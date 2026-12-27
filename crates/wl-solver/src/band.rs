//! Upper-band Cholesky for a small SPD grid. Row i stores A[i,i..=i+bw].
use wl_types::{Error, Result};

pub(super) struct Band {
    stride: usize,
    a: Vec<f64>,
}

impl Band {
    pub fn new(n: usize, bw: usize) -> Result<Self> {
        // Bound memory and factorization work before allocating user-sized arrays.
        // Use a wide product even on wasm32.
        if n > 100_000 || bw > 256 || (n as u64) * (bw as u64) * (bw as u64) > 600_000_000 {
            return Err(Error::MeshTooLarge);
        }
        Ok(Self {
            stride: bw + 1,
            a: vec![0.0; n * (bw + 1)],
        })
    }

    pub fn edge(&mut self, i: usize, j: usize, k: f64) {
        debug_assert!(i < j && j - i < self.stride);
        self.a[i * self.stride] += k;
        self.a[j * self.stride] += k;
        self.a[i * self.stride + j - i] -= k;
    }

    pub fn solve_grounded(mut self, b: &mut [f64]) -> Result<()> {
        // Remove the constant nullspace by prescribing Az(0,0) = 0.
        let s = self.stride;
        self.a[..s].fill(0.0);
        self.a[0] = 1.0;
        b[0] = 0.0;
        self.solve(b)
    }

    /// Add one entry of an element's upper triangle after Dirichlet elimination.
    pub fn add(&mut self, i: usize, j: usize, entry: f64) {
        debug_assert!(i <= j && j - i < self.stride);
        self.a[i * self.stride + j - i] += entry;
    }

    pub fn solve(mut self, b: &mut [f64]) -> Result<()> {
        let s = self.stride;
        for i in 0..b.len() {
            let m = s.min(b.len() - i);
            let (head, tail) = self.a.split_at_mut((i + 1) * s);
            let row = &mut head[i * s..i * s + m];
            let diag = row[0].sqrt();
            if !diag.is_finite() || diag <= 0.0 {
                return Err(Error::Numerical("singular magnetic stiffness"));
            }
            row[0] = diag;
            for x in &mut row[1..] {
                *x /= diag;
            }
            b[i] /= diag;
            for j in 1..m {
                let u = row[j];
                b[i + j] -= u * b[i];
                let dst = &mut tail[(j - 1) * s..(j - 1) * s + m - j];
                for (v, r) in dst.iter_mut().zip(&row[j..]) {
                    *v -= u * r;
                }
            }
        }
        for i in (0..b.len()).rev() {
            let row = &self.a[i * s..i * s + s.min(b.len() - i)];
            let rhs = row[1..]
                .iter()
                .zip(&b[i + 1..])
                .map(|(u, x)| u * x)
                .sum::<f64>();
            b[i] = (b[i] - rhs) / row[0];
        }
        Ok(())
    }
}
