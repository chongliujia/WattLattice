//! Series foil loss and window fields under sinusoidal or DAB harmonic currents.
//! The default excitation uses the original constant-parameter DAB operating point.
//! Optional feedback uses unit-current AC solutions as a series impedance for
//! each retained harmonic, then solves for one common bridge phase shift.
//! Turn feedback also updates per-foil conductivity from the window heat field.
mod feedback;
pub mod fringing;
pub mod loaded;
#[path = "sst_field.rs"]
pub mod sst_field;
mod transient;
pub use feedback::{Feedback, FeedbackStep};
use serde::{Deserialize, Serialize};
pub use transient::{TimeStep, Transient, TransientSettings};
use wl_physics::{Block, Dab, Window};
use wl_project::{OperatingPoint, Study};
use wl_solver::{ac, dab, dab::impedance};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub temperature_c: f64,
    /// Copper thickness / pitch. Remaining thickness is insulation, split at both faces.
    pub fill: f64,
    pub resolution: usize,
    pub dab: bool,
    /// Opt in explicitly so earlier cases and saved projects keep their excitation.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub coupled: bool,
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
            coupled: false,
            max_order: 5,
            sine_rms_a: 100.,
        }
    }
}
impl Settings {
    pub fn check(self) -> Result<(), String> {
        if self.coupled && !self.dab {
            return Err("频变阻抗耦合需要 DAB 谐波激励".into());
        }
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
        conductivity(self.temperature_c)
    }
}

pub fn conductivity(temperature_c: f64) -> f64 {
    58e6 / (1. + 0.00393 * (temperature_c - 20.))
}

/// Optional steady or transient heat field. With feedback the field supplies each
/// turn's temperature instead of using a separate two-node network.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeatRequest {
    pub ambient_c: f64,
    pub settings: crate::heat::Settings,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub feedback: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transient: Option<TransientSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assembly: Option<crate::heat::AssemblySettings>,
}
impl Default for HeatRequest {
    fn default() -> Self {
        Self {
            ambient_c: 25.,
            settings: Default::default(),
            feedback: false,
            transient: None,
            assembly: None,
        }
    }
}
impl HeatRequest {
    pub fn check(self) -> Result<(), String> {
        if !(0.0..180.).contains(&self.ambient_c) {
            return Err("环境温度须在 0 至 180 °C 之间且低于 180 °C".into());
        }
        if let Some(assembly) = self.assembly {
            if !self.feedback {
                return Err("磁芯热场需要开启逐匝电热反馈".into());
            }
            assembly.check()?;
        }
        if let Some(time) = self.transient {
            if !self.feedback {
                return Err("瞬态热仿真需要开启逐匝电热反馈".into());
            }
            time.check()?;
        }
        self.settings.check()
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub schema: String,
    pub window: serde_json::Value,
    pub settings: Settings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heat: Option<HeatRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core: Option<CoreSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fringing: Option<fringing::Spec>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoreSpec {
    pub area_mm2: f64,
    pub mass_kg: f64,
    pub material: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry: Option<crate::core_fem::Geometry>,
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
impl Cell {
    fn scaled(c: ac::Cell, [re, im]: [f64; 2], rms_a: f64, conductivity: &[f64]) -> Self {
        Self {
            turn: c.foil,
            j_a_mm2: c.j_sq.sqrt() * rms_a * 1e-6,
            j_mean_re_a_mm2: (c.j[0] * re - c.j[1] * im) * 1e-6,
            j_mean_im_a_mm2: (c.j[0] * im + c.j[1] * re) * 1e-6,
            eddy_a_mm2: c.eddy_sq.sqrt() * rms_a * 1e-6,
            loss_w_cm3: c
                .foil
                .map_or(0., |t| c.j_sq * rms_a.powi(2) / conductivity[t] * 1e-6),
            b_mt: c.b_sq.sqrt() * rms_a * 1e3,
        }
    }
}
#[derive(Debug, Serialize)]
pub struct Harmonic {
    pub order: u32,
    pub frequency_hz: f64,
    pub rms_a: f64,
    /// Minimum physical skin depth over the turns.
    pub skin_mm: f64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub turn_skin_mm: Vec<f64>,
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
/// The original SPS solution includes the complete switching waveform and
/// the external series branch. It is only a comparison, never an added impedance.
#[derive(Debug, Serialize)]
pub struct Reference {
    pub phase_deg: f64,
    pub rms_a: f64,
    pub peak_a: f64,
    /// One period in (µs, A).
    pub trace: Vec<(f64, f64)>,
}

/// Independently solve the same target with fewer harmonics. A missing
/// point means the target is unreachable at this cutoff.
#[derive(Debug, Serialize)]
pub struct LowerBand {
    pub max_order: u32,
    pub point: Option<BandPoint>,
}

#[derive(Debug, Serialize)]
pub struct BandPoint {
    pub phase_deg: f64,
    pub rms_a: f64,
    pub peak_a: f64,
    pub copper_w: f64,
}

impl LowerBand {
    fn changes_limit(&self, limit_a: f64, peak_a: f64) -> bool {
        self.point
            .as_ref()
            .is_some_and(|p| (p.peak_a > limit_a) != (peak_a > limit_a))
    }
}

// The retained cutoffs all use the same impedance data. Only the SPS phase
// and currents are re-solved at each cutoff.
fn lower_bands(
    external: Dab,
    branches: &[impedance::Branch],
    target_w: f64,
) -> impl Iterator<Item = Result<LowerBand, String>> + '_ {
    (1..branches.len()).map(move |end| {
        let point = impedance::for_power(external, &branches[..end], target_w)
            .map_err(|e| e.to_string())?;
        Ok(LowerBand {
            max_order: branches[end - 1].order,
            point: point.map(|p| BandPoint {
                phase_deg: p.phase_rad.to_degrees(),
                rms_a: p.rms_a,
                peak_a: p.peak_a,
                copper_w: p.copper_w,
            }),
        })
    })
}

/// Compare only attainable lower cutoffs with an already solved sweep point.
pub(crate) fn peak_limit_sensitive(
    external: Dab,
    branches: &[impedance::Branch],
    target_w: f64,
    peak_limit_a: f64,
    peak_a: f64,
) -> Result<bool, String> {
    for band in lower_bands(external, branches, target_w) {
        if band?.changes_limit(peak_limit_a, peak_a) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[derive(Debug, Serialize)]
pub struct Coupled {
    pub target_w: f64,
    pub phase_deg: f64,
    pub pin_w: f64,
    pub pout_w: f64,
    pub external_w: f64,
    pub external_uh: f64,
    pub resistance_mohm: f64,
    pub rms_a: f64,
    pub peak_a: f64,
    pub peak_limit_a: f64,
    pub balance_w: f64,
    /// RMS [real, imaginary] in ascending odd order. The primary bridge
    /// positive-going transition at θ=0 defines the sine reference.
    pub currents_a: Vec<[f64; 2]>,
    pub reference: Option<Reference>,
    pub lower_bands: Vec<LowerBand>,
}
impl Coupled {
    fn solve(
        external: Dab,
        branches: &[impedance::Branch],
        op: &OperatingPoint,
        request: &[u8],
    ) -> Result<Self, String> {
        let point = impedance::for_power(external, branches, op.target_w)
            .map_err(|e| e.to_string())?
            .ok_or("所选谐波与频变阻抗下无法达到目标功率，请核对阶次或降低目标")?;
        let lower_bands = lower_bands(external, branches, op.target_w).collect::<Result<_, _>>()?;
        // The original model can miss the target even if the AC model reaches it.
        let reference = crate::solve(request).ok().and_then(|base| {
            Some(Reference {
                phase_deg: base.phase_deg?,
                rms_a: base.rms_a?,
                peak_a: base.peak_a?,
                trace: base.trace,
            })
        });
        Ok(Self {
            target_w: op.target_w,
            phase_deg: point.phase_rad.to_degrees(),
            pin_w: point.pin_w,
            pout_w: point.pout_w,
            external_w: point.external_w,
            external_uh: op.external_uh,
            resistance_mohm: op.resistance_mohm,
            rms_a: point.rms_a,
            peak_a: point.peak_a,
            peak_limit_a: op.peak_limit_a,
            balance_w: point.balance_w,
            currents_a: point.currents,
            reference,
            lower_bands,
        })
    }

    pub fn peak_limit_sensitive(&self) -> bool {
        self.lower_bands
            .iter()
            .any(|b| b.changes_limit(self.peak_limit_a, self.peak_a))
    }

    pub fn current_a(&self, theta_rad: f64) -> f64 {
        impedance::current_a(&self.currents_a, theta_rad)
    }
}

#[derive(Debug, Serialize)]
pub struct Output {
    pub schema: &'static str,
    pub source: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conductivity_s_m: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feedback: Option<Feedback>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transient: Option<Transient>,
    pub path_mm: f64,
    pub ratio: f64,
    pub total_rms_a: f64,
    /// Undefined for a truncated model with no full-band RMS denominator.
    pub included_i2_fraction: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coupled: Option<Coupled>,
    pub excitation_status: &'static str,
    pub loss_w: f64,
    pub dc_w: f64,
    pub primary_w: f64,
    pub secondary_w: f64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub harmonics: Vec<Harmonic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heat: Option<Box<crate::heat::Output>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fringing: Option<Box<fringing::Report>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loaded_gap: Option<Box<loaded::Study>>,
}
impl Harmonic {
    pub fn mesh_change(&self) -> f64 {
        if self.loss_w == 0. && self.coarse_w == 0. {
            return 0.;
        }
        (self.loss_w - self.coarse_w).abs() / self.loss_w
    }
}
impl Output {
    // Project this exact electrical solution, including all its harmonics.
    pub(crate) fn solve_heat(
        &mut self,
        request: HeatRequest,
        progress: &mut dyn FnMut(u32, usize) -> bool,
    ) -> Result<(), String> {
        self.solve_heat_at(request, None, None, None, progress)
    }
    fn solve_heat_at(
        &mut self,
        request: HeatRequest,
        previous: Option<&TimeStep>,
        frame: Option<&crate::heat::Frame>,
        workspace: Option<&mut crate::heat::Workspace>,
        progress: &mut dyn FnMut(u32, usize) -> bool,
    ) -> Result<(), String> {
        if !progress(0, 1) {
            return Err("求解已取消".into());
        }
        let step = request.transient.map(|t| crate::heat::Advance {
            previous_c: previous.map_or(&[], |s| s.temperature_c.as_slice()),
            dt_s: t.dt_s,
            copper_j_m3k: t.copper_j_m3k,
            insulation_j_m3k: t.insulation_j_m3k,
        });
        let field = crate::heat::solve_field(
            self,
            request.settings,
            request.ambient_c,
            step,
            frame,
            workspace,
            &mut || progress(0, 0),
        )?;
        if !progress(0, 0) {
            return Err("求解已取消".into());
        }
        self.heat = Some(Box::new(field));
        Ok(())
    }

    pub fn mesh_change(&self) -> f64 {
        if let Some(study) = &self.loaded_gap {
            return study.mesh_change();
        }
        self.harmonics
            .iter()
            .map(Harmonic::mesh_change)
            .fold(0., f64::max)
    }
}

struct FoilWindow {
    window: Window,
    length_m: f64,
    path_mm: f64,
    ratio: f64,
    mesh_sigma: f64,
    turn_sigma: Vec<f64>,
    op: OperatingPoint,
    frame: Option<crate::heat::Frame>,
}

impl FoilWindow {
    fn prepare(
        request: &[u8],
        s: Settings,
        model: Option<(&CoreSpec, crate::heat::AssemblySettings)>,
    ) -> Result<Self, String> {
        s.check()?;
        let input: Study = serde_json::from_slice(request).map_err(|e| e.to_string())?;
        input.validate().map_err(|e| e.to_string())?;
        let Study::Window(t) = input else {
            return Err("需要窗口几何".into());
        };
        if t.secondary_offsets_mm != [0.] || t.path_mm[1..] != [0., 0.] || t.path_mm[0] <= 0. {
            return Err("仅支持单个矩形窗口的直段".into());
        }
        let sections = t.sections(0.).map_err(|e| e.to_string())?;
        let op = t.dab.ok_or("请提供激励频率")?;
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
        let frame = if let Some((core, material)) = model {
            let turns = window.blocks.iter().filter(|b| b.ampere_turns > 0.).count() as u32;
            let (peak_mt, core_w) =
                crate::thermal::core_loss(&core.material, core.area_mm2, core.mass_kg, turns, &op)?;
            let local = core.geometry.map(|geometry| crate::core_fem::Input {
                schema: "wl.core-fem.v1".into(),
                geometry,
                window_mm: [t.width_mm, t.height_mm],
                area_mm2: core.area_mm2,
                turns,
                volts: op.vin_v,
                frequency_hz: op.frequency_hz,
                material: core.material.clone(),
            });
            Some(crate::heat::Frame {
                local,
                material,
                peak_mt,
                core_w,
                mass_kg: core.mass_kg,
                layer_turns: t
                    .layers
                    .iter()
                    .map(|l| l.turns.unsigned_abs() as usize)
                    .collect(),
            })
        } else {
            None
        };
        Ok(Self {
            frame,
            turn_sigma: vec![s.conductivity(); window.blocks.len()],
            window,
            length_m: *length,
            path_mm: t.path_mm[0],
            ratio: sections.ratio,
            mesh_sigma: s.conductivity(),
            op,
        })
    }

    /// The winding constraints use 1 A primary. The impedance therefore
    /// depends on frequency and geometry, independent of bridge voltages or load.
    /// Erase the callback type here so the generic FEM kernel is instantiated
    /// in this crate even for an unoptimized desktop caller.
    fn unit_field(
        &self,
        fundamental_hz: f64,
        order: u32,
        resolution: usize,
        progress: &mut dyn FnMut(u32, usize) -> bool,
    ) -> Result<(impedance::Branch, ac::Field), String> {
        if !progress(order, resolution) {
            return Err("求解已取消".into());
        }
        let frequency_hz = fundamental_hz * f64::from(order);
        let field = ac::solve_turns(
            &self.window,
            frequency_hz,
            &self.turn_sigma,
            self.mesh_sigma,
            resolution,
            || progress(0, 0),
        )
        .map_err(|e| {
            let msg = e.to_string();
            if msg.contains("mesh exceeds") {
                "交流网格超出计算预算，请降低网格精度、频率或谐波上限".into()
            } else {
                msg
            }
        })?;
        let branch = impedance::Branch {
            order,
            resistance_ohm: field.loss_w_m * self.length_m,
            leakage_h: field.reactive_var_m * self.length_m
                / (std::f64::consts::TAU * frequency_hz),
        };
        Ok((branch, field))
    }
}

/// Build one frequency's reusable branch table. Drop the fine-mesh field
/// after each order. The sweep needs neither a reference SPS point nor a
/// coarse-mesh comparison.
pub(crate) fn sweep_branches(
    window: &serde_json::Value,
    settings: Settings,
    frequency_hz: f64,
    mut progress: impl FnMut() -> bool,
) -> Result<Vec<impedance::Branch>, String> {
    let request = serde_json::to_vec(window).map_err(|e| e.to_string())?;
    let foil = FoilWindow::prepare(&request, settings, None)?;
    (1..=settings.max_order)
        .step_by(2)
        .map(|order| {
            foil.unit_field(frequency_hz, order, settings.resolution, &mut |_, _| {
                progress()
            })
            .map(|(branch, _)| branch)
        })
        .collect()
}

impl Input {
    /// Progress reports (harmonic order, resolution) before every mesh.
    /// (0, 0) checks cancellation. Order zero with positive resolution starts
    /// a gap pair at that resolution, or the mutually exclusive heat field (1).
    pub fn solve(&self, mut progress: impl FnMut(u32, usize) -> bool) -> Result<Output, String> {
        self.solve_traced(
            |_, _, order, resolution| progress(order, resolution),
            |_, _| {},
        )
    }

    /// Additionally report the feedback step (zero for a single solve) and
    /// the highest temperature used in the AC material model for this step.
    /// The second callback observes completed trials, including unconverged
    /// ones. Only a successful return value may be used as a study result.
    pub fn solve_traced(
        &self,
        progress: impl FnMut(usize, f64, u32, usize) -> bool,
        observe: impl FnMut(&FeedbackStep, &[bool]),
    ) -> Result<Output, String> {
        self.solve_streamed(progress, observe, |_| {})
    }

    /// Time traces emit one frame only after an entire physical step has
    /// converged. The steady trial callback is reserved for steady studies.
    pub fn solve_streamed(
        &self,
        mut progress: impl FnMut(usize, f64, u32, usize) -> bool,
        mut observe: impl FnMut(&FeedbackStep, &[bool]),
        mut frame: impl FnMut(&TimeStep),
    ) -> Result<Output, String> {
        if self.schema != "wl.ac-foil.v1" {
            return Err("未知铜箔算例版本".into());
        }
        if self.fringing.is_some() && (!self.settings.dab || self.heat.is_some()) {
            return Err(fringing::NEED_FIXED.into());
        }
        let assembly = self.heat.and_then(|h| h.assembly);
        if self.core.is_some() != assembly.is_some() {
            return Err("磁芯参数与磁芯热场必须同时提供".into());
        }
        if let Some(core) = &self.core {
            if assembly.is_some_and(|a| a.local_loss) != core.geometry.is_some() {
                return Err("局部铁损与磁芯几何必须同时提供".into());
            }
            if core.geometry.is_some_and(|g| g.toroid || g.gap_mm != 0.) {
                return Err("局部铁损目前仅支持无气隙圆角矩形磁芯".into());
            }
        }
        if assembly.is_some() && !(self.settings.dab && self.settings.coupled) {
            return Err("磁芯热场需要 DAB 频变阻抗耦合".into());
        }
        if let Some(heat) = self.heat {
            heat.check()?;
            if let Some(time) = heat.transient {
                return self.integrate(heat, time, &mut progress, &mut frame);
            }
        }
        let s = self.settings;
        let request = serde_json::to_vec(&self.window).map_err(|e| e.to_string())?;
        if let Some(heat) = self.heat.filter(|h| h.feedback) {
            return self.iterate_turns(
                &request,
                heat,
                None,
                &mut Default::default(),
                &mut progress,
                &mut observe,
            );
        }
        let foil = FoilWindow::prepare(&request, s, None)?;
        if let Some(spec) = self.fringing {
            spec.check(foil.window.height_m * 1e3)?;
            if spec.loaded {
                if !s.coupled {
                    return Err(loaded::NEED_COUPLED.into());
                }
                return loaded::solve(spec, &foil, s, &mut |phase, order, res| {
                    progress(phase, s.temperature_c, order, res)
                });
            }
        }
        let mut stage = |n, res| progress(0, s.temperature_c, n, res);
        let mut output = self.solve_at(&foil, &request, None, None, &mut stage)?;
        if let Some(spec) = self.fringing {
            let study = spec.solve(&foil, s.resolution, &mut stage)?;
            output.fringing = Some(Box::new(study));
            output.schema = "wl.ac-foil-results.v7";
        }
        Ok(output)
    }

    fn solve_at(
        &self,
        foil: &FoilWindow,
        request: &[u8],
        previous: Option<&TimeStep>,
        workspace: Option<&mut crate::heat::Workspace>,
        progress: &mut dyn FnMut(u32, usize) -> bool,
    ) -> Result<Output, String> {
        let s = self.settings;
        let local = self.heat.is_some_and(|h| h.feedback);
        let op = &foil.op;
        let length = foil.length_m;
        let external = Dab {
            vin_v: op.vin_v,
            vout_v: op.vout_v,
            ratio: foil.ratio,
            frequency_hz: op.frequency_hz,
            series_h: op.external_uh * 1e-6,
            series_ohm: op.resistance_mohm * 1e-3,
        };
        let orders = (1..=s.max_order).step_by(2);
        let mut excitation = Vec::new();
        let (mut total_rms_a, mut status) = if s.coupled {
            // Currents are determined after all impedances are available.
            excitation.extend(orders.map(|n| (n, 0.)));
            (0., "BAND_LIMITED")
        } else if s.dab {
            let base = crate::solve(request)?;
            let phi = base
                .phase_deg
                .ok_or("DAB 目标功率未夹根，可改用正弦电流")?
                .to_radians();
            let c = Dab {
                series_h: base.series_uh * 1e-6,
                ..external
            };
            let rms = base.rms_a.ok_or("无 DAB 电流")?;
            for n in orders {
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

        // All meshes are solved exactly once. Varying the trial phase changes
        // the Fourier coefficients, never the linear material or geometry.
        let mut fields = Vec::with_capacity(excitation.len());
        for (order, current) in excitation {
            let mut run = |res| foil.unit_field(op.frequency_hz, order, res, progress);
            let coarse = run(s.resolution / 2)?.1.loss_w_m;
            let (branch, f) = run(s.resolution)?;
            fields.push((branch, current, coarse, f));
        }
        let coupled = if s.coupled {
            if !progress(0, 0) {
                return Err("求解已取消".into());
            }
            let branches: Vec<_> = fields.iter().map(|(b, ..)| *b).collect();
            let point = Coupled::solve(external, &branches, op, request)?;
            total_rms_a = point.rms_a;
            if point.peak_a > op.peak_limit_a {
                status = "BAND_PEAK_LIMIT";
            }
            Some(point)
        } else {
            None
        };
        if fields.is_empty() || total_rms_a <= 0. {
            return Err("没有非零激励电流".into());
        }
        let mut result = Output {
            schema: if foil.frame.as_ref().is_some_and(|f| f.local.is_some()) {
                "wl.ac-foil-results.v6"
            } else if foil.frame.is_some() {
                "wl.ac-foil-results.v5"
            } else if local {
                "wl.ac-foil-results.v3"
            } else if s.coupled {
                "wl.ac-foil-results.v2"
            } else {
                "wl.ac-foil-results.v1"
            },
            source: "simulation",
            conductivity_s_m: (!local).then_some(foil.mesh_sigma),
            feedback: None,
            transient: None,
            path_mm: foil.path_mm,
            ratio: foil.ratio,
            total_rms_a,
            included_i2_fraction: (!s.coupled).then_some(0.),
            coupled,
            excitation_status: status,
            loss_w: 0.,
            dc_w: 0.,
            primary_w: 0.,
            secondary_w: 0.,
            harmonics: vec![],
            heat: None,
            fringing: None,
            loaded_gap: None,
        };
        for (index, (branch, imposed, coarse, f)) in fields.into_iter().enumerate() {
            if !progress(0, 0) {
                return Err("求解已取消".into());
            }
            let order = branch.order;
            let frequency_hz = op.frequency_hz * f64::from(order);
            let [re, im] = result
                .coupled
                .as_ref()
                .map_or([imposed, 0.], |p| p.currents_a[index]);
            let rms_a = re.hypot(im);
            let primary: Vec<_> = foil
                .window
                .blocks
                .iter()
                .map(|b| b.ampere_turns > 0.)
                .collect();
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
            if let Some(coverage) = &mut result.included_i2_fraction {
                *coverage += (rms_a / total_rms_a).powi(2);
            }
            let cells = f
                .cells
                .into_iter()
                .map(|c| Cell::scaled(c, [re, im], rms_a, &foil.turn_sigma))
                .collect();
            let mesh_skin_mm = f.delta_m * 1e3;
            let turn_skin_mm: Vec<_> = if local {
                foil.turn_sigma
                    .iter()
                    .map(|sigma| mesh_skin_mm * (foil.mesh_sigma / sigma).sqrt())
                    .collect()
            } else {
                vec![]
            };
            let skin_mm = turn_skin_mm
                .iter()
                .copied()
                .reduce(f64::min)
                .unwrap_or(mesh_skin_mm);
            result.harmonics.push(Harmonic {
                order,
                frequency_hz,
                rms_a,
                skin_mm,
                turn_skin_mm,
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
        if let Some(point) = &mut result.coupled {
            // Recompute the residual against the actual loss of all exported
            // harmonics, including both windings, rather than an inferred total.
            point.balance_w = point.pin_w - point.pout_w - point.external_w - result.loss_w;
            if !point.balance_w.is_finite() || point.balance_w.abs() > point.pin_w.max(1.) * 1e-8 {
                return Err("耦合工作点功率不平衡".into());
            }
        }
        if let Some(heat) = self.heat {
            result.solve_heat_at(heat, previous, foil.frame.as_ref(), workspace, progress)?;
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
    fn dab_input() -> Input {
        let mut a = sample();
        a.settings.dab = true;
        let op = &mut a.window["dab"];
        op["vout_v"] = 800.into();
        op["external_uh"] = 5.into();
        op["resistance_mohm"] = 12.into();
        a
    }

    #[test]
    fn sweep_uses_the_requested_frequency_even_if_the_template_target_is_unreachable() {
        let mut a = dab_input();
        a.settings.coupled = true;
        a.settings.max_order = 7;
        let hz = 83_000.;
        a.window["dab"]["target_w"] = 1e12.into();
        let branches = sweep_branches(&a.window, a.settings, hz, || true).unwrap();
        assert_eq!(branches.len(), 4);

        // Compare with an independently requested, reachable single point at
        // this frequency, with external R and L applied only in the circuit.
        a.window["dab"]["frequency_hz"] = hz.into();
        a.window["dab"]["target_w"] = 60_000.into();
        let output = a.solve(|_, _| true).unwrap();
        assert_eq!(output.harmonics.len(), branches.len());
        for (b, h) in branches.iter().zip(&output.harmonics) {
            assert_eq!(b.order, h.order);
            assert_eq!(b.resistance_ohm * 1e3, h.rac_mohm);
            assert!((b.leakage_h * 1e6 - h.leakage_uh).abs() < 1e-12);
        }
        let external = Dab {
            vin_v: 800.,
            vout_v: 800.,
            frequency_hz: hz,
            ratio: output.ratio,
            series_h: 5. * 1e-6,
            series_ohm: 12. * 1e-3,
        };
        let mut p = output.coupled.unwrap();
        let first = p.lower_bands[0].point.as_ref().unwrap().peak_a;
        let between = (first + p.peak_a) / 2.;
        assert!(
            !peak_limit_sensitive(external, &branches[..1], p.target_w, between, first).unwrap()
        );
        for (limit, expected) in [(1., false), (between, true), (1e6, false)] {
            p.peak_limit_a = limit;
            let sensitive =
                peak_limit_sensitive(external, &branches, p.target_w, limit, p.peak_a).unwrap();
            assert_eq!(sensitive, p.peak_limit_sensitive());
            assert_eq!(sensitive, expected);
        }
    }

    #[test]
    fn sweep_cancels_between_orders_and_never_returns_a_partial_band() {
        let mut a = dab_input();
        a.settings.coupled = true;
        a.settings.max_order = 1;
        let mut checks = 0;
        sweep_branches(&a.window, a.settings, 50_000., || {
            checks += 1;
            true
        })
        .unwrap();
        assert!(checks > 0);
        a.settings.max_order = 3;
        let mut count = 0;
        let error = sweep_branches(&a.window, a.settings, 50_000., || {
            count += 1;
            count <= checks
        })
        .unwrap_err();
        assert_eq!(error, "求解已取消");
        a.window["path_mm"][1] = 20.into();
        assert!(sweep_branches(&a.window, a.settings, 50_000., || panic!()).is_err());
    }

    #[test]
    fn coupled_power_and_turn_phasors_match_the_exported_fields() {
        let mut a = dab_input();
        assert!(!a.settings.coupled);
        assert!(serde_json::to_value(a.settings)
            .unwrap()
            .get("coupled")
            .is_none());
        let fixed = a.solve(|_, _| true).unwrap();
        assert_eq!(fixed.schema, "wl.ac-foil-results.v1");
        assert!(fixed.included_i2_fraction.is_some());
        assert!(serde_json::to_value(&fixed)
            .unwrap()
            .get("coupled")
            .is_none());

        a.settings.coupled = true;
        a.window["dab"]["peak_limit_a"] = 1.into();
        let r = a.solve(|_, _| true).unwrap();
        assert_eq!(r.schema, "wl.ac-foil-results.v2");
        assert_eq!(r.excitation_status, "BAND_PEAK_LIMIT");
        assert_eq!(r.included_i2_fraction, None);
        let mut p = r.coupled.unwrap();
        assert_eq!(p.lower_bands.len(), 2);
        assert!(!p.peak_limit_sensitive());
        let h1 = p.lower_bands[0].point.as_ref().unwrap().peak_a;
        p.peak_limit_a = (h1 + p.peak_a) / 2.;
        assert!(p.peak_limit_sensitive());
        assert_eq!(p.reference.as_ref().unwrap().rms_a, fixed.total_rms_a);
        assert!((p.pout_w - 100_000.).abs() < 1e-6);
        assert!((p.external_w - 0.012 * p.rms_a.powi(2)).abs() < 1e-8);
        assert!((p.pin_w - p.pout_w - p.external_w - r.loss_w).abs() < 1e-7);
        assert_eq!(p.currents_a.len(), 3);
        for (h, [re, im]) in r.harmonics.iter().zip(p.currents_a) {
            assert!((h.rms_a - re.hypot(im)).abs() < 1e-8);
            assert!((h.loss_w - h.rms_a.powi(2) * h.rac_mohm * 1e-3).abs() < 1e-8);
            let mut amp = [[0., 0.]; 2];
            let nx = h.x_mm.len() - 1;
            for (index, cell) in h.cells.iter().enumerate() {
                if let Some(turn) = cell.turn {
                    let (x, y) = (index % nx, index / nx);
                    let area = (h.x_mm[x + 1] - h.x_mm[x]) * (h.y_mm[y + 1] - h.y_mm[y]);
                    amp[turn][0] += area * cell.j_mean_re_a_mm2;
                    amp[turn][1] += area * cell.j_mean_im_a_mm2;
                }
            }
            for (sign, [a, b]) in [1., -1.].into_iter().zip(amp) {
                assert!((a - sign * re).hypot(b - sign * im) < 1e-7);
            }
        }
    }

    #[test]
    fn coupled_input_checks_cancellation_and_unreachable_targets() {
        let mut a = sample();
        a.settings.coupled = true;
        assert!(a.solve(|_, _| panic!()).unwrap_err().contains("DAB"));
        a = dab_input();
        a.settings.coupled = true;
        assert_eq!(a.solve(|order, _| order != 3).unwrap_err(), "求解已取消");
        a.window["dab"]["target_w"] = 1_000_000.into();
        assert!(a
            .solve(|_, _| true)
            .unwrap_err()
            .contains("无法达到目标功率"));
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
