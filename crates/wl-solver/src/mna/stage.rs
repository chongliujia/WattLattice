//! PWL active-set Newton. On each Newton ray the derivative of the network
//! potential is monotone piecewise linear. Minimize along that ray when a
//! full step crosses diode knees and overshoots, rather than accepting an
//! inconsistent transistor state or alternating indefinitely.
use super::{matrix::Matrix, topology::Plan, Circuit, Kind, Result, State, Vector, N};
use Kind::*;

const OFF_S: f64 = 1e-9;
const DIODE_S: f64 = 100.;
const BODY_V: f64 = 0.7;
const IGBT_V: f64 = 1.2;

// Each pair is a knee voltage and the extra conductance beyond that knee.
fn knees(kind: Kind, on: bool) -> [(f64, f64); 2] {
    let forward = match kind {
        Diode(v) => (v, DIODE_S),
        Igbt(p) if on => (IGBT_V, 1. / p.on_ohm),
        _ => (0., 0.),
    };
    let reverse = match kind {
        Mosfet(_) | Igbt(_) => (BODY_V, DIODE_S),
        _ => (0., 0.),
    };
    [forward, reverse]
}

/// Current and incremental conductance at the trial voltage. h = 0 denotes
/// an instantaneous solve, in which the capacitor voltages are constrained.
fn point(kind: Kind, on: bool, h: f64, i0: f64, v: f64, dv: f64) -> (f64, f64) {
    match kind {
        Source(_) => (0., 0.),
        Resistor(r) => (v / r, 1. / r),
        Inductor(l) | Transformer { leakage_h: l, .. } => (i0 + h / l * v, h / l),
        Capacitor(_) | OutputCapacitor(_) if h == 0. => (0., 0.),
        Capacitor(c) | OutputCapacitor(c) => (c / h * dv, c / h),
        Diode(_) | Mosfet(_) | Igbt(_) => {
            let channel = match kind {
                Mosfet(p) if on => 1. / p.on_ohm,
                _ => 0.,
            };
            let [(vf, gf), (vr, gr)] = knees(kind, on);
            let g = channel + OFF_S;
            if v > vf {
                (v * g + (v - vf) * gf, g + gf)
            } else if v < -vr {
                (v * g + (v + vr) * gr, g + gr)
            } else {
                (v * g, g)
            }
        }
    }
}

pub(super) struct Engine<'a> {
    pub c: &'a Circuit,
    pub plan: Plan,
    pub matrix: Matrix,
    pub gates: [bool; N],
}

impl Engine<'_> {
    /// Resolve the fast Ron*Coss discharge at turn-on. A large initial
    /// SDIRK step alone can cross zero and produce a spurious reverse spike.
    /// Return only the short prefix; the regular grid covers the remainder.
    pub fn edge_steps(&self, start: f64, end: f64, max_step: f64) -> Result<Vec<(f64, f64)>> {
        let mut cap = f64::INFINITY;
        let mut resistance = f64::INFINITY;
        for b in &self.c.branches {
            match b.kind {
                OutputCapacitor(c) => cap = cap.min(c),
                Mosfet(p) | Igbt(p) => resistance = resistance.min(p.on_ohm),
                Resistor(r) => resistance = resistance.min(r),
                _ => {}
            }
        }
        let mut grid = Vec::new();
        let mut h = 0.25 * resistance * cap;
        let mut time = start;
        while h < max_step && 2. * h < end - time {
            if time + h <= time {
                return Err("开关 RC 时间常数低于当前时间分辨率，请缩短仿真时长".into());
            }
            time += h;
            grid.push((h, time));
            h *= 1.2;
        }
        Ok(grid)
    }

    // Length of a damped Newton correction, or None if every device remains
    // consistent at the full step to within an absolute current tolerance.
    fn search(&self, v: &Vector, g: &Vector, step: &Vector) -> Option<f64> {
        let mut changes = Vec::new();
        let mut curvature = 0.;
        for (k, b) in self.c.branches.iter().enumerate() {
            let delta = b.voltage(step);
            curvature += g[k] * delta * delta;
            if !matches!(b.kind, Diode(_) | Mosfet(_) | Igbt(_)) {
                continue;
            }
            for (sign, (vf, gain)) in [1., -1.].into_iter().zip(knees(b.kind, self.gates[k])) {
                let start = sign * v[k] - vf;
                let end = start + sign * delta;
                if (start > 0.) != (end > 0.) && gain * end.abs() > 1e-10 {
                    let cross = -start / (sign * delta);
                    let change = if end > 0. { gain } else { -gain };
                    changes.push((cross, change * delta * delta));
                }
            }
        }
        if changes.is_empty() {
            return None;
        }
        let derivative = |s: f64| {
            changes.iter().fold((s - 1.) * curvature, |d, (x, jump)| {
                d + jump * (s - x).max(0.)
            })
        };
        if derivative(1.) <= 0. {
            return Some(1.);
        }
        let (mut lo, mut hi) = (0., 1.);
        for _ in 0..56 {
            let mid = 0.5 * (lo + hi);
            if derivative(mid) > 0. {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        Some(hi)
    }

    pub fn stage(&mut self, base: &State, h: f64) -> Result<State> {
        let c = self.c;
        let mut increment = [0.; N];
        let mut g = [0.; N];
        let mut v = [0.; N];
        for _ in 0..48 {
            let basis = if h == 0. {
                &self.plan.edge
            } else {
                &self.plan.regular
            };

            let mut kcl = [0.; N];
            self.matrix.clear(basis, c.branches.len())?;
            for (k, &b) in c.branches.iter().enumerate() {
                let dv = b.voltage(&increment);
                v[k] = b.voltage(&base.v) + dv;
                let (i, slope) = point(b.kind, self.gates[k], h, base.i[k], v[k], dv);
                g[k] = slope;
                b.inject(i, &mut kcl);
                self.matrix.stamp(basis, b, slope);
            }
            let direction = self.matrix.solve(basis, &kcl, c.nodes)?;
            let damping = self.search(&v, &g, &direction);
            for j in 0..c.nodes {
                increment[j] += damping.unwrap_or(1.) * direction[j];
            }
            if damping.is_some() {
                continue;
            }

            let mut state = State::zero();
            for (j, x) in increment.iter().enumerate().take(c.nodes) {
                state.v[j] = base.v[j] + x;
            }
            kcl.fill(0.);
            for (k, b) in c.branches.iter().enumerate() {
                // Use the increment directly for capacitor current; subtracting
                // almost equal bus voltages here destroys low-current accuracy.
                state.i[k] = point(
                    b.kind,
                    self.gates[k],
                    h,
                    base.i[k],
                    b.voltage(&state.v),
                    b.voltage(&increment),
                )
                .0;
                b.inject(state.i[k], &mut kcl);
            }
            if h == 0. {
                self.instantaneous(&mut state, &mut kcl)?;
            }
            self.plan.source_currents(&mut state, &mut kcl);
            if !state
                .i
                .iter()
                .chain(&state.v)
                .chain(&kcl)
                .all(|x| x.is_finite())
            {
                return Err("瞬态解超出数值范围，请检查元件值和步长".into());
            }
            let mut scale = [1.; N];
            for (k, b) in c.branches.iter().enumerate() {
                let current = state.i[k].abs();
                scale[b.a] += current;
                scale[b.b] += current;
                match b.kind {
                    Transformer { c, d, ratio, .. } => {
                        scale[c] += ratio * current;
                        scale[d] += ratio * current;
                    }
                    Source(v) if (b.voltage(&state.v) - v).abs() > 1e-8 * v.abs().max(1.) => {
                        return Err(
                            "理想电源电压约束失去精度，请检查悬空节点或过高的共模电压".into()
                        );
                    }
                    _ => {}
                }
            }
            if kcl.iter().zip(scale).all(|(r, s)| r.abs() <= 1e-8 * s) {
                return Ok(state);
            }
            // Repeat the correction to refine a poorly scaled linear solve.
        }
        Err("二极管状态或节点电流未收敛，请检查短路、导通电阻并减小步长".into())
    }

    fn instantaneous(&mut self, state: &mut State, kcl: &mut Vector) -> Result<()> {
        let c = self.c;
        let basis = &self.plan.rates;
        if basis.size > 0 {
            // Capacitor currents are C*dV/dt. This auxiliary KCL solve also
            // distributes current correctly between parallel capacitors.
            self.matrix.clear(basis, c.branches.len())?;
            for &b in &c.branches {
                if let Capacitor(cap) | OutputCapacitor(cap) = b.kind {
                    self.matrix.stamp(basis, b, cap);
                }
            }
            let dvdt = self.matrix.solve(basis, kcl, c.nodes)?;
            for (k, b) in c.branches.iter().enumerate() {
                if let Capacitor(cap) | OutputCapacitor(cap) = b.kind {
                    state.i[k] = cap * b.voltage(&dvdt);
                    b.inject(state.i[k], kcl);
                }
            }
        }
        let basis = &self.plan.shifts;
        if basis.size > 0 {
            // A region linked only by inductors has an unknown common mode.
            // Enforce differentiated KCL on its boundary: sum(v_L/L) = 0.
            let mut residual = [0.; N];
            self.matrix.clear(basis, c.branches.len())?;
            for &b in &c.branches {
                if let Inductor(l) | Transformer { leakage_h: l, .. } = b.kind {
                    self.matrix.stamp(basis, b, 1. / l);
                    b.inject(b.voltage(&state.v) / l, &mut residual);
                }
            }
            let shifts = self.matrix.solve(basis, &residual, c.nodes)?;
            for (v, shift) in state.v.iter_mut().zip(shifts) {
                *v += shift;
            }
        }
        Ok(())
    }
}
