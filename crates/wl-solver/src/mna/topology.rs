//! Eliminate ideal voltage constraints before factorization. A supernode
//! represents equal voltage *increments*, so nonzero source offsets are kept.
//! At an instantaneous switching edge, capacitor voltages and inductor
//! currents are fixed. Two auxiliary projections handle capacitor loops and
//! cutsets of inductors without small fictitious resistors or time steps.
use super::{matrix::Matrix, Circuit, Config, Kind, Result, State, Vector, N};
use Kind::*;

#[derive(Clone, Copy)]
struct Groups([usize; N]);

impl Groups {
    fn new() -> Self {
        Self(std::array::from_fn(|i| i))
    }

    fn join(&mut self, a: usize, b: usize) -> bool {
        let (a, b) = (self.0[a], self.0[b]);
        if a == b {
            return false;
        }
        for i in &mut self.0 {
            if *i == a.max(b) {
                *i = a.min(b);
            }
        }
        true
    }
}

/// Each connected region has its own gauge at its lowest-numbered node.
/// Index N-1 collects all fixed rows; at most N-1 rows are unknown.
pub(super) struct Basis {
    pub map: [usize; N],
    pub size: usize,
}

impl Basis {
    fn new(n: usize, ties: Groups, regions: Groups) -> Self {
        let mut map = [N - 1; N];
        let mut size = 0;
        for i in 0..n {
            let r = ties.0[i];
            if i == r && r != ties.0[regions.0[i]] {
                map[i] = size;
                size += 1;
            }
            map[i] = map[r];
        }
        Self { map, size }
    }

    pub fn lift(&self, x: &Vector, v: &mut Vector, nodes: usize) {
        for i in 0..nodes {
            v[i] += x[self.map[i]];
        }
    }
}

pub(super) struct Plan {
    pub regular: Basis,
    pub edge: Basis,
    pub shifts: Basis,
    pub rates: Basis,
    pub initial: State,
    // (child, parent, branch index, incidence at child), parent first
    sources: Vec<(usize, usize, usize, f64)>,
}

/// Advance over a forest of ideal voltage constraints. Additional capacitor
/// edges can form cycles only when their prescribed initial voltages agree.
fn impose(c: &Circuit, caps: bool, state: &mut State) -> Result<Vec<(usize, usize, usize, f64)>> {
    let mut seen = [false; N];
    let mut tree = vec![];
    for root in 0..c.nodes {
        if seen[root] {
            continue;
        }
        seen[root] = true;
        let mut pending = vec![root];
        while let Some(a) = pending.pop() {
            for (k, b) in c.branches.iter().enumerate() {
                let volts = match b.kind {
                    Source(v) => v,
                    Capacitor(_) if caps => 0.,
                    _ => continue,
                };
                let (child, sign) = if a == b.a {
                    (b.b, -1.)
                } else if a == b.b {
                    (b.a, 1.)
                } else {
                    continue;
                };
                let target = state.v[a] + sign * volts;
                if !seen[child] {
                    seen[child] = true;
                    pending.push(child);
                    state.v[child] = target;
                    tree.push((child, a, k, sign));
                } else if (state.v[child] - target).abs() > 1e-10 * (1. + target.abs()) {
                    return Err("电容零初压与理想电压源冲突，请在充电路径串联电阻或电感".into());
                }
            }
        }
    }
    Ok(tree)
}

impl Plan {
    pub fn new(c: &Circuit, cfg: Config) -> Result<Self> {
        let mut sources = Groups::new();
        let mut caps = Groups::new();
        let mut static_net = Groups::new();
        let mut all = Groups::new();
        for b in &c.branches {
            if matches!(b.kind, Source(_)) && !sources.join(b.a, b.b) {
                return Err("理想电压源形成闭环或并联，支路电流不唯一".into());
            }
            if matches!(b.kind, Source(_) | Capacitor(_)) {
                caps.join(b.a, b.b);
            }
            if !matches!(b.kind, Inductor(_) | Transformer { .. }) {
                static_net.join(b.a, b.b);
            }
            all.join(b.a, b.b);
            if let Transformer { c, d, .. } = b.kind {
                all.join(c, d);
            }
        }
        for (a, b) in cfg.voltage {
            if all.0[a] != all.0[b] {
                return Err("电压探针跨越了彼此隔离的电路，请在同侧选择两个节点".into());
            }
        }
        let mut initial = State::zero();
        let tree = impose(c, false, &mut initial)?;
        initial = State::zero();
        impose(c, true, &mut initial)?;
        // Ordinary capacitors start at zero volts. Keep those constraints
        // and all supply offsets while balancing Coss charge on each free
        // supernode, e.g. a symmetric floating half bridge starts at Vdc/2.
        let fixed = caps;
        for b in &c.branches {
            if matches!(b.kind, OutputCapacitor(_)) {
                caps.join(b.a, b.b);
            }
        }
        let balance = Basis::new(c.nodes, fixed, caps);
        if balance.size > 0 {
            let mut matrix = Matrix::default();
            matrix.clear(&balance, c.branches.len())?;
            let mut charge = [0.; N];
            for &b in &c.branches {
                if let OutputCapacitor(cap) = b.kind {
                    matrix.stamp(&balance, b, cap);
                    b.inject(cap * b.voltage(&initial.v), &mut charge);
                }
            }
            let delta = matrix.solve(&balance, &charge, c.nodes)?;
            for (v, shift) in initial.v.iter_mut().zip(delta) {
                *v += shift;
            }
        }
        Ok(Self {
            regular: Basis::new(c.nodes, sources, all),
            edge: Basis::new(c.nodes, caps, static_net),
            shifts: Basis::new(c.nodes, static_net, all),
            rates: Basis::new(c.nodes, sources, caps),
            initial,
            sources: tree,
        })
    }

    pub fn source_currents(&self, state: &mut State, kcl: &mut Vector) {
        for &(child, parent, k, sign) in self.sources.iter().rev() {
            state.i[k] = -sign * kcl[child];
            kcl[parent] += kcl[child];
            kcl[child] = 0.;
        }
    }
}
