//! Six half bridges. The sign convention is current entering a bridge's
//! left pole from the AC port: ig, -ip, n*ip. Positive current in an open
//! leg clamps to the high rail, negative to the low rail, via a body diode.
use super::*;

#[derive(Clone, Copy, Debug)]
pub(super) struct Cell {
    pub(super) bus: State,
    pub(super) primary: f64,
}

impl Cell {
    pub(super) fn joules(self, p: &Input) -> f64 {
        self.bus.joules(p) + 0.5e-6 * p.series_uh * self.primary.powi(2)
    }
    fn ports(self, n: f64) -> [f64; 3] {
        [self.bus.current, -self.primary, n * self.primary]
    }
    fn buses(self) -> [f64; 3] {
        [self.bus.link, self.bus.link, self.bus.output]
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Driver {
    command: u16,
    gates: u16,
    ready: [f64; 6],
}

impl Default for Driver {
    fn default() -> Self {
        // High/high AFE zero vector, both DAB bridges negative at t = 0−.
        Self {
            command: 0x665,
            gates: 0x665,
            ready: [0.; 6],
        }
    }
}

impl Driver {
    fn update(
        &mut self,
        req: u16,
        t: f64,
        dead: f64,
        cell: Cell,
        n: f64,
        d: &mut [Device; 12],
    ) -> f64 {
        let ports = cell.ports(n);
        let buses = cell.buses();
        let mut next = f64::INFINITY;
        for leg in 0..6 {
            let mask = 3 << (2 * leg);
            let new = req & mask;
            let old = self.gates & mask;
            let j = if leg % 2 == 0 {
                ports[leg / 2]
            } else {
                -ports[leg / 2]
            };
            // At a hard transition bus voltage opposes forward current.
            // Reverse current is already clamped to the same rail.
            let stress = |q: usize| {
                if (q % 2 == 0) == (j < 0.) {
                    buses[leg / 2] * j.abs()
                } else {
                    0.
                }
            };
            if self.command & mask != new && old != 0 {
                let q = old.trailing_zeros() as usize;
                d[q].turn_offs += 1;
                d[q].off_va += stress(q);
                self.gates &= !mask;
                self.ready[leg] = t + dead;
            }
            if self.gates & mask == 0 {
                if self.ready[leg] <= t + EPS {
                    let q = new.trailing_zeros() as usize;
                    d[q].turn_ons += 1;
                    d[q].on_va += stress(q);
                    self.gates |= new;
                } else {
                    next = next.min(self.ready[leg]);
                }
            }
        }
        self.command = req;
        next
    }
}

#[derive(Clone, Copy, Default)]
struct Bridge {
    rail: f64,
    r: f64,
    drop: f64,
    diodes: u16,
}

impl Bridge {
    fn of(gates: u16, sw: &Switching, index: usize, j: f64) -> Self {
        let mut b = Self::default();
        for leg in 0..2 {
            let top = 4 * index + 2 * leg;
            let sign = if leg == 0 { 1. } else { -1. };
            let selected = match (gates >> top) & 3 {
                1 => top,
                2 => top + 1,
                _ => {
                    let q = top + usize::from(j * sign < 0.);
                    b.diodes |= 1 << q;
                    b.drop += sw.diode_v * j.signum();
                    if q == top {
                        b.rail += sign;
                    }
                    continue;
                }
            };
            if selected == top {
                b.rail += sign;
            }
            b.r += sw.ron_mohm[selected] * 1e-3;
        }
        b
    }

    fn voltage(self, bus: f64, current: f64) -> f64 {
        self.rail * bus + self.r * current + self.drop
    }
}

#[derive(Clone, Copy)]
struct Path {
    bridges: [Bridge; 3],
    gates: u16,
    open_grid: bool,
    open_dab: bool,
}

impl Path {
    fn select(run: &Run<'_>, cell: Cell, gates: u16, vg: f64) -> Self {
        let bus = cell.bus;
        let bridge = |i, j| Bridge::of(gates, run.sw, i, j);
        let n = run.p.ratio;
        let mut g = bridge(0, bus.current);
        let mut a = bridge(1, -cell.primary);
        let mut b = bridge(2, cell.primary * n);
        let mut open_grid = false;
        let mut open_dab = false;
        // At zero current use the one-sided diode inequalities. Inside
        // the blocking interval neither diode conducts and i stays zero.
        if bus.current == 0. && g.diodes != 0 {
            g = bridge(0, 1.);
            if vg <= g.voltage(bus.link, 0.) {
                g = bridge(0, -1.);
                open_grid = vg >= g.voltage(bus.link, 0.);
            }
            if open_grid {
                g.diodes = 0;
            }
        }
        if cell.primary == 0. && (a.diodes | b.diodes) != 0 {
            a = bridge(1, -1.);
            b = bridge(2, 1.);
            if a.voltage(bus.link, 0.) <= n * b.voltage(bus.output, 0.) {
                a = bridge(1, 1.);
                b = bridge(2, -1.);
                open_dab = a.voltage(bus.link, 0.) >= n * b.voltage(bus.output, 0.);
            }
            if open_dab {
                a.diodes = 0;
                b.diodes = 0;
            }
        }
        Self {
            bridges: [g, a, b],
            gates,
            open_grid,
            open_dab,
        }
    }

    fn diodes(self) -> u16 {
        self.bridges[0].diodes | self.bridges[1].diodes | self.bridges[2].diodes
    }

    fn edge(self, p: &Input, cell: Cell, t: f64, start: f64) -> Edge {
        let j = cell.ports(p.ratio);
        let buses = cell.buses();
        let [mut g, mut a, mut b] =
            std::array::from_fn(|k| self.bridges[k].voltage(buses[k], j[k]));
        if self.open_grid {
            g = p.grid(t);
        }
        if self.open_dab {
            // Both legs of an SPS bridge are blanked simultaneously.
            let primary_blank = self.gates & 0xf0 == 0;
            let secondary_blank = self.gates & 0xf00 == 0;
            if primary_blank && secondary_blank {
                a = 0.;
                b = 0.;
            } else if primary_blank {
                a = p.ratio * b;
            } else {
                b = a / p.ratio;
            }
        }
        Edge {
            time_us: (t - start) * 1e6,
            grid_a: cell.bus.current,
            link_v: cell.bus.link,
            output_v: cell.bus.output,
            primary_a: cell.primary,
            afe_v: g,
            primary_v: a,
            secondary_v: b,
            gates: self.gates,
            diodes: self.diodes(),
        }
    }
}

struct Step {
    vg: f64,
    mid: Cell,
    end: Cell,
}

// Implicit midpoint on the coupled four-state network. Eliminate the
// line and output equations, then solve a 2x2 Schur complement. Each
// internal port exchanges equal energy in both capacitor and L equations.
impl Path {
    fn advance(self, p: &Input, from: Cell, t: f64, h: f64, load: f64) -> Step {
        let [g, a, b] = self.bridges;
        let vg = p.grid(t + 0.5 * h);
        let n = p.ratio;
        let state = from.bus;
        let li = 2e-3 * p.grid_l_mh / h;
        let ll = 2e-6 * p.series_uh / h;
        let cl = 2e-6 * p.link_uf / h;
        let co = 2e-6 * p.output_uf / h;
        let inv_g = if self.open_grid {
            0.
        } else {
            1. / (li + p.grid_r_ohm + g.r)
        };
        let inv_o = 1. / (co + load);
        let grid0 = (li * state.current + vg - g.drop) * inv_g;
        let out0 = co * state.output * inv_o;
        let s = n * b.rail;
        let inv_p = if self.open_dab {
            0.
        } else {
            1. / (ll + p.series_mohm * 1e-3 + a.r + n * n * b.r + s * s * inv_o)
        };
        let pri0 = (ll * from.primary + a.drop - n * b.drop - s * out0) * inv_p;
        let link = (cl * state.link + g.rail * grid0 - a.rail * pri0)
            / (cl + g.rail * g.rail * inv_g + a.rail * a.rail * inv_p);
        let current = grid0 - g.rail * inv_g * link;
        let primary = pri0 + a.rail * inv_p * link;
        let output = out0 + s * inv_o * primary;
        let mid = Cell {
            bus: State {
                current,
                link,
                output,
            },
            primary,
        };
        let end = Cell {
            bus: State {
                current: 2. * current - state.current,
                link: 2. * link - state.link,
                output: 2. * output - state.output,
            },
            primary: 2. * primary - from.primary,
        };
        Step { vg, mid, end }
    }

    // Split whenever a conducting diode would have to reverse. A change
    // of clamp after the zero is re-evaluated by select() on the next step.
    fn step(self, p: &Input, from: Cell, t: f64, h: f64, load: f64) -> (Step, f64) {
        let mut step = self.advance(p, from, t, h, load);
        let d = self.diodes();
        if d == 0 {
            return (step, h);
        }
        let crosses = |end: Cell| {
            (
                d & 0xf != 0 && end.bus.current * from.bus.current < 0.,
                d & 0xff0 != 0 && end.primary * from.primary < 0.,
            )
        };
        if crosses(step.end) == (false, false) {
            return (step, h);
        }
        let (mut lo, mut hi) = (0., h);
        for _ in 0..44 {
            let mid = 0.5 * (lo + hi);
            let candidate = self.advance(p, from, t, mid, load);
            if crosses(candidate.end) == (false, false) {
                lo = mid;
            } else {
                hi = mid;
                step = candidate;
            }
        }
        let (grid, dab) = crosses(step.end);
        if grid {
            step.end.bus.current = 0.;
        }
        if dab {
            step.end.primary = 0.;
        }
        (step, hi)
    }

    fn conduction(
        self,
        run: &Run<'_>,
        start: Cell,
        step: &Step,
        h: f64,
        devices: &mut [Device; 12],
    ) -> f64 {
        let n = run.p.ratio;
        let mid = step.mid.ports(n);
        let before = start.ports(n);
        let after = step.end.ports(n);
        let v0 = start.buses();
        let v1 = step.end.buses();
        let mut loss = 0.;
        let diodes = self.diodes();
        for leg in 0..6 {
            let port = leg / 2;
            let v = v0[port].max(v1[port]);
            let pair = ((diodes | self.gates) >> (leg * 2)) & 3;
            if pair == 0 {
                continue;
            }
            let q = leg * 2 + usize::from(pair == 2);
            let i = mid[port].abs();
            let peak = before[port].abs().max(after[port].abs());
            let dev = &mut devices[q];
            dev.rms_a += h * i * i;
            dev.peak_a = dev.peak_a.max(peak);
            let block = if diodes & (1 << q) != 0 {
                let e = run.sw.diode_v * h * i;
                dev.diode_j += e;
                loss += e;
                v + run.sw.diode_v
            } else {
                let r = run.sw.ron_mohm[q] * 1e-3;
                let e = r * h * i * i;
                dev.conduction_j += e;
                loss += e;
                let dir = if (q % 2 == 0) == (leg % 2 == 0) {
                    1.
                } else {
                    -1.
                };
                (v0[port] + dir * r * before[port]).max(v1[port] + dir * r * after[port])
            };
            devices[q ^ 1].blocking_v = devices[q ^ 1].blocking_v.max(block);
        }
        loss
    }
}

impl Run<'_> {
    pub(super) fn cycle(
        &self,
        k: usize,
        cp: &mut Checkpoint,
        record: &mut Record,
        mut trace: Option<&mut Vec<Edge>>,
    ) -> Result<Sample, String> {
        let p = self.p;
        let start = k as f64 * self.period;
        let stop = ((k + 1) as f64 * self.period).min(self.end);
        let half = 0.5 * self.period;
        let lag = cp.phase / TAU * self.period;
        let final_period = self.end - p.grid_hz.recip();
        let load_step = p.step_ms * 1e-3;
        let ends = [start + lag, start + half, start + half + lag, stop];
        let mut cycle = Energy::default();
        let mut input = 0.;
        let mut square = 0.;
        let mut peak = 0.0_f64;
        let mut limited = false;
        let mut t = start;
        let mut prior = None;
        while t + EPS < stop {
            if cp.afe.stops[4] <= t + EPS {
                cp.afe.update(p, cp.cell.bus, cp.pin);
            }
            limited |= cp.afe.limited;
            let carrier = cp.afe.stops.partition_point(|&edge| edge <= t + EPS);
            let grid = match carrier {
                0 | 4 => 0x5,
                2 => 0xa,
                _ if cp.afe.duty >= 0. => 0x9,
                _ => 0x6,
            };
            let section = ends.partition_point(|&edge| edge <= t + EPS);
            let dab = [0x690, 0x990, 0x960, 0x660][section];
            let ready = cp.gates.update(
                grid | dab,
                t,
                self.sw.dead_ns * 1e-9,
                cp.cell,
                p.ratio,
                &mut record.devices,
            );
            let mut next = cp.afe.stops[carrier]
                .min(ends[section])
                .min(ready)
                .min(stop)
                .min(t + self.max_step);
            for event in [load_step, final_period] {
                if t + EPS < event {
                    next = next.min(event);
                }
            }
            let before = cp.cell;
            let load = p.load_w(t) / p.output_ref_v.powi(2);
            let path = Path::select(self, before, cp.gates.gates, p.grid((t + next) * 0.5));
            // Opposed bridge voltages can slew the leakage current by
            // tens of amperes per base step. Resolve those short ramps
            // more finely for the midpoint I²R integral and its RMS.
            if path.bridges[1].rail * path.bridges[2].rail < 0. {
                next = next.min(t + self.max_step / 8.);
            }
            let (step, h) = path.step(p, before, t, next - t, load);
            if let Some(edges) = trace.as_deref_mut() {
                let mask = (path.gates, path.diodes());
                if prior != Some(mask) {
                    edges.push(path.edge(p, before, t, start));
                }
                edges.push(path.edge(p, step.end, t + h, start));
                prior = Some(mask);
            }
            cp.cell = step.end;
            if !(0.05..=3.).contains(&(cp.cell.bus.link / p.link_ref_v))
                || !(0.05..=3.).contains(&(cp.cell.bus.output / p.output_ref_v))
                || !cp.cell.primary.is_finite()
                || !cp.cell.bus.current.is_finite()
            {
                return Err(format!(
                    "SST bus outside model range at {:.4} ms",
                    (t + h) * 1e3
                ));
            }
            let m = step.mid;
            let device_loss = path.conduction(self, before, &step, h, &mut record.devices);
            let e = Energy {
                grid: h * m.bus.current * step.vg,
                loss: device_loss
                    + h * (p.grid_r_ohm * m.bus.current.powi(2)
                        + p.series_mohm * 1e-3 * m.primary.powi(2)),
                load: h * load * m.bus.output.powi(2),
                dab: h * m.primary * p.ratio * path.bridges[2].rail * m.bus.output,
            };
            input += h * m.primary * path.bridges[1].rail * m.bus.link;
            square += h * m.primary.powi(2);
            let local = before.primary.abs().max(step.end.primary.abs());
            peak = peak.max(local);
            cycle.add(&e);
            if t + EPS >= final_period {
                record.last.add(before.bus, step.end.bus, h, &e, local);
            }
            t += h;
        }
        record.total.add(&cycle);
        let dt = stop - start;
        let scale = 1e-3 / dt;
        Ok(Sample {
            time_ms: stop * 1e3,
            grid_v: p.grid(stop),
            grid_a: cp.cell.bus.current,
            link_v: cp.cell.bus.link,
            output_v: cp.cell.bus.output,
            phase_deg: cp.phase.to_degrees(),
            dab_peak_a: peak,
            dab_rms_a: (square / dt).sqrt(),
            dab_kw: cycle.dab * scale,
            load_kw: cycle.load * scale,
            afe_modulation: cp.afe.duty,
            afe_limited: limited,
            dab_limited: false,
            grid_kw: cycle.grid * scale,
            dab_input_kw: input * scale,
            loss_kw: cycle.loss * scale,
        })
    }
}

#[test]
fn blanked_bridge_current_reaches_zero_without_artificial_reversal() {
    let p = Input::default();
    let sw = Switching::default();
    let run = Run::new(&p, &sw);
    // Both DAB bridges are in dead time. Their opposing diode clamps
    // extinguish the leakage current before the gates turn on again.
    let initial = Cell {
        bus: State {
            current: 0.,
            link: p.link_ref_v,
            output: p.output_ref_v,
        },
        primary: 1.,
    };
    let path = Path::select(&run, initial, 0x5, 0.);
    assert_eq!(path.diodes(), 0x960);
    let (first, time) = path.step(&p, initial, 0., 100e-9, 0.);
    assert!((8e-9..11e-9).contains(&time));
    assert_eq!(first.end.primary, 0.);
    let off = Path::select(&run, first.end, 0x5, 0.);
    assert!(off.open_dab);
    assert_eq!(off.diodes(), 0);
    let (second, _) = off.step(&p, first.end, time, 100e-9 - time, 0.);
    assert_eq!(second.end.primary, 0.);
}
