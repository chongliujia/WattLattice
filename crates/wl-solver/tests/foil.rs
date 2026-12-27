//! Full-height foils reduce the 2D high-permeability window to exact 1D diffusion.
//! Currents are RMS. Losses below are per metre of straight conductor.
use num_complex::Complex64;
use std::f64::consts::PI;
use wl_physics::{Block, Window, MU_0};
use wl_solver::ac;

const SIGMA: f64 = 58e6;
const HEIGHT: f64 = 0.002;

fn stack(thickness: f64, currents: &[f64]) -> Window {
    let pitch = thickness + 0.0002;
    let blocks = currents
        .iter()
        .enumerate()
        .map(|(i, &ampere_turns)| Block {
            x_m: i as f64 * pitch,
            y_m: 0.,
            width_m: thickness,
            height_m: HEIGHT,
            ampere_turns,
        })
        .collect();
    Window {
        width_m: (currents.len() - 1) as f64 * pitch + thickness,
        height_m: HEIGHT,
        blocks,
    }
}

// H'' = jωμσ H. A single foil has fields a I/h and b I/h at its faces.
// Since J = H', integrating |J|² gives Re[H* H'] at the right face minus
// the left face. In units of I²/(σ h t), the result is (a²+b²) F − 2ab G,
// with F = Re[z coth(z)], G = Re[z/sinh(z)] and z = (1+j) t/δ.
fn exact(thickness: f64, frequency: f64) -> (f64, f64) {
    let u = thickness * (PI * frequency * MU_0 * SIGMA).sqrt();
    let v = 2. * u;
    let den = v.cosh() - v.cos();
    (
        u * (v.sinh() + v.sin()) / den,
        v * (u.sinh() * u.cos() + u.cosh() * u.sin()) / den,
    )
}

fn ratio(w: &Window, frequency: f64, resolution: usize) -> f64 {
    let field = ac::solve(w, frequency, SIGMA, resolution, || true).unwrap();
    let dc: f64 = w
        .blocks
        .iter()
        .map(|b| b.ampere_turns.powi(2) / (SIGMA * b.width_m * b.height_m))
        .sum();
    assert!((field.dc_w_m / dc - 1.).abs() < 1e-10);
    assert!(field.loss_w_m >= dc * (1. - 1e-9));
    assert!(field.current_error.abs() < 1e-7);
    assert!(field.balance_error.abs() < 1e-7);
    field.loss_w_m / dc
}

#[test]
fn opposite_foils_converge_to_one_sided_diffusion() {
    // H(0) = 0, H(t) = I/h in foil 1, reversed in foil 2.
    for (t, frequency) in [(0.25e-3, 50e3), (0.45e-3, 100e3), (0.65e-3, 200e3)] {
        let w = stack(t, &[1., -1.]);
        let (expected, _) = exact(t, frequency);
        let mut previous = f64::INFINITY;
        for n in [1, 2, 4] {
            let actual = ratio(&w, frequency, n);
            let error = (actual / expected - 1.).abs();
            println!("t={t} m f={frequency} Hz n={n} AC/DC={actual:.8} exact={expected:.8} error={error:.3e}");
            assert!(error < previous);
            previous = error;
        }
        assert!(previous < 0.015);
    }
}

#[test]
fn interleaving_matches_two_sided_proximity_solution() {
    let (t, frequency) = (0.42e-3, 100e3);
    let (f, g) = exact(t, frequency);
    let alternating = ratio(&stack(t, &[1., -1., 1., -1.]), frequency, 4);
    let grouped = ratio(&stack(t, &[1., 1., -1., -1.]), frequency, 4);
    // Face fields in units of I/h are 0,1,0,1,0 vs 0,1,2,1,0.
    let expected = 3. * f - 2. * g;
    println!("alternating={alternating:.8} exact={f:.8} grouped={grouped:.8} exact={expected:.8}");
    assert!((alternating / f - 1.).abs() < 0.015);
    assert!((grouped / expected - 1.).abs() < 0.015);
    assert!(grouped > alternating);
}

#[test]
fn thin_foils_approach_dc_loss_at_low_frequency() {
    // Non-unit currents check RMS normalization and absolute losses.
    let w = stack(0.1e-3, &[17., -17.]);
    assert!((ratio(&w, 500., 2) - 1.).abs() < 1e-6);
}

#[test]
fn cell_current_phasors_and_reactive_power_match_diffusion() {
    let (t, frequency) = (0.45e-3, 100e3);
    let w = stack(t, &[1., -1.]);
    let field = ac::solve(&w, frequency, SIGMA, 4, || true).unwrap();
    let inv_delta = (PI * frequency * MU_0 * SIGMA).sqrt();
    let k = Complex64::new(inv_delta, inv_delta);
    let z = k * t;
    // J = dH/dx, so the exact mean complex density is the difference in
    // tangential fields on each cell's faces divided by its thickness.
    let h = |x: f64| (k * x).sinh() / (HEIGHT * z.sinh());
    let mut error_sq = 0.;
    let mut exact_sq = 0.;
    let nx = field.x_m.len() - 1;
    for (row, y) in field.y_m.windows(2).enumerate() {
        for (col, x) in field.x_m.windows(2).enumerate() {
            let cell = &field.cells[row * nx + col];
            let dx = x[1] - x[0];
            let area = dx * (y[1] - y[0]);
            let mid = 0.5 * (x[0] + x[1]);
            let expected = if mid < t {
                assert_eq!(cell.foil, Some(0));
                (h(x[1]) - h(x[0])) / dx
            } else if mid > w.width_m - t {
                assert_eq!(cell.foil, Some(1));
                (h(w.width_m - x[1]) - h(w.width_m - x[0])) / dx
            } else {
                assert!(cell.foil.is_none());
                assert_eq!(cell.j_sq, 0.);
                Complex64::ZERO
            };
            let actual = Complex64::new(cell.j[0], cell.j[1]);
            error_sq += (actual - expected).norm_sqr() * area;
            exact_sq += expected.norm_sqr() * area;
        }
    }
    // Each one-sided foil contributes Im[z coth(z)] times the DC loss.
    // The lossless gap adds omega * mu * (I/h)^2 * gap * h per metre.
    let gap = w.width_m - 2. * t;
    let reactive =
        2. * (z / z.tanh()).im / (SIGMA * t * HEIGHT) + 2. * PI * frequency * MU_0 * gap / HEIGHT;
    let density_error = (error_sq / exact_sq).sqrt();
    let reactive_error = (field.reactive_var_m / reactive - 1.).abs();
    println!("relative errors: current density={density_error:.3e} reactive={reactive_error:.3e}");
    assert!(density_error < 0.015);
    assert!(reactive_error < 0.015);
}
