//! Synthetic oscilloscope samples, independent of the electrical solution.
//! The input trace is piecewise linear with duplicate times at switching edges.
use super::{Output, Result};
use serde::{Deserialize, Serialize};
use std::{f64::consts::TAU, fmt::Write};

pub const MAX_SAMPLES: usize = 200_000;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub current_ma: f64,
    pub voltage_mv: f64,
    pub sample_mhz: f64,
    pub ringing_pct: f64,
    pub ringing_mhz: f64,
    pub decay_ns: f64,
    pub seed: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            current_ma: 50.,
            voltage_mv: 100.,
            sample_mhz: 20.,
            ringing_pct: 2.,
            ringing_mhz: 2.,
            decay_ns: 300.,
            seed: 42,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub settings: Settings,
    pub mode: String,
    /// Measured and clean signals share a uniform [µs, A, V, V] sample grid.
    pub trace: Vec<[f64; 4]>,
    pub clean: Vec<[f64; 4]>,
    /// Sampled current statistics, independent of solver peak and RMS.
    pub peak_a: f64,
    pub rms_a: f64,
    /// Distinct instants with a voltage jump on either probe through the last sample.
    pub event_count: usize,
    status: String,
    channels: [String; 3],
}

impl Settings {
    fn sample_count(&self, rows: &[[f64; 4]]) -> Result<usize> {
        for (value, low, high, name) in [
            (self.current_ma, 0., 1e6, "电流底噪 (mA)"),
            (self.voltage_mv, 0., 1e6, "电压底噪 (mV)"),
            (self.sample_mhz, 0.001, 1000., "采样率 (MS/s)"),
            (self.ringing_pct, 0., 100., "振铃系数 (%)"),
            (self.ringing_mhz, 0.001, 500., "振铃频率 (MHz)"),
            (self.decay_ns, 0.001, 1e7, "衰减时间常数 (ns)"),
        ] {
            if !(low..=high).contains(&value) {
                return Err(format!("{name} 应在 {low} 至 {high} 之间"));
            }
        }
        if self.ringing_pct > 0. && self.sample_mhz <= 2. * self.ringing_mhz {
            return Err("采样率须大于振铃频率的 2 倍，请提高采样率或关闭振铃".into());
        }
        if rows.len() < 2
            || rows.iter().flatten().any(|v| !v.is_finite())
            || rows.windows(2).any(|w| w[1][0] < w[0][0])
        {
            return Err("原始波形须包含至少两行有限数值，时间不能倒退".into());
        }
        let intervals = (rows[rows.len() - 1][0] - rows[0][0]) * self.sample_mhz;
        // Match the PWM solver's time tolerance at an integral endpoint.
        let last = (intervals + 32. * f64::EPSILON * intervals).floor();
        if last >= MAX_SAMPLES as f64 {
            return Err(format!(
                "超过 {MAX_SAMPLES} 个采样点，请降低采样率或缩短仿真时长"
            ));
        }
        if last < 1. {
            return Err("不足两个采样点，请提高采样率或延长仿真时长".into());
        }
        Ok(last as usize + 1)
    }

    pub fn measure(&self, out: &Output) -> Result<Record> {
        let rows = &out.trace;
        let count = self.sample_count(rows)?;
        let mut state = Sampler::new(self.seed);
        let Samples {
            trace,
            clean,
            peak,
            sum,
            event_count,
        } = self.sample(rows, count, &mut state, false)?;
        Ok(Record {
            settings: *self,
            mode: out.mode.clone(),
            status: out.status.clone(),
            channels: out
                .channels
                .clone()
                .unwrap_or_else(|| match out.mode.as_str() {
                    "DAB" => ["原边电流", "原边桥电压", "副边桥电压折算至原边"].map(String::from),
                    "RLC" => ["串联电流", "电源电压", "电容组电压"].map(String::from),
                    _ => ["电流", "电压 1", "电压 2"].map(String::from),
                }),
            trace,
            clean,
            peak_a: peak,
            rms_a: (sum / count as f64).sqrt(),
            event_count,
        })
    }
}

pub(super) struct Sampler {
    taken: u64,
    noise: Gaussian,
    ring: Ring,
}
impl Sampler {
    pub(super) fn new(seed: u32) -> Self {
        Self {
            taken: 0,
            noise: Gaussian {
                state: seed.into(),
                spare: None,
            },
            ring: Ring::default(),
        }
    }
}

pub(super) struct Samples {
    pub trace: Vec<[f64; 4]>,
    pub clean: Vec<[f64; 4]>,
    peak: f64,
    sum: f64,
    event_count: usize,
}

impl Settings {
    pub(super) fn block(&self, rows: &[[f64; 4]], state: &mut Sampler) -> Result<Samples> {
        if state.taken == 0 {
            self.sample_count(rows)?;
        }
        let end = rows.last().unwrap()[0] * self.sample_mhz;
        let after = (end + 32. * f64::EPSILON * end).floor() as u64 + 1;
        let n = after.saturating_sub(state.taken) as usize;
        if !(1..=MAX_SAMPLES).contains(&n) {
            return Err("连续采样点数超限".into());
        }
        self.sample(rows, n, state, true)
    }
    fn sample(
        &self,
        rows: &[[f64; 4]],
        count: usize,
        state: &mut Sampler,
        stream: bool,
    ) -> Result<Samples> {
        let origin = if stream { 0. } else { rows[0][0] };
        let mut trace = Vec::with_capacity(count);
        let mut clean = Vec::with_capacity(count);
        let (mut peak, mut sum) = (0_f64, 0.);
        let noise = &mut state.noise;
        let ring = &mut state.ring;
        let mut time = rows[0][0];
        let mut next = 0;
        let mut event_count = 0;
        // A final fractional interval can contain a switching edge even
        // when it contains no sample. Preserve that transient into the next block.
        for k in 0..count + usize::from(stream) {
            let tail = k == count;
            let t = if tail {
                time.max(rows.last().unwrap()[0])
            } else {
                origin + (state.taken + k as u64) as f64 / self.sample_mhz
            };
            if !tail && k > 0 && t <= time {
                return Err("时间分辨率不足，请降低采样率".into());
            }
            let tol = 32. * f64::EPSILON * t.abs().max(rows[0][0].abs());
            // Consume whole groups of equal times. The right limit is the
            // last row in the group, while interpolation ends at the next left limit.
            while next < rows.len() && rows[next][0] <= t + tol {
                let left = rows[next];
                next += 1;
                while next < rows.len() && rows[next][0] == left[0] {
                    next += 1;
                }
                let right = rows[next - 1];
                let jump = [2, 3].map(|i| {
                    let dv = right[i] - left[i];
                    let scale = left[i].abs().max(right[i].abs()).max(1.);
                    if dv.abs() > 64. * f64::EPSILON * scale {
                        dv
                    } else {
                        0.
                    }
                });
                if jump != [0., 0.] {
                    if !tail {
                        event_count += 1;
                    }
                    let edge = left[0].clamp(time, t);
                    ring.advance(edge - time, self);
                    time = edge;
                    for (state, dv) in ring.state.iter_mut().zip(jump) {
                        state[0] += dv * (self.ringing_pct / 100.);
                    }
                }
            }
            ring.advance(t - time, self);
            time = t;
            if tail {
                break;
            }
            let mut x = rows[next - 1];
            if let Some(y) = rows.get(next) {
                let f = ((t - x[0]) / (y[0] - x[0])).clamp(0., 1.);
                for i in 1..4 {
                    x[i] += f * (y[i] - x[i]);
                }
            }
            x[0] = t;
            let mut y = x;
            y[1] += noise.normal() * self.current_ma * 1e-3;
            for (value, state) in y[2..].iter_mut().zip(ring.state) {
                *value += state[1] + noise.normal() * self.voltage_mv * 1e-3;
            }
            if !x.iter().chain(&y).all(|v| v.is_finite()) {
                return Err("采样数据超出数值范围，请检查电路与噪声设置".into());
            }
            peak = peak.max(y[1].abs());
            sum += y[1] * y[1];
            trace.push(y);
            clean.push(x);
        }
        if !sum.is_finite() {
            return Err("采样电流有效值超出数值范围".into());
        }
        state.taken += count as u64;
        Ok(Samples {
            trace,
            clean,
            peak,
            sum,
            event_count,
        })
    }
}

/// One damped complex phasor per voltage channel. A jump adds a real
/// amplitude and its imaginary component is the accumulated sine response.
/// Each input row and each sample is visited once, even for overlapping tails.
#[derive(Default)]
struct Ring {
    state: [[f64; 2]; 2],
}

impl Ring {
    fn advance(&mut self, dt_us: f64, settings: &Settings) {
        if dt_us == 0. || self.state == [[0.; 2]; 2] {
            return;
        }
        let decay = (-dt_us * 1000. / settings.decay_ns).exp();
        let (sin, cos) = (TAU * settings.ringing_mhz * dt_us).sin_cos();
        for pair in &mut self.state {
            let [x, y] = *pair;
            *pair = [decay * (x * cos - y * sin), decay * (x * sin + y * cos)];
        }
    }
}

/// SplitMix64 uniforms in (0, 1), transformed in pairs by Box–Muller.
/// Always draw all three channels, including when a channel's RMS is zero.
struct Gaussian {
    state: u64,
    spare: Option<f64>,
}

impl Gaussian {
    fn uniform(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (((z ^ (z >> 31)) >> 12) as f64 + 0.5) / (1u64 << 52) as f64
    }
    fn normal(&mut self) -> f64 {
        if let Some(v) = self.spare.take() {
            return v;
        }
        let radius = (-2. * self.uniform().ln()).sqrt();
        let (sin, cos) = (TAU * self.uniform()).sin_cos();
        self.spare = Some(radius * sin);
        radius * cos
    }
}

impl Record {
    pub fn csv(&self) -> Vec<u8> {
        let mut csv = String::from("schema,source,mode,status,time_us,clean_current_a,clean_voltage1_v,clean_voltage2_v,measured_current_a,measured_voltage1_v,measured_voltage2_v,current_ma,voltage_mv,sample_mhz,ringing_pct,ringing_mhz,decay_ns,seed,current_channel,voltage1_channel,voltage2_channel\n");
        let quote = |x: &String| format!("\"{}\"", x.replace('"', "\"\""));
        let [current, v1, v2] = self.channels.each_ref().map(quote);
        let s = self.settings;
        let params = format!(
            "{},{},{},{},{},{},{},{current},{v1},{v2}",
            s.current_ma,
            s.voltage_mv,
            s.sample_mhz,
            s.ringing_pct,
            s.ringing_mhz,
            s.decay_ns,
            s.seed
        );
        let prefix = format!(
            "wl.scope-measurement.v1,synthetic,{},{}",
            self.mode, self.status
        );
        for ([t, i, a, b], [_, im, am, bm]) in self.clean.iter().zip(&self.trace) {
            writeln!(csv, "{prefix},{t},{i},{a},{b},{im},{am},{bm},{params}").unwrap();
        }
        csv.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::circuit::{Graph, Input};

    fn solve(graph: Graph) -> Output {
        let mut window: serde_json::Value =
            serde_json::from_str(include_str!("../../../../fixtures/mft/v1/design.json")).unwrap();
        window["secondary_offsets_mm"] = serde_json::json!([0]);
        Input {
            schema: "wl.circuit.v1".into(),
            graph,
            window,
        }
        .solve(|_| true)
        .unwrap()
    }

    #[test]
    fn actual_probe_events_reproducibility_and_csv() {
        let s = Settings::default();
        let dab = solve(Graph::default());
        let original = dab.clone();
        let data = s.measure(&dab).unwrap();
        assert_eq!(data.trace.len(), 801);
        assert_eq!(data.event_count, 8);
        assert_eq!(data.clean[200][2], -800.);
        assert_eq!(data.clean[800], *dab.trace.last().unwrap());
        assert_eq!(data, s.measure(&dab).unwrap());
        assert_eq!(dab, original);
        let next = Settings { seed: 43, ..s }.measure(&dab).unwrap();
        assert_ne!(next.trace, data.trace);
        assert_eq!(next.clean, data.clean);
        let csv = String::from_utf8(data.csv()).unwrap();
        assert_eq!(csv.lines().count(), 802);
        let first = csv.lines().nth(1).unwrap();
        assert!(first.starts_with("wl.scope-measurement.v1,synthetic,DAB,PASS,0,"));
        assert!(first.contains(",50,100,20,2,2,300,42,"));
        assert_eq!(
            first.split(',').nth(8).unwrap().parse::<f64>().unwrap(),
            data.trace[0][1]
        );

        // PWM transitions do not cause fictitious steps on the default
        // input source and output capacitor probes.
        let buck = s.measure(&solve(Graph::buck())).unwrap();
        assert_eq!(buck.trace.len(), 8001);
        assert_eq!(buck.event_count, 0);
        assert!(String::from_utf8(buck.csv()).unwrap().contains("C1 电压"));
        assert!(s.measure(&solve(Graph::inverter())).unwrap().event_count > 0);
        let rlc = s.measure(&solve(Graph::rlc())).unwrap();
        assert_eq!(rlc.event_count, 0);
        assert_eq!(rlc.trace.len(), 20_001);
    }

    #[test]
    fn right_limits_and_superposition_of_signed_off_grid_steps() {
        let mut out = solve(Graph::rlc());
        out.trace = vec![
            [1., -1., 0., 0.],
            [1.25, 1., 1., 2.],
            [1.25, 3., 11., -18.],
            [1.35, 4., 11., -18.],
            [1.35, 4., 1., -18.],
            [1.5, 4., 1., -18.],
            [1.5, 5., 1., -18.],
            [2.125, 10., 1251., -1268.],
        ];
        let s = Settings {
            sample_mhz: 4.,
            current_ma: 0.,
            voltage_mv: 0.,
            ringing_mhz: 1.,
            ringing_pct: 10.,
            decay_ns: 1000.,
            ..Default::default()
        };
        let data = s.measure(&out).unwrap();
        assert_eq!(data.event_count, 2);
        assert_eq!(data.trace.len(), 5);
        assert_eq!(data.trace[1], out.trace[2]);
        assert_eq!(data.clean[2], out.trace[6]);
        assert_eq!(data.clean[4], [2., 9., 1001., -1018.]);
        let response = |dt: f64| (TAU * dt).sin() * (-dt).exp();
        for ([t, i, v1, v2], x) in data.trace.iter().zip(&data.clean).skip(2) {
            assert_eq!(*i, x[1]);
            let a = response(t - 1.25);
            let b = response(t - 1.35);
            assert!((v1 - x[2] - (a - b)).abs() < 1e-12);
            assert!((v2 - x[3] + 2. * a).abs() < 1e-12);
        }
        let off = Settings {
            ringing_pct: 0.,
            ..s
        }
        .measure(&out)
        .unwrap();
        assert_eq!(off.clean, off.trace);
        assert_eq!(off.peak_a, 9.);
        assert_eq!(off.rms_a, (165_f64 / 5.).sqrt());
    }

    #[test]
    fn independent_white_noise_has_requested_rms_and_zero_mean_at_sample_limit() {
        let mut out = solve(Graph::rlc());
        out.trace = vec![[0.; 4], [1999.99, 0., 0., 0.]];
        let s = Settings {
            sample_mhz: 100.,
            ..Settings::default()
        };
        let data = s.measure(&out).unwrap();
        assert_eq!(data.trace.len(), MAX_SAMPLES);
        let avg = |f: &dyn Fn(&[f64; 4]) -> f64| {
            data.trace.iter().map(f).sum::<f64>() / MAX_SAMPLES as f64
        };
        for (k, sigma) in [(1, 0.05), (2, 0.1), (3, 0.1)] {
            assert!(avg(&|row| row[k]).abs() < sigma * 0.01);
            let rms = avg(&|row| row[k].powi(2)).sqrt();
            assert!((rms - sigma).abs() < sigma * 0.01);
            let lag = data
                .trace
                .windows(2)
                .map(|w| w[0][k] * w[1][k])
                .sum::<f64>();
            assert!(lag.abs() < 0.01 * MAX_SAMPLES as f64 * sigma.powi(2));
            for j in 1..k {
                assert!(avg(&|r| r[k] * r[j]).abs() < 0.01 * sigma * 0.05);
            }
        }
        out.trace[1][0] = 2000.;
        assert!(s.measure(&out).unwrap_err().contains("200000"));
    }

    #[test]
    fn rejects_invalid_inputs_and_under_sampled_ringing() {
        let mut out = solve(Graph::rlc());
        let s = Settings::default();
        for invalid in [
            Settings {
                current_ma: -1.,
                ..s
            },
            Settings {
                voltage_mv: f64::INFINITY,
                ..s
            },
            Settings {
                decay_ns: f64::NAN,
                ..s
            },
            Settings {
                sample_mhz: 0.,
                ..s
            },
            Settings {
                sample_mhz: 4.,
                ..s
            },
            Settings {
                ringing_mhz: 100.,
                ..s
            },
            Settings {
                ringing_pct: 101.,
                ..s
            },
        ] {
            assert!(invalid.measure(&out).is_err());
        }
        assert!(Settings {
            ringing_pct: 0.,
            sample_mhz: 1.,
            ..s
        }
        .measure(&out)
        .is_ok());
        for last in [-1., 0., 0.01, f64::NAN] {
            out.trace = vec![[0.; 4], [last, 0., 0., 0.]];
            assert!(s.measure(&out).is_err());
        }
        out.trace.clear();
        assert!(s.measure(&out).is_err());
    }
}
