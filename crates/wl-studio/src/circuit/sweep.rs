//! SPS operating points for one fixed transformer and one wired DAB.
//! A linear, magnetostatic leakage solve is common to the entire grid.
use super::{referred_series, topology, Result};
use serde::{Deserialize, Serialize};
use std::f64::consts::FRAC_PI_2;
use wl_physics::Dab;
use wl_solver::dab::{self, Target};

pub const MAX_AXIS: usize = 24;
pub const MAX_POINTS: usize = 4096;

/// Per-switch charge-equivalent capacitance Qoss(V)/V and common dead time.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Charge {
    pub primary_pf: f64,
    pub secondary_pf: f64,
    pub dead_ns: f64,
}

impl Charge {
    fn at_buses(self, vin_v: f64, vout_v: f64) -> dab::zvs::Charge {
        dab::zvs::Charge {
            primary_c: self.primary_pf * 1e-12 * vin_v,
            secondary_c: self.secondary_pf * 1e-12 * vout_v,
            dead_s: self.dead_ns / 1e9,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Zvs {
    pub primary_a: f64,
    pub secondary_a: f64,
    pub primary_min_a: f64,
    pub secondary_min_a: f64,
    pub primary_ok: bool,
    pub secondary_ok: bool,
    pub overlap: bool,
}

impl From<dab::zvs::Screen> for Zvs {
    fn from(s: dab::zvs::Screen) -> Self {
        Self {
            primary_a: s.primary.current_a,
            secondary_a: s.secondary.current_a,
            primary_min_a: s.primary.minimum_a,
            secondary_min_a: s.secondary.minimum_a,
            primary_ok: s.primary.ok,
            secondary_ok: s.secondary.ok,
            overlap: s.overlap,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub schema: String,
    pub circuit: super::Input,
    pub vin_v: Vec<f64>,
    pub vout_v: Vec<f64>,
    pub frequency_khz: Vec<f64>,
    /// Phase in degrees when graph.manual_phase is set, otherwise target kW.
    pub demand: Vec<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charge: Option<Charge>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub schema: String,
    pub source: String,
    pub manual_phase: bool,
    pub ratio: f64,
    pub leakage_uh: f64,
    pub series_uh: f64,
    pub resistance_mohm: f64,
    pub peak_limit_a: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charge: Option<Charge>,
    /// Input order is preserved, with demand varying fastest.
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub vin_v: f64,
    pub vout_v: f64,
    pub frequency_khz: f64,
    pub demand: f64,
    pub status: String,
    pub phase_deg: Option<f64>,
    pub peak_a: Option<f64>,
    pub rms_a: Option<f64>,
    pub pout_w: Option<f64>,
    pub pin_w: Option<f64>,
    /// Power at +90 degrees. This is a bracket endpoint, not a rating.
    pub p90_w: f64,
    /// Independent of the peak-current status. Missing on unsolved rows.
    #[serde(default)]
    pub zvs: Option<Zvs>,
}

fn axis(values: &[f64], name: &str, low: f64, high: f64) -> Result<()> {
    if !(1..=MAX_AXIS).contains(&values.len()) {
        return Err(format!("{name}需要 1 至 {MAX_AXIS} 个数值"));
    }
    for (i, value) in values.iter().enumerate() {
        if !(low..=high).contains(value) {
            return Err(format!("{name}应在 {low} 至 {high} 之间"));
        }
        if values[..i].contains(value) {
            return Err(format!("{name}中存在重复值 {value}"));
        }
    }
    Ok(())
}

impl Input {
    /// Check axes and wiring without running FEM. Window geometry is checked
    /// by the circuit's transformer solve, just as in a single-point run.
    pub fn validate(&self) -> Result<usize> {
        self.prepare().map(|(total, _, _)| total)
    }

    fn prepare(&self) -> Result<(usize, topology::Series, topology::Series)> {
        if self.schema != "wl.dab-sweep.v1" || self.circuit.schema != "wl.circuit.v1" {
            return Err("未知的 DAB 扫描或电路算例版本".into());
        }
        let graph = &self.circuit.graph;
        if !graph.is_dab() {
            return Err("工况扫描需要 DAB 电路".into());
        }
        axis(&self.vin_v, "输入电压 (V)", 1., 1e6)?;
        axis(&self.vout_v, "输出电压 (V)", 0.001, 1e6)?;
        axis(&self.frequency_khz, "开关频率 (kHz)", 0.001, 1e4)?;
        if let Some(q) = self.charge {
            // Check representability of the converted thresholds even if
            // every subsequent power target happens to be unbracketed.
            for reduce in [f64::min, f64::max] {
                let vin = self.vin_v.iter().copied().reduce(reduce).unwrap();
                let vout = self.vout_v.iter().copied().reduce(reduce).unwrap();
                q.at_buses(vin, vout).minimum_currents().map_err(|_| {
                    "原副边电荷等效电容和死区时间须为正数，换流电流阈值须在数值范围内"
                })?;
            }
            let fastest = self.frequency_khz.iter().copied().fold(0., f64::max);
            if q.dead_ns >= 5e5 / fastest {
                return Err(format!(
                    "死区时间必须小于 {fastest} kHz 下的半周期 {} ns",
                    5e5 / fastest
                ));
            }
        }
        if graph.manual_phase {
            axis(&self.demand, "移相角 (°)", -90., 90.)?;
        } else {
            axis(&self.demand, "目标功率 (kW)", 0.001, 1e6)?;
        }
        let total =
            self.vin_v.len() * self.vout_v.len() * self.frequency_khz.len() * self.demand.len();
        if total > MAX_POINTS {
            return Err(format!("共 {total} 个工况，最多支持 {MAX_POINTS} 个"));
        }
        let topology::Circuit::Dab { primary, secondary } = graph.circuit()? else {
            return Err("工况扫描需要 DAB 电路".into());
        };
        Ok((total, primary, secondary))
    }

    /// The callback receives (completed, total). It can cancel before either
    /// FEM mesh (completed = 0) or after any row, without a partial export.
    pub fn solve(&self, mut progress: impl FnMut(usize, usize) -> bool) -> Result<Output> {
        let (total, primary, secondary) = self.prepare()?;
        let model = self.circuit.transformer(&mut |_| progress(0, total))?;
        let op = model.operating_point.ok_or("缺少 DAB 工程工况")?;
        let (series_uh, resistance_mohm) =
            referred_series(primary, secondary, model.ratio, model.leakage_uh)?;
        let manual_phase = self.circuit.graph.manual_phase;
        let mut rows = Vec::with_capacity(total);
        for &vin_v in &self.vin_v {
            for &vout_v in &self.vout_v {
                let charge = self.charge.map(|q| q.at_buses(vin_v, vout_v));
                for &frequency_khz in &self.frequency_khz {
                    let c = Dab {
                        vin_v,
                        vout_v,
                        ratio: model.ratio,
                        frequency_hz: frequency_khz * 1e3,
                        series_h: series_uh * 1e-6,
                        series_ohm: resistance_mohm * 1e-3,
                    };
                    let p90_w = dab::at_phase(c, FRAC_PI_2)
                        .map_err(|e| {
                            format!("{vin_v}/{vout_v} V，{frequency_khz} kHz，90° 求解失败，{e}")
                        })?
                        .pout_w;
                    for &demand in &self.demand {
                        let result = if manual_phase {
                            dab::at_phase(c, demand.to_radians()).map(Target::Solved)
                        } else {
                            dab::for_power(c, demand * 1e3)
                        }
                        .map_err(|e| format!("工况 {} 求解失败，{e}", rows.len() + 1))?;
                        let (status, point) = match result {
                            Target::NoBracket { .. } => ("NO_PHASE_BRACKET", None),
                            Target::Solved(p) if p.peak_a > op.peak_limit_a => {
                                ("PEAK_LIMIT", Some(p))
                            }
                            Target::Solved(p) => ("PASS", Some(p)),
                        };
                        rows.push(Row {
                            vin_v,
                            vout_v,
                            frequency_khz,
                            demand,
                            status: status.into(),
                            phase_deg: point.map(|p| p.phase_rad.to_degrees()),
                            peak_a: point.map(|p| p.peak_a),
                            rms_a: point.map(|p| p.rms_a),
                            pout_w: point.map(|p| p.pout_w),
                            pin_w: point.map(|p| p.pin_w),
                            p90_w,
                            zvs: point
                                .as_ref()
                                .map(|p| dab::zvs::screen(c, p, charge))
                                .transpose()
                                .map_err(|e| format!("工况 {} 换流检查失败，{e}", rows.len() + 1))?
                                .map(Zvs::from),
                        });
                        if !progress(rows.len(), total) {
                            return Err("求解已取消".into());
                        }
                    }
                }
            }
        }
        Ok(Output {
            schema: "wl.dab-sweep-results.v1".into(),
            source: "simulation".into(),
            manual_phase,
            ratio: model.ratio,
            leakage_uh: model.leakage_uh,
            series_uh,
            resistance_mohm,
            peak_limit_a: op.peak_limit_a,
            charge: self.charge,
            rows,
        })
    }
}
