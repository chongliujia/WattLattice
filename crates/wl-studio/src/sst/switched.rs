//! Event-driven single-cell SST. The two inductor currents and two bus
//! voltages are continuous, including at a change of PWM carrier or load.
//! A periodic SPS point only initializes the leakage current and supplies
//! the AFE controller's power feed-forward. The solver computes both DAB
//! port powers from the switched path throughout the record.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Switching {
    pub dead_ns: f64,
    pub ron_mohm: [f64; 12],
    pub diode_v: f64,
    /// Optional event-energy screen at 2 kV and 50 A, postprocessing only.
    pub e_on_mj: f64,
    pub e_off_mj: f64,
}

impl Default for Switching {
    fn default() -> Self {
        Self {
            dead_ns: 100.,
            ron_mohm: [20.; 12],
            diode_v: 2.5,
            e_on_mj: 0.,
            e_off_mj: 0.,
        }
    }
}

impl Switching {
    pub(super) fn validate(&self, p: &Input) -> Result<(), String> {
        let max_dead = (200_000. / p.dab_khz.max(p.afe_khz)).min(2000.);
        for (name, value, upper) in [
            ("dead_ns", self.dead_ns, max_dead),
            ("diode_v", self.diode_v, 10.),
            ("e_on_mj", self.e_on_mj, 1000.),
            ("e_off_mj", self.e_off_mj, 1000.),
        ] {
            if !(0.0..=upper).contains(&value) {
                return Err(format!("{name} must be in [0, {upper}]"));
            }
        }
        for (index, r) in self.ron_mohm.iter().enumerate() {
            if !(0.0..=500.).contains(r) {
                return Err(format!("Q{} ron_mohm must be in [0, 500]", index + 1));
            }
        }
        Ok(())
    }

    pub fn switching_j(&self, device: &Device) -> f64 {
        (device.on_va * self.e_on_mj + device.off_va * self.e_off_mj) * 1e-8
    }
}

/// Totals over the entire acquisition. RMS includes the off intervals.
/// Sum of bus V × |I| at hard transitions uses the corresponding side of T1.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Device {
    pub conduction_j: f64,
    pub diode_j: f64,
    pub peak_a: f64,
    pub rms_a: f64,
    pub blocking_v: f64,
    pub turn_ons: usize,
    pub turn_offs: usize,
    pub on_va: f64,
    pub off_va: f64,
    /// Optional postprocessed event energy. Excluded from the circuit balance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_switching_j: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SwitchReport {
    pub devices: [Device; 12],
    /// Leakage-current state at each sample boundary, including t = 0.
    pub primary_a: Vec<f64>,
    #[serde(skip)]
    replay: Option<Replay>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Edge {
    pub time_us: f64,
    pub grid_a: f64,
    pub link_v: f64,
    pub output_v: f64,
    pub primary_a: f64,
    pub afe_v: f64,
    pub primary_v: f64,
    pub secondary_v: f64,
    pub gates: u16,
    pub diodes: u16,
}

mod network;
use network::{Cell, Driver};

#[derive(Clone, Copy, Debug)]
struct Checkpoint {
    afe: Afe,
    gates: Driver,
    cell: Cell,
    phase: f64,
    pin: f64,
}

#[derive(Clone, Debug)]
struct Replay {
    input: Input,
    checkpoints: Vec<Checkpoint>,
}

struct Record {
    devices: [Device; 12],
    last: LastPeriod,
    total: Energy,
}

impl Default for Record {
    fn default() -> Self {
        Self {
            devices: [Device::default(); 12],
            last: LastPeriod::new(),
            total: Energy::default(),
        }
    }
}

struct Run<'a> {
    p: &'a Input,
    sw: &'a Switching,
    end: f64,
    period: f64,
    max_step: f64,
}

impl<'a> Run<'a> {
    fn new(p: &'a Input, sw: &'a Switching) -> Self {
        let period = 1e-3 / p.dab_khz;
        Self {
            p,
            sw,
            end: p.duration_ms * 1e-3,
            period,
            max_step: period / 48.,
        }
    }
}

pub(super) fn solve(
    p: &Input,
    sw: &Switching,
    progress: &mut dyn FnMut(usize, usize) -> bool,
) -> Result<Output, String> {
    Run::new(p, sw).solve(progress)
}

impl Output {
    /// Resolve exactly one selected interval. Samples 0 and 1 both select
    /// the first cycle. Repeated timestamps give left and right limits.
    pub fn edges(&self, input: &Input, index: usize) -> Result<Vec<Edge>, String> {
        let report = self
            .switching
            .as_ref()
            .ok_or("Enable SST switching first")?;
        let sw = input
            .switching
            .as_ref()
            .ok_or("Missing switching settings")?;
        let i = index.max(1);
        let sample = self.samples.get(i).ok_or("Missing SST sample")?;
        if let Some(replay) = &report.replay {
            if &replay.input != input {
                return Err("SST waveform and input disagree".into());
            }
            let mut checkpoint = *replay.checkpoints.get(i - 1).ok_or("Missing SST cycle")?;
            let mut edges = Vec::new();
            Run::new(input, sw).cycle(
                i - 1,
                &mut checkpoint,
                &mut Record::default(),
                Some(&mut edges),
            )?;
            return Ok(edges);
        }
        // Deserialized records omit the private PWM checkpoints.
        let run = input.solve(|_, _| true)?;
        let actual = run.samples.get(i).ok_or("Missing SST cycle")?;
        if [
            (actual.link_v, sample.link_v),
            (actual.output_v, sample.output_v),
            (actual.dab_peak_a, sample.dab_peak_a),
            (actual.time_ms, sample.time_ms),
            (actual.phase_deg, sample.phase_deg),
        ]
        .iter()
        .any(|(a, b)| (a - b).abs() > 1e-8 * a.abs().max(1.))
        {
            return Err("SST waveform and input disagree".into());
        }
        run.edges(input, index)
    }

    pub(crate) fn adjacent_cycles(
        &self,
        input: &Input,
        index: usize,
    ) -> Result<Vec<[f64; 4]>, String> {
        if self.samples.len() < 3 || index >= self.samples.len() {
            return Err("Missing SST sample".into());
        }
        let first = index.clamp(1, self.samples.len() - 2);
        let mut wave: Vec<[f64; 4]> = Vec::new();
        for i in first..=first + 1 {
            let offset = wave.last().map_or(0., |row| row[0]);
            for e in self.edges(input, i)? {
                wave.push([e.time_us + offset, e.primary_a, e.primary_v, e.secondary_v]);
            }
        }
        Ok(wave)
    }
}

impl Run<'_> {
    fn solve(&self, progress: &mut dyn FnMut(usize, usize) -> bool) -> Result<Output, String> {
        let p = self.p;
        let count = ((self.end - EPS) / self.period).ceil() as usize;
        let mut record = Record::default();
        let mut samples = Vec::with_capacity(count + 1);
        let mut checkpoints = Vec::with_capacity(count);
        let mut primary_a = Vec::with_capacity(count + 1);
        let mut dc = Isolation {
            integral: p.load_kw * 1e3,
            limited_cycles: 0,
        };
        let mut cp = Checkpoint {
            afe: Afe::default(),
            gates: Driver::default(),
            cell: Cell {
                bus: State {
                    current: 0.,
                    link: p.link_ref_v,
                    output: p.output_ref_v,
                },
                primary: 0.,
            },
            phase: 0.,
            pin: 0.,
        };
        let mut initial = 0.;
        for k in 0..count {
            if k % 32 == 0 && !progress(k, count) {
                return Err("SST simulation cancelled".into());
            }
            let (point, limited) = dc.update(p, cp.cell.bus)?;
            cp.pin = point.pin_w;
            cp.phase = point.phase_rad;
            if k == 0 {
                cp.cell.primary = point.edges_a[0];
                initial = cp.cell.joules(p);
                primary_a.push(cp.cell.primary);
            }
            checkpoints.push(cp);
            let mut sample = self.cycle(k, &mut cp, &mut record, None)?;
            sample.dab_limited = limited;
            if k == 0 {
                samples.push(Sample {
                    time_ms: 0.,
                    grid_v: 0.,
                    grid_a: 0.,
                    link_v: p.link_ref_v,
                    output_v: p.output_ref_v,
                    grid_kw: 0.,
                    load_kw: p.load_w(0.) * 1e-3,
                    ..sample
                });
            }
            samples.push(sample);
            primary_a.push(cp.cell.primary);
        }
        if !progress(count, count) {
            return Err("SST simulation cancelled".into());
        }
        for d in &mut record.devices {
            d.rms_a = (d.rms_a / self.end).sqrt();
            if self.sw.e_on_mj > 0. || self.sw.e_off_mj > 0. {
                d.estimated_switching_j = Some(self.sw.switching_j(d));
            }
        }
        let balance = record.total.grid
            - record.total.load
            - record.total.loss
            - (cp.cell.joules(p) - initial);
        let summary = record
            .last
            .summary(p, balance, cp.afe.limited_cycles, dc.limited_cycles);
        Ok(Output {
            schema: "wl.sst-results.v1".into(),
            source: "simulation".into(),
            samples,
            summary,
            switching: Some(SwitchReport {
                devices: record.devices,
                primary_a,
                replay: Some(Replay {
                    input: p.clone(),
                    checkpoints,
                }),
            }),
        })
    }
}
#[cfg(test)]
mod tests;
