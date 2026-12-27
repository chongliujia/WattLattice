//! Flux-driven magnetostatic P1 solver with an isotropic, single-valued H(B).
//! Planar cross-section, unit axial depth. Both walls are flux surfaces.
mod mesh;
use crate::band::Band;
pub use mesh::{Boundary, Cell, Mesh, Profile};
use std::collections::VecDeque;
use wl_physics::MU_0;
use wl_types::{positive, Error, Result};

#[derive(Debug, Clone, Copy)]
pub struct FieldValue {
    pub b_t: [f64; 2],
    pub h_amp_m: f64,
}
#[derive(Debug)]
pub struct Solution {
    pub mesh: Mesh,
    pub az: Vec<f64>,
    pub field: Vec<FieldValue>,
    pub iterations: usize,
    pub residual_a: f64,
    pub mmf_at: f64,
    pub energy_j_m: f64,
}

/// A borrowed Newton state before final material range checks. Sampling the
/// cell fields is optional, so residual-only observers pay no field-copy cost.
pub struct Iterate<'a> {
    pub mesh: &'a Mesh,
    pub step: usize,
    pub residual_a: f64,
    pub tolerance_a: f64,
    az: &'a [f64],
    elements: &'a [Element],
}
impl Iterate<'_> {
    /// Cell |B| in tesla, in mesh order, including the air gap.
    pub fn magnitudes_t(&self) -> impl ExactSizeIterator<Item = f64> + '_ {
        self.elements.iter().map(|e| {
            let [x, y] = e.gradient(self.az);
            x.hypot(y)
        })
    }
}

#[derive(Clone, Copy)]
struct Law {
    h: f64,
    tangent: f64,
    energy: f64,
}
struct Material<'a> {
    bh: &'a [(f64, f64)], // (B in tesla, H in A/m)
    integral: Vec<f64>,
}
impl<'a> Material<'a> {
    fn new(bh: &'a [(f64, f64)]) -> Result<Self> {
        if bh.len() < 2 || bh[0] != (0., 0.) {
            return Err(Error::Invalid("B-H must start at zero"));
        }
        let mut integral = vec![0.];
        for pair in bh.windows(2) {
            let [(a, h), (b, k)] = [pair[0], pair[1]];
            positive(b - a, "B-H must have increasing B")?;
            positive(k - h, "B-H must have increasing H")?;
            integral.push(integral.last().unwrap() + (b - a) * (h + k) * 0.5);
        }
        Ok(Self { bh, integral })
    }
    fn at(&self, b: f64, air: bool) -> Law {
        if air {
            return Law {
                h: b / MU_0,
                tangent: 1. / MU_0,
                energy: b * b / (2. * MU_0),
            };
        }
        // Last tangent is allowed for Newton trial states only. A final field
        // beyond the table is rejected before it can leave the solver.
        let i = self
            .bh
            .partition_point(|v| v.0 <= b)
            .saturating_sub(1)
            .min(self.bh.len() - 2);
        let (a, h) = self.bh[i];
        let (c, k) = self.bh[i + 1];
        let tangent = (k - h) / (c - a);
        let value = h + (b - a) * tangent;
        Law {
            h: value,
            tangent,
            energy: self.integral[i] + (b - a) * (value + h) * 0.5,
        }
    }
}
#[derive(Clone, Copy)]
struct Element {
    cell: Cell,
    area: f64,
    grad: [[f64; 2]; 3],
}
fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
impl Element {
    fn new(cell: Cell, mesh: &Mesh) -> Result<Self> {
        let [[x, y], [u, v], [a, b]] = cell.ids.map(|i| mesh.points[i]);
        let det = (u - x) * (b - y) - (v - y) * (a - x);
        positive(det, "invalid triangle")?;
        let grad =
            [[v - b, a - u], [b - y, x - a], [y - v, u - x]].map(|[dx, dy]| [dx / det, dy / det]);
        Ok(Self {
            cell,
            area: 0.5 * det,
            grad,
        })
    }
    fn gradient(&self, az: &[f64]) -> [f64; 2] {
        let [a, b, c] = self.cell.ids.map(|i| az[i]);
        let [[_, _], u, v] = self.grad;
        [
            (b - a) * u[0] + (c - a) * v[0],
            (b - a) * u[1] + (c - a) * v[1],
        ]
    }
}

struct Ordering {
    dof: Vec<Option<usize>>,
    free: usize,
    width: usize,
}
impl Ordering {
    /// Reverse Cuthill-McKee on interior nodes keeps the band narrow across
    /// the periodic seam even when adjacent curved layers have unequal sizes.
    fn new(mesh: &Mesh) -> Result<Self> {
        let mut adj = vec![Vec::new(); mesh.points.len()];
        for tri in &mesh.cells {
            for i in tri.ids {
                if mesh.boundaries[i] == Boundary::Free {
                    for j in tri.ids {
                        if i != j && mesh.boundaries[j] == Boundary::Free && !adj[i].contains(&j) {
                            adj[i].push(j);
                        }
                    }
                }
            }
        }
        let free = mesh
            .boundaries
            .iter()
            .filter(|b| **b == Boundary::Free)
            .count();
        let seed = (0..adj.len())
            .filter(|&i| mesh.boundaries[i] == Boundary::Free)
            .min_by_key(|&i| adj[i].len())
            .ok_or(Error::Invalid("empty core"))?;
        let degrees: Vec<_> = adj.iter().map(Vec::len).collect();
        for row in &mut adj {
            row.sort_unstable_by_key(|&i| (degrees[i], i));
        }
        let mut queue = VecDeque::from([seed]);
        let mut dof = vec![None; adj.len()];
        let mut next = free - 1;
        dof[seed] = Some(next);
        while let Some(i) = queue.pop_front() {
            for &j in &adj[i] {
                if dof[j].is_none() {
                    next -= 1;
                    dof[j] = Some(next);
                    queue.push_back(j);
                }
            }
        }
        if next != 0 {
            return Err(Error::Numerical("disconnected free nodes"));
        }
        let mut width = 0;
        for (i, row) in adj.iter().enumerate() {
            for &j in row {
                width = width.max(dof[i].unwrap().abs_diff(dof[j].unwrap()));
            }
        }
        Ok(Self { dof, width, free })
    }
}

struct System<'a> {
    elements: Vec<Element>,
    material: Material<'a>,
    order: Ordering,
}
impl System<'_> {
    fn assemble(&self, az: &[f64], mut matrix: Option<&mut Band>) -> (Vec<f64>, f64) {
        let mut residual = vec![0.; self.order.free];
        let mut energy = 0.;
        for e in &self.elements {
            let g = e.gradient(az);
            let b = dot(g, g).sqrt();
            let law = self.material.at(b, e.cell.air);
            energy += law.energy * e.area;
            let nu = if b > 0. { law.h / b } else { law.tangent };
            let unit = if b > 0. {
                [g[0] / b, g[1] / b]
            } else {
                [0.; 2]
            };
            for (&id, &grad_i) in e.cell.ids.iter().zip(&e.grad) {
                let Some(i) = self.order.dof[id] else {
                    continue;
                };
                residual[i] += e.area * nu * dot(grad_i, g);
                if let Some(k) = matrix.as_mut() {
                    for (&id, &grad_j) in e.cell.ids.iter().zip(&e.grad) {
                        let Some(j) = self.order.dof[id] else {
                            continue;
                        };
                        if j >= i {
                            let tangent = nu * dot(grad_i, grad_j)
                                + (law.tangent - nu) * dot(unit, grad_i) * dot(unit, grad_j);
                            k.add(i, j, e.area * tangent);
                        }
                    }
                }
            }
        }
        (residual, energy)
    }
    fn newton(
        &self,
        az: &mut [f64],
        mesh: &Mesh,
        mut observe: impl FnMut(Iterate<'_>) -> bool,
    ) -> Result<(usize, f64, f64)> {
        let mut tol = 1e-11;
        let mut trial = az.to_vec();
        for iter in 0..=32 {
            let mut k = Band::new(self.order.free, self.order.width)?;
            let (mut rhs, energy) = self.assemble(az, Some(&mut k));
            let norm = |v: &[f64]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
            let residual = norm(&rhs);
            if !residual.is_finite() || !energy.is_finite() {
                return Err(Error::Numerical("invalid core residual"));
            }
            if iter == 0 {
                tol = f64::max(tol, residual * 1e-9);
            }
            if !observe(Iterate {
                mesh,
                step: iter,
                residual_a: residual,
                tolerance_a: tol,
                az,
                elements: &self.elements,
            }) {
                return Err(Error::Cancelled);
            }
            if residual <= tol {
                return Ok((iter, residual, energy));
            }
            let gradient = rhs.clone();
            k.solve(&mut rhs)?;
            let descent: f64 = gradient.iter().zip(&rhs).map(|(g, d)| g * d).sum();
            let mut alpha = 1.;
            loop {
                for (i, dof) in self.order.dof.iter().enumerate() {
                    if let Some(id) = dof {
                        trial[i] = az[i] - alpha * rhs[*id];
                    }
                }
                let (next, w) = self.assemble(&trial, None);
                // Armijo energy test with residual fallback near machine precision.
                if w <= energy - 1e-4 * alpha * descent
                    || (w <= energy * (1. + 1e-12) && norm(&next) < residual)
                {
                    az.copy_from_slice(&trial);
                    break;
                }
                alpha *= 0.5;
                if alpha < 1e-7 {
                    return Err(Error::Numerical("core line search failed"));
                }
            }
        }
        Err(Error::Numerical("nonlinear core did not converge"))
    }
}

/// Prescribe Az(inner)-Az(outer) = peak flux per axial metre, in Wb/m.
/// Input points are (B [T], H [A/m]) in the positive quadrant, including zero.
pub fn solve(profile: Profile, flux_per_m: f64, bh: &[(f64, f64)]) -> Result<Solution> {
    solve_with_progress(profile, flux_per_m, bh, |_, _, _| {})
}

/// Like [`solve`], with (triangle count, Newton step, residual in A) for the
/// initial iterate and each accepted step, including the converged iterate.
pub fn solve_with_progress(
    profile: Profile,
    flux_per_m: f64,
    bh: &[(f64, f64)],
    mut progress: impl FnMut(usize, usize, f64),
) -> Result<Solution> {
    solve_observed(profile, flux_per_m, bh, |state| {
        progress(state.mesh.cells.len(), state.step, state.residual_a);
        true
    })
}

/// Observe the initial iterate and each accepted Newton step. Returning false
/// cancels with Error::Cancelled, independently of numerical or input errors.
pub fn solve_observed(
    profile: Profile,
    flux_per_m: f64,
    bh: &[(f64, f64)],
    observe: impl FnMut(Iterate<'_>) -> bool,
) -> Result<Solution> {
    positive(flux_per_m, "peak flux per metre")?;
    let material = Material::new(bh)?;
    let mesh = profile.mesh()?;
    let order = Ordering::new(&mesh)?;
    let elements = mesh
        .cells
        .iter()
        .map(|&c| Element::new(c, &mesh))
        .collect::<Result<Vec<_>>>()?;
    let sys = System {
        elements,
        material,
        order,
    };
    let mut az = mesh
        .points
        .iter()
        .zip(&mesh.boundaries)
        .map(|(&[x, y], &boundary)| match boundary {
            Boundary::Inner => flux_per_m,
            Boundary::Outer => 0.,
            Boundary::Free => {
                let a = (x.abs() - profile.window[0] * 0.5 + profile.radius).max(0.);
                let b = (y.abs() - profile.window[1] * 0.5 + profile.radius).max(0.);
                flux_per_m * (1. - (a.hypot(b) - profile.radius) / profile.wall)
            }
        })
        .collect::<Vec<_>>();
    let (iterations, residual_a, energy_j_m) = sys.newton(&mut az, &mesh, observe)?;
    let mut field = Vec::with_capacity(sys.elements.len());
    let mut work = 0.;
    for e in &sys.elements {
        let [x, y] = e.gradient(&az);
        let b = x.hypot(y);
        if !e.cell.air && b > bh.last().unwrap().0 {
            return Err(Error::Invalid("core B exceeds B-H table"));
        }
        let h = sys.material.at(b, e.cell.air).h;
        work += b * h * e.area;
        field.push(FieldValue {
            b_t: [y, -x],
            h_amp_m: h,
        });
    }
    // Boundary reaction via the weak equation. For a nonlinear material this
    // integral of B·H is generally different from twice the stored energy.
    let mmf_at = work / flux_per_m;
    positive(mmf_at, "core MMF")?;
    Ok(Solution {
        mesh,
        az,
        field,
        iterations,
        residual_a,
        mmf_at,
        energy_j_m,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;
    fn ring(step: f64) -> Profile {
        Profile {
            window: [0.06; 2],
            wall: 0.02,
            radius: 0.03,
            step,
            gap: 0.,
        }
    }
    #[test]
    fn linear_annulus_refines_to_closed_form() {
        let mu = 2000. * MU_0;
        let curve = [(0., 0.), (1., 1. / mu)];
        let flux = 0.003;
        let exact = TAU * flux / (mu * (5.0f64 / 3.).ln());
        let mut err = f64::INFINITY;
        for h in [0.005, 0.0025, 0.00125] {
            let r = solve(ring(h), flux, &curve).unwrap();
            let relative = (r.mmf_at / exact - 1.).abs();
            println!(
                "step {h}, cells {}, mmf {} exact {exact}, relative error {relative}",
                r.field.len(),
                r.mmf_at
            );
            assert!(relative < err);
            assert!((r.energy_j_m - 0.5 * r.mmf_at * flux).abs() < 1e-10);
            err = relative;
        }
        assert!(err < 0.001);
    }
    #[test]
    fn rejects_invalid_law_and_final_extrapolation() {
        let p = ring(0.005);
        assert!(solve(p, 0.002, &[(0., 0.), (0.2, 10.), (0.4, 9.)]).is_err());
        assert!(solve(p, 0.012, &[(0., 0.), (0.4, 50.)]).is_err());
    }
}
