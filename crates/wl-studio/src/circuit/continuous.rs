//! Consecutive MNA acquisitions, each bounded by the static solve budgets.
use super::{
    measurement::{Sampler, Settings},
    Input, Result,
};
use wl_solver::mna::Transient;

pub struct Continuous {
    engine: Transient,
    instrument: Option<(Settings, Sampler)>,
}

pub struct Frame {
    /// [absolute µs, current A, probe 1 V, probe 2 V].
    pub trace: Vec<[f64; 4]>,
    pub measured: Vec<[f64; 4]>,
    pub residual: Vec<[f64; 4]>,
}

impl Input {
    pub fn continuous(
        &self,
        settings: Option<Settings>,
        mut progress: impl FnMut(&str) -> bool,
    ) -> Result<Continuous> {
        if self.schema != "wl.circuit.v1" || !self.graph.is_mna() {
            return Err("连续采集需要 MNA 瞬态电路".into());
        }
        let network = self.live_network(&mut progress)?;
        Ok(Continuous {
            engine: Transient::new(network.circuit, network.config)?,
            instrument: settings.map(|s| (s, Sampler::new(s.seed))),
        })
    }
}

impl Continuous {
    pub fn advance(&mut self, progress: impl FnMut(f64) -> bool) -> Result<Frame> {
        let mut trace = self.engine.advance(progress)?.trace;
        for row in &mut trace {
            row[0] *= 1e6;
        }
        let (measured, residual) = if let Some((s, state)) = &mut self.instrument {
            let samples = s.block(&trace, state)?;
            let residual = samples
                .trace
                .iter()
                .zip(samples.clean)
                .map(|(y, x)| [y[0], y[1] - x[1], y[2] - x[2], y[3] - x[3]])
                .collect();
            (samples.trace, residual)
        } else {
            (vec![], vec![])
        };
        Ok(Frame {
            trace,
            measured,
            residual,
        })
    }
}
