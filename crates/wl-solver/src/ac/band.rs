//! Direct solve for a complex symmetric nodal band with dense turn constraints.
//! Each row holds its upper nodal band followed by all turn columns. Eliminating
//! the nodes first confines fill to that pattern and the final dense Schur block.
use num_complex::Complex64 as C;
use wl_types::{Error, Result};

pub(super) struct Band {
    n: usize,
    width: usize,
    stride: usize,
    data: Vec<C>,
}

impl Band {
    pub(super) fn new(n: usize, bw: usize, border: usize) -> Result<Self> {
        if n == 0 {
            return Err(Error::Invalid("empty AC matrix"));
        }
        if n > 150_000 || bw > 150_000 || border > 128 {
            return Err(Error::MeshTooLarge);
        }
        let width = (bw + 1).min(n);
        let stride = width + border;
        // Check before converting the allocation size back to usize on wasm32.
        let count = (n + border) as u64 * stride as u64;
        if count * std::mem::size_of::<C>() as u64 > 160 * 1024 * 1024
            || n as u64 * (stride as u64).pow(2) > 1_400_000_000
        {
            return Err(Error::MeshTooLarge);
        }
        Ok(Self {
            n,
            width,
            stride,
            data: vec![C::ZERO; count as usize],
        })
    }

    /// Assemble one symmetric entry. Supply only one of (i, j) and (j, i).
    pub(super) fn add(&mut self, i: usize, j: usize, value: C) {
        let (r, c) = (i.min(j), i.max(j));
        let offset = if c < self.n {
            assert!(c - r < self.width, "AC entry outside nodal band");
            c - r
        } else {
            self.width + (c - self.n)
        };
        assert!(offset < self.stride, "AC turn index out of range");
        self.data[r * self.stride + offset] += value;
    }

    /// Set a zero gauge after assembly. The corresponding RHS must be zero.
    pub(super) fn pin(&mut self, idx: usize) {
        assert!(idx < self.n);
        for i in idx.saturating_sub(self.width - 1)..idx {
            self.data[i * self.stride + idx - i] = C::ZERO;
        }
        let start = self.stride * idx;
        self.data[start..start + self.stride].fill(C::ZERO);
        self.data[start] = C::ONE;
    }

    /// Unpivoted LDLᵀ for grounded passive K + jM. Transpose here is ordinary
    /// transpose. Conjugating a multiplier would change the diffusion equation.
    /// All right-hand sides share this one factorization.
    pub(super) fn solve_many<const K: usize>(
        mut self,
        rhs: &mut [Vec<C>; K],
        mut active: impl FnMut() -> bool,
    ) -> Result<()> {
        let (n, w, s) = (self.n, self.width, self.stride);
        let len = n + s - w;
        if K == 0 || rhs.iter().any(|b| b.len() != len) {
            return Err(Error::Invalid("AC right hand side size"));
        }
        for i in 0..len {
            if i % 32 == 0 && !active() {
                return Err(Error::Cancelled);
            }
            let (row, tail) = self.data[i * s..].split_at_mut(s);
            let (nodes, turns) = row.split_at_mut(w);
            let m = n.saturating_sub(i).min(w);
            let diag = if i < n { nodes[0] } else { turns[i - n] };
            let inv = diag.finv();
            if !inv.is_finite() || inv == C::ZERO {
                return Err(Error::Numerical("singular AC pivot"));
            }
            let b: [C; K] = std::array::from_fn(|j| rhs[j][i]);
            // Foils are spatially ordered. At early pivots many later turn
            // columns are still exactly zero, so skip those trailing updates.
            let used = turns
                .iter()
                .rposition(|&x| x != C::ZERO)
                .map_or(0, |j| j + 1);
            for j in 1..m {
                if nodes[j] == C::ZERO {
                    continue;
                }
                let multiplier = nodes[j] * inv;
                let target = &mut tail[(j - 1) * s..j * s];
                subtract(&mut target[..m - j], multiplier, &nodes[j..m]);
                subtract(&mut target[w..w + used], multiplier, &turns[..used]);
                for (column, pivot) in rhs.iter_mut().zip(b) {
                    column[i + j] -= multiplier * pivot;
                }
                nodes[j] = multiplier;
            }
            for j in (i + 1).saturating_sub(n)..used {
                if turns[j] == C::ZERO {
                    continue;
                }
                let multiplier = turns[j] * inv;
                let start = (n + j - i - 1) * s + w;
                subtract(
                    &mut tail[start + j..start + used],
                    multiplier,
                    &turns[j..used],
                );
                for (column, pivot) in rhs.iter_mut().zip(b) {
                    column[n + j] -= multiplier * pivot;
                }
                turns[j] = multiplier;
            }
            for (column, pivot) in rhs.iter_mut().zip(b) {
                column[i] = pivot * inv;
            }
        }

        // The forward substitution and diagonal scaling were folded into
        // elimination. The strict upper triangle now holds Lᵀ multipliers.
        for i in (0..len).rev() {
            if i % 256 == 0 && !active() {
                return Err(Error::Cancelled);
            }
            let (nodes, turns) = self.data[i * s..(i + 1) * s].split_at(w);
            for rhs in rhs.iter_mut() {
                let mut value = rhs[i];
                for j in 1..n.saturating_sub(i).min(w) {
                    value -= nodes[j] * rhs[i + j];
                }
                let first = (i + 1).saturating_sub(n);
                for (&a, &x) in turns[first..].iter().zip(&rhs[n + first..]) {
                    value -= a * x;
                }
                if !value.is_finite() {
                    return Err(Error::Numerical("non-finite AC solution"));
                }
                rhs[i] = value;
            }
        }
        Ok(())
    }
}

#[inline]
fn subtract(dst: &mut [C], factor: C, src: &[C]) {
    for (out, &v) in dst.iter_mut().zip(src) {
        *out -= factor * v;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reproduces_complex_solution_with_dense_turn_coupling_and_a_pinned_node() {
        for (n, bw, border) in [(1, 0, 1), (6, 1, 0), (7, 3, 3), (32, 5, 9)] {
            let size = n + border;
            let gauge = n / 2;
            let mut a = Band::new(n, bw, border).unwrap();
            let mut x: Vec<_> = (0..size)
                .map(|i| C::new((i as f64 + 1.0).recip(), i as f64 * 0.14))
                .collect();
            x[gauge] = C::ZERO;
            let mut rhs = vec![C::ZERO; size];
            for i in 0..size {
                for j in i..size {
                    if j < n && j - i > bw {
                        continue;
                    }
                    let v = if i == j {
                        C::new(size as f64, 3.0)
                    } else {
                        C::new((i as f64 - j as f64) / size as f64, 0.17)
                    };
                    a.add(j, i, v);
                    rhs[i] += v * x[j];
                    if i != j {
                        rhs[j] += v * x[i];
                    }
                }
            }
            a.pin(gauge);
            rhs[gauge] = C::ZERO;
            let mut batch = [rhs];
            a.solve_many(&mut batch, || true).unwrap();
            let [rhs] = batch;
            for (value, expected) in rhs.iter().zip(x) {
                assert!((*value - expected).norm() < 1e-12);
            }
        }
    }

    #[test]
    fn independent_rhs_share_one_elimination() {
        let matrix = || {
            let mut a = Band::new(3, 1, 2).unwrap();
            for i in 0..5 {
                a.add(i, i, C::new(3., 0.5));
                if i < 4 {
                    a.add(i, i + 1, C::new(-0.8, 0.2));
                }
            }
            a.add(0, 4, C::new(0., -0.5));
            a
        };
        let mut batch = [vec![C::ZERO; 5], vec![C::ZERO; 5]];
        batch[0][3] = C::ONE;
        batch[1][4] = C::new(2., -4.);
        let independent = batch.clone().map(|b| {
            let mut one = [b];
            matrix().solve_many(&mut one, || true).unwrap();
            let [x] = one;
            x
        });
        matrix().solve_many(&mut batch, || true).unwrap();
        assert_eq!(batch, independent);
        assert_ne!(batch[0], batch[1]);
        batch[1].pop();
        assert!(matches!(
            matrix().solve_many(&mut batch, || true),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn rejects_over_budget_bad_input_and_singular_systems() {
        for args in [
            (usize::MAX, 1, 0),
            (8, usize::MAX, 0),
            (8, 1, 129),
            (150_000, 70, 0),
            (50_000, 160, 20),
        ] {
            assert!(matches!(
                Band::new(args.0, args.1, args.2),
                Err(Error::MeshTooLarge)
            ));
        }
        let a = Band::new(2, 1, 1).unwrap();
        assert!(matches!(
            a.solve_many(&mut [vec![C::ZERO; 2]], || true),
            Err(Error::Invalid(_))
        ));
        for pivot in [C::ZERO, C::new(f64::NAN, 0.)] {
            let mut a = Band::new(1, 0, 0).unwrap();
            a.add(0, 0, pivot);
            assert!(matches!(
                a.solve_many(&mut [vec![C::ONE]], || true),
                Err(Error::Numerical(_))
            ));
        }
    }

    #[test]
    fn cancel_during_factorization() {
        let mut a = Band::new(65, 0, 0).unwrap();
        for i in 0..65 {
            a.add(i, i, C::ONE);
        }
        let mut calls = 0;
        assert_eq!(
            a.solve_many(&mut [vec![C::ONE; 65]], || {
                calls += 1;
                calls < 2
            }),
            Err(Error::Cancelled)
        );
    }
}
