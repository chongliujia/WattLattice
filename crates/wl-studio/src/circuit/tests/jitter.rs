use super::*;

fn inverter() -> Graph {
    let mut g = Graph::inverter();
    g.pwm.jitter_ns = 1000.;
    g
}

fn edges(rows: &[[f64; 4]]) -> Vec<f64> {
    rows.windows(2)
        .filter(|p| p[0][0] == p[1][0])
        .map(|p| p[0][0])
        .collect()
}

#[test]
fn jitter_controls_actual_switching_and_respects_gate_probes() {
    let mut g = inverter();
    let solve = |g: &Graph| input(g.clone()).solve(|_| true).unwrap().trace;
    let trace = solve(&g);
    assert_eq!(trace, solve(&g));
    let events = edges(&trace);
    assert!(events.len() >= 23);
    let mut start = 0.;
    let at = |t| {
        g.parts
            .iter()
            .filter(|p| p.gate_high(g.pwm, t) == Some(true))
            .map(Part::label)
            .collect::<Vec<_>>()
    };
    for cycle in events.chunks_exact(4) {
        let [a, b, c, d] = <[f64; 4]>::try_from(cycle).unwrap();
        close(a - start, 0.5);
        close(c - b, 0.5);
        close(b - start, (d - start) / 2.);
        assert!((49.0..=51.0).contains(&(d - start)));
        assert_eq!(at(a), ["Q1", "Q4"]);
        assert!(at(b).is_empty());
        assert_eq!(at(c), ["Q2", "Q3"]);
        assert!(at(d).is_empty());
        start = d;
    }
    g.pwm.jitter_seed += 1;
    let changed = solve(&g);
    assert_ne!(edges(&changed), events);
    // A new timing train changes electrical state, not just timestamps.
    assert!((trace.last().unwrap()[1] - changed.last().unwrap()[1]).abs() > 1e-3);
    g.pwm.jitter_ns = 0.;
    assert_eq!(solve(&g), solve(&Graph::inverter()));
}

#[test]
fn arbitrary_continuous_boundaries_keep_absolute_edge_times() {
    let g = inverter();
    let expected = input(g.clone()).solve(|_| true).unwrap();
    let mut short = g.clone();
    short.duration_us = 25.;
    let mut stream = input(short).continuous(None, |_| true).unwrap();
    let mut trace = vec![];
    for _ in 0..12 {
        let mut b = stream.advance(|_| true).unwrap();
        if let Some(last) = trace.pop() {
            assert_eq!(last, b.trace[0]);
        }
        trace.append(&mut b.trace);
    }
    assert_eq!(edges(&trace), edges(&expected.trace));
    // A new block boundary can subdivide one time step. Compare integrated
    // inductor current with a tolerance for the SDIRK discretization.
    assert!((trace.last().unwrap()[1] - expected.trace.last().unwrap()[1]).abs() < 1e-3);
}

#[test]
fn clock_limits_and_project_compatibility() {
    let old = json!(Graph::inverter());
    assert!(old["pwm"].get("jitter_ns").is_none());
    assert!(old["pwm"].get("jitter_seed").is_none());
    let original = serde_json::from_value::<Graph>(old).unwrap();
    assert_eq!(original.pwm.jitter_seed, 42);
    assert_eq!(original.pwm.jitter_ns, 0.);
    let mut g = inverter();
    g.pwm.jitter_seed = u32::MAX;
    assert_eq!(serde_json::from_value::<Graph>(json!(g)).unwrap(), g);
    assert_eq!(g.pwm.max_jitter_ns(), 5000.);
    for value in [-1., 5001., f64::NAN] {
        g.pwm.jitter_ns = value;
        assert!(g.check().is_err());
    }
    g.pwm.jitter_ns = g.pwm.max_jitter_ns();
    g.check().unwrap();
    g.pwm.dead_ns = 22500.;
    assert!(g.check().unwrap_err().contains("死区"));
    g.pwm.dead_ns = 0.;
    g.pwm.duty_pct = 0.;
    assert!(g.check().is_err());
    g.pwm.duty_pct = 50.;
    g.duration_us = 48_000.;
    assert!(g.check().unwrap_err().contains("200000"));
    for mut g in [Graph::rlc(), Graph::default()] {
        g.pwm.jitter_ns = 10.;
        assert!(g.check().is_err());
    }
}
