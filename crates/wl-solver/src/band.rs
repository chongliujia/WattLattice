//! Upper-band Cholesky for a small SPD grid. Row i stores A[i,i..=i+bw].
use wl_types::{Error, Result};

pub(super) struct Band {
    stride: usize,
    a: Vec<f64>,
}

/// Only a fully factored matrix can be used for repeated right hand sides.
pub(super) struct Cholesky(Band);

impl Band {
    pub fn new(n: usize, bw: usize) -> Result<Self> {
        Self::allocate(n, bw, 600_000_000)
    }

    /// Larger factorization budget for a single reusable thermal matrix.
    pub fn thermal(n: usize, bw: usize) -> Result<Self> {
        Self::allocate(n, bw, 900_000_000)
    }

    fn allocate(n: usize, bw: usize, max_work: u64) -> Result<Self> {
        // Bound memory and factorization work before allocating user-sized arrays.
        // Use a wide product even on wasm32.
        if n > 100_000
            || bw > 256
            || n * (bw + 1) > 8_000_000
            || (n as u64) * (bw as u64) * (bw as u64) > max_work
        {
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

    pub fn solve(self, b: &mut [f64]) -> Result<()> {
        self.factor_and_solve(b, &mut || true).map(drop)
    }

    /// Eliminate the first right hand side together with the matrix, in place.
    pub fn factor_and_solve(
        mut self,
        b: &mut [f64],
        active: &mut dyn FnMut() -> bool,
    ) -> Result<Cholesky> {
        let s = self.stride;
        debug_assert_eq!(b.len() * s, self.a.len());
        for i in 0..b.len() {
            if i % 32 == 0 && !active() {
                return Err(Error::Cancelled);
            }
            let m = s.min(b.len() - i);
            let (head, tail) = self.a.split_at_mut((i + 1) * s);
            let row = &mut head[i * s..i * s + m];
            let diag = row[0].sqrt();
            if !diag.is_finite() || diag <= 0.0 {
                return Err(Error::Numerical("singular stiffness matrix"));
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
        let factor = Cholesky(self);
        factor.backward(b, active)?;
        Ok(factor)
    }
}

impl Cholesky {
    /// Replay just the forward substitutions of factor_and_solve, in the
    /// same order. This leaves the factor intact even on cancellation.
    pub fn solve(&self, b: &mut [f64], active: &mut dyn FnMut() -> bool) -> Result<()> {
        let s = self.0.stride;
        debug_assert_eq!(b.len() * s, self.0.a.len());
        for i in 0..b.len() {
            if i % 32 == 0 && !active() {
                return Err(Error::Cancelled);
            }
            let row = &self.0.a[i * s..i * s + s.min(b.len() - i)];
            b[i] /= row[0];
            for j in 1..row.len() {
                b[i + j] -= row[j] * b[i];
            }
        }
        self.backward(b, active)
    }

    fn backward(&self, b: &mut [f64], active: &mut dyn FnMut() -> bool) -> Result<()> {
        let s = self.0.stride;
        for i in (0..b.len()).rev() {
            if i % 256 == 0 && !active() {
                return Err(Error::Cancelled);
            }
            let row = &self.0.a[i * s..i * s + s.min(b.len() - i)];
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
