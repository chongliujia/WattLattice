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
    mut active: impl FnMut() -> bool,
) -> Result<Field> {
    if w.blocks.len() > 128 {
        return Err(Error::MeshTooLarge);
    }
    w.validate()?;
    positive(frequency_hz, "AC frequency")?;
    positive(conductivity_s_m, "conductivity")?;
    if !(1..=16).contains(&resolution) {
        return Err(Error::Invalid("AC resolution"));
    }
    let omega = TAU * frequency_hz;
    let sigma = conductivity_s_m;
    let kappa = omega * sigma * MU_0;
    let delta = (2. / kappa).sqrt();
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
            let ids = element(x, y, ny);
            for i in 0..4 {
                for j in i..4 {
                    let (s, m) = coefficients(i, j, dx, dy);
                    k.add(
                        ids[i],
                        ids[j],
                        C::new(s, if foil.is_some() { kappa * m } else { 0. }),
                    );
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
