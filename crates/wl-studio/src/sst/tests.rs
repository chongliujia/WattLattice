use super::*;

fn run(input: &Input) -> Output {
    let mut last = 0;
    let output = input
        .solve(|now, total| {
            assert!((last..=total).contains(&now));
            last = now;
            true
        })
        .unwrap();
    assert_eq!(last + 1, output.samples.len());
    assert!(output.summary.energy_error_j.abs() < 1e-6);
    output
}

#[test]
fn nominal_step_droops_then_recovers_at_three_line_and_link_settings() {
    for (grid_rms_v, link_ref_v) in [(1100., 2000.), (1000., 2200.), (1000., 2250.)] {
        let p = Input {
            grid_rms_v,
            link_ref_v,
            ..Default::default()
        };
        let out = run(&p);
        assert_eq!(out.samples.len(), 16001);
        let s = out.summary;
        assert_eq!(s.afe_limited_cycles, 0);
        assert_eq!(s.dab_limited_cycles, 0);
        assert!((0.99..=1.).contains(&s.power_factor));
        assert!((s.grid_rms_a - 50e3 / grid_rms_v).abs() < 1.);
        assert!((s.link_mean_v - link_ref_v).abs() < 15.);
        assert!((s.load_kw - 50.).abs() < 0.1);
        assert!((50.1..50.6).contains(&s.grid_kw));
        assert!((s.output_mean_v - 1500.).abs() < 1.);
        assert!((0.1..0.5).contains(&s.losses_kw));
        // Single-phase input at unity PF. The oscillatory input power has
        // amplitude P, so the link energy swing is about P/(2 pi f).
        let swing = p.link_uf * 0.5e-6 * (s.link_max_v.powi(2) - s.link_min_v.powi(2));
        let expected = 50e3 / (TAU * p.grid_hz);
        assert!((swing / expected - 1.).abs() < 0.05);
        let valley = out
            .samples
            .iter()
            .map(|x| x.output_v)
            .fold(f64::INFINITY, f64::min);
        assert!((1420.0..1480.).contains(&valley));
        // The first newly loaded cycle still carries the old phase command.
        assert!((out.samples[6000].load_kw - 25.).abs() < 0.1);
        assert!(out.samples[6001].load_kw > 49.);
        assert!(out.samples[6001].dab_kw < 26.);
        assert!(out.samples[6001].output_v < out.samples[6000].output_v);
    }
}

#[test]
fn reverse_load_step_raises_output_and_reduces_input_current() {
    let p = Input {
        load_kw: 50.,
        step_kw: 25.,
        ..Default::default()
    };
    let out = run(&p);
    assert!(out.samples.iter().any(|s| s.output_v > 1540.));
    assert!((out.summary.load_kw - 25.).abs() < 0.05);
    assert!((out.summary.grid_rms_a - 25e3 / p.grid_rms_v).abs() < 1.);
}

#[test]
fn underpowered_stage_hits_phase_limit_and_load_really_falls() {
    let p = Input {
        series_uh: 200.,
        ..Default::default()
    };
    let out = run(&p);
    assert!(out.summary.dab_limited_cycles > 0);
    assert!(out.summary.output_mean_v < 1000.);
    assert!(out.summary.load_kw < 20.);
    assert!(out
        .samples
        .iter()
        .any(|s| s.dab_limited && s.phase_deg == 90.));
    let estimated = p.step_kw * (out.summary.output_mean_v / p.output_ref_v).powi(2);
    assert!((estimated - out.summary.load_kw).abs() < 0.01);
}

#[test]
fn asynchronous_clocks_and_partial_load_cycle_balance_port_energy() {
    let p = Input {
        grid_hz: 60.,
        afe_khz: 5.1,
        dab_khz: 74.6,
        step_ms: 60.0122,
        duration_ms: 155.47,
        ..Default::default()
    };
    let out = run(&p);
    let last = out.samples.last().unwrap();
    assert!((last.time_ms - p.duration_ms).abs() < 1e-9);
    assert!(last.time_ms - out.samples[out.samples.len() - 2].time_ms < 1. / p.dab_khz);
    for pair in out.samples.windows(2) {
        let [a, b] = [pair[0], pair[1]];
        let dt = b.time_ms - a.time_ms;
        assert!(dt > 0.);
        let delta = 0.5e-6 * p.output_uf * (b.output_v.powi(2) - a.output_v.powi(2));
        assert!((delta - (b.dab_kw - b.load_kw) * dt).abs() < 1e-8);
        let grid_side = 0.5e-6 * p.link_uf * (b.link_v.powi(2) - a.link_v.powi(2))
            + 0.5e-3 * p.grid_l_mh * (b.grid_a.powi(2) - a.grid_a.powi(2));
        assert!((grid_side + delta - (b.grid_kw - b.load_kw - b.loss_kw) * dt).abs() < 1e-8);
        if a.time_ms < p.step_ms && b.time_ms > p.step_ms {
            let post = (b.time_ms - p.step_ms) / dt;
            let expected = post * p.step_kw + (1. - post) * p.load_kw;
            assert!((b.load_kw - expected).abs() < 0.1);
        }
    }
}

#[test]
fn ideal_sps_power_uses_actual_starting_buses() {
    let p = Input {
        series_mohm: 0.,
        grid_r_ohm: 0.,
        ..Default::default()
    };
    let out = run(&p);
    assert_eq!(out.summary.losses_kw, 0.);
    for pair in out.samples.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let d = b.phase_deg / 180.;
        let expected_kw =
            a.link_v * a.output_v * p.ratio * d * (1. - d) / (2. * p.dab_khz * p.series_uh);
        assert!((expected_kw - b.dab_kw).abs() < 1e-7);
        assert!((b.dab_input_kw - b.dab_kw).abs() < 1e-7);
    }
}

#[test]
fn both_pwm_pulses_have_correct_area_for_each_polarity() {
    let p = Input::default();
    let mut afe = Afe::default();
    let period = 1e-3 / p.afe_khz;
    for k in 0..200 {
        let t = k as f64 * period;
        afe.update(
            &p,
            State {
                current: 25e3 * p.grid(t) / p.grid_rms_v.powi(2),
                link: p.link_ref_v,
                output: p.output_ref_v,
            },
            25e3,
        );
        assert!(!afe.limited);
        let mut now = t;
        let mut area = 0.;
        let mut pulses = 0;
        while now + EPS < t + period {
            let (sign, edge) = afe.interval(now);
            area += sign * (edge - now);
            pulses += usize::from(sign != 0.);
            now = edge;
        }
        assert_eq!(pulses, 2);
        assert!((area / period - afe.duty).abs() < 1e-11);
    }
}

#[test]
fn invalid_bounds_and_cancellation_return_errors() {
    for p in [
        Input {
            grid_hz: f64::NAN,
            ..Default::default()
        },
        Input {
            step_ms: 201.,
            ..Default::default()
        },
        Input {
            duration_ms: 10.,
            step_ms: 0.,
            ..Default::default()
        },
        Input {
            duration_ms: 501.,
            ..Default::default()
        },
        Input {
            link_ref_v: 1500.,
            ..Default::default()
        },
        Input {
            series_uh: 0.,
            ..Default::default()
        },
        Input {
            schema: "wl.sst.v0".into(),
            ..Default::default()
        },
    ] {
        assert!(p.validate().is_err());
    }
    assert!(Input::default()
        .solve(|k, _| k == 0)
        .unwrap_err()
        .contains("cancel"));
}
