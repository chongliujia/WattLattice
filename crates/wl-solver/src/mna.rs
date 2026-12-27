//! Switched transient, SI units. Bipolar branch current and voltage are
//! positive from terminal a to b. Node 0 is the voltage reference.
//!
//! The source-constrained nodal equations are the Schur complement of MNA.
//! Each island has its own reference. An ideal source loop, an initial
//! capacitor/source conflict or a singular system returns a diagnostic.
//! No artificial capacitor ESR or inductor series loss is added.
//!
//! Semiconductor branches have 1 nS leakage, diode slope resistance 10 mΩ,
//! and body/freewheel diode knees of 0.7 V. An enabled MOSFET is bilateral.
//! An enabled IGBT has a unilateral 1.2 V knee. Output capacitance requires
//! an explicit branch. No reverse recovery, saturation or thermal model.
//! Refine max_step_s to check convergence, especially near diode commutation.
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, PartialEq)]
pub struct Circuit {
    /// Dense node identifiers 0..nodes, including the reference.
    pub nodes: usize,
    pub branches: Vec<Branch>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Branch {
    pub a: usize,
    pub b: usize,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Source(f64),
    Resistor(f64),
    Inductor(f64),
    Capacitor(f64),
    /// Constant Coss. Unlike a user-specified zero-state capacitor, this
    /// branch can share an imposed supply voltage with other Coss branches.
    OutputCapacitor(f64),
    /// Anode at a, parameter is the forward knee voltage.
    Diode(f64),
    /// Drain at a, source at b. Body diode from b to a.
    Mosfet(Pwm),
    /// Collector at a with an antiparallel freewheel diode.
    Igbt(Pwm),
    /// Dots at a and c. Ratio Np/Ns. Leakage inductance on the primary.
    Transformer {
        c: usize,
        d: usize,
        ratio: f64,
        leakage_h: f64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pwm {
    pub frequency_hz: f64,
    pub duty: f64,
    /// Positive angles delay the pulse.
    pub phase_deg: f64,
    /// Both legs delay turn-on only, so each commutation includes one dead time.
    pub dead_s: f64,
    /// Bound on the deviation of any one clock period from nominal, in seconds.
    /// Equal frequency, bound and seed select the same clock for all branches.
    pub jitter_s: f64,
    pub jitter_seed: u32,
    pub inverted: bool,
    pub on_ohm: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    pub duration_s: f64,
    pub max_step_s: f64,
    /// Branch index. The transformer probe reads the primary current.
    pub current: usize,
    pub voltage: [(usize, usize); 2],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    /// [time in seconds, A, V, V], including both sides of each PWM edge.
    pub trace: Vec<[f64; 4]>,
    pub peak_a: f64,
    pub rms_a: f64,
    pub steps: usize,
}

mod jitter;
mod matrix;
mod stage;
mod topology;

use stage::Engine;
use topology::Plan;
use Kind::*;

const N: usize = 64;
const MAX_STEPS: usize = 200_000;
type Vector = [f64; N];

#[derive(Clone, Copy)]
struct State {
    v: Vector,
    i: Vector,
}

impl State {
    fn zero() -> Self {
        Self {
            v: [0.; N],
            i: [0.; N],
        }
    }

    fn sample(&self, t: f64, cfg: Config) -> [f64; 4] {
        let [u, w] = cfg.voltage.map(|(a, b)| self.v[a] - self.v[b]);
        [t, self.i[cfg.current], u, w]
    }
}

impl Pwm {
    fn valid(self) -> bool {
        let d = self.dead_s * self.frequency_hz;
        let deviation = self.jitter_s * self.frequency_hz;
        let short = self.duty.min(1. - self.duty) * (1. - deviation);
        // Distinguish both edges even at the cumulative phase after the
        // maximum allowed number of cycles. Zero width means static drive.
        let resolved = short == 0. && d == 0. || short - d >= 1e-10 && (d == 0. || d >= 1e-10);
        (1.0..=1e7).contains(&self.frequency_hz)
            && (0.0..=1.).contains(&self.duty)
            && self.phase_deg.abs() <= 36000.
            && self.dead_s >= 0.
            && (0.0..=0.1 + 4. * f64::EPSILON).contains(&deviation)
            && (deviation == 0. || short > 0.)
            && resolved
            && (1e-6..=1e6).contains(&self.on_ohm)
    }

    /// State at the right-hand limit and the next absolute edge time.
    /// Integer cycle numbers prevent drift over long PWM trains.
    pub fn gate(self, t: f64) -> (bool, f64) {
        if self.duty == 0. || self.duty == 1. {
            return ((self.duty == 1.) != self.inverted, f64::INFINITY);
        }
        if self.jitter_s > 0. {
            return self.jittered_gate(t);
        }
        let lag = (self.phase_deg / 360.).rem_euclid(1.);
        let cycles = t * self.frequency_hz - lag;
        let right = cycles + 32. * f64::EPSILON * cycles.abs().max(1.);
        let x = right.rem_euclid(1.);
        let dead = self.dead_s * self.frequency_hz;
        let (start, end) = if self.inverted {
            (self.duty + dead, 1.)
        } else {
            (dead, self.duty)
        };
        let next = |edge: f64| ((right - edge).floor() + 1. + edge + lag) / self.frequency_hz;
        (x >= start && x < end, next(start).min(next(end)))
    }
}

impl Circuit {
    pub fn validate(&self, cfg: Config) -> Result<()> {
        self.prepare(cfg).map(|_| ())
    }

    fn prepare(&self, cfg: Config) -> Result<(Plan, f64)> {
        if !(2..=N).contains(&self.nodes) || !(1..=N).contains(&self.branches.len()) {
            return Err("瞬态求解支持 2 至 64 个节点、1 至 64 条支路".into());
        }
        if cfg.current >= self.branches.len()
            || cfg
                .voltage
                .iter()
                .any(|&(a, b)| a >= self.nodes || b >= self.nodes)
        {
            return Err("电流或电压探针越界".into());
        }
        let time = 1e-12..=1e3;
        if !time.contains(&cfg.duration_s) || !time.contains(&cfg.max_step_s) {
            return Err("仿真时长和最大步长应在 1 ps 至 1000 s 之间".into());
        }
        let pair = |a: usize, b: usize| a < self.nodes && b < self.nodes && a != b;
        let mut step = cfg.max_step_s;
        for (k, b) in self.branches.iter().enumerate() {
            if !pair(b.a, b.b) {
                return Err(format!("第 {} 条支路的端点短接或越界", k + 1));
            }
            let valid = match b.kind {
                Source(v) => v.abs() <= 1e6,
                Resistor(r) => (1e-6..=1e9).contains(&r),
                Capacitor(x) | OutputCapacitor(x) | Inductor(x) => (1e-12..=1e3).contains(&x),
                Diode(v) => (0.0..=100.).contains(&v),
                Mosfet(p) | Igbt(p) => {
                    if p.duty > 0. && p.duty < 1. {
                        let shortest = 1. / (40. * p.frequency_hz) - p.jitter_s / 40.;
                        step = step.min(shortest);
                    }
                    p.valid()
                }
                Transformer {
                    c,
                    d,
                    ratio,
                    leakage_h,
                } => {
                    pair(c, d)
                        && (1e-4..=1e4).contains(&ratio)
                        && (1e-12..=1e3).contains(&leakage_h)
                }
            };
            if !valid {
                return Err(format!("第 {} 条支路的参数、PWM 脉宽或死区无效", k + 1));
            }
        }
        let estimate = (cfg.duration_s / step - 1e-10).ceil().max(1.);
        if estimate > MAX_STEPS as f64 {
            return Err(
                "预计超过 200000 步，请缩短时长或增大步长（每个 PWM 周期至少 40 步）".into(),
            );
        }
        let plan = Plan::new(self, cfg)?;
        if 2 * estimate as u64 * matrix::cost(plan.regular.size, self.branches.len())
            > matrix::MAX_WORK
        {
            return Err("预计矩阵运算量超出预算，请缩短仿真时长或简化网络".into());
        }
        Ok((plan, step))
    }

    /// Stiffly accurate second-order SDIRK. Each exact PWM edge
    /// splits the integration interval. Only the algebraic variables may
    /// jump there. An adaptive nonlinear iteration resolves diode conduction
    /// at each stage; diode crossings inside a time step are not located.
    pub fn solve(&self, cfg: Config, progress: impl FnMut(f64) -> bool) -> Result<Output> {
        self.segment(cfg, None, 0., cfg.duration_s, progress)
            .map(|(out, _)| out)
    }

    /// Subsequent blocks start from the preceding *right* limit. Absolute
    /// edge times leave the PWM phase intact across arbitrary block lengths.
    fn segment(
        &self,
        cfg: Config,
        carry: Option<State>,
        start: f64,
        end: f64,
        mut progress: impl FnMut(f64) -> bool,
    ) -> Result<(Output, State)> {
        let (plan, max_step) = self.prepare(cfg)?;
        let mut engine = Engine {
            c: self,
            plan,
            matrix: Default::default(),
            gates: [false; N],
        };
        let mut out = Output {
            trace: vec![],
            peak_a: 0.,
            rms_a: 0.,
            steps: 0,
        };
        if !(end > start && end.is_finite() && start + max_step > start) {
            return Err("连续仿真已达到时间分辨率上限".into());
        }
        let mut t = start;
        let mut state = carry.unwrap_or(engine.plan.initial);
        let mut sum = 0.;
        let mut report = |time: f64| -> Result<()> {
            if progress((time - start) / (end - start)) {
                Ok(())
            } else {
                Err("求解已取消".into())
            }
        };
        report(start)?;
        loop {
            let mut event = end;
            let mut switched = t == 0.;
            for (k, b) in self.branches.iter().enumerate() {
                if let Mosfet(p) | Igbt(p) = b.kind {
                    let (gate, next) = p.gate(t);
                    switched |= gate != engine.gates[k];
                    engine.gates[k] = gate;
                    event = event.min(next);
                }
            }
            if t == start && carry.is_some() {
                out.push(state.sample(t, cfg));
            } else if switched {
                state = engine.stage(&state, 0.)?;
                out.push(state.sample(t, cfg));
            }
            if t == end {
                break;
            }
            // A user-specified integral number of PWM periods can differ
            // from an independently computed edge by a few ulps.
            if end - event <= 32. * f64::EPSILON * end {
                event = end;
            }
            let prefix = engine.edge_steps(t, event, max_step)?;
            let regular = prefix.last().map_or(t, |&(_, time)| time);
            let span = event - regular;
            if span <= 0. {
                return Err("PWM 边沿间隔低于时间分辨率".into());
            }
            let count = (span / max_step - 1e-10).ceil().max(1.) as usize;
            if out.steps + prefix.len() + count > MAX_STEPS {
                return Err("对齐 PWM 边沿后超过 200000 步，请缩短仿真时长".into());
            }
            let h = span / count as f64;
            let grid = (1..=count).map(|j| {
                let time = if j == count {
                    event
                } else {
                    regular + j as f64 * h
                };
                (h, time)
            });
            for (h, time) in prefix.into_iter().chain(grid) {
                if out.steps > 0 && out.steps.is_multiple_of(64) {
                    report(time - h)?;
                }
                let (end, i2) = engine.advance(&state, h, cfg.current)?;
                state = end;
                sum += h * i2;
                out.push(state.sample(time, cfg));
                out.steps += 1;
            }
            t = event;
        }
        report(t)?;
        out.rms_a = (sum / cfg.duration_s).sqrt();
        if !out.rms_a.is_finite() || !out.trace.iter().flatten().all(|x| x.is_finite()) {
            return Err("瞬态波形超出数值范围".into());
        }
        Ok((out, state))
    }
}

/// Advances a fixed, validated circuit by one record at a time. If a solve is
/// cancelled or fails, the last committed physical state remains usable.
pub struct Transient {
    circuit: Circuit,
    config: Config,
    state: Option<State>,
    blocks: u64,
}

impl Transient {
    pub fn new(circuit: Circuit, config: Config) -> Result<Self> {
        circuit.validate(config)?;
        Ok(Self {
            circuit,
            config,
            state: None,
            blocks: 0,
        })
    }
    pub fn advance(&mut self, progress: impl FnMut(f64) -> bool) -> Result<Output> {
        let start = self.blocks as f64 * self.config.duration_s;
        let end = (self.blocks + 1) as f64 * self.config.duration_s;
        let (out, state) = self
            .circuit
            .segment(self.config, self.state, start, end, progress)?;
        self.state = Some(state);
        self.blocks += 1;
        Ok(out)
    }
}

impl Output {
    fn push(&mut self, row: [f64; 4]) {
        self.peak_a = self.peak_a.max(row[1].abs());
        self.trace.push(row);
    }
}

impl Engine<'_> {
    fn advance(&mut self, start: &State, h: f64, current: usize) -> Result<(State, f64)> {
        // Alexander's two-stage L-stable scheme. The same weights integrate
        // i², so finite jumps contribute no spurious trapezoid area.
        const GAMMA: f64 = 1. - std::f64::consts::FRAC_1_SQRT_2;
        const WEIGHT: f64 = (1. - GAMMA) / GAMMA;
        let first = self.stage(start, GAMMA * h)?;
        let mut base = *start;
        for k in 0..self.c.nodes {
            base.v[k] += WEIGHT * (first.v[k] - start.v[k]);
        }
        for k in 0..self.c.branches.len() {
            base.i[k] += WEIGHT * (first.i[k] - start.i[k]);
        }
        let end = self.stage(&base, GAMMA * h)?;
        let i2 = (1. - GAMMA) * first.i[current].powi(2) + GAMMA * end.i[current].powi(2);
        Ok((end, i2))
    }
}

#[cfg(test)]
mod tests;
