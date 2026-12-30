use super::*;
use serde_json::json;
use wl_physics::Dab;
use wl_solver::dab;

fn ramp() -> Cycle {
    Cycle {
        time_ms: 1.,
        frequency_hz: 100_000.,
        ratio: 1.,
        points: vec![
            [0., -1.],
            [0.125, -0.5],
            [0.125, -0.5],
            [0.8, 2.2],
            [1., 3.],
        ],
    }
}

fn geometry() -> serde_json::Value {
    json!({"schema":"wl.window.v1","width_mm":6,"height_mm":12,"path_mm":[100,0,0],"mesh_mm":0.5,
        "secondary_offsets_mm":[0],
        "layers":[{"turns":1,"gap_before_mm":1,"thickness_mm":0.4,"height_mm":10,"bottom_mm":1},
                  {"turns":-1,"gap_before_mm":2,"thickness_mm":0.4,"height_mm":10,"bottom_mm":1}],
        "dab":{"vin_v":2000,"vout_v":1500,"frequency_hz":30000,"target_w":50000,"peak_limit_a":50,
               "external_uh":0,"resistance_mohm":0}})
}

#[test]
fn local_spectrum_keeps_mean_and_even_harmonics_under_uneven_sampling() {
    let cycle = ramp();
    let (dc, rms) = cycle.moments();
    assert!((dc - 1.).abs() < 1e-12 && (rms.powi(2) - 7. / 3.).abs() < 1e-12);
    for n in 1..=7 {
        let [re, im] = cycle.phasor(n);
        assert!(re.abs() < 1e-12);
        assert!((im - 4. * SQRT_2 / (TAU * f64::from(n))).abs() < 1e-12);
    }
    let mut direct = cycle;
    direct.points.fill([0., -3.]);
    direct.points.last_mut().unwrap()[0] = 1.;
    let r = direct
        .solve(&geometry(), Settings::default(), |_, _| true)
        .unwrap();
    assert!(r.harmonics.is_empty());
    assert_eq!(r.dc_a, -3.);
    assert!((r.loss_w - 2. * 9. * 0.1 / (3.6e-6 * 58e6)).abs() < 1e-12);
}

#[test]
fn foil_fem_uses_cycle_frequency_preserves_loss_and_rejects_incompatible_inputs() {
    let cycle = ramp();
    let settings = Settings {
        resolution: 2,
        max_order: 3,
        ..Settings::default()
    };
    let r = cycle.solve(&geometry(), settings, |_, _| true).unwrap();
    assert_eq!(r.harmonics.len(), 3);
    assert_eq!(r.harmonics[1].frequency_hz, 200_000.);
    assert_eq!(r.closure_a, 4.);
    assert!((r.dc_w - 0.2 / (3.6e-6 * 58e6)).abs() < 1e-12);
    let sum: f64 = r.harmonics.iter().map(|h| h.loss_w).sum();
    assert!((r.loss_w - r.dc_w - sum).abs() < 1e-12);
    assert!((r.turn_loss_w.iter().sum::<f64>() - r.loss_w).abs() < 1e-12);
    assert!(r.included_i2_fraction > 0.8 && r.included_i2_fraction < 1.);
    assert!(r
        .harmonics
        .iter()
        .all(|h| h.current_error < 1e-7 && h.balance_error < 1e-7));
    assert!(cycle
        .solve(&geometry(), settings, |order, _| order != 2)
        .is_err());
    assert!(Cycle {
        ratio: 1.5,
        ..cycle
    }
    .solve(&geometry(), settings, |_, _| true)
    .is_err());
}

#[test]
fn legacy_selected_period_matches_analytical_sps_harmonics() {
    let p = Input::default();
    let out = p.solve(|_, _| true).unwrap();
    let i = 6234;
    let cycle = Cycle::at(&p, &out, i).unwrap();
    let prev = out.samples[i - 1];
    let model = Dab {
        vin_v: prev.link_v,
        vout_v: prev.output_v,
        ratio: p.ratio,
        series_h: p.series_uh * 1e-6,
        series_ohm: p.series_mohm * 1e-3,
        frequency_hz: p.dab_khz * 1000.,
    };
    for order in 1..=7 {
        let [re, im] = cycle.phasor(order);
        let expected =
            dab::harmonic_rms_a(model, out.samples[i].phase_deg.to_radians(), order).unwrap();
        assert!((re.hypot(im) - expected).abs() < 1e-5);
    }
    assert!(Cycle::at(&p, &out, out.samples.len()).is_err());
}

#[test]
fn switched_uses_selected_last_cycle_including_endpoint_memory() {
    let p = Input {
        switching: Some(Default::default()),
        duration_ms: 20.,
        step_ms: 10.,
        ..Input::default()
    };
    let out = p.solve(|_, _| true).unwrap();
    let trace = &out.switching.as_ref().unwrap().primary_a;
    let last = out.samples.len() - 1;
    for k in [1, 1003, last] {
        let cycle = Cycle::at(&p, &out, k).unwrap();
        assert!((cycle.points[0][1] - trace[k - 1]).abs() < 1e-8);
        assert!((cycle.points.last().unwrap()[1] - trace[k]).abs() < 1e-8);
        // The circuit uses midpoint quadrature for energy. Fourier analysis
        // integrates linear interpolation, giving Δi²/12 more per interval.
        let correction: f64 = cycle
            .points
            .windows(2)
            .map(|w| (w[1][0] - w[0][0]) * (w[1][1] - w[0][1]).powi(2) / 12.)
            .sum();
        assert!(
            (cycle.moments().1.powi(2) - out.samples[k].dab_rms_a.powi(2) - correction).abs()
                < 1e-6
        );
    }
    let p = Input {
        duration_ms: 20.003,
        ..p
    };
    let out = p.solve(|_, _| true).unwrap();
    assert!(Cycle::at(&p, &out, out.samples.len() - 1).is_err());
}
