//! Core screening and material laws. The short-circuit air window has no core field.
use serde::{Deserialize, Serialize};
use wl_physics::MU_0;

pub const CATALOG: &str = include_str!("../catalog.json");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub schema: String,
    pub material: String,
    pub turns: u32,
    pub area_mm2: f64,
    pub mass_kg: f64,
    pub volts: f64,
    pub frequency_hz: f64,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub peak_mt: f64,
    pub specific_w_kg: Option<f64>,
    pub loss_w: Option<f64>,
    pub status: &'static str,
    pub bh: Vec<(f64, f64)>,
    pub loss_curve: Vec<(f64, f64)>,
    pub h_at_peak_a_m: Option<f64>,
}

// NETL EPCOS N87, Eq. 3 and Table 3. 850 Hz fit, no hysteresis.
// Limit the sampled curve to +/- 300 A/m within the measured loop.
fn n87_mt(h: f64) -> f64 {
    const TERMS: [(f64, f64, f64); 4] = [
        (0.616043844651630, 176.000246482166, 1.0),
        (-0.112194382351634, 62.8368237823821, 1.14154517453573),
        (0.187132470680515, 234.277066144063, 2.19358702117813),
        (0.320513717783709, 85.2674214364020, 2.40337698688833),
    ];
    let mu = TERMS.iter().fold(MU_0, |mu, (m, hk, n)| {
        mu + (m / hk) / (1. + (h / hk).abs().powf(*n))
    });
    1e3 * h * mu
}

/// Positive branch of the 850 Hz fit for isotropic magnetostatic calculations.
/// Reject unsupported H instead of extending the data into saturation.
pub fn n87_b_t(h_a_m: f64) -> Option<f64> {
    (0.0..=300.0).contains(&h_a_m).then(|| n87_mt(h_a_m) * 1e-3)
}

// NETL Eq. 5 and Table 5, symmetric triangular flux at near room temperature.
fn n87_wkg(f_hz: f64, peak_mt: f64) -> f64 {
    8.13979798102726e-6 * f_hz.powf(1.72243554136948) * (peak_mt * 1e-3).powf(2.09754521642878)
}

/// Near-room N87 screening range for symmetric triangular flux.
/// Evaluate the measured fit only in the same range as the core report.
pub fn n87_specific_w_kg(f_hz: f64, peak_mt: f64) -> Option<f64> {
    ((10_000.0..=200_000.0).contains(&f_hz) && (15.0..=60.0).contains(&peak_mt))
        .then(|| n87_wkg(f_hz, peak_mt))
}

fn inverse(curve: &[(f64, f64)], b: f64) -> Option<f64> {
    let pair = curve.windows(2).find(|p| p[0].1 <= b && b <= p[1].1)?;
    let (x, y) = pair[0];
    Some(x + (b - y) * (pair[1].0 - x) / (pair[1].1 - y))
}

pub fn evaluate(input: &Input) -> Result<Report, String> {
    if input.schema != "wl.core.v1" || !matches!(input.material.as_str(), "N87" | "N97") {
        return Err("unsupported core study".into());
    }
    if !(1..=1000).contains(&input.turns)
        || !(1.0..=1e6).contains(&input.area_mm2)
        || !(0.001..=1e5).contains(&input.mass_kg)
        || !(1.0..=1e6).contains(&input.volts)
        || !(1.0..=1e7).contains(&input.frequency_hz)
    {
        return Err("invalid core dimensions or excitation".into());
    }
    // Ideal bipolar primary winding voltage, half-cycle integral divided by 2.
    let peak_mt =
        1e9 * input.volts / (4. * input.frequency_hz * f64::from(input.turns) * input.area_mm2);
    let mut r = Report {
        peak_mt,
        specific_w_kg: None,
        loss_w: None,
        status: "REFERENCE_ONLY",
        bh: vec![],
        loss_curve: vec![],
        h_at_peak_a_m: None,
    };
    if input.material == "N87" {
        r.bh = (-150..=150)
            .map(|i| {
                let h = f64::from(i) * 2.;
                (h, n87_mt(h))
            })
            .collect();
        r.h_at_peak_a_m = inverse(&r.bh, peak_mt);
        r.status = "OUT_OF_RANGE";
        // Deliberately narrow screening domain within Fig. 11(b).
        if (10_000.0..=200_000.0).contains(&input.frequency_hz) {
            r.loss_curve = (15..=60)
                .map(|v| {
                    let b = f64::from(v);
                    (b, n87_wkg(input.frequency_hz, b))
                })
                .collect();
            if let Some(wkg) = n87_specific_w_kg(input.frequency_hz, peak_mt) {
                r.specific_w_kg = Some(wkg);
                r.loss_w = Some(wkg * input.mass_kg);
                r.status = "ESTIMATE";
            }
        }
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Input {
        Input {
            schema: "wl.core.v1".into(),
            material: "N87".into(),
            turns: 20,
            area_mm2: 4000.,
            mass_kg: 3.2,
            volts: 800.,
            frequency_hz: 50000.,
        }
    }
    #[test]
    fn reference_units_and_curve() {
        let r = evaluate(&sample()).unwrap();
        assert!((r.peak_mt - 50.).abs() < 1e-10);
        assert!((r.specific_w_kg.unwrap() - 1.8850259179820823).abs() < 1e-10);
        assert!((r.loss_w.unwrap() - 6.03208293754).abs() < 1e-8);
        assert!(r.bh.windows(2).all(|p| p[1].1 > p[0].1));
        assert_eq!(n87_mt(-100.), -n87_mt(100.));
        assert!((n87_mt(r.h_at_peak_a_m.unwrap()) - 50.).abs() < 0.1);
        assert!(n87_mt(300.) > 420. && n87_mt(300.) < 465.);
    }
    #[test]
    fn no_extrapolation_or_material_substitution() {
        let mut s = sample();
        s.area_mm2 = 500.;
        let r = evaluate(&s).unwrap();
        assert_eq!(r.status, "OUT_OF_RANGE");
        assert!(r.loss_w.is_none());
        s.material = "N97".into();
        s.area_mm2 = 4000.;
        let r = evaluate(&s).unwrap();
        assert!(r.bh.is_empty() && r.loss_w.is_none());
        s.turns = 0;
        assert!(evaluate(&s).is_err());
    }
}
