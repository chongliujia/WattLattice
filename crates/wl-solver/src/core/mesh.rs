//! Conforming P1 mesh for a constant-width rounded frame. Coordinates in metres.
use std::f64::consts::FRAC_PI_2;
use wl_types::{nonnegative, positive, Error, Result};

#[derive(Debug, Clone, Copy)]
pub struct Profile {
    pub window: [f64; 2],
    pub radius: f64,
    pub wall: f64,
    /// Full-width cut at the midpoint of the right straight leg.
    pub gap: f64,
    pub step: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boundary {
    Inner,
    Free,
    Outer,
}
#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub ids: [usize; 3],
    pub air: bool,
}
#[derive(Debug)]
pub struct Mesh {
    pub points: Vec<[f64; 2]>,
    pub boundaries: Vec<Boundary>,
    pub cells: Vec<Cell>,
}

#[derive(Clone, Copy)]
enum Span {
    Arc {
        center: [f64; 2],
        quarter: usize,
    },
    Line {
        from: [f64; 2],
        to: [f64; 2],
        normal: [f64; 2],
        air: bool,
    },
}

impl Span {
    fn segments(self, r: f64, step: f64) -> usize {
        match self {
            // Shorter chords reduce the polygonal boundary error on tight bends.
            Self::Arc { .. } => ((2. * FRAC_PI_2 * r / step).ceil() as usize).max(4),
            Self::Line {
                from: [x, y],
                to: [u, v],
                ..
            } => (((u - x).hypot(v - y) / step).ceil() as usize).max(1),
        }
    }
    fn point(self, r: f64, t: f64) -> [f64; 2] {
        match self {
            Self::Arc {
                center: [x, y],
                quarter,
            } => {
                let (s, c) = ((quarter as f64 + t) * FRAC_PI_2).sin_cos();
                [x + r * c, y + r * s]
            }
            Self::Line {
                from: [x, y],
                to: [u, v],
                normal: [a, b],
                ..
            } => [x + t * (u - x) + a * r, y + t * (v - y) + b * r],
        }
    }
}

// Connect two oriented chains with different point counts. No hanging nodes
// occur between layers, including through the gap and around the periodic seam.
fn stitch(cells: &mut Vec<Cell>, inner: &[usize], outer: &[usize], air: bool) {
    let (m, n) = (inner.len() - 1, outer.len() - 1);
    let (mut i, mut j) = (0, 0);
    while i < m || j < n {
        let (a, b) = (inner[i], outer[j]);
        let c = if j == n || (i < m && (2 * i + 1) * n <= (2 * j + 1) * m) {
            i += 1;
            inner[i]
        } else {
            j += 1;
            outer[j]
        };
        cells.push(Cell {
            ids: [a, b, c],
            air,
        });
    }
}
impl Profile {
    pub fn mesh(self) -> Result<Mesh> {
        let [w, h] = self.window;
        for x in [w, h, self.wall, self.radius, self.step] {
            positive(x, "core dimension")?;
        }
        nonnegative(self.gap, "air gap")?;
        let (a, b) = (0.5 * w - self.radius, 0.5 * h - self.radius);
        if a < 0. || b < 0. {
            return Err(Error::Invalid("corner radius exceeds half of window"));
        }
        if self.gap > 0. && self.gap >= 2. * b {
            return Err(Error::Invalid("air gap requires a longer straight leg"));
        }
        let mut spans = Vec::new();
        let centers = [[a, b], [-a, b], [-a, -b], [a, -b]];
        for (quarter, normal) in [[0., 1.], [-1., 0.], [0., -1.], [1., 0.]]
            .into_iter()
            .enumerate()
        {
            let from = centers[quarter];
            let to = centers[(quarter + 1) % 4];
            spans.push(Span::Arc {
                center: from,
                quarter,
            });
            if from == to {
                continue;
            }
            if quarter == 3 && self.gap > 0. {
                let lo = [a, -self.gap * 0.5];
                let hi = [a, self.gap * 0.5];
                for (from, to, air) in [(from, lo, false), (lo, hi, true), (hi, to, false)] {
                    spans.push(Span::Line {
                        from,
                        to,
                        normal,
                        air,
                    });
                }
            } else {
                spans.push(Span::Line {
                    from,
                    to,
                    normal,
                    air: false,
                });
            }
        }
        // Conservative upper bound before reserving any mesh-sized storage.
        let n = ((self.wall / self.step).ceil() as usize).max(3);
        let count = spans
            .iter()
            .map(|s| s.segments(self.radius + self.wall, self.step))
            .fold(0usize, usize::saturating_add);
        if n > 96 || count.saturating_mul(n + 1) > 60_000 {
            return Err(Error::MeshTooLarge);
        }
        let mut mesh = Mesh {
            points: vec![],
            boundaries: vec![],
            cells: vec![],
        };
        let mut prev: Vec<Vec<usize>> = vec![];
        for k in 0..=n {
            let r = self.radius + self.wall * (k as f64 / n as f64);
            let boundary = if k == 0 {
                Boundary::Inner
            } else if k == n {
                Boundary::Outer
            } else {
                Boundary::Free
            };
            let start = mesh.points.len();
            let mut paths = Vec::new();
            for (idx, &span) in spans.iter().enumerate() {
                let segments = span.segments(r, self.step);
                let mut path = Vec::with_capacity(segments + 1);
                for i in 0..segments {
                    path.push(mesh.points.len());
                    mesh.points.push(span.point(r, i as f64 / segments as f64));
                    mesh.boundaries.push(boundary);
                }
                path.push(if idx + 1 == spans.len() {
                    start
                } else {
                    mesh.points.len()
                });
                if k > 0 {
                    stitch(
                        &mut mesh.cells,
                        &prev[idx],
                        &path,
                        matches!(span, Span::Line { air: true, .. }),
                    );
                }
                paths.push(path);
            }
            prev = paths;
        }
        Ok(mesh)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conforming_and_oriented() {
        let profile = Profile {
            window: [0.022, 0.1],
            radius: 0.006,
            wall: 0.03,
            step: 0.0025,
            gap: 0.0005,
        };
        let mesh = profile.mesh().unwrap();
        let mut edges = std::collections::BTreeMap::new();
        let mut gap = 0.;
        for tri in &mesh.cells {
            let [[x, y], [u, v], [a, b]] = tri.ids.map(|i| mesh.points[i]);
            let area = 0.5 * ((u - x) * (b - y) - (v - y) * (a - x));
            assert!(area > 0.);
            if tri.air {
                gap += area;
            }
            for i in 0..3 {
                let (p, q) = (tri.ids[i], tri.ids[(i + 1) % 3]);
                *edges.entry((p.min(q), p.max(q))).or_insert(0) += 1;
            }
        }
        assert!((gap - profile.wall * profile.gap).abs() < 1e-15);
        for ((i, j), count) in edges {
            if count == 1 {
                assert_ne!(mesh.boundaries[i], Boundary::Free);
                assert_eq!(mesh.boundaries[i], mesh.boundaries[j]);
            } else {
                assert_eq!(count, 2);
            }
        }
        assert!(Profile {
            radius: 0.05,
            ..profile
        }
        .mesh()
        .is_err());
        assert!(Profile {
            step: 1e-12,
            ..profile
        }
        .mesh()
        .is_err());
    }
}
