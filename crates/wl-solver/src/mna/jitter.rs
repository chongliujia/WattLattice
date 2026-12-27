//! Shared, reproducible PWM clock. Indexing the clock by absolute cycle allows
//! both the time integrator and a scope cursor to query any instant directly.
use super::Pwm;

impl Pwm {
    /// Every boundary has a bounded independent offset except the fixed origin.
    /// The resulting period errors are correlated differences of two offsets:
    /// |T_k - T| <= jitter_s and phase error never accumulates.
    fn boundary(self, k: i64) -> f64 {
        if k == 0 {
            return 0.;
        }
        // Counter-based SplitMix64, separated from the measurement noise stream.
        let mut z = (u64::from(self.jitter_seed) ^ 0xd1b54a32d192ed03)
            .wrapping_add((k as u64).wrapping_mul(0x9e3779b97f4a7c15));
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        let u = ((z ^ (z >> 31)) >> 11) as f64 / (1_u64 << 53) as f64;
        k as f64 / self.frequency_hz + (u - 0.5) * self.jitter_s
    }

    pub(super) fn jittered_gate(self, t: f64) -> (bool, f64) {
        if !t.is_finite() || (t * self.frequency_hz).abs() >= (1_u64 << 52) as f64 {
            return (false, f64::INFINITY);
        }
        let lag = (self.phase_deg / 360.).rem_euclid(1.);
        let split = (lag + self.duty).rem_euclid(1.);
        let (rise, fall) = if self.inverted {
            (split, lag)
        } else {
            (lag, split)
        };
        let right = t + 32. * f64::EPSILON * t.abs().max(1. / self.frequency_hz);
        // Interpolate the clock phase first, then add the absolute turn-on
        // delay. Complementary gates therefore retain their specified dead time
        // even for phase-shifted pulses spanning a clock boundary.
        let next = |phase: f64, delay: f64| {
            let edge = |k: i64| {
                let a = self.boundary(k);
                let b = self.boundary(k + 1);
                a + phase * (b - a) + delay
            };
            // The offset is under one nominal period. A shifted edge may be
            // just ahead of or just behind its unshifted counterpart.
            let k = ((right - delay) * self.frequency_hz - phase).floor() as i64;
            let a = edge(k);
            if a > right {
                return a;
            }
            let b = edge(k + 1);
            if b > right {
                b
            } else {
                edge(k + 2)
            }
        };
        let on = next(rise, self.dead_s);
        let off = next(fall, 0.);
        (off < on, off.min(on))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock() -> Pwm {
        Pwm {
            frequency_hz: 20e3,
            duty: 0.36,
            phase_deg: 0.,
            dead_s: 500e-9,
            jitter_s: 5e-6,
            jitter_seed: 42,
            inverted: false,
            on_ohm: 0.015,
        }
    }

    #[test]
    fn bounded_clock_and_absolute_dead_time_for_shifted_gates() {
        let p = clock();
        assert_eq!(p.boundary(0), 0.);
        for k in -3..10_000 {
            let bound = p.boundary(k);
            let next = p.boundary(k + 1);
            assert!((bound - k as f64 / p.frequency_hz).abs() <= p.jitter_s * 0.5);
            assert!((next - bound - 1. / p.frequency_hz).abs() <= p.jitter_s);
        }
        for phase_deg in [0., 45., -135., 359., 180., 270.] {
            let hi = Pwm { phase_deg, ..p };
            let lo = Pwm {
                inverted: true,
                ..hi
            };
            let mut t = 0.;
            for _ in 0..1_000 {
                let (h, h_next) = hi.gate(t);
                let (l, l_next) = lo.gate(t);
                assert!(!(h && l));
                let edge = h_next.min(l_next);
                assert!(edge > t);
                let (a, b) = (hi.gate(edge), lo.gate(edge));
                assert_eq!(a.0 != h, h_next == edge);
                assert_eq!(b.0 != l, l_next == edge);
                if h || l {
                    assert!(!a.0 && !b.0);
                    let next_on = a.1.min(b.1);
                    assert!((next_on - edge - p.dead_s).abs() < 1e-16);
                    assert_eq!(hi.gate(next_on).0, l);
                    assert_eq!(lo.gate(next_on).0, h);
                }
                t = edge;
            }
        }
    }

    #[test]
    fn zero_dead_time_does_not_split_coincident_edges() {
        let hi = Pwm {
            phase_deg: 270.,
            dead_s: 0.,
            ..clock()
        };
        let lo = Pwm {
            inverted: true,
            ..hi
        };
        let mut t = 0.;
        for _ in 0..256 {
            let (h, next) = hi.gate(t);
            assert_eq!(lo.gate(t), (!h, next));
            assert_ne!(h, hi.gate(next).0);
            t = next;
        }
    }
}
