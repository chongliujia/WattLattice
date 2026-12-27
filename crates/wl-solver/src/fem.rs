//! P1 triangles for -ΔAz = μ₀ Jz on a rectangular, infinitely permeable wall.
//! Natural boundary condition dAz/dn = 0. The short-circuit excitation is 1 A.
use super::band::Band;
use wl_physics::{Window, MU_0};
use wl_types::{positive, Error, Result};

#[derive(Debug)]
pub struct Field {
    pub x_m: Vec<f64>,
    pub y_m: Vec<f64>,
    /// Row-major nodal vector potential [Wb/m].
    pub az: Vec<f64>,
    pub leakage_h_per_m: f64,
    pub energy_error: f64,
}

fn axis(length: f64, boundaries: impl Iterator<Item = f64>, step: f64) -> Result<Vec<f64>> {
    let mut stops = vec![0.0, length];
    stops.extend(boundaries);
    stops.sort_by(f64::total_cmp);
    stops.dedup_by(|a, b| (*a - *b).abs() <= length * 1e-12);
    let mut points = vec![0.0];
    for pair in stops.windows(2) {
        let width = pair[1] - pair[0];
        let n = (width / step - 1e-10).ceil().max(1.0) as usize;
        if n > 4096 - points.len() {
            return Err(Error::MeshTooLarge);
        }
        points.extend((1..n).map(|i| pair[0] + width * (i as f64) / (n as f64)));
        points.push(pair[1]);
    }
    Ok(points)
}

impl Field {
    /// Two triangles in each cell, divided along the SW-NE diagonal.
    /// Returns [Bx,By] in tesla at 1 A, first SE, then NW.
    pub fn flux(&self, x: usize, y: usize) -> [[f64; 2]; 2] {
        let nx = self.x_m.len();
        let i = y * nx + x;
        let dx = self.x_m[x + 1] - self.x_m[x];
        let dy = self.y_m[y + 1] - self.y_m[y];
        let a = &self.az;
        [
            [(a[i + nx + 1] - a[i + 1]) / dy, (a[i] - a[i + 1]) / dx],
            [(a[i + nx] - a[i]) / dy, (a[i + nx] - a[i + nx + 1]) / dx],
        ]
    }
}

/// Material-aligned axes shared by the editor and the field solver.
pub fn grid(w: &Window, step_m: f64) -> Result<(Vec<f64>, Vec<f64>)> {
    w.validate()?;
    positive(step_m, "mesh spacing")?;
    let x_m = axis(
        w.width_m,
        w.blocks.iter().flat_map(|b| [b.x_m, b.x_m + b.width_m]),
        step_m,
    )?;
    let y_m = axis(
        w.height_m,
        w.blocks.iter().flat_map(|b| [b.y_m, b.y_m + b.height_m]),
        step_m,
    )?;
    Ok((x_m, y_m))
}

pub fn solve(w: &Window, step_m: f64) -> Result<Field> {
    solve_with_mesh(w, step_m, |_, _| true)
}

/// Inspect the actual axes in metres once the grid fits the band solver's
/// budget. Returning false skips stiffness assembly and factorization.
pub fn solve_with_mesh(
    w: &Window,
    step_m: f64,
    mesh: impl FnOnce(&[f64], &[f64]) -> bool,
) -> Result<Field> {
    let (x_m, y_m) = grid(w, step_m)?;
    let nx = x_m.len();
    let nodes = nx * y_m.len();
    let mut k = Band::new(nodes, nx)?;
    if !mesh(&x_m, &y_m) {
        return Err(Error::Cancelled);
    }
    let mut load = vec![0.0; nodes];
    for (y, sy) in y_m.windows(2).enumerate() {
        for (x, sx) in x_m.windows(2).enumerate() {
            let (dx, dy) = (sx[1] - sx[0], sy[1] - sy[0]);
            let i = nx * y + x;
            // Right triangles: the diagonal edge has zero stiffness.
            for p in [i, i + nx] {
                k.edge(p, p + 1, 0.5 * dy / dx);
            }
            for p in [i, i + 1] {
                k.edge(p, p + nx, 0.5 * dx / dy);
            }
            let (xc, yc) = (sx[0] + dx * 0.5, sy[0] + dy * 0.5);
            // Every material interface is a grid line, so J is constant per cell.
            if let Some(b) = w.blocks.iter().find(|b| {
                xc > b.x_m && xc < b.x_m + b.width_m && yc > b.y_m && yc < b.y_m + b.height_m
            }) {
                let rhs = MU_0 * b.ampere_turns * dx * dy / (6.0 * b.width_m * b.height_m);
                for p in [i, i + 1, i + nx + 1, i, i + nx, i + nx + 1] {
                    load[p] += rhs;
                }
            }
        }
    }
    // A grounded node must not act as an artificial return conductor.
    let imbalance = load.iter().sum::<f64>().abs();
    if imbalance > 1e-10 * load.iter().map(|a| a.abs()).sum::<f64>() {
        return Err(Error::Numerical("unbalanced discretized current"));
    }
    let mut az = load.clone();
    k.solve_grounded(&mut az)?;
    let work = az.iter().zip(&load).map(|(a, j)| a * j).sum::<f64>() / MU_0;
    let mut field = Field {
        x_m,
        y_m,
        az,
        leakage_h_per_m: 0.0,
        energy_error: 0.0,
    };
    let mut integral = 0.0;
    for (y, sy) in field.y_m.windows(2).enumerate() {
        for (x, sx) in field.x_m.windows(2).enumerate() {
            let area = 0.5 * (sx[1] - sx[0]) * (sy[1] - sy[0]);
            for [bx, by] in field.flux(x, y) {
                integral += area * (bx * bx + by * by);
            }
        }
    }
    field.leakage_h_per_m = integral / MU_0; // 2W/I² for I = 1 A
    field.energy_error = (work / field.leakage_h_per_m - 1.0).abs();
    if !field.energy_error.is_finite() || field.energy_error > 1e-7 {
        return Err(Error::Numerical(
            "inconsistent magnetic field and source energies",
        ));
    }
    Ok(field)
}
