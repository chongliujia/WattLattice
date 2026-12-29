//! Map piecewise constant FEM data into averages on the equivalent thermal
//! frame. Areas here are those of the projected polygons, in mm². The caller
//! accounts for the difference in volume weighting between the two models.
use super::{assembly::Grid, BUDGET};
use crate::core_fem::{Input, Output};
use std::{f64::consts::FRAC_PI_4, ops::Range};

const MISMATCH: &str = "磁芯场与等效热框网格不匹配，无法映射铁损";
const CANCELLED: &str = "求解已取消";
const MAX_INTERSECTIONS: usize = 8_000_000;
type Point = [f64; 2];

/// Sutherland-Hodgman clipping against one axis-aligned half-plane. Compute
/// a crossing from the same endpoint on either traversal of a shared edge.
fn clip(poly: &[Point], out: &mut Vec<Point>, axis: usize, cut: f64, keep_high: bool) {
    out.clear();
    let Some(mut prev) = poly.last().copied() else {
        return;
    };
    for &p in poly {
        let (a, b) = if prev[axis] < p[axis] {
            (prev, p)
        } else {
            (p, prev)
        };
        if a[axis] < cut && cut < b[axis] {
            let t = (cut - a[axis]) / (b[axis] - a[axis]);
            let other = 1 - axis;
            let mut q = [cut; 2];
            q[other] = a[other] + t * (b[other] - a[other]);
            out.push(q);
        }
        if p[axis] == cut || (p[axis] > cut) == keep_high {
            out.push(p);
        }
        prev = p;
    }
}

fn area(poly: &[Point]) -> f64 {
    // Use local differences for small overlaps far from the grid origin.
    if poly.len() < 3 {
        return 0.;
    }
    let [x, y] = poly[0];
    poly[1..]
        .windows(2)
        .map(|p| (p[0][0] - x) * (p[1][1] - y) - (p[0][1] - y) * (p[1][0] - x))
        .sum::<f64>()
        .abs()
        * 0.5
}

fn span(axis: &[f64], poly: &[Point], dim: usize) -> Range<usize> {
    let lo = poly.iter().map(|p| p[dim]).fold(f64::INFINITY, f64::min);
    let hi = poly
        .iter()
        .map(|p| p[dim])
        .fold(f64::NEG_INFINITY, f64::max);
    axis[1..].partition_point(|&a| a <= lo)..axis[..axis.len() - 1].partition_point(|&a| a < hi)
}

struct Raster<'a> {
    grid: &'a Grid,
    mean: Vec<f64>,
    covered: Vec<f64>,
    scratch: [Vec<Point>; 3],
    intersections: usize,
    progress: &'a mut dyn FnMut() -> bool,
}

impl Raster<'_> {
    fn deposit(&mut self, poly: &[Point], value: f64) -> Result<(), String> {
        if poly.len() < 3 {
            return Ok(());
        }
        let (x, y) = (&self.grid.x_mm, &self.grid.y_mm);
        let cols = span(x, poly, 0);
        let rows = span(y, poly, 1);
        if cols.len() * rows.len() > MAX_INTERSECTIONS - self.intersections {
            return Err(BUDGET.into());
        }
        let [tmp, strip, cell] = &mut self.scratch;
        for j in rows {
            clip(poly, tmp, 1, y[j], true);
            clip(tmp, strip, 1, y[j + 1], false);
            for i in cols.clone() {
                self.intersections += 1;
                if self.intersections.is_multiple_of(1024) && !(self.progress)() {
                    return Err(CANCELLED.into());
                }
                clip(strip, tmp, 0, x[i], true);
                clip(tmp, cell, 0, x[i + 1], false);
                let weight = area(cell);
                if weight > 0. {
                    let k = j * (x.len() - 1) + i;
                    self.covered[k] += weight;
                    // The update is a convex combination. It preserves a
                    // constant field exactly even on tiny cut cells.
                    let old = self.mean[k];
                    let updated = old + (weight / self.covered[k]) * (value - old);
                    self.mean[k] = updated.clamp(old.min(value), old.max(value));
                }
            }
        }
        Ok(())
    }

    fn finish(mut self) -> Result<Vec<f64>, String> {
        let (x, y) = (&self.grid.x_mm, &self.grid.y_mm);
        for (k, &region) in self.grid.region.iter().enumerate() {
            if k % 4096 == 0 && !(self.progress)() {
                return Err(CANCELLED.into());
            }
            let (i, j) = (k % (x.len() - 1), k / (x.len() - 1));
            let cell = (x[i + 1] - x[i]) * (y[j + 1] - y[j]);
            let expected = if region == 4 { cell } else { 0. };
            if !cell.is_finite()
                || cell <= 0.
                || !self.mean[k].is_finite()
                || (self.covered[k] - expected).abs() > 1e-7 * cell
            {
                return Err(MISMATCH.into());
            }
            if region != 4 {
                self.mean[k] = 0.;
            }
        }
        Ok(self.mean)
    }
}

/// The straight legs keep their tangential coordinate. In each bend, split
/// the triangle at 45° *before* straightening its two halves. This inserts
/// the square corner on every radial layer, including odd arc subdivisions.
pub(super) fn project(
    input: &Input,
    field: &Output,
    specific_w_kg: &[f64],
    grid: &Grid,
    progress: &mut dyn FnMut() -> bool,
) -> Result<Vec<f64>, String> {
    if !progress() {
        return Err(CANCELLED.into());
    }
    let (nx, ny) = (grid.x_mm.len(), grid.y_mm.len());
    if nx.saturating_mul(ny) > 150_000
        || field.points_mm.len() > 60_000
        || field.cells.len() > 120_000
    {
        return Err(BUDGET.into());
    }
    let g = input.geometry;
    let [w, h] = input.window_mm;
    let (r, wall, d) = (g.radius_mm, g.wall_mm, grid.thickness_mm);
    let (a, b) = (0.5 * w - r, 0.5 * h - r);
    if g.toroid
        || g.gap_mm != 0.
        || a < 0.
        || b < 0.
        || [w, h, r, wall, d]
            .iter()
            .any(|v| !v.is_finite() || *v <= 0.)
        || nx < 2
        || ny < 2
        || grid.region.len() != (nx - 1) * (ny - 1)
        || field.cells.is_empty()
        || specific_w_kg.len() != field.cells.len()
    {
        return Err(MISMATCH.into());
    }
    for (axis, len) in [(&grid.x_mm, w), (&grid.y_mm, h)] {
        if axis[0] != 0.
            || !axis.windows(2).all(|p| p[0] < p[1] && p[1].is_finite())
            || (axis[axis.len() - 1] - (len + 2. * d)).abs() > 1e-10 * (len + 2. * d)
        {
            return Err(MISMATCH.into());
        }
    }
    let mut raster = Raster {
        grid,
        mean: vec![0.; grid.region.len()],
        covered: vec![0.; grid.region.len()],
        scratch: std::array::from_fn(|_| Vec::with_capacity(8)),
        intersections: 0,
        progress,
    };
    let centre = [0.5 * w + d, 0.5 * h + d];
    let eps = 64. * f64::EPSILON * (w.max(h) + wall);
    let radius = |rho: f64| -> Result<f64, String> {
        if rho < r - eps || rho > r + wall + eps {
            return Err(MISMATCH.into());
        }
        let depth = if rho <= r + eps {
            0.
        } else if rho >= r + wall - eps {
            1.
        } else {
            (rho - r) / wall
        };
        Ok(r + d * depth)
    };
    let mut half = Vec::with_capacity(4);
    for (i, (tri, &q)) in field.cells.iter().zip(specific_w_kg).enumerate() {
        if i % 128 == 0 && !(raster.progress)() {
            return Err(CANCELLED.into());
        }
        if tri.air
            || !q.is_finite()
            || q < 0.
            || tri.ids.iter().any(|&id| id >= field.points_mm.len())
        {
            return Err(MISMATCH.into());
        }
        let mut p = tri.ids.map(|id| field.points_mm[id]);
        if p.iter().flatten().any(|v| !v.is_finite()) || area(&p) <= 0. {
            return Err(MISMATCH.into());
        }
        // The source mesher stitches each straight or arc separately.
        let tangent = [a, b]
            .into_iter()
            .enumerate()
            .position(|(dim, end)| p.iter().all(|v| v[dim].abs() <= end + eps));
        if let Some(t) = tangent {
            let n = 1 - t;
            let edge = [a, b][n];
            let end = [a, b][t];
            for v in &mut p {
                // Snap tangencies to the very same points as the arc ends.
                if (v[t].abs() - end).abs() <= eps {
                    v[t] = v[t].signum() * end;
                }
                v[t] += centre[t];
                v[n] = centre[n] + v[n].signum() * (edge + radius(v[n].abs() - edge)?);
            }
            raster.deposit(&p, q)?;
            continue;
        }
        let sign = |dim: usize| (p[0][dim] + p[1][dim] + p[2][dim]).signum();
        let (sx, sy) = (sign(0), sign(1));
        // Parametric coordinates (angle in 45° units, scaled radius).
        for v in &mut p {
            let (x, y) = (sx * v[0] - a, sy * v[1] - b);
            if x < -eps || y < -eps {
                return Err(MISMATCH.into());
            }
            let angle = if x.abs() <= eps {
                2.
            } else if y.abs() <= eps {
                0.
            } else if (x - y).abs() <= eps {
                1.
            } else {
                y.atan2(x) / FRAC_PI_4
            };
            *v = [angle, radius(x.hypot(y))?];
        }
        for upper in [false, true] {
            clip(&p, &mut half, 0, 1., upper);
            for v in &mut half {
                let [u, z] = *v;
                let (x, y) = if upper { ((2. - u) * z, z) } else { (z, u * z) };
                *v = [centre[0] + sx * (a + x), centre[1] + sy * (b + y)];
            }
            raster.deposit(&half, q)?;
        }
    }
    raster.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core_fem::Geometry;

    fn sample() -> (Input, Grid) {
        let input = Input {
            schema: "wl.core-fem.v1".into(),
            geometry: Geometry {
                wall_mm: 3.,
                radius_mm: 1.,
                mesh_mm: 1.,
                ..Geometry::default()
            },
            window_mm: [8., 10.],
            area_mm2: 1000.,
            turns: 20,
            volts: 100.,
            frequency_hz: 50_000.,
            material: "N87".into(),
        };
        let x_mm = vec![
            0., 0.7, 1.8, 2., 2.2, 4., 8., 9.4, 10., 10.8, 11.1, 11.8, 12.,
        ];
        let y_mm = vec![0., 0.3, 2., 2.7, 5., 8., 10., 11.6, 12., 12.9, 14.];
        let mut region = Vec::new();
        for y in y_mm.windows(2) {
            for x in x_mm.windows(2) {
                let window = x[0] >= 2. && x[1] <= 10. && y[0] >= 2. && y[1] <= 12.;
                region.push(if window { 0 } else { 4 });
            }
        }
        let grid = Grid {
            x_mm,
            y_mm,
            region,
            turn: vec![],
            source_w_cm3: vec![],
            thickness_mm: 2.,
        };
        (input, grid)
    }

    #[test]
    fn constant_loss_survives_odd_arc_counts_and_compressed_or_stretched_corners() {
        let (mut input, grid) = sample();
        for (r, wall, mesh) in [(1., 3., 1.), (4., 1., 0.7), (0.25, 4., 0.55)] {
            input.geometry.radius_mm = r;
            input.geometry.wall_mm = wall;
            input.geometry.mesh_mm = mesh;
            let field = input.solve().unwrap();
            let q = vec![13.7; field.cells.len()];
            let mapped = project(&input, &field, &q, &grid, &mut || true).unwrap();
            for (&v, &region) in mapped.iter().zip(&grid.region) {
                assert_eq!(v, if region == 4 { 13.7 } else { 0. });
            }
        }
    }

    #[test]
    fn one_outer_layer_and_one_complete_bend_match_analytic_overlap_per_cell() {
        let (input, grid) = sample();
        let field = input.solve().unwrap();
        let mut q = Vec::new();
        for tri in &field.cells {
            let p = tri.ids.map(|i| field.points_mm[i]);
            // Outermost third of the +x leg and the whole (+x,+y) bend.
            q.push(
                if p.iter()
                    .all(|[x, y]| *x >= 6. - 1e-12 && y.abs() <= 4. + 1e-12)
                {
                    7.
                } else if p.iter().all(|[x, y]| *x >= 3. - 1e-12 && *y >= 4. - 1e-12) {
                    11.
                } else {
                    1.
                },
            );
        }
        let mapped = project(&input, &field, &q, &grid, &mut || true).unwrap();
        let fraction = |axis: &[f64], lo: f64, hi: f64| {
            (axis[1].min(hi) - axis[0].max(lo)).max(0.) / (axis[1] - axis[0])
        };
        for (j, y) in grid.y_mm.windows(2).enumerate() {
            for (i, x) in grid.x_mm.windows(2).enumerate() {
                let k = j * (grid.x_mm.len() - 1) + i;
                if grid.region[k] != 4 {
                    assert_eq!(mapped[k], 0.);
                    continue;
                }
                let leg = fraction(x, 12. - 2. / 3., 12.) * fraction(y, 3., 11.);
                let bend = fraction(x, 9., 12.) * fraction(y, 11., 14.);
                let expected = 1. + 6. * leg + 10. * bend;
                assert!((1.0..=11.0).contains(&mapped[k]));
                assert!(
                    (mapped[k] - expected).abs() < 1e-11,
                    "cell {i},{j}: {} vs {expected}",
                    mapped[k]
                );
            }
        }
    }

    #[test]
    fn triangle_straddling_diagonal_retains_its_projected_area() {
        let (input, mut grid) = sample();
        let field = input.solve().unwrap();
        // Isolate the triangle between the 4- and 7-segment arcs. The
        // outer edge crosses 45° halfway between its third and fourth nodes.
        let mut q = vec![0.; field.cells.len()];
        let corner = field
            .cells
            .iter()
            .position(|tri| {
                tri.ids.iter().all(|&i| {
                    let [x, y] = field.points_mm[i];
                    let (x, y) = (x - 3., y - 4.);
                    let u = y.atan2(x) / FRAC_PI_4;
                    let rho = x.hypot(y);
                    ((rho - 1.).abs() < 1e-12 && (u - 1.).abs() < 1e-12)
                        || ((rho - 2.).abs() < 1e-12 && ((u - 1.).abs() - 1. / 7.).abs() < 1e-12)
                })
            })
            .unwrap();
        q[corner] = 1.;
        grid.x_mm[9] = 10.4;
        grid.y_mm[9] = 12.2;
        let mapped = project(&input, &field, &q, &grid, &mut || true).unwrap();
        let mut integral = 0.;
        for (j, y) in grid.y_mm.windows(2).enumerate() {
            for (i, x) in grid.x_mm.windows(2).enumerate() {
                let k = j * (grid.x_mm.len() - 1) + i;
                integral += mapped[k] * (x[1] - x[0]) * (y[1] - y[0]);
            }
        }
        // The projected outer radius is 5/3 mm. Each half-triangle has
        // base (5/3)/7 and height 2/3 mm. Without a split this loses area.
        assert!((integral - 10. / 63.).abs() < 1e-12, "{integral}");
    }

    #[test]
    fn rejects_missing_coverage_wrong_region_bad_data_and_cancellation() {
        let (mut input, mut grid) = sample();
        let mut field = input.solve().unwrap();
        let mut q = vec![1.; field.cells.len()];
        for stop in 1..=3 {
            let mut calls = 0;
            let result = project(&input, &field, &q, &grid, &mut || {
                calls += 1;
                calls != stop
            });
            assert_eq!(result.unwrap_err(), CANCELLED);
        }
        let check = |input: &Input, field: &Output, q: &[f64], grid: &Grid| {
            assert_eq!(
                project(input, field, q, grid, &mut || true).unwrap_err(),
                MISMATCH
            );
        };
        q[0] = f64::NAN;
        check(&input, &field, &q, &grid);
        q[0] = 1.;
        input.geometry.gap_mm = 0.1;
        check(&input, &field, &q, &grid);
        input.geometry.gap_mm = 0.;
        grid.region[0] = 0;
        check(&input, &field, &q, &grid);
        grid.region[0] = 4;
        field.cells.pop();
        q.pop();
        check(&input, &field, &q, &grid);
        grid.x_mm.resize(15000, 12.);
        assert_eq!(
            project(&input, &field, &q, &grid, &mut || true).unwrap_err(),
            BUDGET
        );
    }
}
