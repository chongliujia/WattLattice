//! Single-channel FFT for the scope. The 150 kHz to 30 MHz selection is a
//! frequency screen only. No LISN, receiver filter, detector or limit line is
//! modelled. Neither solver interpolation nor synthetic sampling removes aliases.
//! RMS is the coherent line amplitude of a periodic Hann window. Off-bin tones
//! leak and adjacent bins are correlated. Do not sum these values as band power.

use std::{
    f64::consts::{PI, SQRT_2, TAU},
    fmt::Write,
};

const MIN_SAMPLES: usize = 16;
// Covers 200,000 solver steps plus the closing point. Keep FFT allocations bounded.
const MAX_SAMPLES: usize = 262_144;
pub const EMI_LOW_HZ: f64 = 150_000.;
pub const EMI_HIGH_HZ: f64 = 30_000_000.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Simulation,
    Synthetic,
    Residual,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Simulation => "simulation",
            Self::Synthetic => "synthetic",
            Self::Residual => "synthetic_residual",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bin {
    pub hz: f64,
    /// Line RMS in A or V.
    pub rms: f64,
    /// Relative to 1 µA or 1 µV. Exact zero maps to negative infinity.
    pub db: f64,
}

impl Bin {
    pub fn in_emi_band(&self) -> bool {
        (EMI_LOW_HZ..=EMI_HIGH_HZ).contains(&self.hz)
    }
}

#[derive(Clone, Debug)]
pub struct Spectrum {
    pub source: Source,
    pub channel: usize,
    pub input_rows: usize,
    pub samples: usize,
    pub sample_hz: f64,
    /// DFT bin spacing. Hann equivalent noise bandwidth is 1.5 bins.
    pub resolution_hz: f64,
    pub nyquist_hz: f64,
    /// The input had repeated switching instants or required interpolation.
    pub resampled: bool,
    /// Ascending positive frequencies, excluding DC.
    pub bins: Vec<Bin>,
    pub peak: Option<Bin>,
    pub emi_peak: Option<Bin>,
}

impl Spectrum {
    /// Exact zero has a blank logarithmic column. Preserve the linear value.
    pub fn csv(&self, channel_name: &str) -> Vec<u8> {
        let mut csv = String::from(concat!(
            "schema,source,channel_index,channel,rms_unit,db_unit,input_rows,samples,",
            "sample_hz,resolution_hz,nyquist_hz,resampled,window,coherent_gain,enbw_hz,",
            "dc_removed,frequency_hz,rms,db,in_emi_band,limits\n"
        ));
        let unit = if self.channel == 1 { "A" } else { "V" };
        let prefix = format!(
            "wl.scope-spectrum.v1,{},{},\"{}\",{unit},dBµ{unit},{},{},{},{},{},{},hann_periodic,0.5,{},true",
            self.source.as_str(), self.channel, channel_name.replace('"', "\"\""),
            self.input_rows, self.samples, self.sample_hz, self.resolution_hz, self.nyquist_hz,
            self.resampled, self.resolution_hz * 1.5,
        );
        for bin in &self.bins {
            write!(csv, "{prefix},{},{},", bin.hz, bin.rms).unwrap();
            if bin.db.is_finite() {
                write!(csv, "{}", bin.db).unwrap();
            }
            writeln!(
                csv,
                ",{},screen_only_150kHz_to_30MHz|aliasing_possible|hann_leakage|no_compliance",
                bin.in_emi_band()
            )
            .unwrap();
        }
        csv.into_bytes()
    }
}

/// Analyze one trace column (1 current, 2 or 3 voltage), with time in µs.
/// Uniform records retain their full length and sample rate, even for prime N.
pub fn analyze(trace: &[[f64; 4]], channel: usize, source: Source) -> Result<Spectrum, String> {
    if !(1..=3).contains(&channel) {
        return Err("请选择电流或电压通道".into());
    }
    let (mut x, sample_hz, resampled) = uniform(trace, channel)?;
    let samples = x.len();
    let n = samples as f64;
    let resolution_hz = sample_hz / n;
    // Shift the sum by x[0] so constant signals vanish exactly, even with a DC bias.
    let mean = x[0] + x.iter().map(|v| v - x[0]).sum::<f64>() / n;
    for (j, v) in x.iter_mut().enumerate() {
        *v = (*v - mean) * (0.5 - 0.5 * (TAU * j as f64 / n).cos());
    }
    let amplitudes = magnitudes(&x);
    let mut bins = Vec::with_capacity(samples / 2);
    for (k, amplitude) in amplitudes.into_iter().enumerate().skip(1) {
        // 1 / (N * coherent gain), then fold conjugates and convert peak to RMS.
        // An even-length Nyquist bin is real and has no separate negative partner.
        let factor = if 2 * k == samples { 1. } else { SQRT_2 };
        let rms = amplitude * (2. / n) * factor;
        if !rms.is_finite() {
            return Err("频谱数值超出范围，请检查波形幅值".into());
        }
        // A nominal band-edge bin can land a few ulps outside the range
        // after converting µs to Hz. Keep the inclusive limits reproducible.
        let mut hz = k as f64 * resolution_hz;
        for edge in [EMI_LOW_HZ, EMI_HIGH_HZ] {
            if (hz - edge).abs() <= 8. * f64::EPSILON * edge {
                hz = edge;
            }
        }
        bins.push(Bin {
            hz,
            rms,
            db: 20. * rms.log10() + 120.,
        });
    }
    let strongest = |band_only: bool| {
        bins.iter()
            .copied()
            .filter(|b| b.rms > 0. && (!band_only || b.in_emi_band()))
            .max_by(|a, b| a.rms.total_cmp(&b.rms))
    };
    Ok(Spectrum {
        source,
        channel,
        input_rows: trace.len(),
        samples,
        sample_hz,
        resolution_hz,
        nyquist_hz: 0.5 * sample_hz,
        resampled,
        peak: strongest(false),
        emi_peak: strongest(true),
        bins,
    })
}

fn uniform(trace: &[[f64; 4]], channel: usize) -> Result<(Vec<f64>, f64, bool), String> {
    let short = format!("频谱至少需要 {MIN_SAMPLES} 个等间隔采样点，请增加记录时长或减小仿真步长");
    if trace.len() < MIN_SAMPLES {
        return Err(short);
    }
    if trace
        .iter()
        .any(|r| !r[0].is_finite() || !r[channel].is_finite())
    {
        return Err("时间或所选通道含非有限值".into());
    }
    let start = trace[0][0];
    let end = trace[trace.len() - 1][0];
    let span = end - start;
    let mut max_gap = 0_f64;
    let mut intervals = 0;
    for w in trace.windows(2) {
        let gap = w[1][0] - w[0][0];
        if gap < 0. {
            return Err("波形时间必须递增，开关沿允许相同时间".into());
        }
        if gap > 0. {
            intervals += 1;
            max_gap = max_gap.max(gap);
        }
    }
    if intervals < MIN_SAMPLES - 1 || !span.is_finite() {
        return Err(short);
    }
    let tol = 64. * f64::EPSILON * start.abs().max(end.abs()).max(span);
    // Never manufacture bandwidth by treating coincident edge samples or
    // unusually short substeps as the native time step. Use the largest gap.
    let regular = max_gap <= span / intervals as f64 + tol;
    if !regular {
        // Avoid losing an entire interval to rounding when, e.g., an
        // otherwise regular trace has an extra off-grid switching edge.
        let steps = span / max_gap;
        intervals = if (span / steps.round() - max_gap).abs() <= tol {
            steps.round() as usize
        } else {
            steps.floor() as usize
        };
    }
    if intervals < MIN_SAMPLES - 1 {
        return Err(short);
    }
    if intervals >= MAX_SAMPLES {
        return Err(format!(
            "频谱最多支持 {MAX_SAMPLES} 个采样点，请缩短记录时长"
        ));
    }
    let step = span / intervals as f64;
    let sample_hz = 1e6 / step;
    if !sample_hz.is_finite() || step <= tol {
        return Err("时间分辨率不足，请检查采样时间".into());
    }
    if regular && trace.len() == intervals + 1 {
        return Ok((trace.iter().map(|r| r[channel]).collect(), sample_hz, false));
    }
    let mut x = Vec::with_capacity(intervals + 1);
    let mut left = 0;
    for j in 0..=intervals {
        let t = start + step * j as f64;
        // At a jump use the last row. Interpolate towards the first row of
        // the next group, keeping the left limit intact up to the edge.
        while left + 1 < trace.len() && trace[left + 1][0] <= t + tol {
            left += 1;
        }
        let a = trace[left];
        let mut value = a[channel];
        if t > a[0] + tol && left + 1 < trace.len() {
            let b = trace[left + 1];
            value += (b[channel] - value) * ((t - a[0]) / (b[0] - a[0]));
        }
        x.push(value);
    }
    Ok((x, sample_hz, true))
}

#[derive(Clone, Copy, Default)]
struct Complex(f64, f64);

impl Complex {
    fn unit(theta: f64) -> Self {
        let (s, c) = theta.sin_cos();
        Self(c, s)
    }
    fn mul(self, b: Self) -> Self {
        Self(self.0 * b.0 - self.1 * b.1, self.0 * b.1 + self.1 * b.0)
    }
}

fn radix2(x: &mut [Complex], inverse: bool) {
    let n = x.len();
    debug_assert!(n.is_power_of_two());
    let shift = usize::BITS - n.trailing_zeros();
    for i in 1..n {
        let j = i.reverse_bits() >> shift;
        if i < j {
            x.swap(i, j);
        }
    }
    let sign = if inverse { 1. } else { -1. };
    // Visit butterflies in contiguous blocks, including on long acquisitions.
    let mut roots = Vec::with_capacity(n / 2);
    let mut width = 2;
    while width <= n {
        let half = width / 2;
        roots.clear();
        roots.extend((0..half).map(|j| Complex::unit(sign * TAU * j as f64 / width as f64)));
        for block in x.chunks_exact_mut(width) {
            let (lo, hi) = block.split_at_mut(half);
            for ((left, right), &w) in lo.iter_mut().zip(hi).zip(&roots) {
                let a = *left;
                let b = right.mul(w);
                *left = Complex(a.0 + b.0, a.1 + b.1);
                *right = Complex(a.0 - b.0, a.1 - b.1);
            }
        }
        width *= 2;
    }
    if inverse {
        for v in x {
            v.0 /= n as f64;
            v.1 /= n as f64;
        }
    }
}

// Bluestein's identity 2jk = j² + k² - (j-k)² converts the exact N-point DFT
// to a linear convolution. Padding is internal only, so the bin spacing remains
// fs/N. The final unit-magnitude chirp can be omitted for a magnitude spectrum.
fn magnitudes(x: &[f64]) -> Vec<f64> {
    let n = x.len();
    let a = if n.is_power_of_two() {
        let mut a = x.iter().map(|&v| Complex(v, 0.)).collect::<Vec<_>>();
        radix2(&mut a, false);
        a
    } else {
        let m = (2 * n - 1).next_power_of_two();
        let mut a = vec![Complex::default(); m];
        let mut b = vec![Complex::default(); m];
        for (j, v) in x.iter().enumerate() {
            // Reduce the angle before conversion. u64 also covers wasm32.
            let p = (j as u64).pow(2) % (2 * n as u64);
            let w = Complex::unit(PI * p as f64 / n as f64);
            a[j] = Complex(v * w.0, -v * w.1);
            b[j] = w;
            if j > 0 {
                b[m - j] = w;
            }
        }
        radix2(&mut a, false);
        radix2(&mut b, false);
        for (v, w) in a.iter_mut().zip(b) {
            *v = v.mul(w);
        }
        radix2(&mut a, true);
        a
    };
    a[..=n / 2].iter().map(|v| v.0.hypot(v.1)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::circuit::{measurement::Settings, Graph, Input};

    fn close(actual: f64, expected: f64) {
        let tol = 1e-10 * expected.abs().max(1.);
        assert!(
            (actual - expected).abs() < tol,
            "got {actual}, expected {expected}"
        );
    }

    #[test]
    fn power_of_two_prime_and_composite_match_direct_dft() {
        for n in [64, 97, 110] {
            let x: Vec<_> = (0..n)
                .map(|j| (j as f64 * 0.349).cos() + 0.2 * j as f64)
                .collect();
            let a = magnitudes(&x);
            assert_eq!(a.len(), n / 2 + 1);
            for (k, &amp) in a.iter().enumerate() {
                let (mut re, mut im) = (0., 0.);
                for (j, v) in x.iter().enumerate() {
                    let (s, c) = (-TAU * (k * j) as f64 / n as f64).sin_cos();
                    re += c * v;
                    im += s * v;
                }
                close(amp, re.hypot(im));
            }
        }
    }

    #[test]
    fn removes_dc_and_corrects_hann_gain_in_both_units() {
        for n in [256, 601] {
            let trace: Vec<_> = (0..n)
                .map(|j| {
                    let angle = TAU * j as f64 / n as f64;
                    let ac = SQRT_2 * (2. * (6. * angle).sin() + 0.1 * (55. * angle).cos());
                    [j as f64 * 0.5, 500. + ac, -12. + ac * 0.5, 0.1234]
                })
                .collect();
            let s = analyze(&trace, 1, Source::Synthetic).unwrap();
            assert!(!s.resampled);
            assert_eq!(s.samples, n);
            close(s.sample_hz, 2e6);
            close(s.resolution_hz, 2e6 / n as f64);
            let peak = s.peak.unwrap();
            close(peak.hz, 6. * s.resolution_hz);
            close(peak.rms, 2.);
            close(peak.db, 126.02059991328);
            let line = s.emi_peak.unwrap();
            close(line.hz, 55. * s.resolution_hz);
            close(line.rms, 0.1);
            close(line.db, 100.);
            let csv = String::from_utf8(s.csv("L1,\"电流\"")).unwrap();
            assert!(csv.contains("wl.scope-spectrum.v1,synthetic,1,\"L1,\"\"电流\"\"\",A,dBµA,"));
            assert!(csv.contains("hann_periodic,0.5,") && csv.contains("aliasing_possible"));
            let v = analyze(&trace, 2, Source::Simulation).unwrap();
            close(v.peak.unwrap().db, 120.);
            close(v.emi_peak.unwrap().rms, 0.05);
            let dc = analyze(&trace, 3, Source::Residual).unwrap();
            assert_eq!((dc.peak, dc.emi_peak), (None, None));
            assert!(dc
                .bins
                .iter()
                .all(|b| b.rms == 0. && b.db == f64::NEG_INFINITY));
            let csv = String::from_utf8(dc.csv("R1")).unwrap();
            assert!(csv.contains("synthetic_residual,3,\"R1\",V,dBµV,"));
            assert_eq!(csv.lines().count(), 1 + n / 2);
            assert!(!csv.contains("inf"));
        }
    }

    #[test]
    fn nyquist_is_not_doubled_and_emi_range_is_bounded() {
        let alternating = |dt: f64| {
            let trace: Vec<_> = (0..64)
                .map(|i| [i as f64 * dt, if i % 2 == 0 { 3. } else { -3. }, 0., 0.])
                .collect();
            analyze(&trace, 1, Source::Simulation).unwrap()
        };
        let low = alternating(5.);
        assert!(low.emi_peak.is_none());
        close(low.peak.unwrap().hz, 100_000.);
        close(low.peak.unwrap().rms, 3.);
        let fast = alternating(0.01);
        assert!(fast.peak.unwrap().hz > EMI_HIGH_HZ);
        assert!(!fast.peak.unwrap().in_emi_band());
        let edge = alternating(1e6 / (2. * EMI_LOW_HZ));
        close(edge.emi_peak.unwrap().hz, EMI_LOW_HZ);
        let edge = alternating(1e6 / (2. * EMI_HIGH_HZ));
        close(edge.emi_peak.unwrap().hz, EMI_HIGH_HZ);
    }

    #[test]
    fn screens_only_available_bins_and_does_not_undo_aliasing() {
        let trace: Vec<_> = (0..100)
            .map(|i| {
                let t = i as f64 * 0.01;
                [
                    t,
                    (TAU * 40. * t).sin() + 0.1 * (TAU * 25. * t).sin(),
                    0.,
                    0.,
                ]
            })
            .collect();
        let s = analyze(&trace, 1, Source::Simulation).unwrap();
        close(s.peak.unwrap().hz, 40e6);
        close(s.emi_peak.unwrap().hz, 25e6);

        // Sampling a 1.4 MHz tone at 2 MS/s aliases it to 600 kHz.
        let trace: Vec<_> = (0..100)
            .map(|i| {
                let t = i as f64 * 0.5;
                [t, 0., (TAU * 1.4 * t).sin(), 0.]
            })
            .collect();
        let s = analyze(&trace, 2, Source::Synthetic).unwrap();
        close(s.nyquist_hz, 1e6);
        close(s.emi_peak.unwrap().hz, 600e3);
        close(s.peak.unwrap().rms, 1. / SQRT_2);
    }

    #[test]
    fn irregular_trace_uses_largest_gap_and_preserves_edge_limits() {
        // Grid t = 8.0 is before the jump and must interpolate to its left limit.
        let mut trace = vec![[0., 0., 0., 0.]];
        for j in 1..=32 {
            let t = j as f64;
            if j == 8 {
                trace.push([7.5, 7.5, 0., 0.]);
                trace.push([8.5, 8.5, 0., 0.]);
                trace.push([8.5, 108.5, 0., 0.]);
                continue;
            }
            if j == 16 {
                trace.push([t, 116., 0., 0.]);
            }
            let offset = if j < 8 {
                0.
            } else if j < 16 {
                100.
            } else {
                200.
            };
            trace.push([t, t + offset, 0., 0.]);
        }
        let (x, rate, changed) = uniform(&trace, 1).unwrap();
        assert!(changed);
        close(rate, 1e6);
        assert_eq!(x.len(), 33);
        assert_eq!((x[8], x[9], x[16]), (8., 109., 216.));
        for r in &mut trace {
            r[0] *= 0.1;
        }
        let (scaled, rate, _) = uniform(&trace, 1).unwrap();
        assert_eq!(scaled.len(), x.len());
        close(rate, 10e6);
    }

    #[test]
    fn inverter_raw_and_synthetic_recover_twenty_khz_and_ninth_harmonic() {
        let mut window: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/mft/v1/design.json")).unwrap();
        window["secondary_offsets_mm"] = serde_json::json!([0]);
        let out = Input {
            schema: "wl.circuit.v1".into(),
            graph: Graph::inverter(),
            window,
        }
        .solve(|_| true)
        .unwrap();
        let record = Settings::default().measure(&out).unwrap();
        for (rows, source, count, fs) in [
            (&out.trace, Source::Simulation, 1201, 4e6),
            (&record.trace, Source::Synthetic, 6001, 20e6),
        ] {
            let s = analyze(rows, 2, source).unwrap();
            assert_eq!(s.samples, count);
            assert_eq!(s.resampled, source == Source::Simulation);
            close(s.sample_hz, fs);
            close(s.nyquist_hz, fs * 0.5);
            let peak = s.peak.unwrap();
            let emi = s.emi_peak.unwrap();
            assert!((peak.hz - 20_000.).abs() < s.resolution_hz / 2.);
            assert!((emi.hz - 180_000.).abs() < s.resolution_hz / 2.);
            assert!((305.0..330.0).contains(&peak.rms));
            assert!((35.0..45.0).contains(&emi.rms));
        }
    }

    #[test]
    fn rejects_short_unsorted_and_invalid_samples() {
        let short = [[0.; 4]; 10];
        let err = |r: &[[f64; 4]]| analyze(r, 1, Source::Simulation).unwrap_err();
        assert!(err(&short).contains("至少"));
        assert!(err(&[[2.; 4]; 40]).contains("至少"));
        let mut trace: Vec<_> = (0..32).map(|i| [i as f64, 0., 0., 0.]).collect();
        assert!(analyze(&trace, 0, Source::Simulation).is_err());
        trace[31][0] = 1000.;
        assert!(err(&trace).contains("至少"));
        trace[31][0] = 0.;
        assert!(err(&trace).contains("递增"));
        trace[31][1] = f64::NAN;
        assert!(err(&trace).contains("有限"));
    }
}
