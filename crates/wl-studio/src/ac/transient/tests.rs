use super::*;
use crate::ac::{Feedback, Settings};
use crate::heat;
use serde_json::json;
use std::cell::Cell;

fn schedule(steps: usize) -> TransientSettings {
    TransientSettings {
        dt_s: 0.25,
        steps,
        initial_steps: 0,
        ..Default::default()
    }
}

// Equal ampere-turns in unequal foils. The independent copper setpoint
// deliberately differs from the initial temperature of the window.
fn sample(time: TransientSettings) -> Input {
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
            max_order: 3,
            temperature_c: 120.,
            sine_rms_a: 25.,
            ..Default::default()
        },
        heat: Some(HeatRequest {
            ambient_c: 35.,
            feedback: true,
            transient: Some(time),
            ..Default::default()
        }),
    }
}

#[test]
fn frame_has_a_separate_energy_balance_and_requires_a_valid_dab_core() {
    let mut input = sample(schedule(2));
    let mut heat = input.heat.unwrap();
    heat.assembly = Some(Default::default());
    input.heat = Some(heat);
    assert!(input.solve(|_, _| true).is_err());
    input.core = Some(crate::ac::CoreSpec {
        material: "N87".into(),
        area_mm2: 80000.,
        mass_kg: 0.01,
        geometry: None,
    });
    assert!(input.solve(|_, _| true).is_err());
    input.settings.dab = true;
    input.settings.coupled = true;
    let out = input.solve(|_, _| true).unwrap();
    assert_eq!(out.schema, "wl.ac-foil-results.v5");
    let field = out.heat.as_ref().unwrap();
    let a = field.assembly.as_ref().unwrap();
    close(a.peak_mt, 50.);
    close(a.capacity_j_m3k.unwrap()[4], 4850. * 700.);
    assert!(a.core_w > 0.);
    let mut stored = 0.;
    for step in &out.transient.as_ref().unwrap().steps {
        let core = step.core.unwrap();
        close(step.source_w(), step.loss_w + a.core_w);
        close(step.source_w(), step.storage_w + step.outward_w);
        close(
            step.window_to_core_w().unwrap() + a.core_w,
            step.outward_w + core.storage_w.unwrap(),
        );
        stored += 0.25 * core.storage_w.unwrap();
        close(stored, core.stored_j.unwrap());
        close(stored, (core.mean_c - heat.ambient_c) * 700. * 0.01);
    }
    input.core.as_mut().unwrap().area_mm2 = 1.;
    assert!(input.solve(|_, _| true).is_err());
    input.heat.as_mut().unwrap().assembly = None;
    assert!(input.solve(|_, _| true).is_err());
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-7 * expected.abs().max(1.),
        "{actual} vs {expected}"
    );
}

// Regenerate just the final heat field from the accepted electrical solution
// and the previous time level. Nonlinear trials must not advance the clock.
fn replay(input: &Input, out: &Output) {
    let request = input.heat.unwrap();
    let trace = out.transient.as_ref().unwrap();
    let (last, previous) = trace.steps.split_last().unwrap();
    let step = heat::Advance {
        previous_c: previous.last().map_or(&[], |s| s.temperature_c.as_slice()),
        dt_s: trace.settings.dt_s,
        copper_j_m3k: trace.settings.copper_j_m3k,
        insulation_j_m3k: trace.settings.insulation_j_m3k,
    };
    let field =
        heat::advance(out, request.settings, request.ambient_c, step, &mut || true).unwrap();
    assert_eq!(field.temperature_c, last.temperature_c);
    assert_eq!(field.source_w_cm3, last.source_w_cm3);
    assert_eq!(field.turn_mean_c, last.turn_mean_c);
    assert_eq!(field.turn_loss_w, last.turn_loss_w);
    assert_eq!(field.stored_j, Some(last.stored_j));
    assert_eq!(out.heat.as_ref().unwrap().temperature_c, last.temperature_c);
}

#[test]
fn cold_start_relaxation_advances_the_physical_clock_only_once() {
    let input = sample(schedule(1));
    let ambient = input.heat.unwrap().ambient_c;
    let mut frames = Vec::new();
    let out = input
        .solve_streamed(
            |_, _, _, _| true,
            |_, _| panic!("steady trial published for a time-dependent study"),
            |s| frames.push(s.time_s),
        )
        .unwrap();
    assert_eq!(out.schema, "wl.ac-foil-results.v4");
    assert_eq!(frames, [0.25]);
    let step = &out.transient.as_ref().unwrap().steps[0];
    let trials = &out.feedback.as_ref().unwrap().steps;
    assert_eq!(step.iterations, trials.len());
    assert!(trials.len() > 1);
    assert_eq!(trials[0].turn_temperature_c, [ambient; 2]);
    for (i, &mean) in trials[0].turn_mean_c.iter().enumerate() {
        close(
            trials[1].turn_temperature_c[i],
            ambient + 0.8 * (mean - ambient),
        );
    }
    assert!(step.peak_c > step.copper_mean_c && step.copper_mean_c > ambient);
    assert!(step.storage_w > 0. && step.outward_w > 0.);
    close(step.stored_j, step.storage_w * step.time_s);
    assert_eq!(
        step.turn_temperature_c,
        trials.last().unwrap().turn_temperature_c
    );
    replay(&input, &out);
}

#[test]
fn same_capacity_to_time_ratio_gives_same_temperature_and_scaled_energy() {
    let time = schedule(3);
    let doubled = TransientSettings {
        dt_s: 2. * time.dt_s,
        copper_j_m3k: 2. * time.copper_j_m3k,
        insulation_j_m3k: 2. * time.insulation_j_m3k,
        ..time
    };
    let run = |s| {
        sample(s)
            .solve(|_, _| true)
            .unwrap()
            .transient
            .unwrap()
            .steps
    };
    let a = run(time);
    let b = run(doubled);
    assert_eq!(a.len(), time.steps);
    assert_eq!(b.len(), time.steps);
    for (first, second) in a.iter().zip(&b) {
        assert_eq!(first.temperature_c, second.temperature_c);
        assert_eq!(first.turn_loss_w, second.turn_loss_w);
        close(second.time_s, first.time_s * 2.);
        close(second.storage_w, first.storage_w);
        close(second.stored_j, first.stored_j * 2.);
    }
}

#[test]
fn sine_load_drop_releases_energy_to_all_four_edges() {
    let time = TransientSettings {
        dt_s: 1.,
        initial_steps: 3,
        initial_load_pct: 180.,
        ..schedule(6)
    };
    let input = sample(time);
    let out = input.solve(|_, _| true).unwrap();
    replay(&input, &out);
    let steps = &out.transient.as_ref().unwrap().steps;
    assert_eq!(steps.len(), time.steps);
    let mut energy = 0.;
    for (index, step) in steps.iter().enumerate() {
        assert_eq!(step.time_s, (index + 1) as f64 * time.dt_s);
        assert_eq!(step.rms_a, if index < 3 { 45. } else { 25. });
        assert!(step.pout_w.is_none() && step.phase_deg.is_none() && step.peak_a.is_none());
        assert!(step.edge_w.iter().all(|&p| p > 0.));
        close(step.outward_w, step.edge_w.iter().sum());
        close(step.loss_w, step.turn_loss_w.iter().sum());
        close(step.loss_w, step.outward_w + step.storage_w);
        close(step.balance_w, 0.);
        energy += time.dt_s * (step.loss_w - step.outward_w);
        close(step.stored_j, energy);
        assert!(
            step.residual_k <= Feedback::TOLERANCE_K
                && step.field_change_k <= Feedback::TOLERANCE_K
        );
    }
    assert!(steps[3].storage_w < 0.);
    assert!(steps[3].peak_c < steps[2].peak_c);
    assert!(steps[3].stored_j < steps[2].stored_j);
    let trial = &out.feedback.as_ref().unwrap().steps[0];
    assert_eq!(trial.turn_temperature_c, steps[4].turn_mean_c);
}

#[test]
fn dab_levels_reference_the_original_target_in_every_interval() {
    for pct in [50., 150.] {
        let mut input = sample(TransientSettings {
            initial_steps: 2,
            initial_load_pct: pct,
            ..schedule(4)
        });
        input.settings.dab = true;
        input.settings.coupled = true;
        let out = input.solve(|_, _| true).unwrap();
        replay(&input, &out);
        let trace = out.transient.unwrap();
        assert_eq!(trace.steps.len(), 4);
        for (i, step) in trace.steps.iter().enumerate() {
            let percent = if i < 2 { pct } else { 100. };
            assert_eq!(step.load_pct, percent);
            close(step.pout_w.unwrap(), 20000. * percent / 100.);
            close(step.external_w.unwrap(), 0.012 * step.rms_a.powi(2));
            close(
                step.pin_w.unwrap(),
                step.pout_w.unwrap() + step.external_w.unwrap() + step.loss_w,
            );
        }
        assert_ne!(trace.steps[1].phase_deg, trace.steps[2].phase_deg);
        close(out.coupled.unwrap().target_w, 20000.);
        assert_eq!(input.window["dab"]["target_w"], 20000.);
    }
}

#[test]
fn constant_load_reaches_the_turn_feedback_steady_state() {
    let mut input = sample(TransientSettings {
        dt_s: 10.,
        ..schedule(8)
    });
    let out = input.solve(|_, _| true).unwrap();
    input.heat.as_mut().unwrap().transient = None;
    let steady = input.solve(|_, _| true).unwrap();
    let expected = steady.heat.unwrap();
    let trace = out.transient.unwrap();
    let last = trace.steps.last().unwrap();
    assert!(trace.steps[0].peak_c < last.peak_c);
    assert!(last.storage_w.abs() < 1e-3);
    assert!((last.loss_w - steady.loss_w).abs() < 1e-3);
    assert_eq!(last.temperature_c.len(), expected.temperature_c.len());
    for (t, u) in last.temperature_c.iter().zip(&expected.temperature_c) {
        assert!((t - u).abs() < 0.002);
    }
}

#[test]
fn cancellation_after_an_accepted_step_returns_no_partial_solution() {
    let input = sample(schedule(3));
    let frames = Cell::new(0);
    let err = input
        .solve_streamed(
            |_, _, order, resolution| {
                !(frames.get() == 1 && order == 1 && resolution == input.settings.resolution)
            },
            |_, _| unreachable!(),
            |_| frames.set(frames.get() + 1),
        )
        .unwrap_err();
    assert_eq!(frames.get(), 1);
    assert_eq!(err, "求解已取消");
}

#[test]
fn overtemperature_does_not_publish_the_failed_interval() {
    let mut input = sample(TransientSettings {
        dt_s: 1.,
        initial_steps: 1,
        initial_load_pct: 1.,
        ..schedule(2)
    });
    input.heat.as_mut().unwrap().ambient_c = 179.;
    input.settings.sine_rms_a = 50.;
    let mut frames = vec![];
    let err = input
        .solve_streamed(
            |_, _, _, _| true,
            |_, _| unreachable!(),
            |s| frames.push(s.time_s),
        )
        .unwrap_err();
    assert_eq!(frames, [1.]);
    assert!(err.contains("180"));
}

#[test]
fn invalid_schedule_or_feedback_mode_is_rejected_before_solving() {
    let good = schedule(2);
    for bad in [
        TransientSettings { dt_s: 0., ..good },
        TransientSettings {
            dt_s: f64::NAN,
            ..good
        },
        TransientSettings { steps: 0, ..good },
        TransientSettings { steps: 121, ..good },
        TransientSettings {
            initial_steps: 2,
            ..good
        },
        TransientSettings {
            initial_load_pct: 0.,
            ..good
        },
        TransientSettings {
            initial_load_pct: 201.,
            ..good
        },
        TransientSettings {
            copper_j_m3k: -1.,
            ..good
        },
        TransientSettings {
            insulation_j_m3k: f64::INFINITY,
            ..good
        },
    ] {
        assert!(sample(bad).solve(|_, _| unreachable!()).is_err());
    }
    let mut input = sample(good);
    let mut bad_json = serde_json::to_value(&input).unwrap();
    bad_json["heat"]["transient"]["unknown_key"] = json!(true);
    assert!(serde_json::from_value::<Input>(bad_json).is_err());
    input.heat.as_mut().unwrap().feedback = false;
    assert!(input.solve(|_, _| unreachable!()).is_err());
    input.heat.as_mut().unwrap().feedback = true;
    input.settings.dab = true;
    assert!(input
        .solve(|_, _| unreachable!())
        .unwrap_err()
        .contains("DAB"));
}
