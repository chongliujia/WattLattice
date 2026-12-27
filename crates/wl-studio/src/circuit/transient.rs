//! Exact zero-state response of a single series RLC loop to a DC voltage step.
//! SI internally. The capacitor trace is the voltage across the entire series bank.
use super::{stage, topology::Series, Output, Result};
use std::f64::consts::TAU;

struct Response {
    volts: f64,
    slope: f64, // Vs / L
    decay: f64, // real decay rate, or the slow pole magnitude when overdamped
    split: f64, // imaginary part or half the real pole separation
    oscillates: bool,
}

impl Response {
    fn new(volts: f64, series: Series) -> Self {
        let l = series.l_uh * 1e-6;
        let alpha = series.r_mohm * 1e-3 / (2. * l);
        let omega = (series.inv_c_uf * 1e6 / l).sqrt();
        let split = ((omega - alpha).abs() * (omega + alpha)).sqrt();
        let oscillates = alpha <= omega;
        // Avoid loss of significance in alpha - split for large R.
        let decay = if oscillates {
            alpha
        } else {
            omega * omega / (alpha + split)
        };
        Self {
            volts,
            slope: volts / l,
            decay,
            split,
            oscillates,
        }
    }

    fn first_peak(&self) -> f64 {
        if self.split == 0. {
            self.decay.recip()
        } else if self.oscillates {
            self.split.atan2(self.decay) / self.split
        } else {
            (2. * self.split / self.decay).ln_1p() / (2. * self.split)
        }
    }

    fn state(&self, t: f64) -> (f64, f64) {
        let a = self.decay * t;
        let e = (-a).exp();
        let q = self.split * t;
        // Write i=(Vs/L) t exp(-a) f(q), retaining the limiting value at
        // repeated poles. exp_m1 avoids subtracting two nearly equal decays.
        let (factor, offset) = if q == 0. {
            (1., 0.)
        } else if self.oscillates {
            (q.sin() / q, 2. * (q / 2.).sin().powi(2))
        } else {
            (-(-2. * q).exp_m1() / (2. * q), 0.)
        };
        let i = self.slope * t * e * factor;
        // Vc starts quadratically. Keep 1-(1+a)exp(-a) and the pole
        // separation correction positive even for very short simulations.
        let critical = if a < 1e-3 {
            a * a * (0.5 + a * (-1. / 3. + a * (1. / 8. - a / 30.)))
        } else {
            -(-a).exp_m1() - e * a
        };
        let correction = if !self.oscillates && q < 1e-4 {
            q * (1. - q * (2. / 3. - q * (1. / 3. - q * 2. / 15.)))
        } else {
            1. - factor
        };
        let v = self.volts * (critical + e * (offset + a * correction));
        (i, v)
    }

    fn times(&self, end: f64) -> Result<Vec<f64>> {
        // Retain at least 96 samples per oscillation while the exponential
        // envelope exceeds floating-point precision. Resolve both decay scales.
        let oscillation = if self.oscillates { self.split } else { 0. };
        let active = end.min(36. / self.decay);
        let cycles = active * oscillation / TAU;
        if cycles > 64. {
            return Err(format!(
                "振荡超过 64 个周期，波形会欠采样，请将时长缩短至 {:.5} µs 以内",
                64. * TAU * 1e6 / oscillation
            ));
        }
        let mut times = Vec::new();
        let mut grid = |span: f64, steps: usize| {
            times.extend((1..steps).map(|k| span * (k as f64 / steps as f64)));
        };
        let uniform = 640;
        grid(end, uniform);
        let samples = (cycles * 96.).ceil() as usize;
        if samples as f64 > uniform as f64 * active / end {
            grid(active, samples);
        }
        let fast = if self.oscillates {
            0.
        } else {
            self.decay + 2. * self.split
        };
        for rate in [self.decay, fast] {
            if rate * end > uniform as f64 / 20. {
                let span = (36. / rate).min(end);
                grid(span, (20. * rate * span).ceil() as usize);
            }
        }
        times.extend([0., self.first_peak().min(end), end]);
        times.sort_by(f64::total_cmp);
        times.dedup();
        Ok(times)
    }

    fn rms(&self, times: &[f64], end: f64) -> f64 {
        // Gauss-Legendre integration avoids division by R and cancellation
        // in the energy balance for nearly lossless, short transients.
        let integral = times
            .windows(2)
            .map(|pair| {
                let mid = (pair[0] + pair[1]) * 0.5;
                let h = (pair[1] - pair[0]) * 0.5;
                let sym =
                    |u: f64| self.state(mid - u * h).0.powi(2) + self.state(mid + u * h).0.powi(2);
                h * (0.6521451548625461 * sym(0.3399810435848563)
                    + 0.3478548451374538 * sym(0.8611363115940526))
            })
            .sum::<f64>();
        (integral / end).sqrt()
    }
}

pub(super) fn step(
    volts: f64,
    series: Series,
    duration_us: f64,
    progress: &mut impl FnMut(&str) -> bool,
) -> Result<Output> {
    stage(progress, "RLC 瞬态")?;
    let response = Response::new(volts, series);
    let end = duration_us * 1e-6;
    let times = response.times(end)?;
    let peak_a = response.state(response.first_peak().min(end)).0;
    let rms_a = response.rms(&times, end);
    stage(progress, "生成波形")?;
    let mut trace: Vec<_> = times
        .into_iter()
        .map(|t| {
            let (i, vc) = response.state(t);
            [t * 1e6, i, volts, vc]
        })
        .collect();
    trace.last_mut().unwrap()[0] = duration_us;
    if !peak_a.is_finite() || !rms_a.is_finite() || !trace.iter().flatten().all(|v| v.is_finite()) {
        return Err("RLC 瞬态超出数值范围，请检查元件值或时长".into());
    }
    Ok(Output {
        schema: "wl.circuit-results.v1".into(),
        source: "simulation".into(),
        mode: "RLC".into(),
        status: "TRANSIENT".into(),
        peak_a,
        rms_a,
        leakage_uh: None,
        series_uh: series.l_uh,
        resistance_mohm: series.r_mohm,
        ratio: None,
        phase_deg: None,
        pout_w: None,
        pin_w: None,
        channels: None,
        steps: None,
        trace,
    })
}
