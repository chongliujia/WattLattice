//! Commutation screening on an ideal SPS waveform. The optional charge
//! approximation freezes the edge current for one dead time. It does not
//! simulate the resonant transition, magnetizing branch or nonlinear Coss.
use super::{validate_phase, Point};
use wl_physics::Dab;
use wl_types::{positive, Error, Result};

/// Per-switch output charge at each side's actual DC bus, in coulombs.
#[derive(Clone, Copy, Debug)]
pub struct Charge {
    pub primary_c: f64,
    pub secondary_c: f64,
    pub dead_s: f64,
}

impl Charge {
    /// Each commutating leg moves the charge of both switches during dead time.
    pub fn minimum_currents(self) -> Result<(f64, f64)> {
        positive(self.dead_s, "dead time")?;
        let primary = 2. * self.primary_c / self.dead_s;
        let secondary = 2. * self.secondary_c / self.dead_s;
        positive(primary, "primary charge current")?;
        positive(secondary, "secondary charge current")?;
        Ok((primary, secondary))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Edge {
    /// Positive means the actual winding current assists this transition.
    pub current_a: f64,
    pub minimum_a: f64,
    pub ok: bool,
}

impl Edge {
    fn new(current_a: f64, peak_a: f64, minimum_a: f64) -> Result<Self> {
        if !current_a.is_finite() || !peak_a.is_finite() || !minimum_a.is_finite() {
            return Err(Error::Numerical("non-finite DAB commutation current"));
        }
        // A tiny positive residual at the zero-current boundary is not
        // evidence of correct polarity. Allow equality at a charge threshold.
        let tol = 64. * f64::EPSILON * peak_a.max(1.);
        Ok(Self {
            current_a,
            minimum_a,
            ok: current_a > tol && current_a + tol >= minimum_a,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub primary: Edge,
    pub secondary: Edge,
    /// When true, the edge flags alone cannot classify this operating point.
    pub overlap: bool,
}

/// The other half-period has opposite voltage steps and opposite currents.
/// One commutation per bridge therefore suffices for symmetric SPS.
pub fn screen(c: Dab, point: &Point, charge: Option<Charge>) -> Result<Screen> {
    validate_phase(c, point.phase_rad)?;
    let (primary_min, secondary_min, overlap) = if let Some(q) = charge {
        let (primary, secondary) = q.minimum_currents()?;
        if q.dead_s >= 0.5 / c.frequency_hz {
            return Err(Error::Invalid("dead time must be less than half a period"));
        }
        let separation_s = point.phase_rad.to_degrees().abs() / (360. * c.frequency_hz);
        (primary, secondary, separation_s < q.dead_s)
    } else {
        (0., 0., false)
    };
    let [initial, internal, _] = point.edges_a;
    // For a leading secondary its internal edge is a falling transition.
    // Convert the series current back to the actual secondary winding.
    let secondary = if point.phase_rad < 0. {
        -internal
    } else {
        internal
    };
    Ok(Screen {
        primary: Edge::new(-initial, point.peak_a, primary_min)?,
        secondary: Edge::new(c.ratio * secondary, c.ratio * point.peak_a, secondary_min)?,
        overlap,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dab::at_phase;

    fn circuit() -> Dab {
        Dab {
            vin_v: 800.,
            vout_v: 320.,
            ratio: 2.,
            frequency_hz: 50_000.,
            series_h: 10e-6,
            series_ohm: 0.,
        }
    }

    #[test]
    fn both_directions_use_actual_winding_current_and_edge_polarity() {
        let c = circuit();
        for phase in [-45_f64, -18., -9., 0., 9., 18., 45.] {
            let p = at_phase(c, phase.to_radians()).unwrap();
            let s = screen(c, &p, None).unwrap();
            // With half-period/L = 1, primary current at t=0 is -80-640|d|
            // and the aiding secondary current is 2(-80+800|d|).
            let d = phase.abs() / 180.;
            assert!((s.primary.current_a - (80. + 640. * d)).abs() < 1e-10);
            assert!((s.secondary.current_a - 2. * (-80. + 800. * d)).abs() < 1e-10);
            assert!(s.primary.ok);
            assert_eq!(s.secondary.ok, phase.abs() > 18.);
            assert!(!s.overlap);
        }
        let matched = Dab { vout_v: 400., ..c };
        let p = at_phase(matched, 0.).unwrap();
        let s = screen(matched, &p, None).unwrap();
        assert!(!s.primary.ok && !s.secondary.ok);
        let step_up = Dab { vout_v: 500., ..c };
        let p = at_phase(step_up, 0.).unwrap();
        let s = screen(step_up, &p, None).unwrap();
        assert!(!s.primary.ok && s.secondary.ok);
    }

    #[test]
    fn both_switch_charges_and_dead_time_matter() {
        let c = circuit();
        let p = at_phase(c, 45_f64.to_radians()).unwrap();
        let charge = Charge {
            primary_c: 24e-6,
            secondary_c: 25e-6,
            dead_s: 200e-9,
        };
        let s = screen(c, &p, Some(charge)).unwrap();
        assert!((s.primary.minimum_a - 240.).abs() < 1e-10);
        assert!((s.secondary.minimum_a - 250.).abs() < 1e-10);
        assert!(s.primary.ok && !s.secondary.ok && !s.overlap);
        // 45 degrees at 50 kHz separates the two edges by exactly 2.5 µs.
        for dead_s in [2.499e-6, 2.5e-6, 2.501e-6] {
            let s = screen(c, &p, Some(Charge { dead_s, ..charge })).unwrap();
            assert!(s.primary.ok && s.secondary.ok);
            assert_eq!(s.overlap, dead_s > 2.5e-6);
        }
        let p = at_phase(c, 0.).unwrap();
        assert!(screen(c, &p, Some(charge)).unwrap().overlap);
        for dead_s in [-1., 0., 1e-5, f64::NAN] {
            assert!(screen(c, &p, Some(Charge { dead_s, ..charge })).is_err());
        }
    }
}
