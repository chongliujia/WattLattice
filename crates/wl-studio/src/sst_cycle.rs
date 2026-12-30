//! Reconstruct the local SPS waveform from the voltages at the beginning
//! of an interval, not from the slowly sampled end-of-cycle current envelope.
use crate::{
    circuit::two_periods,
    sst::{Input, Output},
};
use wl_physics::Dab;
use wl_solver::dab;

impl Output {
    /// Two adjacent solved cycles, or two periods of the local SPS solution at fixed bus
    /// voltages. Columns in order: µs, primary A, MV bridge V, LV bridge V.
    pub fn switching_cycle(&self, input: &Input, index: usize) -> Result<Vec<[f64; 4]>, String> {
        if self.switching.is_some() {
            return self.adjacent_cycles(input, index);
        }
        if input.switching.is_some() {
            return Err("SST waveform and input disagree".into());
        }
        let sample = self.samples.get(index).ok_or("Missing SST sample")?;
        let buses = self.samples[index.saturating_sub(1)];
        let model = Dab {
            vin_v: buses.link_v,
            vout_v: buses.output_v,
            ratio: input.ratio,
            frequency_hz: input.dab_khz * 1000.,
            series_h: input.series_uh * 1e-6,
            series_ohm: input.series_mohm * 1e-3,
        };
        let point =
            dab::at_phase(model, sample.phase_deg.to_radians()).map_err(|e| e.to_string())?;
        if (point.peak_a - sample.dab_peak_a).abs() > 1e-7 * point.peak_a.max(1.)
            || (point.pout_w * 1e-3 - sample.dab_kw).abs() > 1e-7 * sample.dab_kw.abs().max(1.)
        {
            return Err("SST waveform and input disagree".into());
        }
        let mut trace = two_periods(model, &point);
        for row in &mut trace {
            row[3] /= model.ratio;
        }
        Ok(trace)
    }
}

#[test]
fn local_cycle_uses_previous_bus_state_and_physical_secondary_voltage() {
    let p = Input::default();
    let out = p.solve(|_, _| true).unwrap();
    for i in [0, 1, 6025, out.samples.len() - 1] {
        let wave = out.switching_cycle(&p, i).unwrap();
        let buses = out.samples[i.saturating_sub(1)];
        let peak = wave.iter().map(|v| v[1].abs()).fold(0., f64::max);
        assert!((peak - out.samples[i].dab_peak_a).abs() < 1e-7);
        assert!(wave
            .iter()
            .all(|s| s[2].abs() == buses.link_v && (s[3].abs() - buses.output_v).abs() < 1e-7));
        assert!((wave.last().unwrap()[0] - 20.).abs() < 1e-7);
    }
    assert!(out.switching_cycle(&p, out.samples.len()).is_err());
    let mut changed = p;
    changed.series_uh += 5.;
    assert!(out.switching_cycle(&changed, 500).is_err());
}
