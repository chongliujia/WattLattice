//! Bipolar single-phase shift DAB driven through a physical winding two-port.
//! Both currents enter the transformer, so power delivered by the secondary
//! is negative port power. The impedance matrix already contains the turns.
use super::impedance::{check_target, first_phase, peak, validate_external};
use num_complex::Complex64 as C;
use std::f64::consts::{PI, SQRT_2, TAU};
use wl_physics::Dab;
use wl_types::{nonnegative, Error, Result};

#[derive(Clone, Debug)]
pub struct Point {
    pub phase_rad: f64,
    pub pin_w: f64,
    pub pout_w: f64,
    pub external_w: f64,
    pub copper_w: f64,
    pub primary_rms_a: f64,
    pub secondary_rms_a: f64,
    /// Absolute peaks of the retained harmonics only.
    pub primary_peak_a: f64,
    pub secondary_peak_a: f64,
    /// Physical [primary, secondary] RMS sine phasors in ascending odd order.
    pub currents: Vec<[C; 2]>,
}

type Matrix = [[C; 2]; 2];

struct Harmonic {
    n: f64,
    v1: f64,
    v2: f64,
    z: Matrix,
    // Responses to each bridge separately at zero phase.
    from_primary: [C; 2],
    from_secondary: [C; 2],
}

impl Harmonic {
    fn new(c: Dab, order: usize, z: Matrix) -> Result<Self> {
        let [[a, b], [d, e]] = z;
        if !z.iter().flatten().all(|v| v.is_finite()) {
            return Err(Error::Invalid("non-finite DAB winding impedance"));
        }
        // Both dissipated power and inductive energy must be nonnegative
        // for any pair of currents. Allow roundoff in the two mutual terms.
        let scale = a.norm().max(e.norm()).max(b.norm()).max(d.norm());
        let tol = 1e-8 * scale;
        if (b - d).norm() > tol
            || a.re < 0.
            || e.re < 0.
            || a.im < 0.
            || e.im < 0.
            || ((b + d.conj()) * 0.5).norm() > a.re.sqrt() * e.re.sqrt() + tol
            || ((b - d.conj()) * 0.5).norm() > a.im.sqrt() * e.im.sqrt() + tol
        {
            return Err(Error::Invalid("non-passive or non-reciprocal DAB winding"));
        }
        let n = order as f64;
        let factor = 2. * SQRT_2 / (PI * n);
        let (v1, v2) = (factor * c.vin_v, factor * c.vout_v);
        let a = a + C::new(c.series_ohm, TAU * n * c.frequency_hz * c.series_h);
        // Scale before computing the determinant. Very tight coupling can
        // make the leakage term smaller than the precision of the entries.
        let scale = scale.max(a.norm());
        if !scale.is_finite() || scale == 0. {
            return Err(Error::Numerical("invalid DAB two-port impedance"));
        }
        let [a, b, d, e] = [a, b, d, e].map(|x| x / scale);
        let det = a * e - b * d;
        if !det.is_finite() || det.norm() < 64. * f64::EPSILON {
            return Err(Error::Numerical("singular DAB two-port impedance"));
        }
        let from_primary = [e, -d].map(|x| x / det * (v1 / scale));
        let from_secondary = [-b, a].map(|x| x / det * (v2 / scale));
        if !from_primary
            .iter()
            .chain(&from_secondary)
            .all(|i| i.is_finite())
        {
            return Err(Error::Numerical("non-finite DAB two-port current"));
        }
        Ok(Self {
            n,
            v1,
            v2,
            z,
            from_primary,
            from_secondary,
        })
    }

    fn sample(&self, phase: f64) -> ([C; 2], f64) {
        let lag = C::from_polar(1., -self.n * phase);
        let currents = std::array::from_fn(|i| self.from_primary[i] + lag * self.from_secondary[i]);
        let pout = -self.v2 * (lag.conj() * currents[1]).re;
        (currents, pout)
    }
}

/// Find the smallest phase in [0, π/2] delivering target_w. Supply one
/// winding impedance matrix in ohms per retained order (1, 3, 5, 7). Only
/// external series R and L belong in c, and both are on the primary.
pub fn for_power(c: Dab, matrices: &[Matrix], target_w: f64) -> Result<Option<Point>> {
    validate_external(c, matrices.len())?;
    nonnegative(target_w, "target_w")?;
    let terms = matrices
        .iter()
        .enumerate()
        .map(|(i, &z)| Harmonic::new(c, 2 * i + 1, z))
        .collect::<Result<Vec<_>>>()?;
    // Pout = -V2 Re(exp(j nφ) Is,p + Is,s). The secondary's self
    // response is constant in φ and does not move the extrema.
    let shape: Vec<_> = terms
        .iter()
        .map(|h| {
            let i = h.from_primary[1];
            [h.v2 * i.im, -h.v2 * i.re]
        })
        .collect();
    let residual = |phase| terms.iter().map(|h| h.sample(phase).1).sum::<f64>() - target_w;
    let Some(phase_rad) = first_phase(&shape, target_w, residual)? else {
        return Ok(None);
    };

    let (mut pin_w, mut pout_w, mut copper_w) = (0., 0., 0.);
    let mut currents = Vec::with_capacity(terms.len());
    for h in terms {
        let ([ip, is], pout) = h.sample(phase_rad);
        currents.push([ip, is]);
        pin_w += h.v1 * ip.re;
        pout_w += pout;
        // Evaluate the frame's dissipation directly, including cross terms.
        let [vp, vs] = h.z.map(|[p, s]| p * ip + s * is);
        copper_w += (vp * ip.conj() + vs * is.conj()).re;
    }
    let stats = |port: usize| {
        let wave: Vec<_> = currents.iter().map(|i| [i[port].re, i[port].im]).collect();
        let rms = currents
            .iter()
            .map(|i| i[port].norm_sqr())
            .sum::<f64>()
            .sqrt();
        (rms, peak(&wave))
    };
    let (primary_rms_a, primary_peak_a) = stats(0);
    let (secondary_rms_a, secondary_peak_a) = stats(1);
    let external_w = c.series_ohm * primary_rms_a.powi(2);
    let balance = pin_w - pout_w - external_w - copper_w;
    let tol = 1e-7 * pin_w.abs().max(pout_w.abs()).max(1.);
    if ![
        pin_w,
        pout_w,
        external_w,
        copper_w,
        balance,
        primary_rms_a,
        secondary_rms_a,
        primary_peak_a,
        secondary_peak_a,
    ]
    .iter()
    .all(|x| x.is_finite())
        || copper_w < -tol
        || balance.abs() > tol
    {
        return Err(Error::Numerical("DAB two-port power balance failed"));
    }
    check_target(pout_w, target_w, c.vout_v, secondary_peak_a)?;
    Ok(Some(Point {
        phase_rad,
        pin_w,
        pout_w,
        external_w,
        copper_w: copper_w.max(0.),
        primary_rms_a,
        secondary_rms_a,
        primary_peak_a,
        secondary_peak_a,
        currents,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dab::impedance;

    fn example() -> Dab {
        Dab {
            vin_v: 400.,
            vout_v: 160.,
            ratio: 2.,
            frequency_hz: 50e3,
            series_h: 5e-6,
            series_ohm: 0.017,
        }
    }

    // Primary leakage in series with an ideal transformer and a parallel
    // magnetizing branch. The secondary bridge fixes the branch voltage.
    fn model(ratio: f64, series: C, magnetizing: C) -> Matrix {
        let mutual = magnetizing / ratio;
        [[series + magnetizing, mutual], [mutual, mutual / ratio]]
    }

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() <= 1e-9 * b.abs().max(1.), "{a} != {b}");
    }

    #[test]
    fn physical_ports_match_series_reference_with_a_shunt_magnetizing_branch() {
        let c = example();
        let omega = TAU * c.frequency_hz;
        let branches = [1, 3, 5, 7].map(|order| impedance::Branch {
            order,
            resistance_ohm: 0.03 * f64::from(order),
            leakage_h: 1.4e-6,
        });
        let z = branches.map(|b| {
            let w = omega * f64::from(b.order);
            model(
                c.ratio,
                C::new(b.resistance_ohm, w * b.leakage_h),
                C::new(0., w * 0.62e-3),
            )
        });
        for count in 1..=4 {
            let reference = impedance::at_phase(c, &branches[..count], 0.37).unwrap();
            let p = for_power(c, &z[..count], reference.pout_w)
                .unwrap()
                .unwrap();
            close(p.phase_rad, reference.phase_rad);
            close(p.pin_w, reference.pin_w);
            close(p.pout_w, reference.pout_w);
            close(p.external_w, reference.external_w);
            close(p.copper_w, reference.copper_w);
            close(p.primary_rms_a, reference.rms_a);
            close(p.primary_peak_a, reference.peak_a);
            for (h, &[ip, is]) in p.currents.iter().enumerate() {
                let n = (2 * h + 1) as f64;
                let v2 = C::from_polar(2. * SQRT_2 * c.vout_v / (PI * n), -n * p.phase_rad);
                let magnetizing = c.ratio * v2 / C::new(0., n * omega * 0.62e-3);
                let [re, im] = reference.currents[h];
                close((ip - C::new(re, im)).norm(), 0.);
                close((is - c.ratio * (magnetizing - ip)).norm(), 0.);
            }
            let wave: Vec<_> = p.currents.iter().map(|[_, i]| [i.re, i.im]).collect();
            let mut peak = 0f64;
            let mut sum = 0.;
            const N: i32 = 32768;
            for k in 0..N {
                let current = impedance::current_a(&wave, TAU * f64::from(k) / f64::from(N));
                peak = peak.max(current.abs());
                sum += current * current;
            }
            close((sum / f64::from(N)).sqrt(), p.secondary_rms_a);
            assert!(peak <= p.secondary_peak_a + 1e-9 && p.secondary_peak_a - peak < 1e-5);
        }
    }

    #[test]
    fn mutual_dissipation_and_secondary_phase_are_counted_once() {
        let c = example();
        let z = model(c.ratio, C::new(0.2, 0.35), C::new(5., 30.));
        let p = for_power(c, &[z], 15e3).unwrap().unwrap();
        let [ip, is] = p.currents[0];
        let [vp, vs] = z.map(|[a, b]| a * ip + b * is);
        let k = 2. * SQRT_2 / PI;
        let zext = C::new(c.series_ohm, TAU * c.frequency_hz * c.series_h);
        close((vp + zext * ip - k * c.vin_v).norm(), 0.);
        close((vs - C::from_polar(k * c.vout_v, -p.phase_rad)).norm(), 0.);
        close(-(vs * is.conj()).re, 15e3);
        close(
            p.copper_w,
            0.2 * ip.norm_sqr() + 5. * (ip + is / c.ratio).norm_sqr(),
        );
        close(p.pin_w, p.pout_w + p.copper_w + p.external_w);
    }

    #[test]
    fn selects_first_solution_including_tangencies_and_rejects_unattainable_power() {
        let c = Dab {
            series_h: 0.,
            series_ohm: 0.,
            ..example()
        };
        let z = model(c.ratio, C::new(1., 2.), C::new(0., 100.));
        let y = C::new(1., 2.).finv();
        let v2 = c.ratio * c.vout_v;
        let power = |angle: f64| {
            8. / PI.powi(2) * v2 * (c.vin_v * (y.re * angle.cos() - y.im * angle.sin()) - y.re * v2)
        };
        let top = 2f64.atan();
        for angle in [0., top - 0.02, top] {
            let p = for_power(c, &[z], power(angle)).unwrap().unwrap();
            close(p.phase_rad, angle);
        }
        assert!(for_power(c, &[z], power(top) + 1e-3).unwrap().is_none());
    }

    #[test]
    fn rejects_bad_frames_and_invalid_drives() {
        let c = Dab {
            series_h: 0.,
            series_ohm: 0.,
            ..example()
        };
        let valid = model(c.ratio, C::new(1., 2.), C::new(0., 30.));
        let mut unequal = valid;
        unequal[0][1].re = 0.15;
        for z in [
            [[C::ZERO; 2]; 2],
            [[C::ONE; 2]; 2],
            [[C::new(1., f64::NAN); 2]; 2],
            [[C::ONE, C::new(2., 0.)], [C::new(2., 0.), C::ONE]],
            [[C::I, C::new(0., 2.)], [C::new(0., 2.), C::I]],
            unequal,
        ] {
            assert!(for_power(c, &[z], 1.).is_err());
        }
        assert!(for_power(c, &[], 1.).is_err());
        assert!(for_power(c, &[valid; 5], 1.).is_err());
        assert!(for_power(c, &[valid], -1.).is_err());
        assert!(for_power(c, &[valid], f64::NAN).is_err());
        assert!(for_power(
            Dab {
                series_h: -1e-6,
                ..c
            },
            &[valid],
            1.
        )
        .is_err());
    }
}
