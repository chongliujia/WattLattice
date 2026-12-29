//! Rigid-bus, bipolar SPS. Phase in radians, positive when the secondary lags.
use std::f64::consts::{FRAC_PI_2, PI, SQRT_2, TAU};
use wl_physics::Dab;
use wl_types::{nonnegative, Error, Result};

pub mod impedance;
pub mod ports;
pub mod zvs;

#[derive(Debug, Clone, Copy)]
pub struct Point {
    pub phase_rad: f64,
    pub pin_w: f64,
    pub pout_w: f64,
    pub loss_w: f64,
    pub peak_a: f64,
    pub rms_a: f64,
    pub closure_a: f64,
    pub balance_w: f64,
    /// Primary current at the start, internal edge and end of the first half-cycle.
    pub edges_a: [f64; 3],
}

#[derive(Debug)]
pub enum Target {
    Solved(Point),
    NoBracket { at_zero_w: f64, at_ninety_w: f64 },
}

fn advance(c: Dab, i: f64, u: f64, h: f64) -> f64 {
    let k = if c.series_ohm == 0.0 {
        h / c.series_h
    } else {
        -(-c.series_ohm * h / c.series_h).exp_m1() / c.series_ohm
    };
    i + (u - c.series_ohm * i) * k
}

// Exact moments of the exponential interpolant between i and j; linear as x→0.
// m = 1/(1-exp(-x))-1/x, variance of normalized current = (m-1/2)/x.
fn moments(i: f64, j: f64, x: f64) -> (f64, f64) {
    let v = if x < 0.1 {
        let y = x * x;
        1. / 12. + y * (-1. / 720. + y * (1. / 30240. - y / 1209600.))
    } else {
        (-1. / (-x).exp_m1() - 1. / x - 0.5) / x
    };
    let m = i + (j - i) * (0.5 + x * v);
    (m, m * m + (j - i).powi(2) * v)
}

fn validate_phase(c: Dab, phase_rad: f64) -> Result<()> {
    c.validate()?;
    if !(-FRAC_PI_2..=FRAC_PI_2).contains(&phase_rad) {
        return Err(Error::Invalid("SPS phase outside [-π/2, π/2]"));
    }
    Ok(())
}

/// RMS magnitude of one steady-state primary current harmonic in amperes.
/// The switching frequency is order 1. Half-wave symmetry removes even orders.
/// The bridge voltage difference has odd-order peak phasor magnitude
/// 4 |Vin − (Np/Ns) Vout exp(−j n φ)| / (n π), driving R + j n ω L.
pub fn harmonic_rms_a(c: Dab, phase_rad: f64, order: u32) -> Result<f64> {
    validate_phase(c, phase_rad)?;
    if order == 0 {
        return Err(Error::Invalid("expected a positive harmonic order"));
    }
    if order.is_multiple_of(2) {
        return Ok(0.);
    }
    let n = f64::from(order);
    let v2 = c.ratio * c.vout_v;
    let (sin, cos) = (n * phase_rad).sin_cos();
    let voltage = (c.vin_v - v2 * cos).hypot(v2 * sin);
    let impedance = c.series_ohm.hypot(TAU * n * c.frequency_hz * c.series_h);
    let rms = (2. * SQRT_2 / (PI * n)) * voltage / impedance;
    if !impedance.is_finite() || !rms.is_finite() {
        return Err(Error::Numerical("non-finite DAB harmonic"));
    }
    Ok(rms)
}

pub fn at_phase(c: Dab, phase_rad: f64) -> Result<Point> {
    validate_phase(c, phase_rad)?;
    let h = 0.5 / c.frequency_hz;
    let d = phase_rad / PI;
    let v2 = c.ratio * c.vout_v;
    // Primary bridge stays positive for the first half. Reverse flow swaps the segments.
    let (f, s) = if d >= 0. { (d, -1.) } else { (1. + d, 1.) };
    let (u0, u1) = (c.vin_v - s * v2, c.vin_v + s * v2);
    let (t0, t1) = (h * f, h * (1. - f));
    let b = advance(c, advance(c, 0., u0, t0), u1, t1);
    let i0 = -b / (1. + (-c.series_ohm * h / c.series_h).exp());
    let i1 = advance(c, i0, u0, t0);
    let i2 = advance(c, i1, u1, t1);
    let i4 = advance(c, advance(c, i2, -u0, t0), -u1, t1);
    let (m0, q0) = moments(i0, i1, c.series_ohm * t0 / c.series_h);
    let (m1, q1) = moments(i1, i2, c.series_ohm * t1 / c.series_h);
    let rms_a = (f * q0 + (1. - f) * q1).sqrt();
    let peak_a = i0.abs().max(i1.abs()).max(i2.abs());
    let pin_w = c.vin_v * (f * m0 + (1. - f) * m1);
    let pout_w = s * v2 * (f * m0 - (1. - f) * m1);
    let loss_w = c.series_ohm * rms_a * rms_a;
    let closure_a = i4 - i0;
    let balance_w = pin_w - pout_w - loss_w;
    if ![pin_w, pout_w, loss_w, rms_a, peak_a, closure_a, balance_w]
        .iter()
        .all(|v| v.is_finite())
        || closure_a.abs() > 1e-7 * peak_a.max(1.)
        || balance_w.abs() > 1e-7 * pin_w.abs().max(pout_w.abs()).max(1.)
    {
        return Err(Error::Numerical("DAB non-finite or failed conservation"));
    }
    Ok(Point {
        phase_rad,
        pin_w,
        pout_w,
        loss_w,
        peak_a,
        rms_a,
        closure_a,
        balance_w,
        edges_a: [i0, i1, i2],
    })
}

pub fn for_power(c: Dab, target_w: f64) -> Result<Target> {
    nonnegative(target_w, "target_w")?;
    let (mut lo, mut hi) = (at_phase(c, 0.)?, at_phase(c, FRAC_PI_2)?);
    let tol = 1e-12 * target_w.max(1.);
    for p in [lo, hi] {
        if (p.pout_w - target_w).abs() <= tol {
            return Ok(Target::Solved(p));
        }
    }
    if lo.pout_w > target_w || hi.pout_w < target_w {
        return Ok(Target::NoBracket {
            at_zero_w: lo.pout_w,
            at_ninety_w: hi.pout_w,
        });
    }
    for _ in 0..64 {
        let p = at_phase(c, (lo.phase_rad + hi.phase_rad) * 0.5)?;
        if (p.pout_w - target_w).abs() <= tol {
            return Ok(Target::Solved(p));
        }
        if p.pout_w < target_w {
            lo = p;
        } else {
            hi = p;
        }
    }
    // Near zero load the bridge power is a difference of terms on the
    // scale of V2' × Ipeak. Only after exhausting a valid bracket, allow
    // roundoff at that scale, capped at 1 nW irrespective of bus voltage.
    let best = if target_w - lo.pout_w <= hi.pout_w - target_w {
        lo
    } else {
        hi
    };
    let roundoff = 16. * f64::EPSILON * c.vout_v * c.ratio * best.peak_a;
    if (best.pout_w - target_w).abs() <= roundoff.min(1e-9) {
        return Ok(Target::Solved(best));
    }
    Err(Error::Numerical("SPS target residual"))
}

/// Edge-aligned samples, including the final closing point. No duplicate zero-length segments.
pub fn waveform(c: Dab, p: &Point) -> Vec<(f64, f64)> {
    let mut trace = Vec::with_capacity(257);
    let half = 0.5 / c.frequency_hz;
    let d = p.phase_rad / PI;
    let (f, s) = if d >= 0. { (d, -1.) } else { (1. + d, 1.) };
    for (start, sign) in [(0., 1.), (half, -1.)] {
        for (i, t, duration, polarity) in [(0, 0., f, s), (1, f, 1. - f, -s)] {
            if duration == 0.0 {
                continue;
            }
            let u = c.vin_v - polarity * c.ratio * c.vout_v;
            for j in 0..64 {
                let dt = half * duration * f64::from(j) / 64.;
                trace.push((
                    start + t * half + dt,
                    sign * advance(c, p.edges_a[i], u, dt),
                ));
            }
        }
    }
    trace.push((2. * half, p.edges_a[0] + p.closure_a));
    trace
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circuit(series_ohm: f64) -> Dab {
        Dab {
            vin_v: 800.,
            vout_v: 320.,
            ratio: 2.,
            frequency_hz: 50_000.,
            series_h: 8.474_239e-6,
            series_ohm,
        }
    }

    #[test]
    fn one_watt_target_with_large_reactive_current() {
        let mut c = Dab {
            vin_v: 640.,
            vout_v: 240.,
            series_h: 8.474_238_502_382_383 * 1e-6,
            ..circuit(0.)
        };
        let Target::Solved(p) = for_power(c, 1.).unwrap() else {
            panic!("1 W is inside the ideal SPS power range");
        };
        let d = p.phase_rad / PI;
        let ideal =
            c.vin_v * c.vout_v * c.ratio * d * (1. - d) / (2. * c.frequency_hz * c.series_h);
        assert!((ideal - 1.).abs() < 1e-9);
        assert!((p.pout_w - 1.).abs() < 1e-9);
        // A series resistor raises the zero-phase power above this target.
        c.series_ohm = 0.05;
        assert!(matches!(
            for_power(c, 1.).unwrap(),
            Target::NoBracket { at_zero_w, .. } if at_zero_w > 1.
        ));
    }

    #[test]
    fn harmonic_power_matches_time_domain_rms() {
        for r in [0., 0.175] {
            let c = circuit(r);
            for phase in [-FRAC_PI_2, -0.7, 0., 0.7, FRAC_PI_2] {
                let point = at_phase(c, phase).unwrap();
                let mean_square: f64 = (1..4096)
                    .step_by(2)
                    .map(|n| harmonic_rms_a(c, phase, n).unwrap().powi(2))
                    .sum();
                assert!((mean_square / point.rms_a.powi(2) - 1.).abs() < 1e-10);

                // Each constant-voltage interval has 64 equal subdivisions,
                // so no Simpson panel straddles a switching edge.
                let trace = waveform(c, &point);
                for n in [1, 2, 3, 5] {
                    let projection = |shift: f64| {
                        let sample = |(t, i): (f64, f64)| {
                            i * (TAU * f64::from(n) * c.frequency_hz * t + shift).cos()
                        };
                        trace
                            .windows(3)
                            .step_by(2)
                            .map(|p| {
                                (p[2].0 - p[0].0) / 6.
                                    * (sample(p[0]) + 4. * sample(p[1]) + sample(p[2]))
                            })
                            .sum::<f64>()
                    };
                    let sampled =
                        SQRT_2 * c.frequency_hz * projection(0.).hypot(projection(FRAC_PI_2));
                    let rms = harmonic_rms_a(c, phase, n).unwrap();
                    assert!(
                        (rms - sampled).abs() < 2e-4,
                        "{phase} {r} {n} {rms} {sampled}"
                    );
                }
            }
        }
    }

    #[test]
    fn harmonic_symmetry_and_input_bounds() {
        let mut c = circuit(0.);
        c.vout_v = c.vin_v / c.ratio;
        assert_eq!(harmonic_rms_a(c, 0., 1).unwrap(), 0.);
        assert_eq!(harmonic_rms_a(c, 0.75, 6).unwrap(), 0.);
        assert!(harmonic_rms_a(c, 0., 0).is_err());
        assert!(harmonic_rms_a(c, PI, 1).is_err());
        assert!(harmonic_rms_a(c, f64::NAN, 2).is_err());
        c.series_ohm = -1.;
        assert!(harmonic_rms_a(c, 0., 2).is_err());
    }
}
