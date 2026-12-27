use super::*;
use serde_json::json;
use std::f64::consts::{E, SQRT_2, TAU};

mod jitter;
mod operating_points;
mod parasitics;

fn input(graph: Graph) -> Input {
    let mut window: serde_json::Value =
        serde_json::from_str(include_str!("../../../../fixtures/mft/v1/design.json")).unwrap();
    window["secondary_offsets_mm"] = json!([0]);
    Input {
        schema: "wl.circuit.v1".into(),
        graph,
        window,
    }
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-8 * expected.abs().max(1.),
        "{actual} vs {expected}"
    );
}

/// Insert a reversed passive part into a wire, independently of coordinates.
fn insert(g: &mut Graph, wire: usize, kind: Kind, value: f64) {
    let mut part = Part::new(g.next_id(kind), kind, 0., 0.);
    part.value = value;
    let b = g.wires[wire].b;
    g.wires[wire].b = part.pin(1);
    g.wires.push(Wire { a: part.pin(0), b });
    g.parts.push(part);
}

#[test]
fn default_matches_window_baseline_and_switching_edges() {
    let mut req = input(Graph::default());
    assert_eq!(
        req.graph.parts.iter().map(Part::label).collect::<Vec<_>>(),
        ["V1", "BP1", "L1", "R1", "T1", "BS1", "VO1"]
    );
    // These are project buses, not independent step-source settings.
    req.graph.parts[0].value = 123.;
    req.graph.parts[6].value = 456.;
    let mut stages = vec![];
    let out = req
        .solve(|s| {
            stages.push(s.to_owned());
            true
        })
        .unwrap();
    assert_eq!(
        stages,
        [
            "检查电路",
            "窗口粗网格",
            "窗口细网格",
            "DAB 工作点",
            "生成波形"
        ]
    );
    assert_eq!(out.mode, "DAB");
    assert_eq!(out.status, "PASS");
    close(out.leakage_uh.unwrap(), 8.47423850238);
    close(out.series_uh, out.leakage_uh.unwrap());
    close(out.peak_a, 252.49805388);
    close(out.rms_a, 172.780007114);
    close(out.phase_deg.unwrap(), 37.6798705304);
    close(out.pout_w.unwrap(), 100_000.);
    close(out.pin_w.unwrap(), 100_000.);
    assert_eq!(&out.trace[0][2..], &[800., -640.]);
    let last = out.trace.last().unwrap();
    close(last[0], 40.);
    assert_eq!(out.trace[0][1..], last[1..]);
    let mut edges = 0;
    for pair in out.trace.windows(2) {
        let [t, i, vp, vs] = pair[0];
        let [end, next, v2, v3] = pair[1];
        assert!(end >= t);
        if end == t {
            assert_ne!((vp, vs), (v2, v3));
            close(i, next);
            edges += 1;
        } else {
            assert_eq!((vp, vs), (v2, v3));
            close(next - i, (vp - vs) * (end - t) / out.series_uh);
        }
    }
    assert_eq!(edges, 8);
}

#[test]
fn wiring_controls_primary_and_reflected_impedances() {
    let mut req = input(Graph::default());
    req.window["dab"]["peak_limit_a"] = json!(1);
    let g = &mut req.graph;
    g.parts[2].value = 0.3;
    g.parts[3].value = 5.;
    insert(g, 5, Kind::Inductor, 1.);
    insert(g, 5, Kind::Resistor, 3.);
    insert(g, 6, Kind::Resistor, 2.);
    insert(g, 6, Kind::Inductor, 0.1);
    insert(g, 7, Kind::Inductor, 0.2);
    insert(g, 7, Kind::Resistor, 1.);
    g.parts.reverse();
    g.wires.reverse();
    for wire in &mut g.wires {
        std::mem::swap(&mut wire.a, &mut wire.b);
    }
    g.manual_phase = true;
    g.phase_deg = -45.;
    let (external_uh, external_mohm) = g.dab_series(2.).unwrap();
    close(external_uh, 1.3 + 4. * 0.3);
    close(external_mohm, 8. + 4. * 3.);
    let out = req.solve(|_| true).unwrap();
    assert_eq!(out.status, "PEAK_LIMIT");
    assert_eq!(out.ratio, Some(2.));
    close(out.series_uh - out.leakage_uh.unwrap(), external_uh);
    close(out.resistance_mohm, external_mohm);
    assert_eq!(&out.trace[0][2..], &[800., 640.]);
    assert!(out.pout_w.unwrap() < 0.);
    close(
        out.pin_w.unwrap() - out.pout_w.unwrap(),
        out.rms_a.powi(2) * 0.020,
    );
}

#[test]
fn dab_series_excludes_leakage_and_refers_secondary_by_turns_squared() {
    let mut g = Graph::default();
    assert_eq!(g.dab_series(2.).unwrap(), (0., 0.));
    insert(&mut g, 6, Kind::Inductor, 8.);
    insert(&mut g, 7, Kind::Resistor, 4.);
    assert_eq!(g.dab_series(0.5).unwrap(), (2., 1.));
    assert_eq!(g.dab_series(2.).unwrap(), (32., 16.));
}

#[test]
fn dab_series_rejects_invalid_ratios_other_modes_and_bad_wiring() {
    let mut g = Graph::default();
    for ratio in [
        -1.,
        0.,
        f64::NAN,
        f64::INFINITY,
        f64::MAX,
        f64::MIN_POSITIVE,
    ] {
        assert!(g.dab_series(ratio).is_err());
    }
    for other in [Graph::rlc(), Graph::buck()] {
        assert!(other.dab_series(2.).unwrap_err().contains("DAB"));
    }
    g.wires.pop();
    assert_eq!(g.dab_series(2.).unwrap_err(), g.check().unwrap_err());
    let mut g = Graph::default();
    insert(&mut g, 6, Kind::Capacitor, 1.);
    assert_eq!(g.dab_series(2.).unwrap_err(), g.check().unwrap_err());
}

#[test]
fn cancel_and_solver_diagnostics() {
    let mut req = input(Graph::default());
    req.window["mesh_mm"] = json!(1.);
    for stop in [
        "检查电路",
        "窗口粗网格",
        "窗口细网格",
        "DAB 工作点",
        "生成波形",
    ] {
        assert_eq!(req.solve(|s| s != stop).unwrap_err(), "求解已取消");
    }
    req.graph.parts[2].value = 100.;
    assert!(req.solve(|_| true).unwrap_err().contains("未夹根"));
    req.window["dab"]["external_uh"] = json!(1.);
    assert!(req.solve(|_| true).unwrap_err().contains("重复计算"));
    req.graph = Graph::rlc();
    assert_eq!(req.solve(|s| s != "RLC 瞬态").unwrap_err(), "求解已取消");
}

#[test]
fn saved_drafts_allow_open_ports_but_reject_bad_indices_and_labels() {
    let mut g = Graph::empty();
    g.validate().unwrap();
    assert!(g.check().unwrap_err().contains("直流电源"));
    g.parts.push(Part::new(1, Kind::Inductor, 0., 0.));
    assert_eq!(g.next_id(Kind::Inductor), 2002);
    g.parts.push(Part::new(2001, Kind::Inductor, 0., 0.));
    assert!(g.validate().unwrap_err().contains("L1"));
    let mut g = Graph::rlc();
    g.wires.pop();
    g.validate().unwrap();
    assert!(g.check().unwrap_err().contains("开路"));
    g.wires[0].a.port = u8::MAX;
    assert!(g.check().unwrap_err().contains("端口"));
    g.wires[0].a.part = u32::MAX;
    assert!(g.validate().unwrap_err().contains("不存在"));
    let mut g = Graph::default();
    g.parts[0].x = f32::NAN;
    assert!(g.validate().is_err());
    g.parts[0].x = 0.;
    g.parts[0].value = f64::INFINITY;
    assert!(g.validate().is_err());
    let mut req = json!(input(Graph::rlc()));
    req["graph"]["parts"][1]["id"] = json!(u64::MAX);
    assert!(serde_json::from_value::<Input>(req).is_err());
}

#[test]
fn ambiguous_or_disconnected_wiring_is_never_silently_ignored() {
    let mut g = Graph::default();
    g.wires.swap(0, 1);
    g.wires[0].b.port = 0;
    g.wires[1].b.port = 1;
    assert!(g.check().unwrap_err().contains("直流侧"));
    let mut g = Graph::default();
    g.wires[6].b.port = 1;
    g.wires[7].b.port = 0;
    assert!(g.check().unwrap_err().contains("极性"));
    let mut g = Graph::default();
    g.wires[0].b = g.parts[0].pin(1);
    assert!(g.check().unwrap_err().contains("短路"));
    let mut g = Graph::default();
    g.wires.push(g.wires[1]);
    assert!(g.check().unwrap_err().contains("重复接线"));
    let mut g = Graph::default();
    insert(&mut g, 8, Kind::Resistor, 2.);
    assert!(g.check().unwrap_err().contains("直流侧"));
    let mut g = Graph::default();
    insert(&mut g, 6, Kind::Capacitor, 2.);
    assert!(g.check().unwrap_err().contains("串联电容"));
    let mut g = Graph::rlc();
    let l = Part::new(g.next_id(Kind::Inductor), Kind::Inductor, 0., 0.);
    let r = Part::new(g.next_id(Kind::Resistor), Kind::Resistor, 0., 0.);
    g.parts.extend([l.clone(), r.clone()]);
    assert!(g.check().unwrap_err().contains("孤立元件"));
    for port in 0..2 {
        g.wires.push(Wire {
            a: l.pin(port),
            b: r.pin(port),
        });
    }
    assert!(g.check().unwrap_err().contains("孤立支路"));
}

fn step(r_mohm: f64, duration_us: f64) -> Input {
    let mut g = Graph::rlc();
    g.parts[0].value = 10.;
    g.parts[1].value = r_mohm;
    g.parts[2].value = 100.;
    g.parts[3].value = 100.;
    g.duration_us = duration_us;
    let mut req = input(g);
    req.window = serde_json::Value::Null;
    req
}

#[test]
fn step_handles_lossless_critical_and_overdamped_cases() {
    let cyc = step(0., TAU * 100.).solve(|_| true).unwrap();
    assert_eq!(cyc.trace[0], [0., 0., 10., 0.]);
    close(cyc.peak_a, 10.);
    close(cyc.rms_a, 10. / SQRT_2);
    for &[t, i, _, vc] in &cyc.trace {
        close(i, 10. * (t / 100.).sin());
        close(vc, 10. * (1. - (t / 100.).cos()));
    }
    for r in [100., 2000. - 1e-8, 2000., 2000. + 1e-8, 4000., 1e6] {
        let out = step(r, 100.).solve(|_| true).unwrap();
        let &[t, i, vs, vc] = out.trace.last().unwrap();
        assert_eq!(t, 100.);
        if (r - 2000.).abs() < 1e-6 {
            close(i, 10. / E);
            close(vc, 10. * (1. - 2. / E));
            close(out.peak_a, i);
        }
        // C=L=100 in micro units, so energy is in µJ.
        close(
            100. * vs * vc - 50. * (vc * vc + i * i),
            r * 1e-3 * out.rms_a.powi(2) * t,
        );
    }
}

#[test]
fn series_capacitors_use_equivalent_bank_and_export_json() {
    let mut req = step(2000., 100.);
    req.graph.parts[3].value = 200.;
    insert(&mut req.graph, 3, Kind::Capacitor, 200.);
    let bytes = crate::evaluate(&serde_json::to_vec(&req).unwrap());
    let out: Output = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(out.schema, "wl.circuit-results.v1");
    assert_eq!(out.source, "simulation");
    assert_eq!(out.mode, "RLC");
    assert_eq!(out.status, "TRANSIENT");
    assert!(out.phase_deg.is_none() && out.pout_w.is_none());
    close(out.peak_a, 10. / E);
    close(out.trace.last().unwrap()[3], 10. * (1. - 2. / E));
}

#[test]
fn step_preserves_small_signals_and_refuses_to_alias() {
    let mut req = step(2000., 1e-3);
    req.graph.parts[2].value = 1e9;
    req.graph.parts[3].value = 1e9;
    let out = req.solve(|_| true).unwrap();
    let last = out.trace.last().unwrap();
    close(last[1] / 1e-11, 1.);
    close(last[3] / 5e-24, 1.);
    assert!(step(0., 100. * TAU * 65.)
        .solve(|_| true)
        .unwrap_err()
        .contains("欠采样"));
    let mut bad = Graph::rlc();
    bad.parts[2].value = 0.;
    assert!(bad.check().unwrap_err().contains("总电感"));
    bad.parts[3].value = -1.;
    assert!(bad.check().unwrap_err().contains("µF"));
}

#[test]
fn switch_templates_replay_with_expected_polarity_and_scale() {
    for (mode, g) in [
        ("buck", Graph::buck()),
        ("boost", Graph::boost()),
        ("inverter", Graph::inverter()),
        ("llc", Graph::llc()),
    ] {
        assert!(g.is_mna() && !g.is_dab());
        let expected_time = g.duration_us;
        let req = input(g);
        let bytes = crate::evaluate(&serde_json::to_vec(&req).unwrap());
        let out: Output = serde_json::from_slice(&bytes).unwrap_or_else(|err| {
            panic!(
                "{mode} {err} {}",
                String::from_utf8_lossy(&bytes[..bytes.len().min(256)])
            )
        });
        let &[end, _, _, last] = out.trace.last().unwrap();
        assert_eq!(out.mode, "MNA");
        assert_eq!(out.status, "TRANSIENT");
        assert!(out.steps.unwrap() > 0 && out.channels.is_some());
        assert!(out.trace.iter().flatten().all(|v| v.is_finite()));
        assert!(out.trace.windows(2).all(|rows| rows[0][0] <= rows[1][0]));
        close(out.trace[0][0], 0.);
        close(end, expected_time);
        assert!(out.peak_a >= out.rms_a && out.rms_a > 0.);
        match mode {
            "buck" => assert!((21.0..25.).contains(&last)),
            "boost" => assert!((34.0..44.).contains(&last)),
            "inverter" => {
                assert!(out.trace.iter().any(|s| s[1] > 10.));
                assert!(out.trace.iter().any(|s| s[1] < -10.));
                for &[_, i, _, vr] in &out.trace {
                    close(vr, 8. * i);
                }
            }
            "llc" => {
                close(out.ratio.unwrap(), 2.);
                close(out.leakage_uh.unwrap(), 8.47423850238);
                assert!((40.0..180.).contains(&last));
            }
            _ => unreachable!(),
        }
    }
}

#[test]
fn old_files_restore_analytic_modes_without_changing_results() {
    for graph in [Graph::default(), Graph::rlc()] {
        let original = input(graph);
        let mut legacy = json!(original);
        legacy["graph"].as_object_mut().unwrap().remove("pwm");
        for part in legacy["graph"]["parts"].as_array_mut().unwrap() {
            for key in ["rotation", "gate", "phase_deg"] {
                part.as_object_mut().unwrap().remove(key);
            }
        }
        let loaded: Input = serde_json::from_value(legacy).unwrap();
        assert_eq!(loaded, original);
        assert!(!loaded.graph.is_mna());
        let result = loaded.solve(|_| true).unwrap();
        assert_eq!(result, original.solve(|_| true).unwrap());
        let saved = json!(result);
        assert!(saved.get("steps").is_none() && saved.get("channels").is_none());
        assert_eq!(serde_json::from_value::<Output>(saved).unwrap(), result);
    }
}

#[test]
fn arbitrary_parallel_branches_and_signed_probes_follow_wiring_only() {
    use Kind::*;
    // Two resistors on a 48 V bus, with two daisy-chained junctions.
    let mut g = Graph::template(
        &[
            (Source, 0., 0.),
            (Resistor, 0., 0.),
            (Resistor, 0., 0.),
            (Junction, 0., 0.),
            (Junction, 0., 0.),
            (Junction, 0., 0.),
        ],
        &[
            (0, 0, 3, 0),
            (1, 0, 3, 0),
            (3, 0, 4, 0),
            (4, 0, 2, 1),
            (2, 0, 5, 0),
            (1, 1, 5, 0),
            (0, 1, 5, 0),
        ],
    );
    g.parts[1].value = 12_000.;
    g.parts[2].value = 24_000.;
    g.duration_us = 2.;
    assert!(!g.pwm.enabled && g.is_mna());
    let out = input(g.clone()).solve(|_| true).unwrap();
    assert_eq!(out.channels.unwrap(), ["R1 电流", "V1 电压", "R1 电压"]);
    close(out.rms_a, 4.);
    g.pwm.current = g.parts[0].id;
    g.pwm.voltage1 = g.parts[1].id;
    g.pwm.voltage2 = g.parts[2].id;
    g.parts.reverse();
    g.wires.reverse();
    for wire in &mut g.wires {
        std::mem::swap(&mut wire.a, &mut wire.b);
    }
    for p in &mut g.parts {
        p.rotation = 3;
    }
    let mut req = input(g);
    req.window = serde_json::Value::Null;
    let out = req.solve(|_| true).unwrap();
    assert_eq!(out.channels.unwrap(), ["V1 电流", "R1 电压", "R2 电压"]);
    close(out.rms_a, 6.);
    for [_, i, u, v] in out.trace {
        close(i, -6.);
        close(u, 48.);
        close(v, -48.);
    }
}

#[test]
fn transformer_uses_fem_and_reflects_isolated_load() {
    use Kind::*;
    let mut g = Graph::template(
        &[(Source, 0., 0.), (Transformer, 0., 0.), (Resistor, 0., 0.)],
        &[(0, 0, 1, 0), (0, 1, 1, 1), (1, 2, 2, 0), (1, 3, 2, 1)],
    );
    g.pwm.enabled = true;
    g.pwm.current = g.parts[1].id;
    g.parts[2].value = 1000.;
    g.duration_us = 12.;
    g.pwm.frequency_khz = 500.;
    let mut req = input(g);
    req.window.as_object_mut().unwrap().remove("dab");
    let out = req.solve(|_| true).unwrap();
    assert_eq!(out.channels.unwrap(), ["T1 电流", "V1 电压", "R1 电压"]);
    close(out.leakage_uh.unwrap(), 8.47423850238);
    close(out.ratio.unwrap(), 2.);
    for [t, i, v1, v2] in out.trace {
        // Reflected R = n² Rload = 4 Ω, time constant in µs.
        let reference = 12. * (1. - (-4. * t / 8.47423850238).exp());
        assert!((i - reference).abs() < 2e-5);
        close(v1, 48.);
        close(v2, 2. * i);
    }
    req.window = serde_json::Value::Null;
    assert!(req.solve(|_| true).unwrap_err().contains("变压器"));
}

#[test]
fn phase_dead_time_and_complement_change_exact_switching_edges() {
    let mut g = Graph::buck();
    g.duration_us = 10.;
    g.pwm.dead_ns = 100.;
    let q = g.parts.iter_mut().find(|p| p.kind == Kind::Mosfet).unwrap();
    q.phase_deg = 90.;
    g.pwm.voltage1 = q.id;
    for (gate, expected) in [(Gate::High, [2.6, 7.5]), (Gate::Low, [2.5, 7.6])] {
        let q = g.parts.iter_mut().find(|p| p.kind == Kind::Mosfet).unwrap();
        q.gate = gate;
        let out = input(g.clone()).solve(|_| true).unwrap();
        let edges: Vec<_> = out
            .trace
            .windows(2)
            .filter(|s| s[0][0] == s[1][0])
            .collect();
        assert_eq!(edges.len(), 2);
        for (edge, time) in edges.iter().zip(expected) {
            close(edge[0][0], time);
            close(edge[0][1], edge[1][1]);
            close(edge[0][3], edge[1][3]);
            assert!((edge[0][2] - edge[1][2]).abs() > 45.);
        }
    }
}

#[test]
fn switched_drafts_checks_and_cancellation() {
    let mut g = Graph::buck();
    g.parts[0].x += 10.;
    g.parts[0].value *= 2.;
    assert!(g.title().contains("Buck"));
    g.pwm.current = g
        .parts
        .iter()
        .find(|p| p.kind == Kind::Junction)
        .unwrap()
        .id;
    g.validate().unwrap();
    assert!(g.check().unwrap_err().contains("测量"));
    g.pwm.current = 0;
    g.pwm.dead_ns = 5000.;
    assert!(g.check().unwrap_err().contains("死区"));
    g.pwm.dead_ns = 0.;
    g.pwm.steps_per_period = 39;
    assert!(g.check().unwrap_err().contains("40"));
    g.pwm.steps_per_period = 200;
    g.parts[0].rotation = 4;
    assert!(g.validate().is_err());
    g.parts[0].rotation = 0;
    g.wires.push(g.wires[0]);
    assert!(g.check().unwrap_err().contains("重复接线"));
    g.wires.pop();
    g.wires.pop();
    assert!(g.title().contains("MNA"));
    assert!(g.check().unwrap_err().contains("开路"));
    let mut g = Graph::default();
    g.pwm.enabled = true;
    assert!(g.check().unwrap_err().contains("DAB 专用"));
    let req = input(Graph::llc());
    for stop in ["构建节点", "窗口细网格", "MNA 瞬态", "瞬态 50%", "生成波形"] {
        assert_eq!(req.solve(|s| s != stop).unwrap_err(), "求解已取消");
    }
}

#[test]
fn same_rlc_drawing_converges_to_the_analytic_response() {
    let mut req = input(Graph::rlc());
    req.graph.duration_us = 250.;
    let exact = req.solve(|_| true).unwrap();
    req.graph.pwm.enabled = true;
    let mut error = |steps| {
        req.graph.pwm.steps_per_period = steps;
        let numerical = req.solve(|_| true).unwrap();
        assert_eq!(numerical.mode, "MNA");
        assert_eq!(
            numerical.channels.unwrap(),
            ["L1 电流", "V1 电压", "C1 电压"]
        );
        let a = exact.trace.last().unwrap();
        let b = numerical.trace.last().unwrap();
        close(a[0], b[0]);
        close(a[2], b[2]);
        [
            numerical.rms_a / exact.rms_a - 1.,
            numerical.peak_a / exact.peak_a - 1.,
            (a[1] - b[1]) / exact.peak_a,
            (a[3] - b[3]) / a[2],
        ]
        .into_iter()
        .map(f64::abs)
        .fold(0., f64::max)
    };
    let coarse = error(40);
    let fine = error(160);
    assert!(fine < 1e-5 && fine < coarse / 8., "{coarse} -> {fine}");
}

#[test]
fn rolling_inverter_retains_edges_pwm_noise_and_ring_across_blocks() {
    let mut g = Graph::inverter();
    g.duration_us = 25.;
    let settings = measurement::Settings::default();
    let mut run = input(g.clone())
        .continuous(Some(settings), |_| true)
        .unwrap();
    let mut expected_raw = vec![];
    let mut measured = vec![];
    for k in 0..12 {
        let frame = run.advance(|_| true).unwrap();
        if k > 0 {
            assert_eq!(expected_raw.last(), frame.trace.first());
        }
        expected_raw.extend_from_slice(&frame.trace[usize::from(k > 0)..]);
        measured.extend(frame.measured);
    }
    g.duration_us = 300.;
    let out = input(g).solve(|_| true).unwrap();
    assert_eq!(out.trace.len(), expected_raw.len());
    for (a, b) in out.trace.iter().zip(&expected_raw) {
        for c in 0..4 {
            close(a[c], b[c]);
        }
    }
    let once = settings.measure(&out).unwrap();
    assert_eq!(once.trace.len(), measured.len());
    for (a, b) in once.trace.iter().zip(&measured) {
        for c in 0..4 {
            close(a[c], b[c]);
        }
    }
    assert!(input(Graph::default()).continuous(None, |_| true).is_err());
}

#[test]
fn non_integer_sample_blocks_preserve_noise_and_event_tails() {
    // The 25 µs turn-off is between sample times. Its decaying ring must
    // contribute to the first point in the next block, exactly once.
    let mut g = Graph::inverter();
    g.duration_us = 25.;
    let settings = measurement::Settings {
        sample_mhz: 19.9,
        ..Default::default()
    };
    let mut stream = input(g.clone())
        .continuous(Some(settings), |_| true)
        .unwrap();
    let mut samples = stream.advance(|_| true).unwrap().measured;
    assert!(samples.last().unwrap()[0] < 25.);
    let next = stream.advance(|_| true).unwrap();
    assert!(next.measured[0][0] > 25.);
    samples.extend(next.measured);
    g.duration_us = 50.;
    let expected = settings
        .measure(&input(g).solve(|_| true).unwrap())
        .unwrap();
    assert_eq!(samples.len(), expected.trace.len());
    for (a, b) in samples.iter().zip(expected.trace) {
        for i in 0..4 {
            close(a[i], b[i]);
        }
    }
}
