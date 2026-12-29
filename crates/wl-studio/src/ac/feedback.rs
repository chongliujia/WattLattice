//! Steady and time-stepped, turn-resolved feedback between the harmonic AC and window heat solvers.
//! Each foil has one conductivity based on its area-weighted mean temperature.
//! The ambient reference mesh stays fixed so that every nodal comparison is physical.
use super::{conductivity, FoilWindow, HeatRequest, Input, Output};
use serde::Serialize;

const MAX_STEPS: usize = 32;
const LIMIT_C: f64 = 180.;
const OUT_OF_RANGE: &str = "逐匝反馈超出 180 °C 电导率范围，请复核散热参数或降低负载";
const NOT_CONVERGED: &str = "逐匝电热反馈在 32 轮内未收敛";
const BAD_FIELD: &str = "逐匝迭代的温度场无效";

#[derive(Debug, Serialize)]
pub struct Feedback {
    /// Electrical input, not the last thermal output. The difference is bounded
    /// by tolerance_k and is preserved so the last AC field can be audited.
    pub turn_temperature_c: Vec<f64>,
    pub turn_conductivity_s_m: Vec<f64>,
    pub tolerance_k: f64,
    pub steps: Vec<FeedbackStep>,
}

impl Feedback {
    pub const TOLERANCE_K: f64 = 1e-3;
}

#[derive(Debug, Clone, Serialize)]
pub struct FeedbackStep {
    pub turn_temperature_c: Vec<f64>,
    pub turn_mean_c: Vec<f64>,
    pub turn_loss_w: Vec<f64>,
    /// Largest absolute change requested by any turn, before relaxation.
    pub residual_k: f64,
    /// Maximum nodal change since the previous field (initially ambient).
    pub field_change_k: f64,
    pub peak_c: f64,
    pub loss_w: f64,
    pub dc_w: f64,
    pub rms_a: f64,
    pub phase_deg: Option<f64>,
    pub peak_a: Option<f64>,
}

// Scalar Aitken relaxation computed from the full residual vector. A bounded
// step also keeps the unaccelerated fixed point unchanged near convergence.
fn damping(previous: &[f64], residual: &[f64], last: f64) -> f64 {
    let (mut dot, mut norm) = (0., 0.);
    for (&old, &r) in previous.iter().zip(residual) {
        let delta = r - old;
        dot += old * delta;
        norm += delta * delta;
    }
    if norm <= 1e-20 {
        0.8
    } else {
        (-last * dot / norm).clamp(0.2, 1.25)
    }
}

impl Input {
    pub(super) fn iterate_turns(
        &self,
        request: &[u8],
        heat: HeatRequest,
        previous: Option<&super::TimeStep>,
        workspace: &mut crate::heat::Workspace,
        progress: &mut dyn FnMut(usize, f64, u32, usize) -> bool,
        observe: &mut dyn FnMut(&FeedbackStep, &[bool]),
    ) -> Result<Output, String> {
        if self.settings.dab && !self.settings.coupled {
            return Err("逐匝反馈需要开启 DAB 频变阻抗耦合".into());
        }
        let mut foil = FoilWindow::prepare(
            request,
            self.settings,
            self.core.as_ref().zip(heat.assembly),
        )?;
        let ambient = heat.ambient_c;
        let mut temperature = previous.map_or_else(
            || vec![ambient; foil.window.blocks.len()],
            |step| step.turn_mean_c.iter().map(|t| t.max(ambient)).collect(),
        );
        foil.mesh_sigma = conductivity(ambient);
        // Separate the preceding iteration (residual) from the immutable
        // preceding time step (heat storage).
        let mut previous_field = Vec::new();
        let mut previous_residual = Vec::new();
        let mut relaxation = 0.8;
        let mut steps = Vec::new();
        for iteration in 1..=MAX_STEPS {
            let max_input = temperature.iter().copied().fold(ambient, f64::max);
            if !progress(iteration, max_input, 0, 0) {
                return Err("求解已取消".into());
            }
            for (sigma, &t) in foil.turn_sigma.iter_mut().zip(&temperature) {
                *sigma = conductivity(t);
            }
            let mut result = self.solve_at(
                &foil,
                request,
                previous,
                Some(workspace),
                &mut |order, mesh| progress(iteration, max_input, order, mesh),
            )?;
            let field = result.heat.as_mut().ok_or(BAD_FIELD)?;
            if iteration == 1 {
                if let Some(prior) = previous {
                    previous_field.clone_from(&prior.temperature_c);
                } else {
                    previous_field.resize(field.temperature_c.len(), ambient);
                }
            }
            if field.turn_mean_c.len() != temperature.len()
                || previous_field.len() != field.temperature_c.len()
                || field
                    .turn_mean_c
                    .iter()
                    .any(|&t| !t.is_finite() || t < ambient - 1e-7)
            {
                return Err(BAD_FIELD.into());
            }
            let residual: Vec<_> = field
                .turn_mean_c
                .iter()
                .zip(&temperature)
                .map(|(mean, trial)| mean - trial)
                .collect();
            let residual_k = residual.iter().map(|v| v.abs()).fold(0., f64::max);
            let field_change_k = field
                .temperature_c
                .iter()
                .zip(&previous_field)
                .map(|(x, y)| (x - y).abs())
                .fold(0., f64::max);
            let dab = result.coupled.as_ref();
            let step = FeedbackStep {
                turn_temperature_c: temperature.clone(),
                turn_mean_c: field.turn_mean_c.clone(),
                turn_loss_w: field.turn_loss_w.clone(),
                residual_k,
                field_change_k,
                peak_c: field.peak_c,
                loss_w: result.loss_w,
                dc_w: result.dc_w,
                rms_a: result.total_rms_a,
                phase_deg: dab.map(|p| p.phase_deg),
                peak_a: dab.map(|p| p.peak_a),
            };
            observe(&step, &field.primary);
            steps.push(step);
            if !progress(iteration, max_input, 0, 0) {
                return Err("求解已取消".into());
            }
            if residual_k <= Feedback::TOLERANCE_K && field_change_k <= Feedback::TOLERANCE_K {
                if field.peak_c > LIMIT_C {
                    return Err(OUT_OF_RANGE.into());
                }
                result.feedback = Some(Feedback {
                    turn_temperature_c: temperature,
                    turn_conductivity_s_m: foil.turn_sigma,
                    tolerance_k: Feedback::TOLERANCE_K,
                    steps,
                });
                return Ok(result);
            }
            // A trial can overshoot. Evaluate the domain boundary before
            // rejecting it. Never use an extrapolated conductivity or count
            // a clipped step as a converged solution.
            relaxation = damping(&previous_residual, &residual, relaxation);
            let mut stalled = false;
            for (trial, &r) in temperature.iter_mut().zip(&residual) {
                stalled |= *trial == LIMIT_C && r > Feedback::TOLERANCE_K;
                *trial = (*trial + relaxation * r).clamp(ambient, LIMIT_C);
            }
            if stalled {
                return Err(OUT_OF_RANGE.into());
            }
            previous_residual = residual;
            previous_field = std::mem::take(&mut field.temperature_c);
        }
        Err(NOT_CONVERGED.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ac::Settings;
    use serde_json::json;

    // Equal currents, different copper areas. The prescribed temperature
    // deliberately differs from ambient to detect a wrong initialization.
    fn sine(rms_a: f64) -> Input {
        Input {
            schema: "wl.ac-foil.v1".into(),
            core: None,
            fringing: None,
            window: json!({
                "schema": "wl.window.v1",
                "width_mm": 2., "height_mm": 2., "path_mm": [300., 0., 0.],
                "mesh_mm": 0.1, "secondary_offsets_mm": [0.],
                "layers": [
                    {"turns": 1, "gap_before_mm": 0.2, "thickness_mm": 0.25, "height_mm": 1.6, "bottom_mm": 0.2},
                    {"turns": -1, "gap_before_mm": 0.2, "thickness_mm": 0.45, "height_mm": 1.6, "bottom_mm": 0.2}
                ],
                "dab": {
                    "vin_v": 800., "vout_v": 800., "frequency_hz": 50000., "target_w": 20000.,
                    "peak_limit_a": 260., "external_uh": 5., "resistance_mohm": 12.
                }
            }),
            settings: Settings {
                dab: false,
                resolution: 2,
                temperature_c: 120.,
                sine_rms_a: rms_a,
                ..Default::default()
            },
            heat: Some(HeatRequest {
                ambient_c: 35.,
                feedback: true,
                ..Default::default()
            }),
        }
    }

    #[test]
    fn first_step_matches_ambient_and_final_conductivities_replay_the_fields() {
        let mut input = sine(50.);
        let ambient = input.heat.unwrap().ambient_c;
        let out = input.solve(|_, _| true).unwrap();
        assert_eq!(out.schema, "wl.ac-foil-results.v3");
        assert!(out.conductivity_s_m.is_none());
        let history = out.feedback.as_ref().unwrap();
        let first = &history.steps[0];
        let last = history.steps.last().unwrap();
        assert_eq!(first.turn_temperature_c, [ambient; 2]);
        assert!(last.dc_w > first.dc_w);
        assert_eq!(last.loss_w, out.loss_w);
        assert_eq!(last.turn_temperature_c, history.turn_temperature_c);
        let field = out.heat.as_ref().unwrap();
        assert_eq!(last.turn_mean_c, field.turn_mean_c);
        assert!((last.turn_temperature_c[0] - last.turn_temperature_c[1]).abs() > 0.1);
        let band = &out.harmonics[0];
        assert_eq!(history.turn_conductivity_s_m.len(), 2);
        for (t, &sigma) in history.turn_conductivity_s_m.iter().enumerate() {
            let expected = 58e6 / (1. + 0.00393 * (last.turn_temperature_c[t] - 20.));
            assert!((sigma / expected - 1.).abs() < 1e-12);
            let skin_mm =
                1e3 / (std::f64::consts::PI.powi(2) * 4e-7 * band.frequency_hz * sigma).sqrt();
            assert!((band.turn_skin_mm[t] / skin_mm - 1.).abs() < 1e-10);
            assert!((band.turn_loss_w[t] - field.turn_loss_w[t]).abs() < 1e-8);
        }
        for cell in &band.cells {
            if let Some(t) = cell.turn {
                let q = cell.j_a_mm2.powi(2) * 1e6 / history.turn_conductivity_s_m[t];
                assert!((cell.loss_w_cm3 - q).abs() < 1e-9);
            }
        }
        let request = serde_json::to_vec(&input.window).unwrap();
        let mut foil = FoilWindow::prepare(&request, input.settings, None).unwrap();
        foil.mesh_sigma = conductivity(ambient);
        foil.turn_sigma.clone_from(&history.turn_conductivity_s_m);
        let replay = input
            .solve_at(&foil, &request, None, None, &mut |_, _| true)
            .unwrap();
        assert_eq!(replay.loss_w, out.loss_w);
        assert_eq!(replay.harmonics[0].turn_loss_w, band.turn_loss_w);
        assert_eq!(replay.heat.unwrap().temperature_c, field.temperature_c);

        input.settings.temperature_c = ambient;
        input.heat.as_mut().unwrap().feedback = false;
        let cold = input.solve(|_, _| true).unwrap();
        let cold_field = cold.heat.unwrap();
        assert_eq!(first.loss_w, cold.loss_w);
        assert_eq!(first.dc_w, cold.dc_w);
        assert_eq!(first.turn_mean_c, cold_field.turn_mean_c);
        assert_eq!(first.turn_loss_w, cold_field.turn_loss_w);
        assert_eq!(band.x_mm, cold.harmonics[0].x_mm);
        assert_eq!(band.y_mm, cold.harmonics[0].y_mm);
    }

    #[test]
    fn convergence_requires_both_turn_and_nodal_residuals() {
        // At low load the nodal field settles first. At a higher current
        // the turn means settle first. Neither alone may stop the solve.
        let (mut turns_first, mut field_first) = (false, false);
        for rms in [5., 25.] {
            let out = sine(rms).solve(|_, _| true).unwrap();
            let history = out.feedback.unwrap();
            let tolerance = history.tolerance_k;
            assert_eq!(tolerance, 1e-3);
            for (index, step) in history.steps.iter().enumerate() {
                let residual = step
                    .turn_mean_c
                    .iter()
                    .zip(&step.turn_temperature_c)
                    .map(|(mean, trial)| (mean - trial).abs())
                    .fold(0., f64::max);
                assert_eq!(step.residual_k, residual);
                let turns_ok = step.residual_k <= tolerance;
                let field_ok = step.field_change_k <= tolerance;
                turns_first |= turns_ok && !field_ok;
                field_first |= field_ok && !turns_ok;
                assert_eq!(turns_ok && field_ok, index + 1 == history.steps.len());
            }
        }
        assert!(turns_first && field_first);
    }

    #[test]
    fn negligible_heating_converges_in_one_step_from_ambient() {
        let input = sine(0.05);
        let ambient = input.heat.unwrap().ambient_c;
        let out = input.solve(|_, _| true).unwrap();
        let history = out.feedback.unwrap();
        assert_eq!(history.steps.len(), 1);
        assert_eq!(history.turn_temperature_c, [ambient; 2]);
        let step = &history.steps[0];
        assert!(step.residual_k > 0. && step.residual_k <= history.tolerance_k);
        let change = out
            .heat
            .unwrap()
            .temperature_c
            .iter()
            .map(|t| (t - ambient).abs())
            .fold(0., f64::max);
        assert_eq!(step.field_change_k, change);
        assert!(change <= history.tolerance_k);
    }

    #[test]
    fn overheating_cannot_converge_by_clipping_temperatures() {
        let mut input = sine(50.);
        input.heat.as_mut().unwrap().ambient_c = 179.;
        let mut max_trial = 0_f64;
        let err = input
            .solve_traced(
                |_, temp, _, _| {
                    max_trial = max_trial.max(temp);
                    true
                },
                |_, _| {},
            )
            .unwrap_err();
        assert_eq!(max_trial, LIMIT_C);
        assert_eq!(err, OUT_OF_RANGE);
    }

    #[test]
    fn a_hotspot_above_the_limit_is_rejected_even_if_all_turn_means_pass() {
        // Pick an ambient such that the limit lies between the hottest
        // turn mean and its peak, with both residuals below tolerance.
        let mut input = sine(0.2);
        input.settings.temperature_c = LIMIT_C;
        input.heat.as_mut().unwrap().feedback = false;
        let trial = input.solve(|_, _| true).unwrap().heat.unwrap();
        let mean = trial.turn_mean_c.iter().copied().fold(0., f64::max);
        let ambient = LIMIT_C - ((mean + trial.peak_c) * 0.5 - trial.ambient_c);
        input.settings.temperature_c = ambient;
        input.heat.as_mut().unwrap().ambient_c = ambient;
        let cold = input.solve(|_, _| true).unwrap().heat.unwrap();
        assert!(cold.turn_mean_c.iter().all(|&t| t < LIMIT_C));
        assert!(cold.peak_c > LIMIT_C && cold.peak_c - ambient < Feedback::TOLERANCE_K);
        input.heat.as_mut().unwrap().feedback = true;
        assert_eq!(input.solve(|_, _| true).unwrap_err(), OUT_OF_RANGE);
    }

    #[test]
    fn cancellation_during_second_fine_mesh_returns_no_partial_solution() {
        let input = sine(50.);
        let mut observations = 0;
        let err = input
            .solve_traced(
                |step, _, order, mesh| (step, order, mesh) != (2, 1, input.settings.resolution),
                |step, primary| {
                    observations += 1;
                    assert_eq!(primary.len(), step.turn_mean_c.len());
                    assert!(step.residual_k > Feedback::TOLERANCE_K);
                },
            )
            .unwrap_err();
        assert_eq!(observations, 1);
        assert_eq!(err, "求解已取消");
    }

    #[test]
    fn dab_requires_impedance_coupling_and_resolves_the_phase_each_step() {
        let mut input = sine(50.);
        input.settings.dab = true;
        assert!(input.solve(|_, _| panic!()).unwrap_err().contains("DAB"));
        input.settings.coupled = true;
        input.settings.max_order = 3;
        let out = input.solve(|_, _| true).unwrap();
        let point = out.coupled.unwrap();
        let steps = out.feedback.unwrap().steps;
        let last = steps.last().unwrap();
        assert_ne!(steps[0].phase_deg, last.phase_deg);
        assert_eq!(last.phase_deg, Some(point.phase_deg));
        assert_eq!(last.peak_a, Some(point.peak_a));
        assert_eq!(last.rms_a, point.rms_a);
        assert!((point.pout_w - 20000.).abs() < 1e-6);
        assert!(point.balance_w.abs() < 1e-7);
    }
}
