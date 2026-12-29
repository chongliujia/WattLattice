//! Frequency-domain, 2D magnetoquasistatic FEM for series foil conductors.
//! Bilinear rectangular elements with an ideal high-permeability window
//! boundary, or an explicit linear ferrite frame for fringing comparisons.
//! RMS phasors with exp(+jωt). All blocks are individual insulated turns.
//! Their signed ampere_turns specify total RMS A, not uniform source densities.
mod band;
pub mod fringing;
pub mod ports;

use band::Band;
use num_complex::Complex64 as C;
use std::f64::consts::TAU;
use wl_physics::{Window, MU_0};
use wl_types::{positive, Error, Result};

const MAX_TURNS: usize = 128;

#[derive(Debug, Clone)]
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

fn axis(w: &Window, delta: f64, res: usize, across: bool, gap: Option<f64>) -> Result<Vec<f64>> {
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
    if let Some(g) = gap.filter(|_| !across) {
        // Keep the two pole faces and the flux measurement line exactly on
        // nodes even if a foil boundary coincides to rounding precision.
        for p in [(end - g) * 0.5, end * 0.5, (end + g) * 0.5] {
            breaks.retain(|&y| (y - p).abs() > 1e-12 * end);
            breaks.push(p);
        }
    }
    breaks.sort_by(f64::total_cmp);
    breaks.dedup_by(|a, b| (*a - *b).abs() <= 1e-12 * end);
    let mut out = vec![0.];
    for pair in breaks.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let width = b - a;
        let mid = (a + b) * 0.5;
        let copper = across
            && w.blocks
                .iter()
                .any(|s| s.x_m < mid && mid < s.x_m + s.width_m);
        let mut step = delta / res as f64;
        if let Some(g) = gap {
            let at_gap = if across {
                !copper && b == end
            } else {
                a <= (end + g) * 0.5 && b >= (end - g) * 0.5
            };
            if at_gap {
                step = step.min(g / (4. * res as f64));
            }
        }
        // Resolve skin depth across each conductor. Along foil height and
        // outside the copper, grade away from material boundaries.
        if copper {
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
    let delta = validate(
        w,
        frequency_hz,
        turn_conductivity_s_m,
        mesh_conductivity_s_m,
        resolution,
    )?;
    if !active() {
        return Err(Error::Cancelled);
    }
    let mesh = Mesh {
        delta,
        xs: axis(w, delta, resolution, true, None)?,
        ys: axis(w, delta, resolution, false, None)?,
        mirror_y: false,
    };
    solve_mesh(w, frequency_hz, turn_conductivity_s_m, mesh, None, active).map(|(field, _)| field)
}

fn validate(
    w: &Window,
    frequency_hz: f64,
    turn_conductivity_s_m: &[f64],
    mesh_conductivity_s_m: f64,
    resolution: usize,
) -> Result<f64> {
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
    Ok(delta)
}

#[derive(Clone, Debug)]
struct Mesh {
    delta: f64,
    xs: Vec<f64>,
    ys: Vec<f64>,
    /// The complete y axis is retained for field export.
    mirror_y: bool,
}

impl Mesh {
    fn ny(&self) -> usize {
        if self.mirror_y {
            self.ys.len().div_ceil(2)
        } else {
            self.ys.len()
        }
    }

    fn copies(&self) -> f64 {
        if self.mirror_y {
            2.
        } else {
            1.
        }
    }
}

/// Common Q1 solve. The returned potential is in elimination order, y-fast.
fn solve_mesh(
    w: &Window,
    frequency_hz: f64,
    turn_conductivity_s_m: &[f64],
    mesh: Mesh,
    frame: Option<fringing::Geometry>,
    mut active: impl FnMut() -> bool,
) -> Result<(Field, Vec<C>)> {
    let problem = Problem {
        w,
        omega: TAU * frequency_hz,
        turn_conductivity_s_m,
        frame,
    };
    let currents: Vec<_> = w.blocks.iter().map(|t| C::from(t.ampere_turns)).collect();
    let [solution] = problem.solve(&mesh, [&currents], &mut active)?;
    problem.integrate(mesh, solution, &currents, active)
}

struct Problem<'a> {
    w: &'a Window,
    omega: f64,
    turn_conductivity_s_m: &'a [f64],
    frame: Option<fringing::Geometry>,
}

impl Problem<'_> {
    fn material(&self, sx: &[f64], sy: &[f64]) -> (Option<usize>, f64) {
        let (u, v) = ((sx[0] + sx[1]) * 0.5, (sy[0] + sy[1]) * 0.5);
        let foil = self.w.blocks.iter().position(|b| {
            u > b.x_m && u < b.x_m + b.width_m && v > b.y_m && v < b.y_m + b.height_m
        });
        let nu = self
            .frame
            .map_or(1., |geometry| geometry.relative_reluctivity(self.w, u, v));
        (foil, nu)
    }

    /// Keep the unexpanded potential and turn gradients. Each RHS is a
    /// separate physical excitation of the same linear system.
    fn solve<const N: usize>(
        &self,
        mesh: &Mesh,
        currents: [&[C]; N],
        mut active: impl FnMut() -> bool,
    ) -> Result<[Vec<C>; N]> {
        let Self {
            w,
            omega,
            turn_conductivity_s_m,
            frame,
        } = *self;
        let mirror_y = mesh.mirror_y;
        let xs = &mesh.xs;
        let nx = xs.len();
        let ny = mesh.ny();
        if nx * mesh.ys.len() > 150_000 {
            return Err(Error::MeshTooLarge);
        }
        let rows = &mesh.ys[..ny];
        let nodes = nx * ny;
        let n = w.blocks.len();
        let mut k = Band::new(nodes, ny + 1, n)?;
        // For a symmetric frame the midplane has zero normal derivative.
        // Each turn's current is divided equally between the two halves.
        let mut rhs = currents.map(|drive| {
            let mut column = vec![C::ZERO; nodes + n];
            for (b, &current) in column[nodes..].iter_mut().zip(drive) {
                *b = current * MU_0 / mesh.copies();
            }
            column
        });
        // In a closed high-µ frame Q/P can exceed 10^5. Subtracting the
        // nearly identical q_t and A_z in finite precision then corrupts P.
        // Change basis before assembly: A = a + φ q_0, q_t = d_t + q_0
        // (d_0 = 0). The lift φ is one throughout the copper, so its column
        // cancels exactly in the mass matrix. It couples only via stiffness.
        // Its RHS is the sum of the original current constraints.
        let lift = frame.map(|geometry| {
            for column in &mut rhs {
                column[nodes] = column[nodes..].iter().sum();
            }
            xs.iter()
                .flat_map(|&x| rows.iter().map(move |&y| geometry.lift(w, x, y)))
                .collect::<Vec<_>>()
        });
        for (y, sy) in rows.windows(2).enumerate() {
            if !active() {
                return Err(Error::Cancelled);
            }
            for (x, sx) in xs.windows(2).enumerate() {
                let (dx, dy) = (sx[1] - sx[0], sy[1] - sy[0]);
                let (foil, nu) = self.material(sx, sy);
                let kappa = foil.map_or(0., |t| omega * turn_conductivity_s_m[t] * MU_0);
                let ids = element(x, y, ny);
                for i in 0..4 {
                    for j in i..4 {
                        let (s, m) = coefficients(i, j, dx, dy);
                        let s = s * nu;
                        k.add(ids[i], ids[j], C::new(s, kappa * m));
                        if let Some(phi) = &lift {
                            // A Q1 stiffness row sums to zero. Form Kφ and
                            // φᵀKφ from differences to preserve this identity.
                            let d = phi[ids[j]] - phi[ids[i]];
                            if d != 0. {
                                k.add(ids[i], nodes, C::from(s * d));
                                k.add(ids[j], nodes, C::from(-s * d));
                                k.add(nodes, nodes, C::from(-s * d * d));
                            }
                        }
                    }
                }
                // Unknown q_t = -grad_z(V_t)/(jω) has the same units as A_z.
                // J_t = jωσ(q_t - A_z). The last row enforces ∫J_t dS = I_t.
                if let Some(t) = foil.filter(|&t| t != 0 || lift.is_none()) {
                    let a = C::new(0., kappa * dx * dy);
                    k.add(nodes + t, nodes + t, a);
                    for i in ids {
                        k.add(i, nodes + t, -a * 0.25);
                    }
                }
            }
        }
        if frame.is_some() {
            // Zero A_z on the entire exterior. This finite air box represents
            // the remote return path of the unbalanced magnetizing current.
            for x in 0..nx {
                k.pin(x * ny);
                if !mirror_y {
                    k.pin(x * ny + ny - 1);
                }
            }
            let end = if mirror_y { ny } else { ny - 1 };
            for y in 1..end {
                k.pin(y);
                k.pin((nx - 1) * ny + y);
            }
        } else {
            k.pin(0);
        }
        k.solve_many(&mut rhs, &mut active)?;
        if let Some(phi) = lift {
            for column in &mut rhs {
                let q0 = column[nodes];
                for (a, &p) in column.iter_mut().zip(&phi) {
                    *a += q0 * p;
                }
                for q in &mut column[nodes + 1..] {
                    *q += q0;
                }
            }
        }
        Ok(rhs)
    }

    /// Perform all quadratic operations after any complex superposition.
    fn integrate(
        &self,
        mesh: Mesh,
        mut rhs: Vec<C>,
        drive: &[C],
        mut active: impl FnMut() -> bool,
    ) -> Result<(Field, Vec<C>)> {
        let Self {
            w,
            omega,
            turn_conductivity_s_m,
            ..
        } = *self;
        let ny = mesh.ny();
        let copies = mesh.copies();
        let Mesh {
            xs,
            ys,
            delta,
            mirror_y,
        } = mesh;
        let nx = xs.len();
        let nodes = nx * ny;
        let rows = &ys[..ny];
        let n = w.blocks.len();
        let mut dc = 0.;
        let mut current = vec![C::ZERO; n];
        let mut loss = vec![0.; n];
        let mut reactive = 0.;
        let mut cells = Vec::with_capacity((nx - 1) * (ys.len() - 1));
        let mut circulating = 0.;
        for (y, sy) in rows.windows(2).enumerate() {
            if !active() {
                return Err(Error::Cancelled);
            }
            for (x, sx) in xs.windows(2).enumerate() {
                let (dx, dy) = (sx[1] - sx[0], sy[1] - sy[0]);
                let area = dx * dy * copies;
                let a = element(x, y, ny).map(|i| rhs[i]);
                let b_sq = linear_sq(a[1] - a[0], a[3] - a[2]) / dy.powi(2)
                    + linear_sq(a[2] - a[0], a[3] - a[1]) / dx.powi(2);
                let (foil, nu) = self.material(sx, sy);
                reactive += omega / MU_0 * b_sq * area * nu;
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
                    let uniform = drive[t] / (turn.width_m * turn.height_m);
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
        let max_i = drive.iter().map(|i| i.norm()).fold(0., f64::max);
        for (t, b) in w.blocks.iter().enumerate() {
            dc += drive[t].norm_sqr() / (turn_conductivity_s_m[t] * b.width_m * b.height_m);
            source += C::new(0., omega) * drive[t].conj() * rhs[nodes + t];
            current_error = current_error.max((current[t] - drive[t]).norm());
        }
        let balance_error = if max_i == 0. {
            // Both ports may be undriven. Their exact field and power vanish.
            source.norm().max(loss_w_m).max(reactive)
        } else {
            current_error /= max_i;
            if dc <= 0. || loss_w_m <= 0. || reactive <= 0. {
                return Err(Error::Numerical("non-positive AC field power"));
            }
            ((source.re - loss_w_m) / loss_w_m)
                .abs()
                .max(((source.im - reactive) / reactive).abs())
                .max(((loss_w_m - dc - circulating) / loss_w_m).abs())
        };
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
            || current_error > 1e-6
            || balance_error > 1e-6
        {
            return Err(Error::Numerical("AC current or power balance failed"));
        }
        rhs.truncate(nodes);
        if mirror_y {
            // A_z, J_z and the scalar cell moments are even in y. The midplane
            // has one shared nodal row and no shared cell row.
            rhs = rhs
                .chunks_exact(ny)
                .flat_map(|col| col.iter().chain(col[..ny - 1].iter().rev()))
                .copied()
                .collect();
            for j in (0..ny - 1).rev() {
                cells.extend_from_within(j * (nx - 1)..(j + 1) * (nx - 1));
            }
        }
        Ok((
            Field {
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
            },
            rhs,
        ))
    }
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
