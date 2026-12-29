//! A slow thermal envelope over periodic electrical operating points.
//! Each backward-Euler step holds the preceding nodal field fixed throughout
//! its electrical/thermal fixed point iteration. Only converged steps advance.
use super::{HeatRequest, Input, Output};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransientSettings {
    pub dt_s: f64,
    pub steps: usize,
    pub initial_load_pct: f64,
    pub initial_steps: usize,
    pub copper_j_m3k: f64,
    pub insulation_j_m3k: f64,
}

impl Default for TransientSettings {
    fn default() -> Self {
        Self {
            dt_s: 10.,
            steps: 12,
            initial_load_pct: 50.,
            initial_steps: 3,
            copper_j_m3k: 3.45e6,
            insulation_j_m3k: 1.6e6,
        }
    }
}

impl TransientSettings {
    pub fn check(self) -> Result<(), String> {
        if !(0.001..=86400.).contains(&self.dt_s) || !(1..=120).contains(&self.steps) {
            return Err("瞬态步长须在 0.001 至 86400 s 之间，总步数须在 1 至 120 之间".into());
        }
        if self.initial_steps >= self.steps || !(1.0..=200.).contains(&self.initial_load_pct) {
            return Err("初段步数须小于总步数，初段负载须在 1% 至 200% 之间".into());
        }
        for c in [self.copper_j_m3k, self.insulation_j_m3k] {
            if !(1e3..=1e8).contains(&c) {
                return Err("体积热容须在 0.001 至 100 MJ/(m³·K) 之间".into());
            }
        }
        Ok(())
    }

    /// The load is constant over each interval, including its right endpoint.
    pub fn load_pct(self, index: usize) -> f64 {
        if index < self.initial_steps {
            self.initial_load_pct
        } else {
            100.
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Transient {
    pub settings: TransientSettings,
    pub steps: Vec<TimeStep>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct TimeStep {
    pub time_s: f64,
    pub load_pct: f64,
    pub peak_c: f64,
    pub copper_mean_c: f64,
    pub peak_turn: usize,
    pub peak_x_mm: f64,
    pub peak_y_mm: f64,
    pub loss_w: f64,
    pub dc_w: f64,
    pub outward_w: f64,
    pub storage_w: f64,
    pub stored_j: f64,
    pub balance_w: f64,
    pub iterations: usize,
    pub phase_deg: Option<f64>,
    pub pin_w: Option<f64>,
    pub pout_w: Option<f64>,
    pub external_w: Option<f64>,
    pub rms_a: f64,
    pub peak_a: Option<f64>,
    pub residual_k: f64,
    pub field_change_k: f64,
    pub temperature_c: Vec<f64>,
    pub source_w_cm3: Vec<f64>,
    pub turn_temperature_c: Vec<f64>,
    pub turn_mean_c: Vec<f64>,
    pub turn_peak_c: Vec<f64>,
    pub turn_loss_w: Vec<f64>,
    pub edge_w: [f64; 4],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub core: Option<crate::heat::CoreStats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub core_w: Option<f64>,
}

const BAD_STEP: &str = "瞬态温度场或储能数据无效";
const BUDGET: &str = "瞬态场数据超出预算，请减少步数或降低网格精度";

impl TimeStep {
    pub fn source_w(&self) -> f64 {
        self.loss_w + self.core_w.unwrap_or(0.)
    }

    /// Net power crossing the window perimeter toward the ferrite.
    pub fn window_to_core_w(&self) -> Option<f64> {
        Some(self.loss_w - (self.storage_w - self.core?.storage_w?))
    }
    fn record(
        settings: TransientSettings,
        index: usize,
        out: &Output,
        previous_j: f64,
    ) -> Result<Self, String> {
        let f = out.heat.as_deref().ok_or(BAD_STEP)?;
        let fb = out.feedback.as_ref().ok_or(BAD_STEP)?;
        let last = fb.steps.last().ok_or(BAD_STEP)?;
        let stored_j = f.stored_j.ok_or(BAD_STEP)?;
        let storage_w = f.storage_w.ok_or(BAD_STEP)?;
        let change_j = storage_w * settings.dt_s;
        if !(stored_j - previous_j - change_j).is_finite()
            || (stored_j - previous_j - change_j).abs()
                > 1e-7 * stored_j.abs().max(previous_j.abs()).max(1.)
        {
            return Err(BAD_STEP.into());
        }
        Ok(Self {
            time_s: (index + 1) as f64 * settings.dt_s,
            load_pct: settings.load_pct(index),
            peak_c: f.peak_c,
            copper_mean_c: f.copper_mean_c,
            peak_turn: f.peak_turn,
            peak_x_mm: f.peak_x_mm,
            peak_y_mm: f.peak_y_mm,
            loss_w: out.loss_w,
            dc_w: out.dc_w,
            outward_w: f.outward_w.iter().sum(),
            edge_w: f.outward_w,
            core: f.assembly.as_ref().map(|a| a.core),
            core_w: f.assembly.as_ref().map(|a| a.core_w),
            storage_w,
            stored_j,
            balance_w: f.balance_w,
            iterations: fb.steps.len(),
            pin_w: out.coupled.as_ref().map(|p| p.pin_w),
            pout_w: out.coupled.as_ref().map(|p| p.pout_w),
            external_w: out.coupled.as_ref().map(|p| p.external_w),
            phase_deg: last.phase_deg,
            rms_a: last.rms_a,
            peak_a: last.peak_a,
            residual_k: last.residual_k,
            field_change_k: last.field_change_k,
            temperature_c: f.temperature_c.clone(),
            source_w_cm3: f.source_w_cm3.clone(),
            turn_temperature_c: fb.turn_temperature_c.clone(),
            turn_mean_c: f.turn_mean_c.clone(),
            turn_peak_c: f.turn_peak_c.clone(),
            turn_loss_w: f.turn_loss_w.clone(),
        })
    }
}

impl Input {
    pub(super) fn integrate(
        &self,
        heat: HeatRequest,
        settings: TransientSettings,
        progress: &mut dyn FnMut(usize, f64, u32, usize) -> bool,
        frame: &mut dyn FnMut(&TimeStep),
    ) -> Result<Output, String> {
        let mut steps: Vec<TimeStep> = Vec::with_capacity(settings.steps);
        let mut trial = Self {
            schema: self.schema.clone(),
            window: self.window.clone(),
            settings: self.settings,
            heat: Some(heat),
            core: self.core.clone(),
            fringing: None,
        };
        // Keep the two load levels independent of the previous interval.
        let nominal = if self.settings.dab {
            self.window["dab"]["target_w"]
                .as_f64()
                .ok_or("请提供 DAB 目标功率")?
        } else {
            self.settings.sine_rms_a
        };
        // The mesh and material coefficients are fixed across time steps.
        // Only the previous temperature and the heat source change.
        let mut workspace = crate::heat::Workspace::default();
        for index in 0..settings.steps {
            let load = nominal * (settings.load_pct(index) / 100.);
            if self.settings.dab {
                trial.window["dab"]["target_w"] = load.into();
            } else {
                trial.settings.sine_rms_a = load;
            }
            let request = serde_json::to_vec(&trial.window).map_err(|e| e.to_string())?;
            let mut result = trial.iterate_turns(
                &request,
                heat,
                steps.last(),
                &mut workspace,
                progress,
                &mut |_, _| {},
            )?;
            let field = result.heat.as_ref().ok_or(BAD_STEP)?;
            // Bound the two history arrays (temperature and source) jointly.
            if field.temperature_c.len() * settings.steps > 2_000_000 {
                return Err(BUDGET.into());
            }
            let step = TimeStep::record(
                settings,
                index,
                &result,
                steps.last().map_or(0., |s| s.stored_j),
            )?;
            frame(&step);
            if !progress(0, step.peak_c, 0, 0) {
                return Err("求解已取消".into());
            }
            steps.push(step);
            if index + 1 == settings.steps {
                if heat.assembly.is_none() {
                    result.schema = "wl.ac-foil-results.v4";
                }
                result.transient = Some(Transient { settings, steps });
                return Ok(result);
            }
        }
        Err(BAD_STEP.into())
    }
}

#[cfg(test)]
mod tests;
