//! Frequency-domain, 2D magnetoquasistatic FEM for series foil conductors.
//! Bilinear rectangular elements, ideal high-permeability window boundary.
//! RMS phasors with exp(+jωt). All blocks are individual insulated turns.
//! Their signed ampere_turns specify total RMS A, not uniform source densities.
mod band;

use band::Band;
use num_complex::Complex64 as C;
use std::f64::consts::TAU;
use wl_physics::{Window, MU_0};
use wl_types::{positive, Error, Result};

const MAX_TURNS: usize = 128;

#[derive(Debug)]
pub struct Cell {
    pub foil: Option<usize>,
    /// Spatial mean of complex axial RMS current density, A/m².
    pub j: [f64; 2],
    /// Spatial mean of |J|². Integrated exactly for Q1, not |mean J|².
    pub j_sq: f64,
    /// Spatial mean of |J - I/S|², the circulating part within one turn.
    pub eddy_sq: f64,
    /// Spatial mean of |B|², T².
    pub b_sq: f64,
}

#[derive(Debug)]
pub struct Field {
    /// Reference skin depth used for meshing, common to all turns.
    pub delta_m: f64,
    pub x_m: Vec<f64>,
    pub y_m: Vec<f64>,
    /// x is the fast index of exported cells.
    pub cells: Vec<Cell>,
    pub loss_w_m: f64,
    pub dc_w_m: f64,
    pub turn_loss_w_m: Vec<f64>,
    pub reactive_var_m: f64,
    pub balance_error: f64,
    pub current_error: f64,
}

fn axis(w: &Window, delta: f64, res: usize, across: bool) -> Result<Vec<f64>> {
    let end = if across { w.width_m } else { w.height_m };
    let mut breaks = vec![0., end];
    for b in &w.blocks {
        let (a, h) = if across {
            (b.x_m, b.width_m)
        } else {
            (b.y_m, b.height_m)
        };
        breaks.extend([a, (a + h).min(end)]);
    }
    breaks.sort_by(f64::total_cmp);
    breaks.dedup_by(|a, b| (*a - *b).abs() <= 1e-12 * end);
    let mut out = vec![0.];
    let step = delta / res as f64;
    for pair in breaks.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let width = b - a;
        let mid = (a + b) * 0.5;
        // Resolve skin depth across each conductor. Along foil height and
        // outside the copper, grade away from material boundaries.
        if across
            && w.blocks
                .iter()
                .any(|s| s.x_m < mid && mid < s.x_m + s.width_m)
        {
            let n = ((width / step - 1e-10).ceil() as usize).max(res);
            if n > 4096 - out.len() {
                return Err(Error::MeshTooLarge);
            }
            out.extend((1..n).map(|i| a + width * i as f64 / n as f64));
        } else if width > step {
            let mut half = Vec::new();
            let mut pos = 0.;
            let mut h = step;
            let growth = 1. + 0.6 / (res as f64).sqrt();
            let max_h = (end / (6. * res as f64)).max(step);
            while pos + 1.35 * h < 0.5 * width {
                pos += h;
                half.push(pos);
                h = (h * growth).min(max_h);
                if out.len() + half.len() * 2 > 4092 {
                    return Err(Error::MeshTooLarge);
                }
            }
            out.extend(half.iter().map(|x| a + x));
            out.push(mid);
            out.extend(half.iter().rev().map(|x| b - x));
        }
        out.push(b);
        if out.len() > 4095 {
            return Err(Error::MeshTooLarge);
        }
    }
    Ok(out)
}

fn element(x: usize, y: usize, ny: usize) -> [usize; 4] {
    let i = x * ny + y;
    [i, i + 1, i + ny, i + ny + 1]
}

// Exact Q1 stiffness and consistent conductivity mass. Ordering (00,01,10,11).
fn coefficients(i: usize, j: usize, dx: f64, dy: f64) -> (f64, f64) {
    let axis = |same| if same { (1., 1. / 3.) } else { (-1., 1. / 6.) };
    let (kx, mx) = axis(i / 2 == j / 2);
    let (ky, my) = axis(i % 2 == j % 2);
    (kx * my * dy / dx + ky * mx * dx / dy, mx * my * dx * dy)
}

/// Exact spatial mean of a squared linear complex profile on [-1,1].
fn linear_sq(l: C, r: C) -> f64 {
    (l.norm_sqr() + r.norm_sqr() + (l * r.conj()).re) / 3.
}
fn mean_square(j: [C; 4]) -> f64 {
    let sum = (j[0] + j[1] + j[2] + j[3]).norm_sqr();
    let pairs = (j[0] + j[1]).norm_sqr()
        + (j[2] + j[3]).norm_sqr()
        + (j[0] + j[2]).norm_sqr()
        + (j[1] + j[3]).norm_sqr();
    (sum + pairs + j.iter().map(|z| z.norm_sqr()).sum::<f64>()) / 36.
}

/// Solve one harmonic. Eddy currents are induced by the combined winding
/// field. The independent voltage gradient per turn enforces its net current.
pub fn solve(
    w: &Window,
    frequency_hz: f64,
    conductivity_s_m: f64,
    resolution: usize,
    active: impl FnMut() -> bool,
) -> Result<Field> {
    let uniform = [conductivity_s_m; MAX_TURNS];
    let turns = uniform.get(..w.blocks.len()).ok_or(Error::MeshTooLarge)?;
    solve_turns(w, frequency_hz, turns, conductivity_s_m, resolution, active)
}

/// Solve with one conductivity per block in window order. Using an upper
/// bound for the mesh conductivity resolves the shortest skin depth and
/// keeps the mesh fixed across successive temperature iterates.
pub fn solve_turns(
    w: &Window,
    frequency_hz: f64,
    turn_conductivity_s_m: &[f64],
    mesh_conductivity_s_m: f64,
    resolution: usize,
    mut active: impl FnMut() -> bool,
) -> Result<Field> {
    if w.blocks.len() > MAX_TURNS {
        return Err(Error::MeshTooLarge);
    }
    w.validate()?;
    positive(frequency_hz, "AC frequency")?;
    positive(mesh_conductivity_s_m, "conductivity")?;
    if turn_conductivity_s_m.len() != w.blocks.len() {
        return Err(Error::Invalid("one conductivity per turn required"));
    }
    for &sigma in turn_conductivity_s_m {
        positive(sigma, "turn conductivity")?;
        if sigma > mesh_conductivity_s_m {
            return Err(Error::Invalid("turn conductivity exceeds mesh reference"));
        }
    }
    if !(1..=16).contains(&resolution) {
        return Err(Error::Invalid("AC resolution"));
    }
    let omega = TAU * frequency_hz;
    let delta = (2. / (omega * mesh_conductivity_s_m * MU_0)).sqrt();
    positive(delta, "skin depth")?;
    if !active() {
        return Err(Error::Cancelled);
    }
    let xs = axis(w, delta, resolution, true)?;
    let ys = axis(w, delta, resolution, false)?;
    let (nx, ny) = (xs.len(), ys.len());
    let nodes = nx * ny;
    let n = w.blocks.len();
    let mut k = Band::new(nodes, ny + 1, n)?;
    let mut rhs = vec![C::ZERO; nodes + n];
    let mut dc = 0.;
    for (t, turn) in w.blocks.iter().enumerate() {
        let sigma = turn_conductivity_s_m[t];
        rhs[nodes + t] = C::from(MU_0 * turn.ampere_turns);
        dc += turn.ampere_turns.powi(2) / (sigma * turn.width_m * turn.height_m);
    }
    let mut region = Vec::with_capacity((nx - 1) * (ny - 1));
    for (y, sy) in ys.windows(2).enumerate() {
        if !active() {
            return Err(Error::Cancelled);
        }
        for (x, sx) in xs.windows(2).enumerate() {
            let (dx, dy) = (sx[1] - sx[0], sy[1] - sy[0]);
            let (u, v) = ((sx[0] + sx[1]) * 0.5, (sy[0] + sy[1]) * 0.5);
            let foil = w.blocks.iter().position(|b| {
                u > b.x_m && u < b.x_m + b.width_m && v > b.y_m && v < b.y_m + b.height_m
            });
            region.push(foil);
            let kappa = foil.map_or(0., |t| omega * turn_conductivity_s_m[t] * MU_0);
            let ids = element(x, y, ny);
            for i in 0..4 {
                for j in i..4 {
                    let (s, m) = coefficients(i, j, dx, dy);
                    k.add(ids[i], ids[j], C::new(s, kappa * m));
                }
            }
            // Unknown q_t = -grad_z(V_t)/(jω) has the same units as A_z.
            // J_t = jωσ(q_t - A_z). The last row enforces ∫J_t dS = I_t.
            if let Some(t) = foil {
                let a = C::new(0., kappa * dx * dy);
                k.add(nodes + t, nodes + t, a);
                for i in ids {
                    k.add(i, nodes + t, -a * 0.25);
                }
            }
        }
    }
    k.pin(0);
    k.solve(&mut rhs, &mut active)?;
    let mut current = vec![C::ZERO; n];
    let mut loss = vec![0.; n];
    let mut reactive = 0.;
    let mut cells = Vec::with_capacity(region.len());
    let mut circulating = 0.;
    for (y, sy) in ys.windows(2).enumerate() {
        if !active() {
            return Err(Error::Cancelled);
        }
        for (x, sx) in xs.windows(2).enumerate() {
            let (dx, dy) = (sx[1] - sx[0], sy[1] - sy[0]);
            let area = dx * dy;
            let a = element(x, y, ny).map(|i| rhs[i]);
            let b_sq = linear_sq(a[1] - a[0], a[3] - a[2]) / dy.powi(2)
                + linear_sq(a[2] - a[0], a[3] - a[1]) / dx.powi(2);
            reactive += omega / MU_0 * b_sq * area;
            let foil = region[y * (nx - 1) + x];
            let mut cell = Cell {
                foil,
                j: [0.; 2],
                j_sq: 0.,
                eddy_sq: 0.,
                b_sq,
            };
            if let Some(t) = foil {
                let turn = w.blocks[t];
                let sigma = turn_conductivity_s_m[t];
                let uniform = turn.ampere_turns / (turn.width_m * turn.height_m);
                let j = a.map(|v| C::new(0., omega * sigma) * (rhs[nodes + t] - v));
                let avg = j.iter().sum::<C>() * 0.25;
                cell.j = [avg.re, avg.im];
                cell.j_sq = mean_square(j);
                cell.eddy_sq = mean_square(j.map(|v| v - uniform));
                current[t] += avg * area;
                loss[t] += cell.j_sq * area / sigma;
                circulating += cell.eddy_sq * area / sigma;
            }
            cells.push(cell);
        }
    }
    let loss_w_m = loss.iter().sum::<f64>();
    let mut source = C::ZERO;
    let mut current_error = 0f64;
    let max_i = w
        .blocks
        .iter()
        .map(|b| b.ampere_turns.abs())
        .fold(0., f64::max);
    for (t, b) in w.blocks.iter().enumerate() {
        source += C::new(0., omega * b.ampere_turns) * rhs[nodes + t];
        current_error = current_error.max((current[t] - b.ampere_turns).norm() / max_i);
    }
    let balance_error = ((source.re - loss_w_m) / loss_w_m)
        .abs()
        .max(((source.im - reactive) / reactive).abs())
        .max(((loss_w_m - dc - circulating) / loss_w_m).abs());
    if ![
        loss_w_m,
        dc,
        reactive,
        current_error,
        balance_error,
        source.re,
        source.im,
    ]
    .iter()
    .all(|v| v.is_finite())
        || dc <= 0.
        || loss_w_m <= 0.
        || current_error > 1e-6
        || balance_error > 1e-6
    {
        return Err(Error::Numerical("AC current or power balance failed"));
    }
    Ok(Field {
        delta_m: delta,
        x_m: xs,
        y_m: ys,
        cells,
        loss_w_m,
        dc_w_m: dc,
        turn_loss_w_m: loss,
        reactive_var_m: reactive,
        balance_error,
        current_error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wl_physics::Block;

    const SIGMA: [f64; 2] = [58e6, 38e6];
    const REFERENCE: f64 = 60e6;

    fn pair() -> Window {
        // Full-height foils with a 0.15 mm gap give one-sided 1D diffusion.
        let block = Block {
            x_m: 0.,
            y_m: 0.,
            width_m: 0.45e-3,
            height_m: 2e-3,
            ampere_turns: 17.,
        };
        Window {
            width_m: 0.9e-3,
            height_m: block.height_m,
            blocks: vec![
                block,
                Block {
                    x_m: 0.6e-3,
                    width_m: 0.3e-3,
                    ampere_turns: -17.,
                    ..block
                },
            ],
        }
    }

    #[test]
    fn uniform_profile_preserves_scalar_results_and_fixed_grid() {
        let window = pair();
        let uniform = solve(&window, 50e3, REFERENCE, 3, || true).unwrap();
        let run = |s: &[f64]| solve_turns(&window, 50e3, s, REFERENCE, 3, || true).unwrap();
        let equal = run(&[REFERENCE; 2]);
        assert_eq!(uniform.turn_loss_w_m, equal.turn_loss_w_m);
        assert_eq!(uniform.dc_w_m, equal.dc_w_m);
        assert_eq!(uniform.reactive_var_m, equal.reactive_var_m);
        let mixed = run(&SIGMA);
        assert_eq!(uniform.delta_m, mixed.delta_m);
        assert_eq!(uniform.x_m, mixed.x_m);
        assert_eq!(uniform.y_m, mixed.y_m);
        assert_ne!(uniform.turn_loss_w_m, mixed.turn_loss_w_m);
    }

    #[test]
    fn mixed_foils_match_absolute_dc_loss_and_complex_diffusion_power() {
        let w = pair();
        for hz in [10., 100e3] {
            let field = solve_turns(&w, hz, &SIGMA, REFERENCE, 6, || true).unwrap();
            let omega_mu = TAU * hz * MU_0;
            let gap = w.blocks[1].x_m - w.blocks[0].width_m;
            let mut dc_sum = 0.;
            let mut reactive = omega_mu * w.blocks[0].ampere_turns.powi(2) * gap / w.height_m;
            for (t, b) in w.blocks.iter().enumerate() {
                let dc = b.ampere_turns.powi(2) / (SIGMA[t] * b.width_m * b.height_m);
                dc_sum += dc;
                // One-sided diffusion gives complex power per metre equal
                // to I²Rdc z coth(z) for each foil's own z = (1+j)t/δ.
                let u = b.width_m * (0.5 * omega_mu * SIGMA[t]).sqrt();
                let z = C::new(u, u);
                let power = dc * z / z.tanh();
                reactive += power.im;
                let loss = field.turn_loss_w_m[t];
                assert!((loss / power.re - 1.).abs() < 0.01);
                if hz == 10. {
                    assert!((loss / dc - 1.).abs() < 1e-7);
                }
            }
            assert!((field.dc_w_m / dc_sum - 1.).abs() < 1e-12);
            assert!((field.reactive_var_m / reactive - 1.).abs() < 0.01);
            assert!(field.current_error < 1e-7 && field.balance_error < 1e-7);
        }
    }

    #[test]
    fn conductivity_indices_follow_blocks_even_when_spatial_order_changes() {
        let mut w = pair();
        let forward = solve_turns(&w, 100e3, &SIGMA, REFERENCE, 3, || true).unwrap();
        w.blocks.reverse();
        let reversed = [SIGMA[1], SIGMA[0]];
        let backward = solve_turns(&w, 100e3, &reversed, REFERENCE, 3, || true).unwrap();
        for (a, b) in forward
            .turn_loss_w_m
            .iter()
            .zip(backward.turn_loss_w_m.iter().rev())
        {
            assert!((a / b - 1.).abs() < 1e-9);
        }
        for (a, b) in forward.cells.iter().zip(&backward.cells) {
            assert_eq!(a.foil, b.foil.map(|t| 1 - t));
        }
    }

    #[test]
    fn turn_inputs_reject_invalid_conductivities_and_honor_budgets_and_cancellation() {
        let w = pair();
        let invalid = |s: &[f64], mesh| {
            let result = solve_turns(&w, 50e3, s, mesh, 2, || panic!("invalid parameters"));
            assert!(matches!(result, Err(Error::Invalid(_))));
        };
        invalid(&SIGMA[..1], REFERENCE);
        invalid(&SIGMA, SIGMA[1]);
        for bad in [0., -1., f64::NAN, f64::INFINITY] {
            invalid(&[SIGMA[0], bad], REFERENCE);
            invalid(&SIGMA, bad);
        }
        let result = solve_turns(&w, 50e3, &SIGMA, REFERENCE, 2, || false);
        assert_eq!(result.unwrap_err(), Error::Cancelled);
        let result = solve_turns(&w, 1e15, &SIGMA, REFERENCE, 16, || true);
        assert_eq!(result.unwrap_err(), Error::MeshTooLarge);
    }
}
