//! Series foil loss and window fields under sinusoidal or DAB harmonic currents.
//! The DAB working point is the existing lossless-window solution. Harmonics
//! are independent linear solves; the resulting losses do not alter that point.
use serde::{Deserialize, Serialize};
use wl_physics::{Block, Dab, Window};
use wl_project::Study;
use wl_solver::{ac, dab};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub temperature_c: f64,
    /// Copper thickness / pitch. Remaining thickness is insulation, split at both faces.
    pub fill: f64,
    pub resolution: usize,
    pub dab: bool,
    pub max_order: u32,
    pub sine_rms_a: f64,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            temperature_c: 20.,
            fill: 0.9,
            resolution: 4,
            dab: true,
            max_order: 5,
            sine_rms_a: 100.,
        }
    }
}
impl Settings {
    pub fn check(self) -> Result<(), String> {
        if !(0.1..=1.).contains(&self.fill)
            || !(0.0..=180.).contains(&self.temperature_c)
            || !matches!(self.max_order, 1 | 3 | 5 | 7)
            || !matches!(self.resolution, 2 | 4)
            || !(0.001..=1_000_000.).contains(&self.sine_rms_a)
        {
            return Err("交流铜损参数超出支持范围".into());
        }
        Ok(())
    }
    pub fn conductivity(self) -> f64 {
        58e6 / (1. + 0.00393 * (self.temperature_c - 20.))
    }
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub schema: String,
    pub window: serde_json::Value,
    pub settings: Settings,
}
#[derive(Debug, Serialize)]
pub struct Cell {
    pub turn: Option<usize>,
    pub j_a_mm2: f64,
    pub j_mean_re_a_mm2: f64,
    pub j_mean_im_a_mm2: f64,
    pub eddy_a_mm2: f64,
    pub loss_w_cm3: f64,
    pub b_mt: f64,
}
#[derive(Debug, Serialize)]
pub struct Harmonic {
    pub order: u32,
    pub frequency_hz: f64,
    pub rms_a: f64,
    pub skin_mm: f64,
    pub loss_w: f64,
    pub dc_w: f64,
    pub coarse_w: f64,
    pub rac_mohm: f64,
    pub rdc_mohm: f64,
    pub leakage_uh: f64,
    pub balance_error: f64,
    pub current_error: f64,
    pub x_mm: Vec<f64>,
    pub y_mm: Vec<f64>,
    pub cells: Vec<Cell>,
    pub turn_loss_w: Vec<f64>,
    pub primary: Vec<bool>,
}
#[derive(Debug, Serialize)]
pub struct Output {
    pub schema: &'static str,
    pub source: &'static str,
    pub conductivity_s_m: f64,
    pub path_mm: f64,
    pub ratio: f64,
    pub total_rms_a: f64,
    pub included_i2_fraction: f64,
    pub excitation_status: &'static str,
    pub loss_w: f64,
    pub dc_w: f64,
    pub primary_w: f64,
    pub secondary_w: f64,
    pub harmonics: Vec<Harmonic>,
}
impl Harmonic {
    pub fn mesh_change(&self) -> f64 {
        (self.loss_w - self.coarse_w).abs() / self.loss_w
    }
}
impl Output {
    pub fn mesh_change(&self) -> f64 {
        self.harmonics
            .iter()
            .map(Harmonic::mesh_change)
            .fold(0., f64::max)
    }
}

impl Input {
    /// Progress reports (harmonic order, resolution) before every mesh.
    /// During the band solve order=0 means a cancellation check only.
    pub fn solve(&self, mut progress: impl FnMut(u32, usize) -> bool) -> Result<Output, String> {
        if self.schema != "wl.ac-foil.v1" {
            return Err("未知铜箔算例版本".into());
        }
        let s = self.settings;
        s.check()?;
        let request = serde_json::to_vec(&self.window).map_err(|e| e.to_string())?;
        let input: Study = serde_json::from_slice(&request).map_err(|e| e.to_string())?;
        input.validate().map_err(|e| e.to_string())?;
        let Study::Window(t) = input else {
            return Err("需要窗口几何".into());
        };
        if t.secondary_offsets_mm != [0.] || t.path_mm[1..] != [0., 0.] || t.path_mm[0] <= 0. {
            return Err("仅支持单个矩形窗口的直段".into());
        }
        let op = t.dab.as_ref().ok_or("请提供激励频率")?;
        let sections = t.sections(0.).map_err(|e| e.to_string())?;
        let (_, length, parent) = &sections.slices[0];
        let mut window = Window {
            width_m: parent.width_m,
            height_m: parent.height_m,
            blocks: vec![],
        };
        for (block, layer) in parent.blocks.iter().zip(&t.layers) {
            let n = layer.turns.unsigned_abs() as usize;
            if n > 128 - window.blocks.len() {
                return Err("当前交流模型最多支持 128 匝铜箔".into());
            }
            let pitch = block.width_m / n as f64;
            for i in 0..n {
                window.blocks.push(Block {
                    x_m: block.x_m + (i as f64 + 0.5 * (1. - s.fill)) * pitch,
                    width_m: pitch * s.fill,
                    ampere_turns: block.ampere_turns / n as f64,
                    ..*block
                });
            }
        }
        let sigma = s.conductivity();
        let mut excitation = vec![];
        let (total_rms_a, status) = if s.dab {
            let base = crate::solve(&request)?;
            let phi = base
                .phase_deg
                .ok_or("DAB 目标功率未夹根，可改用正弦电流")?
                .to_radians();
            let c = Dab {
                vin_v: op.vin_v,
                vout_v: op.vout_v,
                ratio: base.ratio,
                frequency_hz: op.frequency_hz,
                series_h: base.series_uh * 1e-6,
                series_ohm: op.resistance_mohm * 1e-3,
            };
            let rms = base.rms_a.ok_or("无 DAB 电流")?;
            for n in (1..=s.max_order).step_by(2) {
                let current = dab::harmonic_rms_a(c, phi, n).map_err(|e| e.to_string())?;
                if current > rms * 1e-12 {
                    excitation.push((n, current));
                }
            }
            (rms, base.status)
        } else {
            excitation.push((1, s.sine_rms_a));
            (s.sine_rms_a, "SINE")
        };
        if excitation.is_empty() || total_rms_a <= 0. {
            return Err("没有非零激励电流".into());
        }
        let mut result = Output {
            schema: "wl.ac-foil-results.v1",
            source: "simulation",
            conductivity_s_m: sigma,
            path_mm: t.path_mm[0],
            ratio: sections.ratio,
            total_rms_a,
            included_i2_fraction: 0.,
            excitation_status: status,
            loss_w: 0.,
            dc_w: 0.,
            primary_w: 0.,
            secondary_w: 0.,
            harmonics: vec![],
        };
        for (order, rms_a) in excitation {
            let frequency_hz = op.frequency_hz * f64::from(order);
            let mut run = |res| {
                if !progress(order, res) {
                    return Err("求解已取消".to_string());
                }
                ac::solve(&window, frequency_hz, sigma, res, || progress(0, 0)).map_err(|e| {
                    let msg = e.to_string();
                    if msg.contains("mesh exceeds") {
                        "交流网格超出计算预算，请降低网格精度、频率或谐波上限".into()
                    } else {
                        msg
                    }
                })
            };
            // Solve at 1 A primary to obtain resistance without ill-conditioning
            // for weak harmonics, then scale each field by its RMS amplitude.
            let coarse = run(s.resolution / 2)?.loss_w_m;
            let f = run(s.resolution)?;
            let primary: Vec<_> = window.blocks.iter().map(|b| b.ampere_turns > 0.).collect();
            let scale = length * rms_a.powi(2);
            let turn_loss_w: Vec<_> = f.turn_loss_w_m.iter().map(|x| x * scale).collect();
            for (&p, &loss) in primary.iter().zip(&turn_loss_w) {
                if p {
                    result.primary_w += loss;
                } else {
                    result.secondary_w += loss;
                }
            }
            let loss_w = f.loss_w_m * scale;
            let dc_w = f.dc_w_m * scale;
            result.loss_w += loss_w;
            result.dc_w += dc_w;
            result.included_i2_fraction += (rms_a / total_rms_a).powi(2);
            let cells = f
                .cells
                .into_iter()
                .map(|c| Cell {
                    turn: c.foil,
                    j_a_mm2: c.j_sq.sqrt() * rms_a * 1e-6,
                    j_mean_re_a_mm2: c.j[0] * rms_a * 1e-6,
                    j_mean_im_a_mm2: c.j[1] * rms_a * 1e-6,
                    eddy_a_mm2: c.eddy_sq.sqrt() * rms_a * 1e-6,
                    loss_w_cm3: c.j_sq * rms_a.powi(2) / sigma * 1e-6,
                    b_mt: c.b_sq.sqrt() * rms_a * 1e3,
                })
                .collect();
            result.harmonics.push(Harmonic {
                order,
                frequency_hz,
                rms_a,
                skin_mm: f.delta_m * 1e3,
                loss_w,
                dc_w,
                coarse_w: coarse * scale,
                rac_mohm: f.loss_w_m * length * 1e3,
                rdc_mohm: f.dc_w_m * length * 1e3,
                leakage_uh: f.reactive_var_m * length * 1e6
                    / (std::f64::consts::TAU * frequency_hz),
                balance_error: f.balance_error,
                current_error: f.current_error,
                x_mm: f.x_m.into_iter().map(|x| x * 1e3).collect(),
                y_mm: f.y_m.into_iter().map(|y| y * 1e3).collect(),
                cells,
                turn_loss_w,
                primary,
            });
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Input {
        let mut a: Input =
            serde_json::from_str(include_str!("../../../fixtures/ac/foil.json")).unwrap();
        a.settings.dab = false;
        a.settings.resolution = 2;
        a.window["width_mm"] = serde_json::json!(2.);
        a.window["height_mm"] = serde_json::json!(2.);
        for (i, n) in [1, -1].iter().enumerate() {
            a.window["layers"][i] = serde_json::json!({"turns":n,"gap_before_mm":0.2,"thickness_mm":0.3,"height_mm":2.,"bottom_mm":0.});
        }
        a
    }
    #[test]
    fn series_foil_scaling_and_conservation() {
        let mut a = sample();
        let mut events = vec![];
        let r = a
            .solve(|o, m| {
                if o != 0 {
                    events.push((o, m));
                }
                true
            })
            .unwrap();
        assert_eq!(events, vec![(1, 1), (1, 2)]);
        assert_eq!(r.excitation_status, "SINE");
        assert_eq!(r.harmonics.len(), 1);
        let h = &r.harmonics[0];
        assert!((h.skin_mm - 0.29554331).abs() < 1e-7);
        assert_eq!(h.turn_loss_w.len(), 2);
        assert!((r.primary_w + r.secondary_w - r.loss_w).abs() < 1e-7);
        assert!((r.loss_w / r.dc_w - h.rac_mohm / h.rdc_mohm).abs() < 1e-8);
        a.settings.sine_rms_a *= 2.;
        let b = a.solve(|_, _| true).unwrap();
        assert!((b.loss_w / r.loss_w - 4.).abs() < 1e-7);
        a.settings.temperature_c = 120.;
        let c = a.solve(|_, _| true).unwrap();
        assert!((c.dc_w / b.dc_w - 1.393).abs() < 1e-7);
        assert!(c.harmonics[0].skin_mm > h.skin_mm);
    }
    #[test]
    fn no_partial_result_on_cancel_or_unsupported_case() {
        let mut a = sample();
        assert_eq!(a.solve(|order, _| order != 0).unwrap_err(), "求解已取消");
        a.settings.fill = 0.;
        assert!(a.solve(|_, _| panic!()).is_err());
        a.settings.fill = 0.9;
        a.window["layers"][0]["turns"] = serde_json::json!(200);
        assert!(a.solve(|_, _| panic!()).is_err());
        let mut a = sample();
        a.settings.dab = true;
        a.window["dab"]["target_w"] = serde_json::json!(1e14);
        assert!(a.solve(|_, _| panic!()).is_err());
    }
}
