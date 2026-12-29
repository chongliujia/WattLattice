//! Voltage-driven two-port comparison. Each frame and each resolution gets
//! its own phase for the same output power. Per-order currents are complex,
//! so field interference is retained inside each foil before integrating loss.
use super::{
    fringing::{self, Case, Report, Spec, Turn},
    FoilWindow, Output, Settings,
};
use serde::Serialize;
use wl_physics::Dab;
use wl_solver::{
    ac::{fringing as fem, ports},
    dab::ports as bridge,
};

pub const NEED_COUPLED: &str = "带载气隙对照需要 DAB 频变阻抗耦合";
const UNREACHABLE: &str = "当前谐波与外接阻抗下无法达到目标功率，请降低目标功率或增加谐波阶次";

#[derive(Debug, Serialize)]
pub struct Study {
    pub target_w: f64,
    pub peak_limit_a: f64,
    pub gapped: Point,
    pub closed: Point,
    pub delta_loss_w: f64,
    pub delta_eddy_w: f64,
    pub coarse_delta_loss_w: f64,
    pub turns: Vec<TurnLoss>,
    /// Ascending odd orders. Each carries its own matched pair of meshes.
    pub harmonics: Vec<Harmonic>,
}

#[derive(Debug, Serialize)]
pub struct Point {
    pub phase_deg: f64,
    pub pin_w: f64,
    pub pout_w: f64,
    pub external_w: f64,
    pub primary_rms_a: f64,
    pub secondary_rms_a: f64,
    pub primary_peak_a: f64,
    pub secondary_peak_a: f64,
    pub loss_w: f64,
    pub eddy_w: f64,
    pub balance_w: f64,
    pub coarse_loss_w: f64,
}

#[derive(Debug, Serialize)]
pub struct TurnLoss {
    pub primary: bool,
    pub clearance_mm: f64,
    pub closed_w: f64,
    pub gapped_w: f64,
    pub delta_w: f64,
    pub closed_eddy_w: f64,
    pub gapped_eddy_w: f64,
}

#[derive(Debug, Serialize)]
pub struct Harmonic {
    pub order: u32,
    #[serde(flatten)]
    pub field: Report,
}

#[derive(Debug, Serialize)]
pub struct Drive {
    /// Both positive into the transformer, physical RMS [real, imaginary] A.
    pub primary_a: [f64; 2],
    pub secondary_a: [f64; 2],
    /// Physical port order P,S. Z excludes the external primary series branch.
    pub impedance_ohm: [[[f64; 2]; 2]; 2],
    pub turn_loss_w: Vec<f64>,
}

impl Study {
    pub fn mesh_change(&self) -> f64 {
        [&self.gapped, &self.closed]
            .into_iter()
            .map(|p| (p.loss_w - p.coarse_loss_w).abs() / p.loss_w)
            .fold(0., f64::max)
    }

    pub fn peak_exceeded(&self) -> bool {
        self.gapped.primary_peak_a.max(self.closed.primary_peak_a) > self.peak_limit_a
    }
}

impl Point {
    fn from_solution<'a>(
        p: &bridge::Point,
        coarse_loss_w: f64,
        fields: impl Iterator<Item = &'a Case>,
    ) -> Result<Self, String> {
        let mut loss_w = 0.;
        let mut eddy_w = 0.;
        for field in fields {
            loss_w += field.loss_w;
            eddy_w += field.eddy_w;
        }
        let balance_w = p.pin_w - p.pout_w - p.external_w - loss_w;
        if !balance_w.is_finite()
            || balance_w.abs() > 1e-7 * p.pin_w.max(1.)
            || (loss_w - p.copper_w).abs() > 1e-6 * loss_w.max(1.)
        {
            return Err("带载磁场铜损与端口功率不平衡".into());
        }
        Ok(Self {
            phase_deg: p.phase_rad.to_degrees(),
            pin_w: p.pin_w,
            pout_w: p.pout_w,
            external_w: p.external_w,
            primary_rms_a: p.primary_rms_a,
            primary_peak_a: p.primary_peak_a,
            secondary_rms_a: p.secondary_rms_a,
            secondary_peak_a: p.secondary_peak_a,
            loss_w,
            eddy_w,
            balance_w,
            coarse_loss_w,
        })
    }
}

fn check(ok: bool) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err("求解已取消".into())
    }
}

type Progress<'a> = dyn FnMut(usize, u32, usize) -> bool + 'a;

struct Grid {
    gapped: bridge::Point,
    closed: bridge::Point,
    harmonics: Vec<Harmonic>,
}

fn grid(
    spec: Spec,
    foil: &FoilWindow,
    settings: Settings,
    res: usize,
    coarse: Option<&[f64]>,
    progress: &mut Progress<'_>,
) -> Result<Grid, String> {
    let op = &foil.op;
    let w = &foil.window;
    let freq = |order| op.frequency_hz * f64::from(order);
    let mut pairs = Vec::new();
    for order in (1..=settings.max_order).step_by(2) {
        check(progress(1, order, res))?;
        let pair = ports::build(
            w,
            spec.geometry(),
            freq(order),
            foil.mesh_sigma,
            res,
            foil.length_m,
            || progress(0, 0, 0),
        )
        .map_err(|e| {
            let msg = e.to_string();
            if msg.contains("mesh exceeds") {
                "气隙网格超出计算预算，请降低精度或缩小模型".to_owned()
            } else {
                msg
            }
        })?;
        pairs.push(pair);
    }
    let c = Dab {
        vin_v: op.vin_v,
        vout_v: op.vout_v,
        ratio: foil.ratio,
        frequency_hz: op.frequency_hz,
        series_h: op.external_uh * 1e-6,
        series_ohm: op.resistance_mohm * 1e-3,
    };
    let point = |gap: bool| {
        let matrices: Vec<_> = pairs
            .iter()
            .map(|p| if gap { p.gapped.z } else { p.closed.z })
            .collect();
        bridge::for_power(c, &matrices, op.target_w)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| UNREACHABLE.to_owned())
    };
    let gapped = point(true)?;
    let closed = point(false)?;
    let mut harmonics = Vec::with_capacity(pairs.len());
    for (index, pair) in pairs.into_iter().enumerate() {
        let order = 2 * index as u32 + 1;
        check(progress(2, order, res))?;
        let mut excite = |port: ports::Port, point: &bridge::Point| {
            let i = point.currents[index];
            let impedance_ohm = port.z.map(|row| row.map(|v| [v.re, v.im]));
            let field = port
                .evaluate(i, || progress(0, 0, 0))
                .map_err(|e| e.to_string())?;
            let drive = Drive {
                primary_a: [i[0].re, i[0].im],
                secondary_a: [i[1].re, i[1].im],
                impedance_ohm,
                turn_loss_w: field
                    .field
                    .turn_loss_w_m
                    .iter()
                    .map(|v| v * foil.length_m)
                    .collect(),
            };
            let raw = fem::Case {
                primary_rms_a: i[0].norm(),
                b_rms_t: field.b_rms_t,
                field: field.field,
                az: field.az,
            };
            Ok::<_, String>((raw, drive))
        };
        let (gap, gp) = excite(pair.gapped, &gapped)?;
        let (ref_case, cp) = excite(pair.closed, &closed)?;
        let g = fringing::eddy(&gap.field, foil);
        let r = fringing::eddy(&ref_case.field, foil);
        let turns = w
            .blocks
            .iter()
            .enumerate()
            .map(|(i, b)| Turn {
                primary: b.ampere_turns > 0.,
                clearance_mm: ((w.width_m - b.x_m - b.width_m) * 1e3).max(0.),
                closed_eddy_w: r[i],
                gapped_eddy_w: g[i],
                delta_eddy_w: g[i] - r[i],
            })
            .collect();
        let x_mm = gap.field.x_m.iter().map(|v| v * 1e3).collect();
        let y_mm = gap.field.y_m.iter().map(|v| v * 1e3).collect();
        let mut gap = Case::new(gap, foil, &g);
        let mut reference = Case::new(ref_case, foil, &r);
        gap.port = Some(gp);
        reference.port = Some(cp);
        let delta_eddy_w = gap.eddy_w - reference.eddy_w;
        let field = Report {
            spec,
            width_mm: w.width_m * 1e3,
            height_mm: w.height_m * 1e3,
            frequency_hz: freq(order),
            target_b_rms_mt: None,
            x_mm,
            y_mm,
            turns,
            gapped: gap,
            closed: reference,
            delta_eddy_w,
            coarse_delta_eddy_w: coarse.map_or(delta_eddy_w, |base| base[index]),
        };
        harmonics.push(Harmonic { order, field });
    }
    Ok(Grid {
        gapped,
        closed,
        harmonics,
    })
}

pub(super) fn solve(
    spec: Spec,
    foil: &FoilWindow,
    s: Settings,
    progress: &mut Progress<'_>,
) -> Result<Output, String> {
    // Retain only the coarse integrals while factoring the finer meshes.
    let mut gap_w = 0.;
    let mut ref_w = 0.;
    let mut coarse = Vec::new();
    for h in grid(spec, foil, s, s.resolution / 2, None, progress)?.harmonics {
        gap_w += h.field.gapped.loss_w;
        ref_w += h.field.closed.loss_w;
        coarse.push(h.field.delta_eddy_w);
    }
    let fine = grid(spec, foil, s, s.resolution, Some(&coarse), progress)?;
    check(progress(0, 0, 0))?;
    let gapped = Point::from_solution(
        &fine.gapped,
        gap_w,
        fine.harmonics.iter().map(|h| &h.field.gapped),
    )?;
    let closed = Point::from_solution(
        &fine.closed,
        ref_w,
        fine.harmonics.iter().map(|h| &h.field.closed),
    )?;
    let mut primary_w = 0.;
    let mut secondary_w = 0.;
    let mut dc_w = 0.;
    let mut turns: Vec<_> = fine.harmonics[0]
        .field
        .turns
        .iter()
        .map(|t| TurnLoss {
            primary: t.primary,
            clearance_mm: t.clearance_mm,
            closed_w: 0.,
            gapped_w: 0.,
            delta_w: 0.,
            closed_eddy_w: 0.,
            gapped_eddy_w: 0.,
        })
        .collect();
    for h in &fine.harmonics {
        let f = &h.field;
        dc_w += f.gapped.dc_w;
        for (i, t) in turns.iter_mut().enumerate() {
            let loss = f.gapped.port.as_ref().unwrap().turn_loss_w[i];
            if t.primary {
                primary_w += loss;
            } else {
                secondary_w += loss;
            }
            t.gapped_w += loss;
            t.closed_w += f.closed.port.as_ref().unwrap().turn_loss_w[i];
            t.gapped_eddy_w += f.turns[i].gapped_eddy_w;
            t.closed_eddy_w += f.turns[i].closed_eddy_w;
            t.delta_w = t.gapped_w - t.closed_w;
        }
    }
    let study = Study {
        target_w: foil.op.target_w,
        peak_limit_a: foil.op.peak_limit_a,
        delta_loss_w: gapped.loss_w - closed.loss_w,
        delta_eddy_w: gapped.eddy_w - closed.eddy_w,
        coarse_delta_loss_w: gapped.coarse_loss_w - closed.coarse_loss_w,
        gapped,
        closed,
        turns,
        harmonics: fine.harmonics,
    };
    Ok(Output {
        schema: "wl.ac-foil-results.v8",
        source: "simulation",
        conductivity_s_m: Some(foil.mesh_sigma),
        path_mm: foil.path_mm,
        ratio: foil.ratio,
        total_rms_a: study.gapped.primary_rms_a,
        included_i2_fraction: None,
        excitation_status: if study.peak_exceeded() {
            "BAND_PEAK_LIMIT"
        } else {
            "BAND_LIMITED"
        },
        loss_w: study.gapped.loss_w,
        dc_w,
        primary_w,
        secondary_w,
        coupled: None,
        feedback: None,
        transient: None,
        heat: None,
        fringing: None,
        harmonics: vec![],
        loaded_gap: Some(Box::new(study)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ac::Input;

    fn case() -> Input {
        let mut input: Input =
            serde_json::from_str(include_str!("../../../../fixtures/ac/loaded-gap.json")).unwrap();
        input.settings.resolution = 2;
        input
    }

    #[test]
    fn matched_power_each_mesh_both_windings_and_mixed_sign_turns() {
        let mut input = case();
        let mut phases = vec![];
        let o = input
            .solve_traced(
                |stage, _, n, res| {
                    if n > 0 {
                        phases.push((stage, n, res));
                    }
                    true
                },
                |_, _| {},
            )
            .unwrap();
        assert_eq!(o.schema, "wl.ac-foil-results.v8");
        assert!(o.fringing.is_none() && o.coupled.is_none() && o.harmonics.is_empty());
        let s = o.loaded_gap.as_ref().unwrap();
        assert_eq!(
            phases,
            [
                (1, 1, 1),
                (1, 3, 1),
                (2, 1, 1),
                (2, 3, 1),
                (1, 1, 2),
                (1, 3, 2),
                (2, 1, 2),
                (2, 3, 2)
            ]
        );
        for p in [&s.closed, &s.gapped] {
            assert!((p.pout_w - s.target_w).abs() < 1e-7);
            assert!(p.balance_w.abs() < 1e-6 && p.loss_w > p.eddy_w);
            assert!(p.primary_peak_a > p.primary_rms_a && p.secondary_peak_a > p.secondary_rms_a);
        }
        assert!((o.loss_w - o.primary_w - o.secondary_w).abs() < 1e-8);
        assert!((o.loss_w - s.gapped.eddy_w - o.dc_w).abs() < 1e-8);
        assert!((s.turns.iter().map(|t| t.delta_w).sum::<f64>() - s.delta_loss_w).abs() < 1e-8);
        assert!(s.gapped.phase_deg != s.closed.phase_deg);
        assert!(s.delta_loss_w < 0. && s.turns.last().unwrap().delta_w > 0.);
        assert!(o.mesh_change() > 0.);
        assert!(!s.peak_exceeded());
        input.window["dab"]["peak_limit_a"] = 10.into();
        input.window["dab"]["resistance_mohm"] = 25.into();
        let second = input.solve(|_, _| true).unwrap();
        let sg = second.loaded_gap.unwrap();
        assert!(sg.peak_exceeded() && sg.gapped.external_w > 0.);
        assert_eq!(second.excitation_status, "BAND_PEAK_LIMIT");
    }

    #[test]
    fn incomplete_gap_comparisons_never_become_results() {
        let mut input = case();
        input.settings.coupled = false;
        assert_eq!(input.solve(|_, _| true).unwrap_err(), NEED_COUPLED);
        input.settings.coupled = true;
        input.heat = Some(Default::default());
        assert_eq!(input.solve(|_, _| true).unwrap_err(), fringing::NEED_FIXED);
        input.heat = None;
        let r = input.solve_traced(|stage, _, n, res| (stage, n, res) != (2, 3, 2), |_, _| {});
        assert_eq!(r.unwrap_err(), "求解已取消");
        input.window["dab"]["target_w"] = 1_000_000.into();
        assert_eq!(input.solve(|_, _| true).unwrap_err(), UNREACHABLE);
    }
}
