use std::f64::consts::{FRAC_PI_2, PI};
use wl_physics::{Block, Dab, Window, MU_0};
use wl_solver::{
    dab::{at_phase, for_power, waveform, Target},
    fem,
};
use wl_types::Error;

fn base() -> Dab {
    Dab {
        vin_v: 800.,
        vout_v: 320.,
        ratio: 2.,
        frequency_hz: 50_000.,
        series_h: 8e-6,
        series_ohm: 0.,
    }
}

fn close(a: f64, b: f64, tol: f64) {
    assert!(
        (a - b).abs() <= tol,
        "{a} vs {b} (absolute tolerance {tol})"
    );
}

#[test]
fn aipe_10kw_published_reference() {
    // AIPE-Workflows examples/dab-10kw, analytical SPS table. See docs/validation.md.
    let c = Dab {
        vout_v: 400.,
        frequency_hz: 100_000.,
        series_h: 35e-6,
        ..base()
    };
    let Target::Solved(p) = for_power(c, 10_000.).unwrap() else {
        panic!()
    };
    close(p.phase_rad.to_degrees(), 22.5, 1e-9);
    close(p.peak_a, 14.2857, 5e-5);
    close(p.rms_a, 13.6775, 5e-5);
    close(at_phase(c, FRAC_PI_2).unwrap().pout_w, 22_857., 0.5);
}

#[test]
fn ideal_power_both_directions_and_waveform_edges() {
    for deg in [-90_f64, -30., 0., 30., 90.] {
        let c = base();
        let d = deg / 180.;
        let p = at_phase(c, d * PI).unwrap();
        close(
            p.pout_w,
            c.vin_v * c.ratio * c.vout_v * d * (1. - d.abs()) / (2. * c.frequency_hz * c.series_h),
            1e-8,
        );
        let trace = waveform(c, &p);
        assert!(trace.windows(2).all(|v| v[0].0 < v[1].0));
        close(trace.last().unwrap().0, 1. / c.frequency_hz, 1e-15);
        close(trace.last().unwrap().1, trace[0].1, 1e-9);
        close(
            trace.iter().map(|p| p.1.abs()).fold(0., f64::max),
            p.peak_a,
            1e-9,
        );
    }
}

#[test]
fn no_bracket_endpoint_and_invalid_cases_are_distinct() {
    let c = base();
    let max = at_phase(c, FRAC_PI_2).unwrap().pout_w;
    assert!(matches!(for_power(c, max).unwrap(), Target::Solved(_)));
    assert!(matches!(
        for_power(c, max + 1.).unwrap(),
        Target::NoBracket { .. }
    ));
    assert!(for_power(c, f64::NAN).is_err());
    assert!(at_phase(c, PI).is_err());
    assert!(at_phase(Dab { series_h: 0., ..c }, 0.).is_err());
    assert!(at_phase(
        Dab {
            series_ohm: -1.,
            ..c
        },
        0.
    )
    .is_err());
}

#[test]
fn series_resistance_zero_limit_and_conservation() {
    let ideal = at_phase(base(), 0.5).unwrap();
    for r in [1e-14, 0.01, 0.02, 0.3, 1.] {
        let c = Dab {
            series_ohm: r,
            ..base()
        };
        let p = at_phase(c, 0.5).unwrap();
        close(p.pin_w - p.pout_w, r * p.rms_a.powi(2), 1e-6);
        close(p.closure_a, 0., 1e-9);
        if r < 1e-12 {
            close(p.rms_a, ideal.rms_a, 1e-9);
        }
    }
}

fn sheets() -> Window {
    // Two 4 mm full-height slabs with 2 mm separation. 20 A-turns at 1 A.
    let b = Block {
        x_m: 0.,
        y_m: 0.,
        width_m: 0.004,
        height_m: 0.01,
        ampere_turns: 20.,
    };
    Window {
        width_m: 0.01,
        height_m: 0.01,
        blocks: vec![
            b,
            Block {
                x_m: 0.006,
                ampere_turns: -20.,
                ..b
            },
        ],
    }
}

#[test]
fn planar_sheet_energy_converges_to_ampere_law() {
    let w = sheets();
    let exact = MU_0 * 20_f64.powi(2) * (0.002 + 0.008 / 3.) / 0.01;
    let mut last = f64::INFINITY;
    for step in [1e-3, 5e-4, 2.5e-4] {
        let field = fem::solve(&w, step).unwrap();
        let error = (field.leakage_h_per_m / exact - 1.).abs();
        assert!(error < last / 3. && field.energy_error < 1e-9);
        last = error;
    }
    assert!(last < 0.001);
}

#[test]
fn invalid_magnetic_inputs_do_not_return_a_field() {
    let mut w = sheets();
    assert!(matches!(fem::solve(&w, 1e-10), Err(Error::MeshTooLarge)));
    w.blocks[1].x_m = 0.002;
    assert!(fem::solve(&w, 1e-3).is_err());
    w.blocks.pop();
    assert!(fem::solve(&w, 1e-3).is_err());
}
