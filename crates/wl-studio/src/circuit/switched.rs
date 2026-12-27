//! Compile the drawing into an electrical netlist. Only terminals connected
//! by wires share a potential. Visual crossings and coincident XY never do.
use super::{stage, topology::range, Gate, Graph, Input, Kind, Output, Part, Pin, Pwm, Result};
use std::collections::{HashMap, HashSet};
use wl_solver::mna;

pub(super) struct Network {
    pub(super) circuit: mna::Circuit,
    pub(super) config: mna::Config,
    channels: [String; 3],
    transformer: Option<super::TransformerModel>,
}

impl Graph {
    /// Check topology and simulation budget before running a potentially
    /// expensive FEM job. Reference the first source's negative terminal.
    pub(super) fn network(&self) -> Result<Network> {
        self.validate()?;
        let pwm = self.pwm;
        if !(0.001..=10_000.).contains(&pwm.frequency_khz)
            || !(40..=10_000).contains(&pwm.steps_per_period)
        {
            return Err("频率应在 0.001 至 10000 kHz，每周期 40 至 10000 步".into());
        }
        let pulse_ns = pwm.duty_pct.min(100. - pwm.duty_pct) * 1e4 / pwm.frequency_khz;
        if !(0.0..=100.).contains(&pwm.duty_pct)
            || pwm.dead_ns < 0.
            || (pwm.dead_ns > 0. && pwm.dead_ns >= pulse_ns)
        {
            return Err("占空比应在 0 至 100 %，死区应非负且短于导通与关断时间".into());
        }
        if !(0.0..=pwm.max_jitter_ns()).contains(&pwm.jitter_ns) {
            return Err("周期抖动应在零与标称周期的 10% 之间".into());
        }
        if pwm.jitter_ns > 0. {
            if pulse_ns == 0. || !self.parts.iter().any(|p| p.kind.is_switch()) {
                return Err("周期抖动需要有脉冲的 MOSFET 或 IGBT".into());
            }
            let minimum = (1e6 / pwm.frequency_khz - pwm.jitter_ns)
                * (pwm.duty_pct.min(100. - pwm.duty_pct) / 100.);
            if pwm.dead_ns >= minimum {
                return Err("死区过长，请减小死区或周期抖动".into());
            }
        }
        if !(0.001..=1e9).contains(&self.duration_us) {
            return Err("仿真时长应在 0.001 至 1e9 µs 之间".into());
        }
        if let Some(p) = self
            .parts
            .iter()
            .find(|p| matches!(p.kind, Kind::Primary | Kind::Secondary | Kind::Sink))
        {
            return Err(format!(
                "{} 是 DAB 专用模块，开关网络请使用分立器件和直流电源",
                p.label()
            ));
        }
        let parts: Vec<_> = self
            .parts
            .iter()
            .filter(|p| p.kind != Kind::Junction)
            .collect();
        let source = parts
            .iter()
            .position(|p| p.kind == Kind::Source)
            .ok_or("缺少直流电源，首个电源负极用作参考点")?;
        let (nodes, count) = self.nets(parts[source].pin(1))?;
        let mut branches = Vec::with_capacity(parts.len());
        for &part in &parts {
            let node = |port| nodes[&part.pin(port)];
            let (a, b) = (node(0), node(1));
            if a == b || (part.kind == Kind::Transformer && node(2) == node(3)) {
                return Err(format!("{} 的两端被导线短接，请检查接线点", part.label()));
            }
            let kind = if part.kind == Kind::Transformer {
                // Graph::check does not yet have a project. Use nominal
                // parameters for structural validation only. Input::switched
                // unconditionally replaces them before solving.
                mna::Kind::Transformer {
                    c: node(2),
                    d: node(3),
                    ratio: 1.,
                    leakage_h: 1e-6,
                }
            } else {
                device(part, pwm)?
            };
            branches.push(mna::Branch { a, b, kind });
        }
        let mut circuit = mna::Circuit {
            nodes: count,
            branches,
        };
        let [current, v1, v2] = probes(&parts, pwm, source)?;
        let voltage = [v1, v2].map(|index| {
            let b = circuit.branches[index];
            (b.a, b.b)
        });
        // Bind probes before expanding the schematic. The first source's
        // voltage is measured at the external posts, after the series drop.
        pwm.parasitics(&mut circuit, source)?;
        let config = mna::Config {
            duration_s: self.duration_us * 1e-6,
            max_step_s: pwm.max_step_s(),
            current,
            voltage,
        };
        circuit.validate(config)?;
        let current_name = if pwm.coss_pf > 0. && parts[current].kind.is_switch() {
            "导通电流（不含 Coss）"
        } else {
            "电流"
        };
        let channels = [
            format!("{} {current_name}", parts[current].label()),
            format!("{} 电压", parts[v1].label()),
            format!("{} 电压", parts[v2].label()),
        ];
        Ok(Network {
            circuit,
            config,
            channels,
            transformer: None,
        })
    }

    fn nets(&self, ground: Pin) -> Result<(HashMap<Pin, usize>, usize)> {
        let parts: HashMap<_, _> = self.parts.iter().map(|p| (p.id, p)).collect();
        let mut links: HashMap<Pin, Vec<Pin>> = HashMap::new();
        for wire in &self.wires {
            for (a, b) in [(wire.a, wire.b), (wire.b, wire.a)] {
                let part = parts[&a.part];
                if a.part == b.part {
                    return Err(format!("{} 自连短路，请断开导线", part.label()));
                }
                let linked = links.entry(a).or_default();
                if linked.contains(&b) || (!linked.is_empty() && part.kind != Kind::Junction) {
                    return Err(format!(
                        "{} 端口 {} 重复接线，分支请使用接线点",
                        part.label(),
                        a.port
                    ));
                }
                linked.push(b);
            }
        }
        let pins = self
            .parts
            .iter()
            .flat_map(|p| (0..p.kind.pins()).map(|i| p.pin(i)));
        for pin in pins.clone() {
            let part = parts[&pin.part];
            let degree = links.get(&pin).map_or(0, Vec::len);
            if degree == 0 || (degree == 1 && part.kind == Kind::Junction) {
                return Err(format!(
                    "{} 端口 {} 开路，请补全连线",
                    part.label(),
                    pin.port
                ));
            }
        }

        // Traverse components (including both transformer windings) to catch
        // isolated drawings without electrically joining isolated references.
        let mut visited = HashSet::new();
        let mut pending = vec![ground.part];
        while let Some(id) = pending.pop() {
            if visited.insert(id) {
                let p = parts[&id];
                for i in 0..p.kind.pins() {
                    pending.extend(links[&p.pin(i)].iter().map(|b| b.part));
                }
            }
        }
        if let Some(p) = self.parts.iter().find(|p| !visited.contains(&p.id)) {
            return Err(format!("{} 属于孤立支路，请接入主电路", p.label()));
        }

        // Traverse wires only. Assign IDs in terminal order, independent of
        // wire direction, ordering and randomized hash map iteration.
        let mut nodes = HashMap::new();
        let mut count = 0;
        for start in std::iter::once(ground).chain(pins) {
            if nodes.contains_key(&start) {
                continue;
            }
            let mut pending = vec![start];
            let mut terminals = 0;
            while let Some(pin) = pending.pop() {
                if nodes.insert(pin, count).is_none() {
                    terminals += usize::from(parts[&pin.part].kind != Kind::Junction);
                    pending.extend(links[&pin].iter().copied());
                }
            }
            if terminals < 2 {
                return Err(format!(
                    "{} 所在线路未接到其他器件",
                    parts[&start.part].label()
                ));
            }
            count += 1;
        }
        Ok((nodes, count))
    }
}

impl Pwm {
    /// Limit the clock's period deviation to 10% of the nominal period.
    pub fn max_jitter_ns(self) -> f64 {
        1e5 / self.frequency_khz
    }

    /// Maximum step before exact alignment to PWM edges. With Coss, use
    /// at least 32 steps per nominal bus LC period and a 2 ns ceiling.
    pub fn max_step_s(self) -> f64 {
        let mut step = 1. / (self.frequency_khz * 1000. * f64::from(self.steps_per_period));
        if self.jitter_ns > 0. {
            step -= self.jitter_ns * 1e-9 / f64::from(self.steps_per_period);
        }
        if self.coss_pf > 0. {
            step = step.min(2e-9);
            if self.bus_nh > 0. {
                let period = std::f64::consts::TAU * (self.bus_nh * self.coss_pf * 1e-21).sqrt();
                step = step.min(period / 32.);
            }
        }
        step
    }

    fn parasitics(self, circuit: &mut mna::Circuit, source: usize) -> Result<()> {
        use mna::Kind as M;
        for (name, value, min, unit) in [
            ("开关 Coss", self.coss_pf, 1., "pF"),
            ("母排电感", self.bus_nh, 0.001, "nH"),
            ("母排电阻", self.bus_mohm, 0.001, "mΩ"),
        ] {
            if value != 0. && !(min..=1e6).contains(&value) {
                return Err(format!("{name} 应为零或在 {min} 至 1e6 {unit} 之间"));
            }
        }
        if self.coss_pf > 0. {
            let original = circuit.branches.len();
            for k in 0..original {
                let b = circuit.branches[k];
                if matches!(b.kind, M::Mosfet(_) | M::Igbt(_)) {
                    circuit.branches.push(mna::Branch {
                        kind: M::OutputCapacitor(self.coss_pf * 1e-12),
                        ..b
                    });
                }
            }
            if circuit.branches.len() == original {
                return Err("Coss 需要 MOSFET 或 IGBT，请添加功率开关或将 Coss 置零".into());
            }
            if self.max_step_s() < 1e-12 {
                return Err("母排 LC 振荡所需步长小于 1 ps，请检查寄生参数及单位".into());
            }
        } else if self.bus_nh > 0. && self.duty_pct > 0. && self.duty_pct < 100. {
            // A feed inductor terminated only by blocking switches can
            // otherwise dump its current into the 1 nS off-state leakage.
            let rail = circuit.branches[source].a;
            let switches = circuit
                .branches
                .iter()
                .enumerate()
                .filter(|(k, b)| *k != source && (b.a == rail || b.b == rail))
                .map(|(_, b)| match b.kind {
                    M::Mosfet(p) | M::Igbt(p) if b.a == rail => Some(p),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>();
            // A permanently conducting complementary pair still provides
            // a path. Examine both transitions of each shared-period drive.
            if matches!(circuit.branches[source].kind, M::Source(v) if v > 0.)
                && switches.is_some_and(|pwm| {
                    pwm.iter().any(|p| {
                        let (on, edge) = p.gate(0.);
                        let off = if on { edge } else { p.gate(edge).1 };
                        pwm.iter().all(|q| !q.gate(off).0)
                    })
                })
            {
                return Err(
                    "母排电感直接馈入开关，关断时缺少续流路径，请设置 Coss 或在母排侧接入支撑电容"
                        .into(),
                );
            }
        }
        for (value, kind) in [
            (self.bus_nh, M::Inductor(self.bus_nh * 1e-9)),
            (self.bus_mohm, M::Resistor(self.bus_mohm * 1e-3)),
        ] {
            if value > 0. {
                let a = circuit.nodes;
                circuit.nodes += 1;
                let b = std::mem::replace(&mut circuit.branches[source].a, a);
                circuit.branches.push(mna::Branch { a, b, kind });
            }
        }
        Ok(())
    }
}

impl Part {
    fn drive(&self, pwm: Pwm) -> mna::Pwm {
        mna::Pwm {
            frequency_hz: pwm.frequency_khz * 1000.,
            duty: pwm.duty_pct / 100.,
            dead_s: pwm.dead_ns * 1e-9,
            jitter_s: pwm.jitter_ns * 1e-9,
            jitter_seed: pwm.jitter_seed,
            phase_deg: self.phase_deg,
            inverted: self.gate == Gate::Low,
            on_ohm: self.value * 1e-3,
        }
    }

    /// Right-hand PWM command on a solved network. This is not a statement
    /// about channel or diode conduction. Use the integrator's edge convention.
    pub fn gate_high(&self, pwm: Pwm, time_us: f64) -> Option<bool> {
        self.kind
            .is_switch()
            .then(|| self.drive(pwm).gate(time_us * 1e-6).0)
    }
}

fn device(p: &Part, pwm: Pwm) -> Result<mna::Kind> {
    use mna::Kind as M;
    Ok(match p.kind {
        Kind::Source => {
            range(p, -1e6, 1e6, "V")?;
            M::Source(p.value)
        }
        Kind::Resistor => {
            range(p, 1e-3, 1e9, "mΩ")?;
            M::Resistor(p.value * 1e-3)
        }
        Kind::Inductor => {
            range(p, 1e-6, 1e9, "µH")?;
            M::Inductor(p.value * 1e-6)
        }
        Kind::Capacitor => {
            range(p, 1e-6, 1e9, "µF")?;
            M::Capacitor(p.value * 1e-6)
        }
        Kind::Diode => {
            range(p, 0., 100., "V")?;
            M::Diode(p.value)
        }
        Kind::Mosfet | Kind::Igbt => {
            range(p, 1e-3, 1e9, "mΩ")?;
            if p.phase_deg.abs() > 36_000. {
                return Err(format!("{} 的驱动相位应在 ±36000° 内", p.label()));
            }
            let drive = p.drive(pwm);
            if p.kind == Kind::Mosfet {
                M::Mosfet(drive)
            } else {
                M::Igbt(drive)
            }
        }
        _ => return Err(format!("{} 不是开关网络支路", p.label())),
    })
}

/// Explicit probes bind to stable part IDs, never to a drawing index. Missing
/// probes must be reselected instead of silently displaying another quantity.
fn probes(parts: &[&Part], p: Pwm, source: usize) -> Result<[usize; 3]> {
    let select = |id: u32, name: &str, preferred: &[Kind]| {
        if id != 0 {
            return parts
                .iter()
                .position(|part| part.id == id)
                .ok_or_else(|| format!("{name}测量支路 {id} 不存在或是接线点，请重新选择"));
        }
        Ok(preferred
            .iter()
            .find_map(|&k| parts.iter().position(|part| part.kind == k))
            .or_else(|| parts.iter().position(|part| part.kind != Kind::Source))
            .unwrap_or(source))
    };
    Ok([
        select(p.current, "电流", &[Kind::Inductor, Kind::Resistor])?,
        select(p.voltage1, "电压 1", &[Kind::Source])?,
        select(p.voltage2, "电压 2", &[Kind::Capacitor, Kind::Resistor])?,
    ])
}

impl Input {
    pub(super) fn live_network(&self, progress: &mut impl FnMut(&str) -> bool) -> Result<Network> {
        stage(progress, "构建节点")?;
        let mut network = self.graph.network()?;
        // Every transformer is a separate instance of the same design.
        network.transformer = self
            .graph
            .parts
            .iter()
            .any(|p| p.kind == Kind::Transformer)
            .then(|| self.transformer(progress))
            .transpose()?;
        if let Some(model) = &network.transformer {
            for branch in &mut network.circuit.branches {
                if let mna::Kind::Transformer {
                    ratio, leakage_h, ..
                } = &mut branch.kind
                {
                    *ratio = model.ratio;
                    *leakage_h = model.leakage_uh * 1e-6;
                }
            }
        }
        Ok(network)
    }

    pub(super) fn switched(&self, progress: &mut impl FnMut(&str) -> bool) -> Result<Output> {
        let Network {
            circuit,
            config,
            channels,
            transformer,
        } = self.live_network(progress)?;
        stage(progress, "MNA 瞬态")?;
        let mut last = 0;
        let mut out = circuit.solve(config, |fraction| {
            let step = (fraction * 10.) as usize;
            if step > last && step < 10 {
                last = step;
                progress(&format!("瞬态 {}%", step * 10))
            } else {
                progress("")
            }
        })?;
        stage(progress, "生成波形")?;
        for sample in &mut out.trace {
            sample[0] *= 1e6;
        }
        Ok(Output {
            schema: "wl.circuit-results.v1".into(),
            source: "simulation".into(),
            mode: "MNA".into(),
            status: "TRANSIENT".into(),
            peak_a: out.peak_a,
            rms_a: out.rms_a,
            leakage_uh: transformer.as_ref().map(|m| m.leakage_uh),
            series_uh: 0.,
            resistance_mohm: 0.,
            ratio: transformer.as_ref().map(|m| m.ratio),
            phase_deg: None,
            pout_w: None,
            pin_w: None,
            channels: Some(channels),
            steps: Some(out.steps),
            trace: out.trace,
        })
    }
}
