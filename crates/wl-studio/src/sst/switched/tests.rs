use super::*;

fn cell() -> Input {
    Input {
        duration_ms: 40.,
        step_ms: 18.,
        switching: Some(Switching::default()),
        ..Default::default()
    }
}

#[test]
fn switched_cell_integrates_every_storage_element_and_dab_ports() {
    let p = cell();
    let out = p.solve(|_, _| true).unwrap();
    let sw = out.switching.as_ref().unwrap();
    assert_eq!(out.samples.len(), sw.primary_a.len());
    assert!(out.summary.energy_error_j.abs() < 1e-6);
    let mut path_loss = 0.;
    for (j, w) in out.samples.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        let dt = b.time_ms - a.time_ms;
        let di = 0.5e-6 * p.series_uh * (sw.primary_a[j + 1].powi(2) - sw.primary_a[j].powi(2));
        let dg = 0.5e-3 * p.grid_l_mh * (b.grid_a.powi(2) - a.grid_a.powi(2));
        let dv = 0.5e-6 * p.link_uf * (b.link_v.powi(2) - a.link_v.powi(2));
        let dw = 0.5e-6 * p.output_uf * (b.output_v.powi(2) - a.output_v.powi(2));
        let all = (b.grid_kw - b.loss_kw - b.load_kw) * dt;
        assert!((all - di - dg - dv - dw).abs() < 1e-8);
        assert!((dw - (b.dab_kw - b.load_kw) * dt).abs() < 1e-8);
        path_loss +=
            (b.dab_input_kw - b.dab_kw) * dt - di - p.series_mohm * 1e-6 * b.dab_rms_a.powi(2) * dt;
    }
    let devices = sw.devices[4..]
        .iter()
        .map(|d| d.conduction_j + d.diode_j)
        .sum::<f64>();
    assert!((path_loss - devices).abs() < 1e-6);
    assert!(out.samples[1800].output_v > out.samples[1801].output_v);
    assert!((out.samples.last().unwrap().output_v - 1500.).abs() < 20.);
}

#[test]
fn switched_edge_replay_tracks_both_limits_and_gate_interlocks() {
    let p = cell();
    let out = p.solve(|_, _| true).unwrap();
    let report = out.switching.as_ref().unwrap();
    for i in [1, 213, 985, 1800, 1801, 3815, 4000] {
        let trace = out.edges(&p, i).unwrap();
        let first = trace[0];
        let last = trace.last().unwrap();
        assert_eq!(first.primary_a, report.primary_a[i - 1]);
        assert_eq!(last.primary_a, report.primary_a[i]);
        assert_eq!(last.link_v, out.samples[i].link_v);
        assert_eq!(last.output_v, out.samples[i].output_v);
        assert!((last.time_us - 10.).abs() < 1e-8 && first.time_us == 0.);
        for row in &trace {
            for leg in 0..6 {
                let gates = (row.gates >> (2 * leg)) & 3;
                let diodes = (row.diodes >> (2 * leg)) & 3;
                assert!(gates < 3 && diodes < 3 && gates * diodes == 0);
            }
        }
        assert_eq!(first.gates & 0xf0, 0);
        let on = trace.iter().find(|e| e.gates & 0xf0 != 0).unwrap();
        assert_eq!(on.gates & 0xf0, 0x90);
        assert!((on.time_us - 0.1).abs() < 1e-8);
        let mut rms = 0.;
        for pair in trace.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let dt = b.time_us - a.time_us;
            assert!(dt >= 0.);
            if dt == 0. {
                assert_eq!(a.primary_a, b.primary_a);
                assert_eq!(a.grid_a, b.grid_a);
                continue;
            }
            let mean = 0.5 * (a.primary_a + b.primary_a);
            rms += dt * mean.powi(2);
            let v = 0.5 * (a.primary_v + b.primary_v - p.ratio * (a.secondary_v + b.secondary_v));
            let flux = dt * (v - mean * 1e-3 * p.series_mohm);
            assert!((flux - p.series_uh * (b.primary_a - a.primary_a)).abs() < 1e-5);
        }
        assert!(((rms / 10.).sqrt() - out.samples[i].dab_rms_a).abs() < 1e-7);
    }
    let waves = out.switching_cycle(&p, 1801).unwrap();
    assert_eq!(waves[0][1], report.primary_a[1800]);
    assert_eq!(waves.last().unwrap()[1], report.primary_a[1802]);
    assert_ne!(waves[0][1], waves.last().unwrap()[1]);
    let mut other = p.clone();
    other.series_uh *= 1.2;
    assert!(out.edges(&other, 1000).is_err());
    let encoded = serde_json::to_vec(&out).unwrap();
    let restored: Output = serde_json::from_slice(&encoded).unwrap();
    let wave = restored.edges(&p, 1801).unwrap();
    assert_eq!(wave[0].primary_a, report.primary_a[1800]);
}

#[test]
fn switched_devices_report_loss_and_forward_current_transitions_individually() {
    let p = cell();
    let actual = p.solve(|_, _| true).unwrap();
    let report = actual.switching.as_ref().unwrap();
    let screen = Switching {
        e_on_mj: 1.,
        e_off_mj: 2.,
        ..Default::default()
    };
    for (k, device) in report.devices.iter().enumerate() {
        assert_eq!(device.turn_ons, if k < 4 { 400 } else { 4000 });
        assert_eq!(device.turn_offs, device.turn_ons);
        assert!(device.conduction_j > 0. && device.diode_j > 0.);
        assert!(device.blocking_v > 1400.);
        assert!(device.rms_a > 0. && device.peak_a > device.rms_a);
        assert!(screen.switching_j(device) > 0.);
        assert_eq!(p.switching.as_ref().unwrap().switching_j(device), 0.);
    }
    let mut q = p.clone();
    let s = q.switching.as_mut().unwrap();
    s.dead_ns = 0.;
    s.ron_mohm[0] = 0.;
    let other = q.solve(|_, _| true).unwrap();
    let devices = other.switching.unwrap().devices;
    assert!(devices.iter().all(|d| d.diode_j == 0.));
    assert_eq!(devices[0].conduction_j, 0.);
    assert!(devices[1].conduction_j > 0.);
    assert!((actual.summary.losses_kw - other.summary.losses_kw).abs() > 1e-3);
}

#[test]
fn switched_ideal_tracks_sps_and_converges_with_smaller_steps() {
    let mut p = cell();
    p.switching = Some(Switching {
        dead_ns: 0.,
        ron_mohm: [0.; 12],
        ..Default::default()
    });
    let fast = Input {
        switching: None,
        ..p.clone()
    }
    .solve(|_, _| true)
    .unwrap();
    let sw = p.switching.as_ref().unwrap();
    let mut run = Run::new(&p, sw);
    let default = run.solve(&mut |_, _| true).unwrap();
    assert!((fast.summary.grid_kw - default.summary.grid_kw).abs() < 0.1);
    assert!((fast.summary.dab_peak_a - default.summary.dab_peak_a).abs() < 2.);
    run.max_step *= 0.5;
    let fine = run.solve(&mut |_, _| true).unwrap();
    assert!((default.summary.dab_peak_a - fine.summary.dab_peak_a).abs() < 0.05);
    assert!((default.summary.losses_kw - fine.summary.losses_kw).abs() < 0.002);
    assert!((default.summary.link_min_v - fine.summary.link_min_v).abs() < 0.05);
}

#[test]
fn switched_asynchronous_and_short_last_cycle_keep_continuity() {
    let p = Input {
        duration_ms: 41.561,
        step_ms: 20.0012,
        afe_khz: 6.4,
        dab_khz: 77.4,
        grid_hz: 60.,
        ..cell()
    };
    let out = p.solve(|_, _| true).unwrap();
    assert!(out.summary.energy_error_j.abs() < 1e-6);
    let last = out.samples.len() - 1;
    let final_wave = out.edges(&p, last).unwrap();
    let duration = (out.samples[last].time_ms - out.samples[last - 1].time_ms) * 1000.;
    assert!((duration - final_wave.last().unwrap().time_us).abs() < 1e-8);
    assert!(duration < 1000. / p.dab_khz);
}

#[test]
fn switched_checks_invalid_bounds_and_can_cancel() {
    let p = cell();
    assert!(p.solve(|k, _| k < 10).unwrap_err().contains("cancelled"));
    for settings in [
        Switching {
            ron_mohm: [-1.; 12],
            ..Default::default()
        },
        Switching {
            dead_ns: 2001.,
            ..Default::default()
        },
        Switching {
            diode_v: f64::NAN,
            ..Default::default()
        },
        Switching {
            e_on_mj: 1001.,
            ..Default::default()
        },
    ] {
        assert!(Input {
            switching: Some(settings),
            ..p.clone()
        }
        .validate()
        .is_err());
    }
}
#[test]
fn nonideal_switched_step_refinement() {
    let p = cell();
    let sw = p.switching.as_ref().unwrap();
    let mut run = Run::new(&p, sw);
    let base = run.solve(&mut |_, _| true).unwrap();
    run.max_step *= 0.5;
    let fine = run.solve(&mut |_, _| true).unwrap();
    assert!((base.summary.dab_peak_a - fine.summary.dab_peak_a).abs() < 0.1);
    assert!((base.summary.losses_kw - fine.summary.losses_kw).abs() < 0.002);
    assert!((base.summary.link_min_v - fine.summary.link_min_v).abs() < 0.1);
}
