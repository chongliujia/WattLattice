//! Band-limited bipolar SPS with one primary-referred impedance per odd harmonic.
//! Here `Dab::series_h` and `Dab::series_ohm` describe only the external branch.
use num_complex::Complex64;
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI, SQRT_2, TAU};
use wl_physics::Dab;
use wl_types::{nonnegative, positive, Error, Result};

/// Window contribution at `order * frequency_hz`, excluding external components.
#[derive(Clone, Copy, Debug)]
pub struct Branch {
    pub order: u32,
    pub resistance_ohm: f64,
    pub leakage_h: f64,
}

#[derive(Clone, Debug)]
pub struct Point {
    pub phase_rad: f64,
    pub pin_w: f64,
    pub pout_w: f64,
    pub copper_w: f64,
    pub external_w: f64,
    pub rms_a: f64,
    /// Absolute peak of the retained harmonics only.
    pub peak_a: f64,
    pub balance_w: f64,
    /// Sine-reference RMS phasors [real, imaginary] at orders 1, 3, 5, 7.
    pub currents: Vec<[f64; 2]>,
}

impl Point {
    pub fn current_a(&self, theta_rad: f64) -> f64 {
        current_a(&self.currents, theta_rad)
    }
}

/// Reconstruct instantaneous primary current at electrical angle ωt.
pub fn current_a(currents: &[[f64; 2]], theta_rad: f64) -> f64 {
    SQRT_2
        * currents
            .iter()
            .enumerate()
            .map(|(i, &[re, im])| {
                let (sin, cos) = ((2 * i + 1) as f64 * theta_rad).sin_cos();
                re * sin + im * cos
            })
            .sum::<f64>()
}

struct Harmonic {
    n: f64,
    primary: f64,
    secondary: f64,
    admittance: Complex64,
    copper_r: f64,
}

impl Harmonic {
    /// Return the current phasor and independently measured secondary real power.
    fn sample(&self, phase: f64) -> (Complex64, f64) {
        let v2 = Complex64::from_polar(self.secondary, -self.n * phase);
        let current = (self.primary - v2) * self.admittance;
        (current, (v2.conj() * current).re)
    }
}

pub(super) fn validate_external(c: Dab, count: usize) -> Result<()> {
    positive(c.vin_v, "vin_v")?;
    positive(c.vout_v, "vout_v")?;
    positive(c.ratio, "ratio")?;
    positive(c.frequency_hz, "frequency_hz")?;
    nonnegative(c.series_h, "external inductance")?;
    nonnegative(c.series_ohm, "external resistance")?;
    if !(1..=4).contains(&count) {
        return Err(Error::Invalid("expected one to four odd DAB harmonics"));
    }
    Ok(())
}

fn prepare(c: Dab, branches: &[Branch]) -> Result<Vec<Harmonic>> {
    validate_external(c, branches.len())?;
    let secondary = c.ratio * c.vout_v;
    positive(secondary, "referred secondary voltage")?;
    let mut terms = Vec::with_capacity(branches.len());
    for (i, b) in branches.iter().enumerate() {
        if b.order != (2 * i + 1) as u32 {
            return Err(Error::Invalid(
                "expected successive odd orders starting at 1",
            ));
        }
        nonnegative(b.resistance_ohm, "winding resistance")?;
        nonnegative(b.leakage_h, "winding leakage inductance")?;
        let n = f64::from(b.order);
        let z = Complex64::new(
            b.resistance_ohm + c.series_ohm,
            TAU * n * c.frequency_hz * (b.leakage_h + c.series_h),
        );
        positive(z.norm(), "total series impedance")?;
        let admittance = z.finv();
        if !admittance.is_finite() {
            return Err(Error::Numerical("non-finite DAB admittance"));
        }
        let k = 2. * SQRT_2 / (PI * n);
        terms.push(Harmonic {
            n,
            primary: k * c.vin_v,
            secondary: k * secondary,
            admittance,
            copper_r: b.resistance_ohm,
        });
    }
    Ok(terms)
}

// Both power and current are short trigonometric sums. Find all their turning
// points instead of assuming monotonic power or sampling a peak on a fixed grid.
fn bisect(mut a: f64, mut b: f64, f: impl Fn(f64) -> f64) -> f64 {
    let sign = f(a).is_sign_positive();
    for _ in 0..80 {
        let mid = (a + b) * 0.5;
        if mid == a || mid == b {
            break;
        }
        let y = f(mid);
        if y == 0. {
            return mid;
        }
        if y.is_sign_positive() == sign {
            a = mid;
        } else {
            b = mid;
        }
    }
    if f(a).abs() <= f(b).abs() {
        a
    } else {
        b
    }
}

/// Isolate roots on (-1,1) by splitting at the derivative's roots. A missed
/// even-multiplicity zero cannot change the sign of the waveform derivative.
fn roots(p: &[f64]) -> Vec<f64> {
    if p.len() <= 1 {
        return Vec::new();
    }
    let derivative: Vec<_> = p
        .iter()
        .enumerate()
        .skip(1)
        .map(|(i, a)| *a * i as f64)
        .collect();
    let value = |t: f64| p.iter().rev().fold(0_f64, |v, &a| v.mul_add(t, a));
    let mut out = Vec::new();
    let mut a = -1.;
    let mut ya = value(a);
    for b in roots(&derivative).into_iter().chain([1.]) {
        let yb = value(b);
        if yb == 0. && b < 1. {
            out.push(b);
        } else if ya != 0. && yb != 0. && ya.is_sign_positive() != yb.is_sign_positive() {
            out.push(bisect(a, b, value));
        }
        a = b;
        ya = yb;
    }
    out
}

/// For Σ(a sin nθ + b cos nθ), find extrema over a half period. On the first
/// interval [-π/4, π/4], t = tan θ. Multiplying the derivative by (1+t²)^(7/2)
/// gives a polynomial of degree ≤ 7. The rows below are the real (even powers)
/// and imaginary (odd powers) coefficients of (1+jt)^n (1+t²)^((7-n)/2).
fn extrema(terms: &[[f64; 2]]) -> Vec<f64> {
    const BASIS: [[f64; 8]; 4] = [
        [1., 1., 3., 3., 3., 3., 1., 1.],
        [1., 3., -1., 5., -5., 1., -3., -1.],
        [1., 5., -9., -5., -5., -9., 5., 1.],
        [1., 7., -21., -35., 35., 21., -7., -1.],
    ];
    // Only the locations of the zeros matter. Keep intermediate polynomial
    // derivatives bounded even for a very large input admittance.
    let scale = terms.iter().flatten().fold(0_f64, |m, v| m.max(v.abs()));
    if scale == 0. {
        return vec![0.];
    }
    let mut p = [0.; 8];
    for (i, &[a, b]) in terms.iter().enumerate() {
        let n = (2 * i + 1) as f64;
        let weights = [a / scale, -b / scale];
        for (j, term) in p.iter_mut().enumerate() {
            *term += n * BASIS[i][j] * weights[j % 2];
        }
    }
    let mut angles: Vec<_> = roots(&p).into_iter().map(f64::atan).collect();
    angles.push(FRAC_PI_4);
    // On [π/4, 3π/4], t = cot θ stays bounded and reverses the coefficients.
    p.reverse();
    angles.extend(roots(&p).into_iter().rev().map(|t| FRAC_PI_2 - t.atan()));
    angles.push(3. * FRAC_PI_4);
    angles
}

pub(super) fn peak(currents: &[[f64; 2]]) -> f64 {
    extrema(currents)
        .into_iter()
        .map(|theta| current_a(currents, theta).abs())
        .fold(0., f64::max)
}

fn point(terms: &[Harmonic], external_r: f64, phase_rad: f64) -> Result<Point> {
    let mut currents = Vec::with_capacity(terms.len());
    let (mut pin_w, mut pout_w, mut copper_w, mut i2) = (0., 0., 0., 0.);
    for h in terms {
        let (i, power) = h.sample(phase_rad);
        currents.push([i.re, i.im]);
        pin_w += h.primary * i.re;
        pout_w += power;
        copper_w += h.copper_r * i.norm_sqr();
        i2 += i.norm_sqr();
    }
    let external_w = external_r * i2;
    let balance_w = pin_w - pout_w - copper_w - external_w;
    let peak_a = peak(&currents);
    if ![pin_w, pout_w, copper_w, external_w, i2, balance_w, peak_a]
        .iter()
        .all(|v| v.is_finite())
        || balance_w.abs() > 1e-7 * pin_w.abs().max(pout_w.abs()).max(1.)
    {
        return Err(Error::Numerical(
            "DAB harmonic non-finite or failed conservation",
        ));
    }
    Ok(Point {
        phase_rad,
        pin_w,
        pout_w,
        copper_w,
        external_w,
        rms_a: i2.sqrt(),
        peak_a,
        balance_w,
        currents,
    })
}

/// Positive phase means the secondary bridge lags the primary.
pub fn at_phase(c: Dab, branches: &[Branch], phase_rad: f64) -> Result<Point> {
    if !(-FRAC_PI_2..=FRAC_PI_2).contains(&phase_rad) {
        return Err(Error::Invalid("SPS phase outside [-π/2, π/2]"));
    }
    point(&prepare(c, branches)?, c.series_ohm, phase_rad)
}

/// First phase in [0, π/2] delivering the requested secondary power.
/// Interior maxima and descending segments are both admissible.
pub fn for_power(c: Dab, branches: &[Branch], target_w: f64) -> Result<Option<Point>> {
    nonnegative(target_w, "target_w")?;
    let terms = prepare(c, branches)?;
    // Apart from a positive common scale and a constant offset, Pout is
    // Σ (G cos nφ + B sin nφ)/n², with Y = G − jB.
    let shape: Vec<_> = terms
        .iter()
        .map(|h| {
            let y = h.admittance / h.n.powi(2);
            [-y.im, y.re]
        })
        .collect();
    let residual = |phase| terms.iter().map(|h| h.sample(phase).1).sum::<f64>() - target_w;
    let Some(phase) = first_phase(&shape, target_w, residual)? else {
        return Ok(None);
    };
    let p = point(&terms, c.series_ohm, phase)?;
    check_target(p.pout_w, target_w, c.vout_v * c.ratio, p.peak_a)?;
    Ok(Some(p))
}

pub(super) fn check_target(power: f64, target: f64, voltage: f64, peak_a: f64) -> Result<()> {
    let roundoff = 16. * f64::EPSILON * voltage * peak_a;
    if (power - target).abs() > (1e-12 * target.max(1.)).max(roundoff.min(1e-9)) {
        return Err(Error::Numerical("DAB harmonic target residual"));
    }
    Ok(())
}

/// First crossing of the target, including tangencies. Each row of shape
/// multiplies sin(nφ), cos(nφ) respectively. A DC offset only affects residual.
pub(super) fn first_phase(
    shape: &[[f64; 2]],
    target_w: f64,
    residual: impl Fn(f64) -> f64,
) -> Result<Option<f64>> {
    let tolerance = 1e-12 * target_w.max(1.);
    let mut a = 0.;
    let mut ya = residual(a);
    if ya.abs() <= tolerance {
        return Ok(Some(a));
    }
    for b in extrema(shape)
        .into_iter()
        .filter(|&x| x > 0. && x < FRAC_PI_2)
        .chain([FRAC_PI_2])
    {
        let yb = residual(b);
        if !ya.is_finite() || !yb.is_finite() {
            return Err(Error::Numerical("non-finite DAB harmonic power"));
        }
        if yb.abs() <= tolerance {
            return Ok(Some(b));
        }
        if ya.is_sign_positive() != yb.is_sign_positive() {
            return Ok(Some(bisect(a, b, residual)));
        }
        a = b;
        ya = yb;
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circuit() -> Dab {
        Dab {
            vin_v: 800.,
            vout_v: 320.,
            ratio: 2.,
            frequency_hz: 50_000.,
            series_h: 0.,
            series_ohm: 0.,
        }
    }

    fn branch(order: u32, resistance_ohm: f64, leakage_h: f64) -> Branch {
        Branch {
            order,
            resistance_ohm,
            leakage_h,
        }
    }

    fn close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() <= 1e-10 * expected.abs().max(1.),
            "{actual} != {expected}"
        );
    }

    #[test]
    fn fundamental_matches_ideal_power_and_sine_reference_in_both_directions() {
        let c = circuit();
        let branches = [branch(1, 0., 8e-6)];
        let k = 2. * SQRT_2 / PI;
        let v2 = c.ratio * c.vout_v;
        let x = TAU * c.frequency_hz * branches[0].leakage_h;
        for phase in [-FRAC_PI_2, -0.2, 0., 0.42, FRAC_PI_2] {
            let p = at_phase(c, &branches, phase).unwrap();
            let power = k * k * c.vin_v * v2 / x * phase.sin();
            close(p.pin_w, power);
            close(p.pout_w, power);
            close(p.peak_a, SQRT_2 * p.rms_a);
            close(
                p.current_a(0.),
                -SQRT_2 * k * (c.vin_v - v2 * phase.cos()) / x,
            );
            close(p.current_a(FRAC_PI_2), SQRT_2 * k * v2 * phase.sin() / x);
            if phase >= 0. {
                close(
                    for_power(c, &branches, power).unwrap().unwrap().phase_rad,
                    phase,
                );
            }
        }
        let matched = Dab { vout_v: 400., ..c };
        let p = for_power(matched, &branches, 0.).unwrap().unwrap();
        assert_eq!((p.phase_rad, p.rms_a, p.peak_a), (0., 0., 0.));
    }

    #[test]
    fn per_order_impedances_match_rl_harmonics_and_independent_time_averages() {
        let c = Dab {
            series_h: 1.3e-6,
            series_ohm: 0.02,
            ..circuit()
        };
        let branches = [
            branch(1, 0.11, 7.7e-6),
            branch(3, 0.26, 7.3e-6),
            branch(5, 0.33, 7.1e-6),
            branch(7, 0.42, 6.9e-6),
        ];
        for n in 1..=4 {
            let band = &branches[..n];
            for phase in [-FRAC_PI_2, -0.6, 0., 0.43, FRAC_PI_2] {
                let p = at_phase(c, band, phase).unwrap();
                let mut copper = 0.;
                for (h, &[re, im]) in band.iter().zip(&p.currents) {
                    let total = Dab {
                        series_h: c.series_h + h.leakage_h,
                        series_ohm: c.series_ohm + h.resistance_ohm,
                        ..c
                    };
                    let rms = crate::dab::harmonic_rms_a(total, phase, h.order).unwrap();
                    close(re.hypot(im), rms);
                    copper += h.resistance_ohm * rms.powi(2);
                }
                close(p.copper_w, copper);
                close(p.external_w, c.series_ohm * p.rms_a.powi(2));
                assert!(p.balance_w.abs() < 1e-9);
                let voltage = |theta: f64| {
                    band.iter()
                        .map(|h| {
                            let order = f64::from(h.order);
                            4. * (order * theta).sin() / (PI * order)
                        })
                        .sum::<f64>()
                };
                let (mut pin, mut pout, mut i2, mut peak) = (0., 0., 0., 0_f64);
                const N: i32 = 16384;
                for j in 0..N {
                    let theta = TAU * f64::from(j) / f64::from(N);
                    let i = p.current_a(theta);
                    pin += c.vin_v * voltage(theta) * i;
                    pout += c.ratio * c.vout_v * voltage(theta - phase) * i;
                    i2 += i * i;
                    peak = peak.max(i.abs());
                }
                close(pin / f64::from(N), p.pin_w);
                close(pout / f64::from(N), p.pout_w);
                close((i2 / f64::from(N)).sqrt(), p.rms_a);
                assert!(p.peak_a >= peak - 1e-10 && p.peak_a - peak < 1e-6 * peak);
            }
        }
    }

    #[test]
    fn signed_phasors_match_fourier_projection_of_the_switched_rl_waveform() {
        let c = circuit();
        let total = Dab {
            series_h: 8.5e-6,
            series_ohm: 0.175,
            ..c
        };
        let band = [1, 3, 5, 7].map(|n| branch(n, total.series_ohm, total.series_h));
        for phase in [-0.74, 0.57] {
            let switched = crate::dab::at_phase(total, phase).unwrap();
            let trace = crate::dab::waveform(total, &switched);
            let p = at_phase(c, &band, phase).unwrap();
            for (h, &[re, im]) in band.iter().zip(&p.currents) {
                let project = |(t, i): (f64, f64)| {
                    let (s, c) = (TAU * f64::from(h.order) * total.frequency_hz * t).sin_cos();
                    Complex64::new(s, c) * i
                };
                // Each switching interval is sampled in 64 equal steps, so
                // Simpson panels stay on one side of each voltage step.
                let coefficient = trace
                    .windows(3)
                    .step_by(2)
                    .map(|w| {
                        (w[2].0 - w[0].0) / 6.
                            * (project(w[0]) + 4. * project(w[1]) + project(w[2]))
                    })
                    .sum::<Complex64>()
                    * (SQRT_2 * total.frequency_hz);
                let error = (coefficient - Complex64::new(re, im)).norm();
                assert!(error < 1e-3, "order {}: {error} A", h.order);
            }
        }
    }

    #[test]
    fn finds_tangent_near_tangent_and_descending_only_targets() {
        let c = circuit();
        let band = [branch(1, 1.1, 8e-6)];
        let x = TAU * c.frequency_hz * band[0].leakage_h;
        let maximum = x.atan2(band[0].resistance_ohm);
        let top = at_phase(c, &band, maximum).unwrap().pout_w;
        close(
            for_power(c, &band, top).unwrap().unwrap().phase_rad,
            maximum,
        );
        assert!(for_power(c, &band, top + 0.001).unwrap().is_none());
        // Both solutions fit inside a 0.0001 rad interval away from grid nodes.
        let first = maximum - 1e-5;
        let target = at_phase(c, &band, first).unwrap().pout_w;
        let p = for_power(c, &band, target).unwrap().unwrap();
        close(p.phase_rad, first);
        close(p.pout_w, target);
        let resistive = [branch(1, 0.5, 0.)];
        let p = for_power(c, &resistive, 0.).unwrap().unwrap();
        close(p.phase_rad, (c.vout_v * c.ratio / c.vin_v).acos());
        assert!(p.copper_w > 0.);
    }

    #[test]
    fn returns_first_solution_on_a_multipeaked_seventh_order_curve() {
        let c = circuit();
        let band = [
            branch(1, 0., 1e-3),
            branch(3, 0., 1e-3),
            branch(5, 0., 1e-3),
            branch(7, 0., 1e-6),
        ];
        let target = at_phase(c, &band, 0.14).unwrap().pout_w;
        assert!(at_phase(c, &band, 0.).unwrap().pout_w < target);
        assert!(at_phase(c, &band, FRAC_PI_2).unwrap().pout_w < target);
        assert!(at_phase(c, &band, 5. * PI / 14.).unwrap().pout_w > target);
        close(
            for_power(c, &band, target).unwrap().unwrap().phase_rad,
            0.14,
        );
    }

    #[test]
    fn rejects_invalid_bands_nonpassive_elements_and_nonfinite_values() {
        let c = circuit();
        let h = branch(1, 0., 1e-6);
        for band in [
            vec![],
            vec![h; 5],
            vec![h, h],
            vec![h, branch(5, 0., 1e-6)],
            vec![branch(2, 1., 0.)],
            vec![branch(1, 0., 0.)],
            vec![branch(1, -1., 1e-6)],
            vec![branch(1, 1., -1e-6)],
            vec![branch(1, f64::INFINITY, 1e-6)],
            vec![branch(1, 1., f64::NAN)],
        ] {
            assert!(at_phase(c, &band, 0.).is_err());
            assert!(for_power(c, &band, 1.).is_err());
        }
        for bad in [
            Dab {
                series_h: -1e-9,
                ..c
            },
            Dab {
                series_ohm: -0.1,
                ..c
            },
            Dab { ratio: 0., ..c },
            Dab {
                vin_v: f64::NAN,
                ..c
            },
            Dab {
                frequency_hz: f64::MAX,
                ..c
            },
        ] {
            assert!(for_power(bad, &[h], 1.).is_err());
        }
        assert!(for_power(c, &[h], -1.).is_err());
        assert!(for_power(c, &[h], f64::NAN).is_err());
        assert!(at_phase(c, &[h], PI).is_err());
        assert!(at_phase(c, &[h], f64::NAN).is_err());
    }
}
