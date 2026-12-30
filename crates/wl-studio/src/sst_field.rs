//! One-way SST → foil-window AC FEM. Only the selected period is extended
//! periodically. A nonzero closure current warns of a local transient.
//! DC transport and every nonzero harmonic up to the cutoff contribute to
//! copper loss. They never feed a second resistance into the cell solver.
use super::{Cell, FoilWindow, Harmonic, Settings};
use crate::sst::{Input, Output};
use serde::Serialize;
use std::f64::consts::{SQRT_2, TAU};

#[derive(Clone, PartialEq, Debug)]
pub struct Cycle {
    time_ms: f64,
    frequency_hz: f64,
    ratio: f64,
    // Time normalized to one period, current in primary amperes.
    points: Vec<[f64; 2]>,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema: &'static str,
    pub source: &'static str,
    /// End of the selected DAB interval, in the SST record.
    pub time_ms: f64,
    pub frequency_hz: f64,
    pub rms_a: f64,
    pub dc_a: f64,
    /// Loss from the signed cycle mean alone, both windings.
    pub dc_w: f64,
    /// Difference between the two endpoint currents, before periodization.
    pub closure_a: f64,
    /// Fraction of primary I², including DC. This is not a loss bound.
    pub included_i2_fraction: f64,
    pub primary_w: f64,
    pub secondary_w: f64,
    pub loss_w: f64,
    pub primary: Vec<bool>,
    pub dc_turn_loss_w: Vec<f64>,
    pub turn_loss_w: Vec<f64>,
    pub harmonics: Vec<Harmonic>,
}

// Integral of a linear ramp on [-1, 1] against exp(-i*z*t). A short
// dead-time interval can make direct evaluation of the derivative unstable.
fn sinc(z: f64) -> (f64, f64) {
    if z.abs() < 1e-3 {
        let a = z * z;
        return (1. + a * (a / 120. - 1. / 6.), z * (a / 30. - 1. / 3.));
    }
    let (s, c) = z.sin_cos();
    (s / z, (c - s / z) / z)
}

impl Cycle {
    pub fn at(input: &Input, out: &Output, index: usize) -> Result<Self, String> {
        input.validate()?;
        let k = index.max(1);
        let end = out.samples.get(k).ok_or("请选择完整的 DAB 周期")?;
        let start = out.samples[k - 1];
        let frequency_hz = input.dab_khz * 1e3;
        if ((end.time_ms - start.time_ms) * input.dab_khz - 1.).abs() > 1e-7 {
            return Err("请选择完整的 DAB 周期".into());
        }
        let period_us = 1e6 / frequency_hz;
        if input.switching.is_some() != out.switching.is_some() {
            return Err("SST waveform and input disagree".into());
        }
        let mut points: Vec<[f64; 2]> = if out.switching.is_some() {
            out.edges(input, k)?
                .into_iter()
                .map(|v| [v.time_us / period_us, v.primary_a])
                .collect()
        } else {
            out.switching_cycle(input, k)?
                .into_iter()
                .take_while(|v| v[0] < period_us * (1. + 1e-9))
                .map(|v| [v[0] / period_us, v[1]])
                .collect()
        };
        if points.len() < 2
            || points[0][0].abs() > 1e-8
            || (points.last().unwrap()[0] - 1.).abs() > 1e-8
            || points.iter().flatten().any(|v| !v.is_finite())
            || points.windows(2).any(|w| w[1][0] < w[0][0] - 1e-10)
        {
            return Err("请选择完整的 DAB 周期".into());
        }
        points.first_mut().unwrap()[0] = 0.;
        points.last_mut().unwrap()[0] = 1.;
        Ok(Self {
            time_ms: end.time_ms,
            frequency_hz,
            ratio: input.ratio,
            points,
        })
    }

    /// Exact moments of the piecewise-linear trace, not of a sequence
    /// sampled at irregular switching instants with equal sample weights.
    fn moments(&self) -> (f64, f64) {
        let (mut dc, mut rms2) = (0., 0.);
        for w in self.points.windows(2) {
            let ([t0, a], [t1, b]) = (w[0], w[1]);
            dc += (t1 - t0) * (a + b) / 2.;
            rms2 += (t1 - t0) * (a * a + a * b + b * b) / 3.;
        }
        (dc, rms2.sqrt())
    }

    fn phasor(&self, order: u32) -> [f64; 2] {
        let omega = TAU * f64::from(order);
        let (mut re, mut im) = (0., 0.);
        for w in self.points.windows(2) {
            let ([t0, a], [t1, b]) = (w[0], w[1]);
            let h = t1 - t0;
            let (s, c) = (omega * 0.5 * (t0 + t1)).sin_cos();
            let (v, dv) = sinc(omega * 0.5 * h);
            let u = 0.5 * (a + b) * v;
            let q = 0.5 * (b - a) * dv;
            re += h * (u * c + q * s);
            im += h * (q * c - u * s);
        }
        [SQRT_2 * re, SQRT_2 * im]
    }

    pub fn solve(
        &self,
        window: &serde_json::Value,
        settings: Settings,
        mut progress: impl FnMut(u32, usize) -> bool,
    ) -> Result<Report, String> {
        let request = serde_json::to_vec(window).map_err(|e| e.to_string())?;
        let foil = FoilWindow::prepare(&request, settings, None)?;
        if (foil.ratio - self.ratio).abs() > 1e-8 * self.ratio {
            return Err("T1 与 SST 匝比不一致，请检查绕组或重新导入 T1。".into());
        }
        if !progress(0, 0) {
            return Err("求解已取消".into());
        }
        let (dc_a, rms_a) = self.moments();
        if !rms_a.is_finite() || rms_a <= 0. {
            return Err("没有非零激励电流".into());
        }
        let dc_turn_loss_w: Vec<_> = foil
            .window
            .blocks
            .iter()
            .map(|b| {
                (dc_a * b.ampere_turns).powi(2) * foil.length_m
                    / (b.width_m * b.height_m * foil.mesh_sigma)
            })
            .collect();
        let dc_w = dc_turn_loss_w.iter().sum();
        let mut turn_loss_w = dc_turn_loss_w.clone();
        let mut included_i2_fraction = (dc_a / rms_a).powi(2);
        let mut harmonics = vec![];
        for order in 1..=settings.max_order {
            let phasor = self.phasor(order);
            let rms = phasor[0].hypot(phasor[1]);
            if rms < rms_a * 1e-12 {
                continue;
            }
            included_i2_fraction += (rms / rms_a).powi(2);
            let h = harmonic(
                &foil,
                self.frequency_hz,
                order,
                phasor,
                settings.resolution,
                &mut progress,
            )?;
            for (total, loss) in turn_loss_w.iter_mut().zip(&h.turn_loss_w) {
                *total += loss;
            }
            harmonics.push(h);
        }
        if !progress(0, 0) {
            return Err("求解已取消".into());
        }
        let (mut primary_w, mut secondary_w) = (0., 0.);
        for (&loss, block) in turn_loss_w.iter().zip(&foil.window.blocks) {
            if block.ampere_turns > 0. {
                primary_w += loss;
            } else {
                secondary_w += loss;
            }
        }
        Ok(Report {
            schema: "wl.sst-field-results.v1",
            source: "simulation",
            time_ms: self.time_ms,
            frequency_hz: self.frequency_hz,
            rms_a,
            dc_a,
            dc_w,
            closure_a: self.points.last().unwrap()[1] - self.points[0][1],
            included_i2_fraction: included_i2_fraction.min(1.),
            primary_w,
            secondary_w,
            loss_w: primary_w + secondary_w,
            primary: foil
                .window
                .blocks
                .iter()
                .map(|b| b.ampere_turns > 0.)
                .collect(),
            dc_turn_loss_w,
            turn_loss_w,
            harmonics,
        })
    }
}

fn harmonic(
    foil: &FoilWindow,
    frequency_hz: f64,
    order: u32,
    phasor: [f64; 2],
    resolution: usize,
    progress: &mut dyn FnMut(u32, usize) -> bool,
) -> Result<Harmonic, String> {
    let coarse = foil
        .unit_field(frequency_hz, order, resolution / 2, progress)?
        .1
        .loss_w_m;
    let (branch, f) = foil.unit_field(frequency_hz, order, resolution, progress)?;
    let rms_a = phasor[0].hypot(phasor[1]);
    let scale = rms_a.powi(2) * foil.length_m;
    Ok(Harmonic {
        order,
        frequency_hz: frequency_hz * f64::from(order),
        rms_a,
        skin_mm: f.delta_m * 1e3,
        turn_skin_mm: vec![],
        loss_w: f.loss_w_m * scale,
        dc_w: f.dc_w_m * scale,
        coarse_w: coarse * scale,
        rac_mohm: branch.resistance_ohm * 1e3,
        rdc_mohm: f.dc_w_m * foil.length_m * 1e3,
        leakage_uh: branch.leakage_h * 1e6,
        balance_error: f.balance_error,
        current_error: f.current_error,
        x_mm: f.x_m.into_iter().map(|x| x * 1e3).collect(),
        y_mm: f.y_m.into_iter().map(|y| y * 1e3).collect(),
        cells: f
            .cells
            .into_iter()
            .map(|c| Cell::scaled(c, phasor, rms_a, &foil.turn_sigma))
            .collect(),
        turn_loss_w: f.turn_loss_w_m.into_iter().map(|x| x * scale).collect(),
        primary: foil
            .window
            .blocks
            .iter()
            .map(|b| b.ampere_turns > 0.)
            .collect(),
    })
}

#[cfg(test)]
#[path = "sst_field/tests.rs"]
mod tests;
