use super::*;
use wl_solver::mna;

fn inverter() -> Graph {
    let mut g = Graph::inverter();
    g.duration_us = 26.;
    g.pwm.coss_pf = 2000.;
    g.pwm.bus_nh = 50.;
    g.pwm.bus_mohm = 80.;
    g.pwm.voltage1 = g.parts[1].id;
    g.pwm.voltage2 = g.parts[0].id;
    g
}

#[test]
fn inverter_turnoff_rings_and_converges_with_smaller_steps() {
    let req = input(inverter());
    let out = req.solve(|_| true).unwrap();
    assert_eq!(out.channels.unwrap(), ["L1 电流", "Q1 电压", "V1 电压"]);
    let maximum = |trace: &[[f64; 4]], k: usize, a: f64, b: f64| {
        *trace
            .iter()
            .filter(|s| (a..b).contains(&s[0]))
            .max_by(|x, y| x[k].total_cmp(&y[k]))
            .unwrap()
    };

    // Until first turn-on both symmetric legs are floating. Each pair
    // has C/2 in series; together the bus sees C. Check its step response.
    let first = maximum(&out.trace, 3, 0., 0.05);
    let alpha = 0.080 / (2. * 50e-9_f64);
    let omega = (1. / (50e-9 * 2e-9) - alpha * alpha).sqrt();
    let tp = std::f64::consts::PI / omega;
    assert!((first[0] - tp * 1e6).abs() < 0.002);
    assert!((first[3] - 400. * (1. + (-alpha * tp).exp())).abs() < 2.);
    close(first[2], first[3] / 2.);

    // At the 25 µs turn-off, Coss voltages and inductor current stay
    // continuous. The charged bridge subsequently commutates and rings.
    let edge = out
        .trace
        .windows(3)
        .find(|s| (s[0][0] - 25.).abs() < 1e-8 && s[0][0] == s[1][0])
        .unwrap();
    for k in 1..4 {
        close(edge[0][k], edge[1][k]);
    }
    let slew_v_per_ns = (edge[2][2] - edge[1][2]) / ((edge[2][0] - edge[1][0]) * 1e3);
    assert!((19.0..21.).contains(&slew_v_per_ns));
    let peak = maximum(&out.trace, 2, 25., 25.1);
    let next = maximum(&out.trace, 2, 25.1, 25.2);
    assert!((470.0..510.).contains(&peak[2]));
    assert!(next[2] < peak[2] && next[2] > 450.);
    assert!((0.085..0.093).contains(&(next[0] - peak[0])));
    let mut n = req.live_network(&mut |_| true).unwrap();
    n.config.max_step_s *= 0.5;
    let fine = n.circuit.solve(n.config, |_| true).unwrap();
    let refined = maximum(&fine.trace, 2, 25e-6, 25.1e-6);
    assert!((refined[2] - peak[2]).abs() < 1.);
    assert!((fine.rms_a - out.rms_a).abs() < 0.01);
}

#[test]
fn only_coss_binds_to_switches_and_keeps_probe_ids() {
    for mut g in [
        Graph::inverter(),
        Graph::buck(),
        Graph::boost(),
        Graph::llc(),
    ] {
        g.duration_us = 0.6;
        g.pwm.coss_pf = 2000.;
        let switches: Vec<_> = g.parts.iter().filter(|p| p.kind.is_switch()).collect();
        g.pwm.current = switches[0].id;
        g.pwm.voltage1 = switches[0].id;
        let n = g.network().unwrap();
        let branches = &n.circuit.branches;
        let capacitors = branches
            .iter()
            .filter(|b| matches!(b.kind, mna::Kind::OutputCapacitor(_)));
        assert_eq!(capacitors.clone().count(), switches.len());
        for b in capacitors {
            assert!(branches.iter().any(|q| (q.a, q.b) == (b.a, b.b)
                && matches!(q.kind, mna::Kind::Mosfet(_) | mna::Kind::Igbt(_))));
        }
        let out = input(g).solve(|_| true).unwrap();
        assert!(out.channels.unwrap()[0].contains("不含 Coss"));
        for edge in out.trace.windows(2).filter(|s| s[0][0] == s[1][0]) {
            close(edge[0][2], edge[1][2]);
        }
    }
}

#[test]
fn source_probe_includes_series_drop_and_matches_explicit_components() {
    let mut g = Graph::buck();
    g.duration_us = 2.;
    g.pwm.coss_pf = 2000.;
    // This LC period keeps both integrations on the same 2 ns grid.
    g.pwm.bus_nh = 80.;
    g.pwm.bus_mohm = 80.;
    g.pwm.current = g.parts[0].id;
    let automatic = input(g.clone()).solve(|_| true).unwrap();
    g.pwm.bus_nh = 0.;
    g.pwm.bus_mohm = 0.;
    insert(&mut g, 0, Kind::Inductor, 0.08);
    insert(&mut g, 0, Kind::Resistor, 80.);
    let explicit = input(g).solve(|_| true).unwrap();
    assert_eq!(automatic.trace.len(), explicit.trace.len());
    for (a, b) in automatic.trace.iter().zip(&explicit.trace) {
        close(a[1], b[1]);
        close(a[3], b[3]);
    }
    assert!(automatic.trace.last().unwrap()[2] < 48.);
}

#[test]
fn parasitic_settings_round_trip_and_validate_before_simulation() {
    let original = Graph::inverter();
    let old = json!(original);
    for key in ["coss_pf", "bus_nh", "bus_mohm"] {
        assert!(old["pwm"].get(key).is_none());
    }
    assert_eq!(serde_json::from_value::<Graph>(old).unwrap(), original);
    let mut g = inverter();
    assert_eq!(serde_json::from_value::<Graph>(json!(g)).unwrap(), g);
    for (key, value) in [("coss_pf", 0.5), ("bus_nh", -1.), ("bus_mohm", 1e7)] {
        let mut bad = json!(g);
        bad["pwm"][key] = json!(value);
        assert!(serde_json::from_value::<Graph>(bad)
            .unwrap()
            .check()
            .is_err());
    }
    g.duration_us = 1000.;
    assert!(g.check().unwrap_err().contains("200000"));
    g.pwm.bus_nh = 0.001;
    g.pwm.coss_pf = 1.;
    assert!(g.check().unwrap_err().contains("1 ps"));
    g.pwm.bus_nh = f64::NAN;
    assert!(g.validate().is_err());
    let mut passive = Graph::rlc();
    passive.pwm.coss_pf = 100.;
    assert!(passive.check().unwrap_err().contains("MNA"));
    passive.pwm.enabled = true;
    assert!(passive.check().unwrap_err().contains("Coss"));
    let mut open = inverter();
    open.pwm.coss_pf = 0.;
    assert!(open.check().unwrap_err().contains("续流"));
}

#[test]
fn continuous_blocks_preserve_coss_at_the_first_gate_edge() {
    let mut g = inverter();
    g.duration_us = 0.5;
    let mut stream = input(g.clone()).continuous(None, |_| true).unwrap();
    let a = stream.advance(|_| true).unwrap();
    let b = stream.advance(|_| true).unwrap();
    assert_eq!(a.trace.last(), b.trace.first());
    g.duration_us *= 2.;
    let full = input(g).solve(|_| true).unwrap();
    assert_eq!(full.trace.len(), a.trace.len() + b.trace.len() - 1);
    for (block, actual) in a
        .trace
        .iter()
        .chain(b.trace.iter().skip(1))
        .zip(&full.trace)
    {
        for k in 0..4 {
            close(block[k], actual[k]);
        }
    }
    // The geometric prefix resolves a hard turn-on before resuming
    // regular sampling. A coarse first SDIRK step would cross -3 V.
    assert!(b.trace.windows(2).any(|s| s[1][0] - s[0][0] < 2e-5));
    assert!(b.trace.iter().all(|s| s[2] > -2.));
}
