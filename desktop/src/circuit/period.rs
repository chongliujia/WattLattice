//! Time-weighted measurements on the oscilloscope's piecewise linear trace.
//! A trailing PWM period need not represent a periodic steady state.

#[derive(Debug)]
pub(super) struct Period {
    pub current_rms_a: f64,
    pub voltage_mean_v: f64,
    pub voltage_pp_v: f64,
}

/// Trace rows are [time in µs, current in A, voltage 1 in V, voltage 2 in V].
/// Integrate the current and the second voltage over [end − T, end].
pub(super) fn measure(trace: &[[f64; 4]], frequency_khz: f64) -> Option<Period> {
    ending_at(trace, trace.last()?[0], 1000. / frequency_khz)
}

pub(super) fn previous(trace: &[[f64; 4]], frequency_khz: f64) -> Option<Period> {
    let period = 1000. / frequency_khz;
    ending_at(trace, trace.last()?[0] - period, period)
}

fn ending_at(trace: &[[f64; 4]], end: f64, period: f64) -> Option<Period> {
    let start = end - period;
    let first = trace.first()?[0];
    // Match the engine's PWM edge tolerance. Without this a tiny pre-edge
    // sliver can contribute a full voltage jump to the peak-to-peak reading.
    let tol = 32. * f64::EPSILON * start.abs().max(end.abs()).max(period);
    if !start.is_finite() || !first.is_finite() || period <= tol || first > start + tol {
        return None;
    }
    let (mut duration, mut i2, mut v) = (0., 0., 0.);
    let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
    for pair in trace.windows(2).rev() {
        let [t0, i0, _, v0] = pair[0];
        let [t1, i1, _, v1] = pair[1];
        if !t0.is_finite() || t0 > t1 {
            return None;
        }
        if t1 <= start + tol {
            break;
        }
        if t0 == t1 || t0 >= end - tol {
            // Only segments inside the window contribute, so a jump at the
            // start uses its right limit and one at the end its left limit.
            continue;
        }
        let left = t0.max(start);
        let right = t1.min(end);
        let interpolate = |t| {
            let f = (t - t0) / (t1 - t0);
            (i0 + f * (i1 - i0), v0 + f * (v1 - v0))
        };
        let (ia, va) = interpolate(left);
        let (ib, vb) = interpolate(right);
        let dt = right - left;
        duration += dt;
        // Exact integral of a squared linear ramp, not the trapezoid of i².
        i2 += dt * (ia * ia + ia * ib + ib * ib) / 3.;
        v += dt * (va + vb) / 2.;
        low = low.min(va).min(vb);
        high = high.max(va).max(vb);
    }
    let result = Period {
        current_rms_a: (i2 / duration).sqrt(),
        voltage_mean_v: v / duration,
        voltage_pp_v: high - low,
    };
    (result.current_rms_a.is_finite()
        && result.voltage_mean_v.is_finite()
        && result.voltage_pp_v.is_finite())
    .then_some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(got: f64, expected: f64) {
        assert!((got - expected).abs() < 1e-11, "{got} vs {expected}");
    }

    #[test]
    fn clips_a_ramp_and_integrates_its_square() {
        // The last 10 µs start at t=3 with i=-5 and v=6. Earlier
        // extrema must not enter the measurement.
        let trace = [[0., -8., 12., 0.], [4., -4., 12., 8.], [13., 5., 12., 26.]];
        let m = measure(&trace, 100.).unwrap();
        close(m.current_rms_a, 5. / 3_f64.sqrt());
        close(m.voltage_mean_v, 16.);
        close(m.voltage_pp_v, 20.);
    }

    #[test]
    fn excludes_outside_edge_limits_but_retains_both_sides_of_interior_jump() {
        let trace = [
            [0., 4., 0., 100.],
            [10., 4., 0., 100.],
            [10., -3., 0., -2.],
            [12., -3., 0., -2.],
            [12., 1., 0., 6.],
            [20., 1., 0., 6.],
            [20., 8., 0., -100.],
        ];
        let m = measure(&trace, 100.).unwrap();
        close(m.current_rms_a, 2.6_f64.sqrt());
        close(m.voltage_mean_v, 4.4);
        close(m.voltage_pp_v, 8.);
        let mut rounded = trace;
        rounded[5][0] = 20_f64.next_down();
        rounded[6][0] = rounded[5][0];
        close(measure(&rounded, 100.).unwrap().voltage_pp_v, 8.);
    }

    #[test]
    fn compares_adjacent_periods_even_when_the_sample_straddles_the_boundary() {
        let trace = [[0., 0., 0., 0.], [23., 23., 0., 46.]];
        let prev = previous(&trace, 100.).unwrap();
        close(prev.voltage_mean_v, 16.);
        close(prev.voltage_pp_v, 20.);
        close(prev.current_rms_a, (217. / 3_f64).sqrt());
        close(measure(&trace, 100.).unwrap().voltage_mean_v, 36.);
        assert!(previous(&trace, 80.).is_none());

        let step = [
            [0., 0., 0., 1.],
            [10., 0., 0., 1.],
            [10., 0., 0., 2.],
            [20., 0., 0., 2.],
        ];
        close(previous(&step, 100.).unwrap().voltage_mean_v, 1.);
        close(measure(&step, 100.).unwrap().voltage_mean_v, 2.);
    }

    #[test]
    fn rejects_partial_periods_and_invalid_inputs() {
        let trace = [[0., 2., 0., 6.], [10_f64.next_down(), 2., 0., 6.]];
        close(measure(&trace, 100.).unwrap().current_rms_a, 2.);
        assert!(measure(&[], 100.).is_none());
        assert!(measure(&trace[..1], 100.).is_none());
        for f in [99., 0., -100., f64::NAN, f64::INFINITY] {
            assert!(measure(&trace, f).is_none());
        }
        let mut invalid = trace;
        invalid[0][1] = f64::NAN;
        assert!(measure(&invalid, 100.).is_none());
    }
}
