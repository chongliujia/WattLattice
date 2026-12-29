//! Steady-state feedback between the foil FEM, DAB and a two-node thermal network.
//! The winding node represents both straight winding sections at a common mean
//! temperature. The core is a constant heat source from the near-room-temperature
//! N87 screening fit. External circuit losses are outside the two thermal nodes.
use crate::ac;
use serde::{Deserialize, Serialize};
use wl_project::Study;

const MAX_C: f64 = 180.;
const MAX_STEPS: usize = 24;
const BAD_WINDOW: &str = "电磁热求解需要有效的变压器窗口与 DAB 工况";
const BAD_CORE: &str = "仅支持 N87，且铁损模型要求 10 至 200 kHz、15 至 60 mT";
const NEED_COUPLED: &str = "电磁热求解需要 DAB 频变阻抗耦合";
const RANGE: &str = "热网络超出数值范围";

/// Thermal resistances are in millikelvin per watt. Defaults describe an
/// illustrative cooling network, without calibration to a physical assembly.
#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub ambient_c: f64,
    pub winding_ambient_mk_w: f64,
    pub core_ambient_mk_w: f64,
    pub winding_core_mk_w: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            ambient_c: 25.,
            winding_ambient_mk_w: 4.,
            core_ambient_mk_w: 65.,
            winding_core_mk_w: 20.,
        }
    }
}

impl Settings {
    pub fn check(self) -> Result<(), String> {
        if !(0.0..MAX_C).contains(&self.ambient_c) {
            return Err("环境温度须在 0 至 180 °C 之间且低于 180 °C".into());
        }
        for r in [
            self.winding_ambient_mk_w,
            self.core_ambient_mk_w,
            self.winding_core_mk_w,
        ] {
            if !r.is_finite() || r * 1e-3 <= 0. {
                return Err("热阻须为有限正数".into());
            }
        }
        Ok(())
    }

    /// Eliminate the core node analytically at the trial winding temperature.
    /// The residual is the winding temperature predicted for these losses by
    /// the two-node steady-state network minus the trial temperature.
    fn network(self, winding_c: f64, winding_w: f64, core_w: f64) -> Result<Heat, String> {
        let wa = self.winding_ambient_mk_w * 1e-3;
        let ca = self.core_ambient_mk_w * 1e-3;
        let wc = self.winding_core_mk_w * 1e-3;
        let rise = winding_c - self.ambient_c;
        let fraction = ca / (wc + ca);
        let effective = wa * ((wc + ca) / (wa + wc + ca));
        let residual_c = effective * (winding_w + fraction * core_w) - rise;
        let winding_to_air_w = rise / wa;
        let winding_to_core_w = (rise - core_w * ca) / (wc + ca);
        let core_to_air_w = core_w + winding_to_core_w;
        let core_c = self.ambient_c + fraction * (rise + wc * core_w);
        let balance_w = winding_w + core_w - winding_to_air_w - core_to_air_w;
        if ![
            core_c,
            residual_c,
            balance_w,
            winding_to_air_w,
            core_to_air_w,
            winding_to_core_w,
        ]
        .into_iter()
        .all(f64::is_finite)
        {
            return Err(RANGE.into());
        }
        Ok(Heat {
            core_c,
            residual_c,
            winding_to_air_w,
            core_to_air_w,
            winding_to_core_w,
            balance_w,
        })
    }
}

struct Heat {
    core_c: f64,
    residual_c: f64,
    winding_to_air_w: f64,
    core_to_air_w: f64,
    winding_to_core_w: f64,
    balance_w: f64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub schema: String,
    pub ac: ac::Input,
    pub material: String,
    pub area_mm2: f64,
    pub mass_kg: f64,
    pub settings: Settings,
}

#[derive(Debug, Serialize)]
pub struct Step {
    pub winding_c: f64,
    /// Core node temperature satisfying the core balance at this trial.
    pub core_c: f64,
    pub winding_w: f64,
    /// Uniform-current I²R contribution using the trial's AC RMS currents.
    pub dc_w: f64,
    /// Network target at this trial's losses minus the FEM temperature.
    pub residual_c: f64,
    pub phase_deg: f64,
    pub rms_a: f64,
    pub peak_a: f64,
}

#[derive(Debug, Serialize)]
pub struct Output {
    pub schema: &'static str,
    pub source: &'static str,
    pub settings: Settings,
    pub peak_mt: f64,
    pub core_w: f64,
    pub winding_w: f64,
    pub winding_c: f64,
    pub core_c: f64,
    pub winding_to_air_w: f64,
    pub core_to_air_w: f64,
    /// Signed heat flow. Negative means the core heats the winding.
    pub winding_to_core_w: f64,
    /// Total generated heat less both heat flows to ambient.
    pub balance_w: f64,
    pub steps: Vec<Step>,
}

pub(crate) fn core_loss(
    material: &str,
    area_mm2: f64,
    mass_kg: f64,
    turns: u32,
    op: &wl_project::OperatingPoint,
) -> Result<(f64, f64), String> {
    if material != "N87" {
        return Err(BAD_CORE.into());
    }
    let report = wl_materials::evaluate(&wl_materials::Input {
        schema: "wl.core.v1".into(),
        material: material.to_owned(),
        turns,
        area_mm2,
        mass_kg,
        volts: op.vin_v,
        frequency_hz: op.frequency_hz,
    })
    .map_err(|_| "磁芯尺寸或激励无效")?;
    Ok((report.peak_mt, report.loss_w.ok_or(BAD_CORE)?))
}

impl Input {
    fn core(&self) -> Result<(f64, f64), String> {
        let study: Study =
            serde_json::from_value(self.ac.window.clone()).map_err(|_| BAD_WINDOW)?;
        study.validate().map_err(|_| BAD_WINDOW)?;
        let Study::Window(t) = study else {
            return Err(BAD_WINDOW.into());
        };
        let op = t.dab.ok_or(BAD_WINDOW)?;
        let turns = t
            .layers
            .iter()
            .try_fold(0u32, |sum, layer| {
                sum.checked_add(layer.turns.max(0) as u32)
            })
            .ok_or(BAD_WINDOW)?;
        core_loss(&self.material, self.area_mm2, self.mass_kg, turns, &op)
    }

    /// Report (one-based iteration, winding °C, harmonic, mesh resolution).
    /// The last pair is (0, 0) for cancellation or (0, 1) for the 2D heat solve.
    pub fn solve(
        &self,
        mut progress: impl FnMut(usize, f64, u32, usize) -> bool,
    ) -> Result<(Output, ac::Output), String> {
        if self.schema != "wl.electrothermal.v1" {
            return Err("未知电磁热算例版本".into());
        }
        self.settings.check()?;
        if self.ac.fringing.is_some() {
            return Err(ac::fringing::NEED_FIXED.into());
        }
        if self.ac.core.is_some() {
            return Err("磁芯热场与双节点热网络不能同时启用".into());
        }
        if !self.ac.settings.dab || !self.ac.settings.coupled {
            return Err(NEED_COUPLED.into());
        }
        self.ac.settings.check()?;
        if let Some(heat) = self.ac.heat {
            heat.check()?;
            if heat.feedback {
                return Err("逐匝反馈与双节点热网络不能同时启用".into());
            }
            if heat.ambient_c != self.settings.ambient_c {
                return Err("二维热场与热网络须使用相同的环境温度".into());
            }
        }
        let (peak_mt, core_w) = self.core()?;
        let mut request = ac::Input {
            schema: self.ac.schema.clone(),
            window: self.ac.window.clone(),
            settings: self.ac.settings,
            heat: None,
            core: None,
            fringing: None,
        };
        let mut steps: Vec<Step> = vec![];
        let mut lo = self.settings.ambient_c;
        let mut hi = None;
        let mut winding_c = lo;
        for iteration in 1..=MAX_STEPS {
            request.settings.temperature_c = winding_c;
            let mut field = request.solve(|n, res| progress(iteration, winding_c, n, res))?;
            if !progress(iteration, winding_c, 0, 0) {
                return Err("求解已取消".into());
            }
            let p = field.coupled.as_ref().ok_or(NEED_COUPLED)?;
            let winding_w = field.loss_w;
            let heat = self.settings.network(winding_c, winding_w, core_w)?;
            let residual = heat.residual_c;
            steps.push(Step {
                winding_c,
                core_c: heat.core_c,
                winding_w,
                dc_w: field.dc_w,
                residual_c: residual,
                phase_deg: p.phase_deg,
                rms_a: p.rms_a,
                peak_a: p.peak_a,
            });
            if residual.abs() <= 1e-5 && heat.balance_w.abs() <= 1e-7 * (core_w + winding_w).max(1.)
            {
                if let Some(settings) = self.ac.heat {
                    field.solve_heat(settings, &mut |n, res| {
                        progress(iteration, winding_c, n, res)
                    })?;
                }
                return Ok((
                    Output {
                        schema: "wl.electrothermal-results.v1",
                        source: "simulation",
                        settings: self.settings,
                        peak_mt,
                        core_w,
                        winding_w,
                        winding_c,
                        core_c: heat.core_c,
                        winding_to_air_w: heat.winding_to_air_w,
                        core_to_air_w: heat.core_to_air_w,
                        winding_to_core_w: heat.winding_to_core_w,
                        balance_w: heat.balance_w,
                        steps,
                    },
                    field,
                ));
            }

            // Start with the linear network target. Thereafter try a secant
            // step. A failed step either probes the model's upper boundary
            // for a sign change or bisects an already established bracket.
            if residual > 0. {
                if winding_c == MAX_C {
                    return Err("铜温在 180 °C 以内未找到热平衡，请复核散热条件".into());
                }
                lo = winding_c;
            } else {
                hi = Some(winding_c);
            }
            let trial = if iteration == 1 {
                winding_c + residual
            } else {
                let prev = &steps[iteration - 2];
                winding_c - residual * (winding_c - prev.winding_c) / (residual - prev.residual_c)
            };
            winding_c = match hi {
                Some(upper) if trial > lo && trial < upper => trial,
                Some(upper) => lo + 0.5 * (upper - lo),
                None if trial > lo => trial.min(MAX_C),
                None => MAX_C,
            };
        }
        Err("电磁热迭代未收敛".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Small window for repeated full solves. One turn and 80,000 mm² retain
    // the 50 mT core excitation of the 20-turn, 4,000 mm² reference design.
    fn sample() -> Input {
        let mut ac: ac::Input =
            serde_json::from_str(include_str!("../../../fixtures/ac/foil.json")).unwrap();
        ac.settings.coupled = true;
        ac.settings.resolution = 2;
        for key in ["width_mm", "height_mm"] {
            ac.window[key] = json!(2.);
        }
        ac.window["mesh_mm"] = json!(0.1);
        for (i, turns) in [1, -1].into_iter().enumerate() {
            ac.window["layers"][i] = json!({
                "turns":turns,"gap_before_mm":0.2,"thickness_mm":0.3,
                "height_mm":2.,"bottom_mm":0.
            });
        }
        let op = &mut ac.window["dab"];
        op["vout_v"] = json!(800.);
        op["external_uh"] = json!(5.);
        op["resistance_mohm"] = json!(12.);
        Input {
            schema: "wl.electrothermal.v1".into(),
            ac,
            material: "N87".into(),
            area_mm2: 80_000.,
            mass_kg: 3.2,
            settings: Settings::default(),
        }
    }

    #[test]
    fn analytical_network_with_reverse_heat_flow() {
        let network = Settings {
            ambient_c: 25.,
            winding_ambient_mk_w: 1000.,
            core_ambient_mk_w: 1000.,
            winding_core_mk_w: 3000.,
        };
        // 20 W generated in the winding and 70 W in the core. The core
        // sends 10 W to the winding. The two paths to air carry 30 and 60 W.
        let h = network.network(55., 20., 70.).unwrap();
        assert_eq!(h.core_c, 85.);
        assert_eq!(h.winding_to_air_w, 30.);
        assert_eq!(h.core_to_air_w, 60.);
        assert_eq!(h.winding_to_core_w, -10.);
        assert_eq!(h.balance_w, 0.);
        assert_eq!(h.residual_c, 0.);
    }

    #[test]
    fn converged_field_and_thermal_nodes_share_the_same_temperature_and_losses() {
        let mut input = sample();
        let mut temperatures = Vec::new();
        let (r, o) = input
            .solve(|iteration, c, n, mesh| {
                if n == 1 && mesh == 1 {
                    assert_eq!(iteration, temperatures.len() + 1);
                    temperatures.push(c);
                }
                true
            })
            .unwrap();
        assert_eq!(r.schema, "wl.electrothermal-results.v1");
        assert_eq!(r.peak_mt, 50.);
        assert!((r.core_w - 6.03208293754).abs() < 1e-8);
        assert_eq!(temperatures.len(), r.steps.len());
        assert!(temperatures.len() > 1);
        assert_eq!(temperatures[0], input.settings.ambient_c);
        assert_eq!(*temperatures.last().unwrap(), r.winding_c);
        assert_eq!(o.loss_w, r.winding_w);
        assert!(o.coupled.as_ref().unwrap().external_w > 0.);
        assert!(r.balance_w.abs() < 1e-7 * (r.winding_w + r.core_w));
        assert!(r.steps.last().unwrap().residual_c.abs() <= 1e-5);
        assert!(
            (r.winding_w - r.winding_to_air_w - r.winding_to_core_w - r.balance_w).abs() < 1e-9
        );
        assert!((r.core_w + r.winding_to_core_w - r.core_to_air_w).abs() < 1e-9);
        assert!(((r.winding_c - r.core_c) / 0.020 - r.winding_to_core_w).abs() < 1e-9);
        // Replay every trial as an independent fixed-temperature AC solve.
        for (t, step) in temperatures.into_iter().zip(&r.steps) {
            input.ac.settings.temperature_c = t;
            let field = input.ac.solve(|_, _| true).unwrap();
            let p = field.coupled.unwrap();
            assert_eq!(step.winding_c, t);
            assert_eq!(step.winding_w, field.loss_w);
            assert_eq!(step.dc_w, field.dc_w);
            assert_eq!(step.phase_deg, p.phase_deg);
            assert_eq!(step.rms_a, p.rms_a);
            assert_eq!(step.peak_a, p.peak_a);
            assert!(
                ((step.core_c - 25.) / 0.065 + (step.core_c - t) / 0.020 - r.core_w).abs() < 1e-9
            );
        }
        assert_eq!(Some(input.ac.settings.conductivity()), o.conductivity_s_m);
    }

    #[test]
    fn optional_heat_field_uses_only_the_converged_copper_losses() {
        let mut input = sample();
        let (baseline, ac) = input.solve(|_, _, _, _| true).unwrap();
        assert!(ac.heat.is_none());
        input.ac.heat = Some(Default::default());
        let mut events = vec![];
        let (report, ac) = input
            .solve(|step, c, order, mesh| {
                if (order, mesh) == (0, 1) {
                    events.push((step, c));
                }
                true
            })
            .unwrap();
        assert_eq!(events, [(baseline.steps.len(), baseline.winding_c)]);
        assert_eq!(
            serde_json::to_vec(&report).unwrap(),
            serde_json::to_vec(&baseline).unwrap()
        );
        let field = ac.heat.unwrap();
        assert!((field.source_w - report.winding_w).abs() < 1e-7);
        assert!((field.outward_w.iter().sum::<f64>() - report.winding_w).abs() < 1e-5);
        assert!(input.solve(|_, _, n, r| (n, r) != (0, 1)).is_err());
        input.settings.ambient_c += 10.;
        assert!(input
            .solve(|_, _, _, _| panic!("inconsistent ambient"))
            .is_err());
    }

    #[test]
    fn reject_missing_loss_data_and_invalid_network_before_fem() {
        let mut input = sample();
        for bad in [0., -1., f64::NAN, f64::INFINITY] {
            input.settings.core_ambient_mk_w = bad;
            assert!(input.settings.check().is_err());
        }
        input.settings = Settings::default();
        input.settings.ambient_c = MAX_C;
        assert!(input.solve(|_, _, _, _| panic!()).is_err());
        input.settings = Settings::default();
        input.ac.settings.coupled = false;
        assert_eq!(
            input.solve(|_, _, _, _| panic!()).unwrap_err(),
            NEED_COUPLED
        );
        input.ac.settings.coupled = true;
        input.ac.settings.temperature_c = f64::NAN;
        assert!(input.solve(|_, _, _, _| panic!()).is_err());
        input.ac.settings.temperature_c = 20.;
        input.material = "N97".into();
        assert_eq!(input.solve(|_, _, _, _| panic!()).unwrap_err(), BAD_CORE);
        input.material = "N87".into();
        input.area_mm2 = 20_000.;
        assert_eq!(input.solve(|_, _, _, _| panic!()).unwrap_err(), BAD_CORE);
    }

    #[test]
    fn no_partial_results_after_cancel_or_above_copper_model_limit() {
        let mut input = sample();
        assert_eq!(input.solve(|i, _, _, _| i < 2).unwrap_err(), "求解已取消");
        input.settings.ambient_c = 179.9;
        let mut maximum: f64 = 0.;
        let err = input
            .solve(|_, t, _, _| {
                maximum = maximum.max(t);
                true
            })
            .unwrap_err();
        assert_eq!(maximum, MAX_C);
        assert!(err.contains("180 °C"));
    }
}
