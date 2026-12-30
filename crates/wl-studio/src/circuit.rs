//! Circuit editor, special-purpose DAB/RLC solvers and switched networks.
//! Coordinates only affect drawing. Component IDs and port pairs define nets.
mod continuous;
pub use continuous::{Continuous, Frame};
pub mod measurement;
pub mod sweep;
mod switched;
mod templates;
mod topology;
mod transient;

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use wl_physics::Dab;
use wl_project::Study;
use wl_solver::dab::{self, Target};

type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    Source,
    Primary,
    Inductor,
    Resistor,
    Transformer,
    Secondary,
    Sink,
    Capacitor,
    Mosfet,
    Igbt,
    Diode,
    Junction,
}
impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Source => "直流电源",
            Self::Primary => "原边全桥",
            Self::Inductor => "电感",
            Self::Resistor => "电阻",
            Self::Transformer => "变压器",
            Self::Secondary => "副边全桥",
            Self::Sink => "输出母线",
            Self::Capacitor => "电容",
            Self::Mosfet => "MOSFET",
            Self::Igbt => "IGBT",
            Self::Diode => "二极管",
            Self::Junction => "接线点",
        }
    }
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Source => "V",
            Self::Primary => "BP",
            Self::Inductor => "L",
            Self::Resistor => "R",
            Self::Transformer => "T",
            Self::Secondary => "BS",
            Self::Sink => "VO",
            Self::Capacitor => "C",
            Self::Mosfet | Self::Igbt => "Q",
            Self::Diode => "D",
            Self::Junction => "J",
        }
    }
    pub fn pins(self) -> u8 {
        match self {
            Self::Primary | Self::Transformer | Self::Secondary => 4,
            Self::Junction => 1,
            _ => 2,
        }
    }
    pub fn is_switch(self) -> bool {
        matches!(self, Self::Mosfet | Self::Igbt)
    }
    fn base(self) -> u32 {
        self as u32 * 1000
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Gate {
    #[default]
    High,
    Low,
}

fn zero(value: &f64) -> bool {
    *value == 0.
}

fn default_clock_seed(value: &u32) -> bool {
    *value == Pwm::default().jitter_seed
}

/// Time base and scope settings. A zero probe ID selects a branch automatically.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Pwm {
    pub enabled: bool,
    pub frequency_khz: f64,
    pub duty_pct: f64,
    pub dead_ns: f64,
    /// Maximum period deviation of the common PWM clock, in ns.
    #[serde(skip_serializing_if = "zero")]
    pub jitter_ns: f64,
    #[serde(skip_serializing_if = "default_clock_seed")]
    pub jitter_seed: u32,
    /// Constant capacitance across each MOSFET/IGBT in an MNA network.
    #[serde(skip_serializing_if = "zero")]
    pub coss_pf: f64,
    /// Series parasitics at the first DC supply's positive terminal.
    #[serde(skip_serializing_if = "zero")]
    pub bus_nh: f64,
    #[serde(skip_serializing_if = "zero")]
    pub bus_mohm: f64,
    pub steps_per_period: u32,
    pub current: u32,
    pub voltage1: u32,
    pub voltage2: u32,
}

impl Default for Pwm {
    fn default() -> Self {
        Self {
            enabled: false,
            frequency_khz: 50.,
            duty_pct: 50.,
            dead_ns: 0.,
            jitter_ns: 0.,
            jitter_seed: 42,
            coss_pf: 0.,
            bus_nh: 0.,
            bus_mohm: 0.,
            steps_per_period: 200,
            current: 0,
            voltage1: 0,
            voltage2: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub id: u32,
    pub kind: Kind,
    pub x: f32,
    pub y: f32,
    /// V for source/diode, µH for L, mΩ for R and switch Ron, µF for C.
    pub value: f64,
    /// Clockwise quarter turns. Rotating a drawing preserves its terminal IDs.
    #[serde(default)]
    pub rotation: u8,
    #[serde(default)]
    pub gate: Gate,
    #[serde(default)]
    pub phase_deg: f64,
}
impl Part {
    pub fn new(id: u32, kind: Kind, x: f32, y: f32) -> Self {
        let value = match kind {
            Kind::Source => 48.,
            Kind::Inductor => 100.,
            Kind::Resistor => 400.,
            Kind::Capacitor | Kind::Mosfet | Kind::Igbt => 10.,
            Kind::Diode => 0.7,
            _ => 0.,
        };
        Self {
            id,
            kind,
            x,
            y,
            value,
            rotation: 0,
            gate: Gate::High,
            phase_deg: 0.,
        }
    }
    pub fn label(&self) -> String {
        let ordinal = self
            .id
            .checked_sub(self.kind.base())
            .filter(|v| (1..1000).contains(v))
            .unwrap_or(self.id);
        format!("{}{ordinal}", self.kind.prefix())
    }
    fn pin(&self, port: u8) -> Pin {
        Pin {
            part: self.id,
            port,
        }
    }
}

/// Four-terminal ports are left +/− then right +/−. Supply terminals are
/// +/−. Passive series elements are undirected, with terminals 0 and 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    pub part: u32,
    pub port: u8,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wire {
    pub a: Pin,
    pub b: Pin,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Graph {
    pub parts: Vec<Part>,
    pub wires: Vec<Wire>,
    pub manual_phase: bool,
    pub phase_deg: f64,
    pub duration_us: f64,
    #[serde(default)]
    pub pwm: Pwm,
}
impl Graph {
    pub fn empty() -> Self {
        Self {
            parts: vec![],
            wires: vec![],
            manual_phase: false,
            phase_deg: 30.,
            duration_us: 1000.,
            pwm: Pwm::default(),
        }
    }
    pub fn next_id(&self, kind: Kind) -> u32 {
        // Reserve a block per kind for short stable labels. Imported graphs
        // may have arbitrary IDs, so check for both ID and display collisions.
        let mut id = kind.base() + 1;
        loop {
            let label = Part::new(id, kind, 0., 0.).label();
            if !self.parts.iter().any(|p| p.id == id || p.label() == label) {
                return id;
            }
            id += 1;
        }
    }
    pub fn is_mna(&self) -> bool {
        self.pwm.enabled
            || self
                .parts
                .iter()
                .any(|p| p.kind.is_switch() || matches!(p.kind, Kind::Diode | Kind::Junction))
    }
    pub fn is_dab(&self) -> bool {
        !self.is_mna()
            && self.parts.iter().any(|p| {
                matches!(
                    p.kind,
                    Kind::Primary | Kind::Secondary | Kind::Transformer | Kind::Sink
                )
            })
    }
    /// External (µH, mΩ) referred to the primary for ratio Np/Ns.
    /// Excludes the transformer's own leakage inductance.
    pub fn dab_series(&self, ratio: f64) -> Result<(f64, f64)> {
        const DAB_ONLY: &str = "外接串联阻抗仅适用于 DAB 原理图";
        if self.is_mna() {
            return Err(DAB_ONLY.into());
        }
        let topology::Circuit::Dab { primary, secondary } = self.circuit()? else {
            return Err(DAB_ONLY.into());
        };
        referred_series(primary, secondary, ratio, 0.)
    }
    fn template(parts: &[(Kind, f32, f32)], links: &[(usize, u8, usize, u8)]) -> Self {
        let mut g = Self::empty();
        for &(kind, x, y) in parts {
            g.parts.push(Part::new(g.next_id(kind), kind, x, y));
        }
        for &(i, a, j, b) in links {
            g.wires.push(Wire {
                a: g.parts[i].pin(a),
                b: g.parts[j].pin(b),
            });
        }
        g
    }
    pub fn rlc() -> Self {
        use Kind::*;
        Self::template(
            &[
                (Source, 165., 170.),
                (Resistor, 347., 116.),
                (Inductor, 515., 116.),
                (Capacitor, 685., 116.),
            ],
            &[(0, 0, 1, 0), (1, 1, 2, 0), (2, 1, 3, 0), (3, 1, 0, 1)],
        )
    }
}
impl Default for Graph {
    fn default() -> Self {
        use Kind::*;
        let mut g = Self::template(
            &[
                (Source, 55., 170.),
                (Primary, 200., 170.),
                (Inductor, 330., 116.),
                (Resistor, 440., 116.),
                (Transformer, 565., 170.),
                (Secondary, 727., 170.),
                (Sink, 865., 170.),
            ],
            &[
                (0, 0, 1, 0),
                (0, 1, 1, 1),
                (1, 2, 2, 0),
                (2, 1, 3, 0),
                (3, 1, 4, 0),
                (1, 3, 4, 1),
                (4, 2, 5, 0),
                (4, 3, 5, 1),
                (5, 2, 6, 0),
                (5, 3, 6, 1),
            ],
        );
        // Start at the same operating point as the project's leakage FEM.
        g.parts[2].value = 0.;
        g.parts[3].value = 0.;
        g
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub schema: String,
    pub graph: Graph,
    pub window: serde_json::Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub schema: String,
    pub source: String,
    pub mode: String,
    pub status: String,
    pub peak_a: f64,
    pub rms_a: f64,
    pub leakage_uh: Option<f64>,
    /// Analytical series parameters. Zero for arbitrary networks, which do
    /// not have a single series path. See leakage_uh for a project transformer.
    pub series_uh: f64,
    pub resistance_mohm: f64,
    pub ratio: Option<f64>,
    pub phase_deg: Option<f64>,
    pub pout_w: Option<f64>,
    pub pin_w: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channels: Option<[String; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<usize>,
    /// [µs, A, V, V]. Both bridge voltages are referred to the primary.
    /// For the step response the last two columns are source and capacitor.
    /// For an MNA network the probes select all three channels.
    pub trace: Vec<[f64; 4]>,
}

struct TransformerModel {
    ratio: f64,
    leakage_uh: f64,
    operating_point: Option<wl_project::OperatingPoint>,
}

fn stage(progress: &mut impl FnMut(&str) -> bool, name: &str) -> Result<()> {
    if progress(name) {
        Ok(())
    } else {
        Err("求解已取消".into())
    }
}

fn referred_series(
    primary: topology::Series,
    secondary: topology::Series,
    ratio: f64,
    leakage_uh: f64,
) -> Result<(f64, f64)> {
    if !ratio.is_finite() || ratio <= 0. {
        return Err("变压器匝比必须为有限正数".into());
    }
    let n2 = ratio.powi(2);
    let series_uh = leakage_uh + primary.l_uh + n2 * secondary.l_uh;
    let resistance_mohm = primary.r_mohm + n2 * secondary.r_mohm;
    if !series_uh.is_finite() || !resistance_mohm.is_finite() || n2 == 0. {
        return Err("折算至原边的串联阻抗超出数值范围".into());
    }
    Ok((series_uh, resistance_mohm))
}

impl Input {
    pub fn solve(&self, mut progress: impl FnMut(&str) -> bool) -> Result<Output> {
        if self.schema != "wl.circuit.v1" {
            return Err("未知电路算例版本".into());
        }
        stage(&mut progress, "检查电路")?;
        if self.graph.is_mna() {
            return self.switched(&mut progress);
        }
        match self.graph.circuit()? {
            topology::Circuit::Step { volts, series } => {
                transient::step(volts, series, self.graph.duration_us, &mut progress)
            }
            topology::Circuit::Dab { primary, secondary } => {
                self.dab(primary, secondary, &mut progress)
            }
        }
    }

    fn transformer(&self, progress: &mut impl FnMut(&str) -> bool) -> Result<TransformerModel> {
        let study: Study = serde_json::from_value(self.window.clone())
            .map_err(|e| format!("变压器窗口格式错误，{e}"))?;
        study
            .validate()
            .map_err(|e| format!("变压器尺寸或工况无效，{e}"))?;
        let Study::Window(t) = study else {
            return Err("电路需要变压器窗口算例".into());
        };
        if t.secondary_offsets_mm != [0.] || t.path_mm[1..] != [0., 0.] {
            return Err("电路仅支持单个未偏移的矩形窗口直段".into());
        }
        if !self.graph.is_mna() && t.dab.is_none() {
            return Err("缺少 DAB 工程工况".into());
        }
        if t.dab
            .as_ref()
            .is_some_and(|op| op.external_uh != 0. || op.resistance_mohm != 0.)
        {
            return Err("请将工程附加电感和电阻置零，在电路图中添加串联元件以避免重复计算".into());
        }
        let shape = t.sections(0.).map_err(|e| format!("变压器绕组无效，{e}"))?;
        let (_, length, window) = shape.slices.first().ok_or("窗口路径长度太小")?;
        stage(progress, "窗口粗网格")?;
        let section = wl_analysis::section_traced(
            window,
            t.mesh_mm * 1e-3,
            |_| progress("窗口细网格"),
            |_, _, _| true,
        )
        .map_err(|e| match e {
            wl_analysis::Error::Cancelled => e.to_string(),
            wl_analysis::Error::MeshTooLarge => "窗口网格超出计算预算，请增大网格步长".into(),
            _ => format!("窗口漏感计算失败，{e}"),
        })?;
        Ok(TransformerModel {
            ratio: shape.ratio,
            leakage_uh: length * section.field.leakage_h_per_m * 1e6,
            operating_point: t.dab,
        })
    }

    fn dab(
        &self,
        primary: topology::Series,
        secondary: topology::Series,
        progress: &mut impl FnMut(&str) -> bool,
    ) -> Result<Output> {
        let model = self.transformer(progress)?;
        let op = model.operating_point.ok_or("缺少 DAB 工程工况")?;
        stage(progress, "DAB 工作点")?;
        let leakage_uh = model.leakage_uh;
        let (series_uh, resistance_mohm) =
            referred_series(primary, secondary, model.ratio, leakage_uh)?;
        let c = Dab {
            vin_v: op.vin_v,
            vout_v: op.vout_v,
            frequency_hz: op.frequency_hz,
            ratio: model.ratio,
            series_h: series_uh * 1e-6,
            series_ohm: resistance_mohm * 1e-3,
        };
        let point = if self.graph.manual_phase {
            dab::at_phase(c, self.graph.phase_deg.to_radians())
                .map_err(|e| format!("移相工作点求解失败，{e}"))?
        } else {
            match dab::for_power(c, op.target_w).map_err(|e| format!("目标功率求解失败，{e}"))?
            {
                Target::Solved(p) => p,
                Target::NoBracket {
                    at_zero_w,
                    at_ninety_w,
                } => {
                    return Err(format!(
                        "目标功率未夹根，0° 和 90° 时分别为 {:.3} 和 {:.3} kW，请检查串联阻抗或改用手动移相",
                        at_zero_w / 1000.,
                        at_ninety_w / 1000.
                    ));
                }
            }
        };
        stage(progress, "生成波形")?;
        let trace = two_periods(c, &point);
        if !trace.iter().flatten().all(|v| v.is_finite())
            || !trace.last().is_some_and(|s| s[0] > 0.)
        {
            return Err("开关频率或桥臂电压超出数值范围".into());
        }
        Ok(Output {
            schema: "wl.circuit-results.v1".into(),
            source: "simulation".into(),
            mode: "DAB".into(),
            status: if point.peak_a > op.peak_limit_a {
                "PEAK_LIMIT"
            } else {
                "PASS"
            }
            .into(),
            peak_a: point.peak_a,
            rms_a: point.rms_a,
            leakage_uh: Some(leakage_uh),
            series_uh,
            resistance_mohm,
            ratio: Some(c.ratio),
            phase_deg: Some(point.phase_rad.to_degrees()),
            pout_w: Some(point.pout_w),
            pin_w: Some(point.pin_w),
            channels: None,
            steps: None,
            trace,
        })
    }
}

/// The current solver samples at every switching edge. Evaluate bridge signs
/// inside each interval, then repeat only edge timestamps to draw vertical steps.
pub(crate) fn two_periods(c: Dab, p: &dab::Point) -> Vec<[f64; 4]> {
    let current = dab::waveform(c, p);
    let period = c.frequency_hz.recip();
    let lag = p.phase_rad / std::f64::consts::TAU;
    let bipolar = |t: f64| if t.rem_euclid(1.) < 0.5 { 1. } else { -1. };
    let mut trace = Vec::with_capacity(2 * current.len() + 8);
    let mut last = None;
    for cycle in [0., period] {
        for pair in current.windows(2) {
            let [(t, i), (end, next)] = [pair[0], pair[1]];
            let phase = (t + end) * 0.5 * c.frequency_hz;
            let v1 = c.vin_v * bipolar(phase);
            let v2 = c.vout_v * c.ratio * bipolar(phase - lag);
            if last != Some((v1, v2)) {
                trace.push([(cycle + t) * 1e6, i, v1, v2]);
                last = Some((v1, v2));
            }
            trace.push([(cycle + end) * 1e6, next, v1, v2]);
        }
    }
    let [_, i, v1, v2] = trace[0];
    trace.push([2. * period * 1e6, i, v1, v2]);
    trace
}
