//! One single-phase SST cell, precharged at the two voltage references.
//! The grid bridge is switched. The isolation stage can use a periodic SPS
//! solution or continuous switch-level integration. No core saturation,
//! switching-loss feedback, PLL acquisition or protection.
//! All component defaults are examples, not identified hardware parameters.
use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, SQRT_2, TAU};
use wl_physics::Dab;
use wl_solver::dab;
mod switched;
pub use switched::{Device, Edge, SwitchReport, Switching};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub schema: String,
    pub grid_rms_v: f64,
    pub grid_hz: f64,
    pub grid_l_mh: f64,
    pub grid_r_ohm: f64,
    pub afe_khz: f64,
    pub link_ref_v: f64,
    pub link_uf: f64,
    pub dab_khz: f64,
    /// Np/Ns. Series parameters are totals referred to the primary.
    pub ratio: f64,
    pub series_uh: f64,
    pub series_mohm: f64,
    pub output_ref_v: f64,
    pub output_uf: f64,
    /// Resistive loads specified by power at output_ref_v.
    pub load_kw: f64,
    pub step_kw: f64,
    pub step_ms: f64,
    pub duration_ms: f64,
    /// Select continuous time-domain integration of all twelve devices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub switching: Option<Switching>,
}

impl Default for Input {
    fn default() -> Self {
        Self {
            schema: "wl.sst.v1".into(),
            grid_rms_v: 1100.,
            grid_hz: 50.,
            grid_l_mh: 3.,
            grid_r_ohm: 0.1,
            afe_khz: 10.,
            link_ref_v: 2000.,
            link_uf: 160.,
            dab_khz: 100.,
            ratio: 1.5,
            series_uh: 40.,
            series_mohm: 100.,
            output_ref_v: 1500.,
            output_uf: 200.,
            load_kw: 25.,
            step_kw: 50.,
            step_ms: 60.,
            duration_ms: 160.,
            switching: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Output {
    pub schema: String,
    pub source: String,
    pub samples: Vec<Sample>,
    pub summary: Summary,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub switching: Option<SwitchReport>,
}

/// One sample at each DAB cycle boundary. Circuit states are instantaneous.
/// Powers refer to the preceding interval, with the first sample previewing
/// initial conditions. The two converter clocks can be asynchronous.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Sample {
    pub time_ms: f64,
    pub grid_v: f64,
    pub grid_a: f64,
    pub link_v: f64,
    pub output_v: f64,
    pub phase_deg: f64,
    pub dab_peak_a: f64,
    pub dab_rms_a: f64,
    pub dab_kw: f64,
    pub load_kw: f64,
    pub afe_modulation: f64,
    pub afe_limited: bool,
    pub dab_limited: bool,
    pub grid_kw: f64,
    pub dab_input_kw: f64,
    pub loss_kw: f64,
}

/// Averages, extrema and RMS cover the last line period. Limiter counts
/// and the energy residual cover the entire record, including the load step.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Summary {
    pub grid_rms_a: f64,
    pub power_factor: f64,
    pub grid_kw: f64,
    pub link_mean_v: f64,
    pub link_min_v: f64,
    pub link_max_v: f64,
    pub output_mean_v: f64,
    pub output_min_v: f64,
    pub output_max_v: f64,
    pub load_kw: f64,
    pub dab_peak_a: f64,
    pub energy_error_j: f64,
    pub afe_limited_cycles: usize,
    pub dab_limited_cycles: usize,
    pub dab_kw: f64,
    /// Line and DAB series resistances plus modeled device conduction.
    pub losses_kw: f64,
}

impl Input {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != "wl.sst.v1" {
            return Err("Expected wl.sst.v1".into());
        }
        for (name, value, lo, hi) in [
            ("grid_rms_v", self.grid_rms_v, 100., 3500.),
            ("grid_hz", self.grid_hz, 40., 70.),
            ("grid_l_mh", self.grid_l_mh, 0.1, 50.),
            ("grid_r_ohm", self.grid_r_ohm, 0., 5.),
            ("afe_khz", self.afe_khz, 2., 40.),
            ("link_ref_v", self.link_ref_v, 100., 5000.),
            ("link_uf", self.link_uf, 10., 5000.),
            ("dab_khz", self.dab_khz, 20., 250.),
            ("ratio", self.ratio, 0.1, 10.),
            ("series_uh", self.series_uh, 1., 1000.),
            ("series_mohm", self.series_mohm, 0., 5000.),
            ("output_ref_v", self.output_ref_v, 100., 5000.),
            ("output_uf", self.output_uf, 10., 5000.),
            ("load_kw", self.load_kw, 0., 150.),
            ("step_kw", self.step_kw, 0., 150.),
            ("duration_ms", self.duration_ms, 1000. / self.grid_hz, 500.),
            ("step_ms", self.step_ms, 0., self.duration_ms),
        ] {
            if !(lo..=hi).contains(&value) {
                return Err(format!("{name} must be in [{lo}, {hi}]"));
            }
        }
        if self.link_ref_v <= self.grid_rms_v * SQRT_2 {
            return Err("The boost link reference must exceed the AC peak voltage".into());
        }
        if let Some(s) = &self.switching {
            s.validate(self)?;
        }
        Ok(())
    }

    fn grid(&self, time: f64) -> f64 {
        SQRT_2 * self.grid_rms_v * (TAU * self.grid_hz * time).sin()
    }

    fn load_w(&self, time: f64) -> f64 {
        1e3 * if time + EPS < self.step_ms * 1e-3 {
            self.load_kw
        } else {
            self.step_kw
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct State {
    current: f64,
    link: f64,
    output: f64,
}

impl State {
    fn joules(self, p: &Input) -> f64 {
        0.5 * (p.grid_l_mh * 1e-3 * self.current.powi(2)
            + p.link_uf * 1e-6 * self.link.powi(2)
            + p.output_uf * 1e-6 * self.output.powi(2))
    }
}

/// PI in the energy domain. Error is in J, output and integrator in W.
/// Freeze only integration that would drive the command further into a rail.
fn demand(integral: &mut f64, error: f64, kp: f64, ki_dt: f64, ff: f64, limit: f64) -> (f64, bool) {
    let raw = ff + *integral + kp * error;
    let cmd = raw.clamp(0., limit);
    if (raw - cmd) * error <= 0. {
        *integral += ki_dt * error;
    }
    (cmd, raw != cmd)
}

#[derive(Default, Clone, Copy, Debug)]
struct Afe {
    integral: f64,
    cycles: usize,
    limited_cycles: usize,
    duty: f64,
    limited: bool,
    // Five intervals per center-aligned carrier: 0, +/-V, 0, +/-V, 0.
    stops: [f64; 5],
}

impl Afe {
    fn update(&mut self, p: &Input, state: State, pin: f64) {
        let period = 1e-3 / p.afe_khz;
        let t = self.cycles as f64 * period;
        let omega = TAU * p.grid_hz;
        let line_l = p.grid_l_mh * 1e-3;
        let c = p.link_uf * 1e-6;
        // At unity PF, dE/dt contains -P cos(2 wt). Follow that ripple
        // rather than forcing a distorted input current to suppress it.
        let ripple = pin / (2. * omega);
        let target = 0.5 * c * p.link_ref_v.powi(2) - ripple * (2. * omega * t).sin();
        let error = target - 0.5 * c * state.link.powi(2);
        let ff = pin + p.grid_r_ohm * (pin / p.grid_rms_v).powi(2);
        // Nominal power feedforward and PI correction in the same units.
        let prior = self.integral;
        let (power, saturated) = demand(
            &mut self.integral,
            error,
            80.,
            1600. * period,
            ff,
            f64::INFINITY,
        );

        // Ideal grid synchronization. Predict the bridge voltage for the
        // next sample of a sinusoidal reference, including L and R drops.
        let end_i = power / p.grid_rms_v.powi(2) * p.grid(t + period);
        let avg_i = 0.5 * (end_i + state.current);
        let command = p.grid(t + 0.5 * period)
            - p.grid_r_ohm * avg_i
            - line_l * (end_i - state.current) / period;
        let predicted_link = state.link + (avg_i * command - pin) * period / (2. * c * state.link);
        let bus = if predicted_link > 0. {
            predicted_link
        } else {
            state.link
        };
        let modulation = command / bus;
        self.duty = modulation.clamp(-1., 1.);
        if modulation.abs() > 1. {
            // Freeze the slow voltage integrator when the current loop rails.
            self.integral = prior;
        }
        self.limited = saturated || modulation.abs() > 1.;
        self.limited_cycles += usize::from(self.limited);
        self.cycles += 1;
        let d = self.duty.abs();
        self.stops = [
            t + (1. - d) * 0.25 * period,
            t + (1. + d) * 0.25 * period,
            t + (3. - d) * 0.25 * period,
            t + (3. + d) * 0.25 * period,
            self.cycles as f64 * period,
        ];
    }

    /// Pulse edges, including both crossings of each leg, are exact events.
    fn interval(&self, time: f64) -> (f64, f64) {
        let k = self.stops.partition_point(|&edge| edge <= time + EPS);
        let sign = if k == 1 || k == 3 {
            self.duty.signum()
        } else {
            0.
        };
        (sign, self.stops[k])
    }
}

struct Isolation {
    integral: f64,
    limited_cycles: usize,
}

impl Isolation {
    fn update(&mut self, p: &Input, state: State) -> Result<(dab::Point, bool), String> {
        let model = Dab {
            vin_v: state.link,
            vout_v: state.output,
            ratio: p.ratio,
            series_h: p.series_uh * 1e-6,
            frequency_hz: p.dab_khz * 1e3,
            series_ohm: p.series_mohm * 1e-3,
        };
        let error = 0.5 * p.output_uf * 1e-6 * (p.output_ref_v.powi(2) - state.output.powi(2));
        // Invert the *ideal* SPS law only for the phase command. Actual
        // bridge powers below come from the lossy RL solution. No measured
        // load feedforward, so a load step perturbs the output voltage.
        let max_power =
            model.vin_v * model.ratio * model.vout_v / (8. * model.frequency_hz * model.series_h);
        let (power, limited) = demand(
            &mut self.integral,
            error,
            1000.,
            320000. / model.frequency_hz,
            0.,
            max_power,
        );
        self.limited_cycles += usize::from(limited);
        let phase = 0.5 * PI * (1. - (1. - power / max_power).sqrt());
        let point = dab::at_phase(model, phase).map_err(|e| e.to_string())?;
        Ok((point, limited))
    }
}

// Time comparisons only. About 100 million times smaller than a typical
// integration step. Avoid falling back into a just-completed PWM interval.
const EPS: f64 = 1e-14;

#[derive(Default)]
struct Energy {
    grid: f64,
    loss: f64,
    load: f64,
    dab: f64,
}

impl Energy {
    fn add(&mut self, other: &Self) {
        self.grid += other.grid;
        self.loss += other.loss;
        self.load += other.load;
        self.dab += other.dab;
    }
}

/// Advance the three energy stores with a fixed bridge state and fixed
/// cycle-averaged DAB port powers. No voltage source holds either capacitor.
fn advance(
    p: &Input,
    s: &mut State,
    t: f64,
    h: f64,
    sign: f64,
    isolated: &dab::Point,
) -> Result<Energy, String> {
    let vg = p.grid(t + 0.5 * h);
    let l = p.grid_l_mh * 1e-3;
    let c = p.link_uf * 1e-6;
    // Implicit midpoint equations:
    // 2L(im-i0)/h = vg - R im - sign vm
    // 2C(vm-v0)/h = sign im - Pin/vm
    // Eliminate im. Take the quadratic root continuous as h -> 0.
    let inverse = 1. / (2. * l / h + p.grid_r_ohm);
    let free = (vg + (2. * l / h) * s.current) * inverse;
    let a = 2. * c / h + sign * sign * inverse;
    let b = 2. * c / h * s.link + sign * free;
    let mid_v = (b + (b * b - 4. * a * isolated.pin_w).sqrt()) / (2. * a);
    let mid_i = free - sign * inverse * mid_v;
    s.current = 2. * mid_i - s.current;
    s.link = 2. * mid_v - s.link;

    // Exact resistive load update for E' = Pout - 2G E / C.
    let cout = p.output_uf * 1e-6;
    let conductance = p.load_w(t) / p.output_ref_v.powi(2);
    let x = 2. * conductance * h / cout;
    let factor = if x == 0. { 1. } else { -(-x).exp_m1() / x };
    let delta = (isolated.pout_w - conductance * s.output.powi(2)) * h * factor;
    s.output = (s.output.powi(2) + 2. * delta / cout).sqrt();
    if !(0.05..=3.).contains(&(s.link / p.link_ref_v))
        || !(0.05..=3.).contains(&(s.output / p.output_ref_v))
        || !s.current.is_finite()
    {
        return Err(format!(
            "SST bus outside model range at {:.4} ms",
            (t + h) * 1e3
        ));
    }
    Ok(Energy {
        grid: vg * mid_i * h,
        loss: (p.grid_r_ohm * mid_i.powi(2) + isolated.loss_w) * h,
        load: isolated.pout_w * h - delta,
        dab: isolated.pout_w * h,
    })
}

struct LastPeriod {
    net: Energy,
    line_i2: f64,
    link: f64,
    link_min: f64,
    link_max: f64,
    output: f64,
    output_min: f64,
    output_max: f64,
    dab_peak: f64,
}

impl LastPeriod {
    fn new() -> Self {
        Self {
            net: Energy::default(),
            line_i2: 0.,
            link: 0.,
            link_min: f64::INFINITY,
            link_max: 0.,
            output: 0.,
            output_min: f64::INFINITY,
            output_max: 0.,
            dab_peak: 0.,
        }
    }

    fn add(&mut self, before: State, after: State, h: f64, energy: &Energy, peak: f64) {
        self.net.add(energy);
        // Integrate the square of the linear interpolant, retaining the
        // switching ripple even when samples align with carrier boundaries.
        let (a, b) = (before.current, after.current);
        self.line_i2 += h * (a * a + a * b + b * b) / 3.;
        self.link += h * (before.link + after.link) * 0.5;
        self.link_min = self.link_min.min(before.link).min(after.link);
        self.link_max = self.link_max.max(before.link).max(after.link);
        self.output += h * (before.output + after.output) * 0.5;
        self.output_min = self.output_min.min(before.output).min(after.output);
        self.output_max = self.output_max.max(before.output).max(after.output);
        self.dab_peak = self.dab_peak.max(peak);
    }
    fn summary(
        &self,
        p: &Input,
        residual: f64,
        afe_limited_cycles: usize,
        dab_limited_cycles: usize,
    ) -> Summary {
        let rms = (self.line_i2 * p.grid_hz).sqrt();
        let power = self.net.grid * p.grid_hz;
        Summary {
            grid_rms_a: rms,
            power_factor: if rms > 0. {
                power / (rms * p.grid_rms_v)
            } else {
                0.
            },
            grid_kw: power * 1e-3,
            link_mean_v: self.link * p.grid_hz,
            link_min_v: self.link_min,
            link_max_v: self.link_max,
            output_mean_v: self.output * p.grid_hz,
            output_min_v: self.output_min,
            output_max_v: self.output_max,
            load_kw: self.net.load * p.grid_hz * 1e-3,
            dab_peak_a: self.dab_peak,
            energy_error_j: residual,
            afe_limited_cycles,
            dab_limited_cycles,
            dab_kw: self.net.dab * p.grid_hz * 1e-3,
            losses_kw: self.net.loss * p.grid_hz * 1e-3,
        }
    }
}

impl Input {
    pub fn solve(&self, mut progress: impl FnMut(usize, usize) -> bool) -> Result<Output, String> {
        self.validate()?;
        if let Some(settings) = &self.switching {
            return switched::solve(self, settings, &mut progress);
        }
        let p = self;
        let end = p.duration_ms * 1e-3;
        let final_period = end - p.grid_hz.recip();
        let load_step = p.step_ms * 1e-3;
        let period = 1e-3 / p.dab_khz;
        let total = ((end - EPS) / period).ceil() as usize;
        let mut state = State {
            current: 0.,
            link: p.link_ref_v,
            output: p.output_ref_v,
        };
        let mut afe = Afe::default();
        let mut dc = Isolation {
            integral: p.load_kw * 1000.,
            limited_cycles: 0,
        };
        let initial_energy = state.joules(p);
        let mut record = Energy::default();
        let mut last = LastPeriod::new();
        let mut samples = Vec::with_capacity(total + 1);
        let mut t = 0.;
        for k in 0..total {
            if k % 128 == 0 && !progress(k, total) {
                return Err("SST simulation cancelled".into());
            }
            let (point, limited) = dc.update(p, state)?;
            let start = t;
            let stop = if k + 1 == total {
                end
            } else {
                (k + 1) as f64 * period
            };
            let mut cycle = Energy::default();
            let mut afe_limited = false;
            while t + EPS < stop {
                if t + EPS >= afe.stops[4] {
                    afe.update(p, state, point.pin_w);
                }
                afe_limited |= afe.limited;
                let (sign, edge) = afe.interval(t);
                // Split at PWM edges, the load transition and the start of
                // the reporting window. Limit the step on slow DAB clocks.
                let mut next = edge.min(stop).min(t + 10e-6);
                for event in [load_step, final_period] {
                    if t + EPS < event {
                        next = next.min(event);
                    }
                }
                let before = state;
                let h = next - t;
                let energy = advance(p, &mut state, t, h, sign, &point)?;
                if t + EPS >= final_period {
                    last.add(before, state, h, &energy, point.peak_a);
                }
                cycle.add(&energy);
                t = next;
            }
            t = stop;
            record.add(&cycle);
            let scale = 1e-3 / (stop - start);
            let sample = Sample {
                time_ms: t * 1e3,
                grid_v: p.grid(t),
                grid_a: state.current,
                link_v: state.link,
                output_v: state.output,
                phase_deg: point.phase_rad.to_degrees(),
                dab_peak_a: point.peak_a,
                dab_rms_a: point.rms_a,
                dab_kw: point.pout_w * 1e-3,
                load_kw: cycle.load * scale,
                afe_modulation: afe.duty,
                afe_limited,
                dab_limited: limited,
                grid_kw: cycle.grid * scale,
                dab_input_kw: point.pin_w * 1e-3,
                loss_kw: cycle.loss * scale,
            };
            if k == 0 {
                samples.push(Sample {
                    time_ms: 0.,
                    grid_v: 0.,
                    grid_a: 0.,
                    link_v: p.link_ref_v,
                    output_v: p.output_ref_v,
                    grid_kw: 0.,
                    load_kw: p.load_w(0.) * 1e-3,
                    loss_kw: point.loss_w * 1e-3,
                    ..sample
                });
            }
            samples.push(sample);
        }
        if !progress(total, total) {
            return Err("SST simulation cancelled".into());
        }

        let residual = record.grid - record.load - record.loss - (state.joules(p) - initial_energy);
        let summary = last.summary(p, residual, afe.limited_cycles, dc.limited_cycles);
        Ok(Output {
            schema: "wl.sst-results.v1".into(),
            source: "simulation".into(),
            samples,
            summary,
            switching: None,
        })
    }
}

#[cfg(test)]
mod tests;
