//! Dense SPD Schur complement of the voltage-source-constrained MNA system.
//! Small circuits only. Factorizations are counted against the work budget.
use super::{topology::Basis, Branch, Kind::Transformer, Result, Vector, N};

impl Branch {
    /// Generalized voltage conjugate to this branch's current. The ideal
    /// transformer has no hidden storage: is = -n ip, vl = vp - n vs.
    pub(super) fn voltage(&self, v: &Vector) -> f64 {
        let primary = v[self.a] - v[self.b];
        match self.kind {
            Transformer { c, d, ratio, .. } => primary - ratio * (v[c] - v[d]),
            _ => primary,
        }
    }

    pub(super) fn inject(&self, i: f64, kcl: &mut Vector) {
        kcl[self.a] += i;
        kcl[self.b] -= i;
        if let Transformer { c, d, ratio, .. } = self.kind {
            kcl[c] -= ratio * i;
            kcl[d] += ratio * i;
        }
    }
}

#[derive(Default)]
pub(super) struct Matrix {
    values: Vec<f64>,
    work: u64,
}

pub(super) const MAX_WORK: u64 = 4_000_000_000;

pub(super) fn cost(n: usize, count: usize) -> u64 {
    (n * n * n + 40 * count) as u64
}

impl Matrix {
    pub fn clear(&mut self, basis: &Basis, count: usize) -> Result<()> {
        let n = basis.size;
        self.work += cost(n, count);
        if self.work > MAX_WORK {
            return Err("瞬态矩阵运算量超出预算，请缩短仿真时长或简化网络".into());
        }
        self.values.resize(n * n, 0.);
        self.values.fill(0.);
        Ok(())
    }

    pub fn stamp(&mut self, basis: &Basis, branch: Branch, g: f64) {
        if g == 0. {
            return;
        }
        let n = basis.size;
        let mut add = |a: usize, b: usize, gain: f64| {
            let i = basis.map[a];
            let j = basis.map[b];
            if i < n && j < n {
                self.values[i * n + j] += gain;
            }
        };
        if let Transformer { c, d, ratio, .. } = branch.kind {
            let q = [(branch.a, 1.), (branch.b, -1.), (c, -ratio), (d, ratio)];
            for (i, x) in q {
                for (j, y) in q {
                    add(i, j, g * x * y);
                }
            }
        } else if basis.map[branch.a] != basis.map[branch.b] {
            add(branch.a, branch.a, g);
            add(branch.b, branch.b, g);
            add(branch.a, branch.b, -g);
            add(branch.b, branch.a, -g);
        }
    }

    /// Solve G δv = -KCL on the free supernodes. Diagonal-relative
    /// pivot checks catch both exact singularities and near cancellation.
    pub fn solve(&mut self, basis: &Basis, kcl: &Vector, nodes: usize) -> Result<Vector> {
        let n = basis.size;
        let a = &mut self.values;
        let mut x = [0.; N];
        for (&row, &value) in basis.map.iter().zip(kcl).take(nodes) {
            x[row] -= value;
        }
        x[N - 1] = 0.;
        for i in 0..n {
            let row = i * n;
            for j in 0..=i {
                let mut value = a[row + j];
                for k in 0..j {
                    value -= a[row + k] * a[j * n + k];
                }
                if i == j {
                    if !value.is_finite() || value <= 1e-15 * a[row + i].abs() {
                        return Err("瞬态矩阵奇异或病态，请检查变压器两侧回路、阻抗与步长".into());
                    }
                    a[row + i] = value.sqrt();
                } else {
                    a[row + j] = value / a[j * n + j];
                    x[i] -= a[row + j] * x[j];
                }
            }
            x[i] /= a[row + i];
        }
        for i in (0..n).rev() {
            for j in i + 1..n {
                x[i] -= a[j * n + i] * x[j];
            }
            x[i] /= a[i * n + i];
        }
        let mut result = [0.; N];
        basis.lift(&x, &mut result, nodes);
        Ok(result)
    }
}
