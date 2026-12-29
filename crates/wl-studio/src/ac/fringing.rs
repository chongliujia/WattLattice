//! Open-secondary comparison at fixed fundamental flux, independent of the
//! load-current solution. A change in magnetizing current is part of this
//! comparison. The two losses must not be superposed on the DAB loss.
use super::{Cell, FoilWindow};
use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, SQRT_2, TAU};
use wl_solver::ac::{fringing as fem, Field};

pub const NEED_FIXED: &str = "气隙对照需要固定铜温和 DAB 激励，请关闭热场与电热迭代";

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub wall_mm: f64,
    pub gap_mm: f64,
    pub area_mm2: f64,
    pub mu_r: f64,
    pub padding_mm: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub loaded: bool,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub spec: Spec,
    pub width_mm: f64,
    pub height_mm: f64,
    pub frequency_hz: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_b_rms_mt: Option<f64>,
    pub x_mm: Vec<f64>,
    pub y_mm: Vec<f64>,
    pub turns: Vec<Turn>,
    pub gapped: Case,
    pub closed: Case,
    pub delta_eddy_w: f64,
    pub coarse_delta_eddy_w: f64,
}

#[derive(Debug, Serialize)]
pub struct Turn {
    pub primary: bool,
    /// Horizontal distance from the foil's right face to the gap mouth.
    pub clearance_mm: f64,
    pub closed_eddy_w: f64,
    pub gapped_eddy_w: f64,
    pub delta_eddy_w: f64,
}

#[derive(Debug, Serialize)]
pub struct Case {
    pub primary_rms_a: f64,
    pub b_rms_mt: f64,
    pub eddy_w: f64,
    pub dc_w: f64,
    pub loss_w: f64,
    pub reactive_var: f64,
    pub balance_error: f64,
    pub current_error: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<super::loaded::Drive>,
    /// Complex nodal A_z, x varies fastest. Loaded cases use the primary bridge
    /// voltage as phase reference. Open cases use the primary current.
    pub az_wb_m: Vec<[f64; 2]>,
    pub cells: Vec<Cell>,
}

// Integrate the actual circulating field, avoiding loss - dc cancellation.
pub(super) fn eddy(field: &Field, foil: &FoilWindow) -> Vec<f64> {
    let mut watts = vec![0.; foil.window.blocks.len()];
    let nx = field.x_m.len() - 1;
    for (i, c) in field.cells.iter().enumerate() {
        if let Some(t) = c.foil {
            let (x, y) = (i % nx, i / nx);
            let dx = field.x_m[x + 1] - field.x_m[x];
            let dy = field.y_m[y + 1] - field.y_m[y];
            watts[t] += c.eddy_sq * dx * dy * foil.length_m / foil.turn_sigma[t];
        }
    }
    watts
}

impl Case {
    pub(super) fn new(raw: fem::Case, foil: &FoilWindow, watts: &[f64]) -> Self {
        let f = raw.field;
        Self {
            port: None,
            primary_rms_a: raw.primary_rms_a,
            b_rms_mt: raw.b_rms_t * 1e3,
            eddy_w: watts.iter().sum(),
            dc_w: f.dc_w_m * foil.length_m,
            loss_w: f.loss_w_m * foil.length_m,
            reactive_var: f.reactive_var_m * foil.length_m,
            balance_error: f.balance_error,
            current_error: f.current_error,
            az_wb_m: raw.az,
            cells: f
                .cells
                .into_iter()
                .map(|c| Cell::scaled(c, [1., 0.], 1., &foil.turn_sigma))
                .collect(),
        }
    }
}

impl Spec {
    pub fn check(&self, height_mm: f64) -> Result<(), String> {
        if !(self.gap_mm.is_finite() && self.gap_mm > 0. && self.gap_mm < height_mm) {
            return Err("请设置大于零且小于窗口高度的磁芯气隙".into());
        }
        if !(0.1..=5000.).contains(&self.wall_mm)
            || !(1.0..=1e6).contains(&self.area_mm2)
            || !(1.0..=1e5).contains(&self.mu_r)
            || !(0.1..=1e4).contains(&self.padding_mm)
        {
            return Err("请检查气隙对照的磁芯壁厚、截面积、相对磁导率和空气域".into());
        }
        Ok(())
    }

    pub(super) fn geometry(self) -> fem::Geometry {
        fem::Geometry {
            wall_m: self.wall_mm * 1e-3,
            gap_m: self.gap_mm * 1e-3,
            padding_m: self.padding_mm * 1e-3,
            mu_r: self.mu_r,
        }
    }

    pub(super) fn solve(
        self,
        foil: &FoilWindow,
        resolution: usize,
        progress: &mut dyn FnMut(u32, usize) -> bool,
    ) -> Result<Report, String> {
        let w = &foil.window;
        let geometry = self.geometry();
        let np = w.blocks.iter().filter(|b| b.ampere_turns > 0.).count();
        let frequency_hz = foil.op.frequency_hz;
        // Fundamental RMS of a symmetric +/-Vin square wave. Set a common
        // reference flux, not a terminal voltage constraint on the FEM.
        let v1 = 2. * SQRT_2 / PI * foil.op.vin_v;
        let target = v1 / (TAU * frequency_hz * np as f64 * self.area_mm2 * 1e-6);
        let mut run = |res| {
            if !progress(0, res) {
                return Err("求解已取消".to_owned());
            }
            fem::solve(
                w,
                geometry,
                frequency_hz,
                foil.mesh_sigma,
                res,
                target,
                || progress(0, 0),
            )
            .map_err(|e| {
                let msg = e.to_string();
                if msg.contains("mesh exceeds") {
                    "气隙网格超出计算预算，请降低精度或缩小模型".into()
                } else {
                    msg
                }
            })
        };
        let coarse_delta_eddy_w = {
            let pair = run(resolution / 2)?;
            eddy(&pair.gapped.field, foil).iter().sum::<f64>()
                - eddy(&pair.closed.field, foil).iter().sum::<f64>()
        };
        let pair = run(resolution)?;
        let g = eddy(&pair.gapped.field, foil);
        let c = eddy(&pair.closed.field, foil);
        let turns = w
            .blocks
            .iter()
            .enumerate()
            .map(|(i, b)| Turn {
                primary: b.ampere_turns > 0.,
                clearance_mm: ((w.width_m - (b.x_m + b.width_m)) * 1e3).max(0.),
                closed_eddy_w: c[i],
                gapped_eddy_w: g[i],
                delta_eddy_w: g[i] - c[i],
            })
            .collect();
        let x_mm = pair.gapped.field.x_m.iter().map(|x| x * 1e3).collect();
        let y_mm = pair.gapped.field.y_m.iter().map(|y| y * 1e3).collect();
        let gapped = Case::new(pair.gapped, foil, &g);
        let closed = Case::new(pair.closed, foil, &c);
        if !progress(0, 0) {
            return Err("求解已取消".into());
        }
        Ok(Report {
            spec: self,
            width_mm: w.width_m * 1e3,
            height_mm: w.height_m * 1e3,
            frequency_hz,
            target_b_rms_mt: Some(target * 1e3),
            x_mm,
            y_mm,
            turns,
            delta_eddy_w: gapped.eddy_w - closed.eddy_w,
            coarse_delta_eddy_w,
            gapped,
            closed,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::ac::Input;

    fn sample() -> Input {
        let mut case: Input =
            serde_json::from_str(include_str!("../../../../fixtures/ac/fringing.json")).unwrap();
        case.settings.resolution = 2;
        case
    }

    #[test]
    fn open_secondary_diagnostic_preserves_the_loaded_solution() {
        let mut case = sample();
        let mut stages = vec![];
        let mut output = case
            .solve(|n, r| {
                if n == 0 && r != 0 {
                    stages.push(r);
                }
                true
            })
            .unwrap();
        assert_eq!(stages, [1, 2]);
        assert_eq!(output.schema, "wl.ac-foil-results.v7");
        let study = output.fringing.take().unwrap();
        assert!((study.target_b_rms_mt.unwrap() - 53.07029336).abs() < 1e-7);
        let n = study.turns.len();
        assert_eq!(n, 18);
        assert!(study.gapped.primary_rms_a > study.closed.primary_rms_a);
        assert!(study
            .turns
            .iter()
            .any(|t| !t.primary && t.gapped_eddy_w > 0.));
        for data in [&study.gapped, &study.closed] {
            assert!((data.loss_w - data.eddy_w - data.dc_w).abs() < 1e-9);
            assert_eq!(data.az_wb_m.len(), study.x_mm.len() * study.y_mm.len());
            assert!((data.b_rms_mt - study.target_b_rms_mt.unwrap()).abs() < 1e-10);
        }
        let delta = study.turns.iter().map(|t| t.delta_eddy_w).sum::<f64>();
        assert!((delta - study.delta_eddy_w).abs() < 1e-10);
        case.fringing = None;
        let loaded = case.solve(|_, _| true).unwrap();
        assert_eq!(loaded.schema, "wl.ac-foil-results.v2");
        output.schema = loaded.schema;
        assert_eq!(
            serde_json::to_vec(&output).unwrap(),
            serde_json::to_vec(&loaded).unwrap()
        );
    }

    #[test]
    fn invalid_mixed_modes_and_cancelled_comparisons_never_return_partial_data() {
        let mut case = sample();
        case.heat = Some(Default::default());
        assert_eq!(case.solve(|_, _| true).unwrap_err(), super::NEED_FIXED);
        case.heat = None;
        case.settings.dab = false;
        case.settings.coupled = false;
        assert_eq!(case.solve(|_, _| true).unwrap_err(), super::NEED_FIXED);
        let mut case = sample();
        case.fringing.as_mut().unwrap().gap_mm = 54.;
        assert!(case
            .solve(|_, _| panic!("invalid gap reached assembly"))
            .is_err());
        let mut started = false;
        let fail = sample().solve(|n, r| {
            started |= (n, r) == (0, 2);
            !started
        });
        assert!(started && fail.is_err());
    }
}
