//! Sequential design for a single geometric variable. The response surface
//! proposes gaps only. All reported currents must be re-solved from the FE field.
use wl_physics::Dab;
use wl_solver::dab::Target;

#[derive(Clone, Copy, Debug)]
pub struct Load {
    pub vin_v: f64,
    pub vout_v: f64,
    pub frequency_hz: f64,
    pub turns_ratio: f64,
    pub target_w: f64,
    pub limit_a: f64,
}
#[derive(Clone, Copy, Debug)]
pub struct Proposal {
    pub gap_mm: f64,
    pub leakage_uh: f64,
    pub explore: bool,
}

// A linear trend plus a zero-mean Gaussian process for the remaining curvature.
// Inputs are mapped to [0,1]. Matérn 3/2 kernel with normalized length 0.25.
fn kernel(x: f64, y: f64) -> f64 {
    let s = (x - y).abs() * 4. * 3f64.sqrt();
    (1. + s) * (-s).exp()
}
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(u, v)| u * v).sum()
}
struct Surface {
    x: Vec<f64>,
    lower: Vec<Vec<f64>>,
    target: Vec<f64>,
    intercept: f64,
    slope: f64,
}
impl Surface {
    fn forward(&self, mut values: Vec<f64>) -> Vec<f64> {
        for (i, row) in self.lower.iter().enumerate() {
            values[i] = (values[i] - dot(&row[..i], &values[..i])) / row[i];
        }
        values
    }
    fn fit(x: Vec<f64>, y: &[f64]) -> Result<Self, String> {
        let n = x.len();
        let mean = x.iter().sum::<f64>() / n as f64;
        let slope = x.iter().zip(y).map(|(a, b)| (a - mean) * b).sum::<f64>()
            / x.iter().map(|a| (a - mean).powi(2)).sum::<f64>();
        let intercept = y.iter().sum::<f64>() / n as f64 - slope * mean;
        let mut lower = vec![vec![0.; n]; n];
        for i in 0..n {
            for j in 0..=i {
                let value = kernel(x[i], x[j]) - dot(&lower[i][..j], &lower[j][..j]);
                lower[i][j] = if i == j {
                    (value + 1e-9).sqrt()
                } else {
                    value / lower[j][j]
                };
                if !lower[i][j].is_finite() {
                    return Err("漏感拟合失败，请检查间距".into());
                }
            }
        }
        let residual = x
            .iter()
            .zip(y)
            .map(|(a, b)| b - intercept - slope * a)
            .collect();
        let mut surface = Self {
            x,
            lower,
            target: vec![],
            intercept,
            slope,
        };
        surface.target = surface.forward(residual);
        Ok(surface)
    }
    fn predict(&self, x: f64) -> (f64, f64) {
        let v = self.forward(self.x.iter().map(|t| kernel(x, *t)).collect());
        (
            self.intercept + self.slope * x + dot(&v, &self.target),
            (1. - dot(&v, &v)).max(0.).sqrt(),
        )
    }
}

/// Input rows are (gap_mm, measured-by-FEM leakage_uh). Every third proposal
/// goes to a less sampled region. Others prioritize feasible low RMS designs.
pub fn propose(rows: &[(f64, f64)], load: Load, round: usize) -> Result<Proposal, String> {
    if !(2..64).contains(&rows.len())
        || rows
            .iter()
            .any(|(x, y)| !x.is_finite() || *x < 0. || !y.is_finite() || *y <= 0.)
    {
        return Err("需要 2 至 63 个有效间距样本".into());
    }
    let low = rows.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let high = rows.iter().map(|p| p.0).fold(0., f64::max);
    let range = high - low;
    if !(0.01..=1e6).contains(&range) {
        return Err("可搜索的间距范围不足".into());
    }
    let normalize = |x: f64| (x - low) / range;
    let model = Surface::fit(
        rows.iter().map(|p| normalize(p.0)).collect(),
        &rows.iter().map(|p| p.1).collect::<Vec<_>>(),
    )?;
    let explore = round % 3 == 2;
    let mut best_score = f64::INFINITY;
    let mut next = None;
    let count = (range * 100.).ceil().min(1024.) as usize;
    for i in 0..=count {
        let gap_mm = ((low + range * i as f64 / count as f64) * 100.).round() / 100.;
        if gap_mm < low || gap_mm > high || rows.iter().any(|p| (p.0 - gap_mm).abs() < 1e-8) {
            continue;
        }
        let (leakage_uh, spread) = model.predict(normalize(gap_mm));
        if leakage_uh <= 0. || !leakage_uh.is_finite() {
            continue;
        }
        let circuit = Dab {
            vin_v: load.vin_v,
            vout_v: load.vout_v,
            ratio: load.turns_ratio,
            frequency_hz: load.frequency_hz,
            series_h: leakage_uh * 1e-6,
            series_ohm: 0.,
        };
        let score = if explore {
            -spread
        } else {
            let (status, target) = wl_analysis::screen(circuit, load.target_w, load.limit_a)
                .map_err(|e| e.to_string())?;
            match target {
                Target::Solved(p) if status == "PASS" => p.rms_a / load.limit_a,
                Target::Solved(p) => 2. + (p.peak_a - load.limit_a) / p.peak_a,
                Target::NoBracket { .. } => 4. - spread,
            }
        };
        if score < best_score {
            best_score = score;
            next = Some(Proposal {
                gap_mm,
                leakage_uh,
                explore,
            });
        }
    }
    next.ok_or_else(|| "候选间距已穷尽".to_string())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interpolates_training_data_and_has_more_uncertainty_interior() {
        let model = Surface::fit(vec![0., 0.2, 1.], &[1., 1.6, 4.3]).unwrap();
        let (y, s) = model.predict(0.2);
        assert!((y - 1.6).abs() < 1e-6);
        assert!(s < 1e-3 && model.predict(0.6).1 > 0.5);
    }
}
