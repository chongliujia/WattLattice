use super::*;

fn b(a: usize, b: usize, kind: Kind) -> Branch {
    Branch { a, b, kind }
}

fn config(current: usize) -> Config {
    Config {
        duration_s: 1e-3,
        max_step_s: 1e-5,
        current,
        voltage: [(1, 0), (2, 0)],
    }
}

fn near(actual: f64, wanted: f64, tol: f64) {
    assert!(
        (actual - wanted).abs() < tol,
        "{actual} vs {wanted} tol {tol}"
    );
}

fn gate(inverted: bool) -> Pwm {
    Pwm {
        frequency_hz: 100e3,
        duty: 0.5,
        phase_deg: 0.,
        dead_s: 0.,
        jitter_s: 0.,
        jitter_seed: 42,
        inverted,
        on_ohm: 0.012,
    }
}

#[test]
fn coss_charge_balances_across_an_energized_bridge() {
    // Lower and upper capacitances are 3:1, so the initial midpoint is
    // Vdc/4. A shunt R then drains the midpoint with tau = R (C1 + C2).
    let mut c = Circuit {
        nodes: 3,
        branches: vec![
            b(1, 0, Source(400.)),
            b(1, 2, OutputCapacitor(1e-9)),
            b(2, 0, OutputCapacitor(3e-9)),
            b(2, 0, Resistor(10.)),
        ],
    };
    let mut cfg = config(1);
    cfg.duration_s = 80e-9;
    cfg.max_step_s = 0.2e-9;
    let out = c.solve(cfg, |_| true).unwrap();
    near(out.trace[0][3], 100., 1e-12);
    for [t, i, _, v] in out.trace {
        let expected = 100. * (-t / 40e-9).exp();
        near(v, expected, 5e-5);
        near(i, expected / 40., 2e-6);
    }
    c.branches[2].kind = Capacitor(3e-9);
    near(c.solve(cfg, |_| true).unwrap().trace[0][3], 0., 1e-12);
    c.branches[1].kind = Capacitor(1e-9);
    assert!(c.validate(cfg).unwrap_err().contains("零初压"));
}

#[test]
fn parallel_capacitors_and_source_current() {
    let c = Circuit {
        nodes: 3,
        branches: vec![
            b(1, 0, Source(10.)),
            b(1, 2, Resistor(10.)),
            b(2, 0, Capacitor(25e-6)),
            b(2, 0, Capacitor(75e-6)),
        ],
    };
    for (index, scale) in [(0, -1.), (1, 1.), (2, 0.25), (3, 0.75)] {
        let o = c.solve(config(index), |_| true).unwrap();
        near(o.trace[0][1], scale, 1e-12);
        assert_eq!(o.trace[0][2..], [10., 0.]);
        near(
            o.rms_a,
            scale.abs() * ((1. - (-2_f64).exp()) / 2.).sqrt(),
            1e-5,
        );
        for [t, i, _, v] in o.trace {
            let decay = (-t / 1e-3).exp();
            near(i, scale * decay, 2e-6);
            near(v, 10. * (1. - decay), 2e-5);
        }
    }
}

#[test]
fn series_inductor_cutset_and_second_order_accuracy() {
    let c = Circuit {
        nodes: 4,
        branches: vec![
            b(1, 0, Source(10.)),
            b(1, 2, Inductor(3e-3)),
            b(2, 3, Inductor(7e-3)),
            b(3, 0, Resistor(10.)),
        ],
    };
    let mut cfg = config(2);
    let mut errors = vec![];
    for dt in [1e-4, 5e-5, 2.5e-5] {
        cfg.max_step_s = dt;
        let o = c.solve(cfg, |_| true).unwrap();
        near(o.trace[0][3], 7., 1e-12);
        errors.push((o.trace.last().unwrap()[1] - (1. - (-1_f64).exp())).abs());
    }
    for e in errors.windows(2) {
        near(e[0] / e[1], 4., 0.1);
    }
}

#[test]
fn isolation_leakage_and_reflected_resistance() {
    let c = Circuit {
        nodes: 4,
        branches: vec![
            b(1, 0, Source(10.)),
            b(
                1,
                0,
                Transformer {
                    c: 2,
                    d: 3,
                    ratio: 2.,
                    leakage_h: 10e-3,
                },
            ),
            b(2, 3, Resistor(2.5)),
        ],
    };
    let mut cfg = config(1);
    assert!(c.validate(cfg).unwrap_err().contains("隔离"));
    cfg.voltage[1] = (2, 3);
    let o = c.solve(cfg, |_| true).unwrap();
    for [t, i, _, v] in o.trace {
        near(i, 1. - (-t / 1e-3).exp(), 2e-6);
        near(v, 5. * i, 1e-10);
    }
}

#[test]
fn diode_knee_and_freewheel_polarities() {
    let on = Pwm {
        duty: 1.,
        on_ohm: 0.02,
        ..gate(false)
    };
    let off = Pwm { duty: 0., ..on };
    for (device, bias, wanted) in [
        (Diode(0.8), 5., 4.2 / 1.01),
        (Diode(0.8), 0.7, 0.),
        (Diode(0.8), -5., 0.),
        (Mosfet(off), -5., -4.3 / 1.01),
        (Mosfet(on), -5., -5. / 1.02),
        (Igbt(on), 5., 3.8 / 1.02),
        (Igbt(off), -5., -4.3 / 1.01),
    ] {
        let c = Circuit {
            nodes: 3,
            branches: vec![
                b(1, 0, Source(bias)),
                b(1, 2, Resistor(1.)),
                b(2, 0, device),
            ],
        };
        let out = c.solve(config(2), |_| true).unwrap();
        near(out.trace[0][1], wanted, 1e-8);
        near(out.rms_a, wanted.abs(), 1e-8);
    }
}

#[test]
fn complementary_phase_dead_time_and_exact_event_limits() {
    let p = Pwm {
        frequency_hz: 1e3,
        phase_deg: 90.,
        dead_s: 20e-6,
        duty: 0.4,
        ..gate(false)
    };
    let q = Pwm {
        inverted: true,
        ..p
    };
    let c = Circuit {
        nodes: 4,
        branches: vec![
            b(1, 0, Source(12.)),
            b(1, 2, Mosfet(p)),
            b(2, 0, Resistor(3.)),
            b(1, 3, Mosfet(q)),
            b(3, 0, Resistor(3.)),
        ],
    };
    let mut cfg = config(1);
    cfg.voltage = [(2, 0), (3, 0)];
    cfg.max_step_s = 23e-6;
    let out = c.solve(cfg, |_| true).unwrap();
    let edges: Vec<_> = out
        .trace
        .windows(2)
        .filter(|s| s[0][0] == s[1][0])
        .collect();
    assert_eq!(edges.len(), 4);
    for (s, t) in edges.iter().zip([250., 270., 650., 670.]) {
        near(s[0][0] * 1e6, t, 1e-9);
    }
    for [_, _, a, b] in out.trace {
        assert!(a < 1e-6 || b < 1e-6);
    }
    near(out.rms_a, (12. / 3.012) * 0.38_f64.sqrt(), 1e-8);
}

#[test]
fn buck_and_boost_at_load() {
    for boost in [false, true] {
        let p = Pwm {
            duty: if boost { 0.4 } else { 0.5 },
            ..gate(false)
        };
        let mut branches = if boost {
            vec![
                b(1, 0, Source(24.)),
                b(1, 2, Inductor(47e-6)),
                b(2, 0, Mosfet(p)),
                b(2, 3, Diode(0.7)),
            ]
        } else {
            vec![
                b(1, 0, Source(48.)),
                b(2, 3, Inductor(47e-6)),
                b(1, 2, Mosfet(p)),
                b(0, 2, Diode(0.7)),
            ]
        };
        branches.extend([
            b(3, 0, Capacitor(10e-6)),
            b(3, 0, Resistor(if boost { 8. } else { 4. })),
        ]);
        let c = Circuit { nodes: 4, branches };
        let cfg = Config {
            duration_s: 1.5e-3,
            max_step_s: 1e-7,
            voltage: [(2, 0), (3, 0)],
            ..config(1)
        };
        let out = c.solve(cfg, |_| true).unwrap();
        let mean_v = out
            .trace
            .windows(2)
            .filter(|p| p[0][0] >= cfg.duration_s - 10.01e-6)
            .map(|p| 0.5 * (p[0][3] + p[1][3]) * (p[1][0] - p[0][0]))
            .sum::<f64>()
            / 10e-6;
        near(mean_v, if boost { 39.3 } else { 23.65 }, 0.4);
    }
}

#[test]
fn llc_with_isolated_full_wave_rectifier() {
    let gate = |inverted| {
        Mosfet(Pwm {
            dead_s: 100e-9,
            on_ohm: 0.03,
            ..gate(inverted)
        })
    };
    let c = Circuit {
        nodes: 9,
        branches: vec![
            b(1, 0, Source(400.)),
            b(1, 2, gate(false)),
            b(2, 0, gate(true)),
            b(2, 3, Inductor(15e-6)),
            b(3, 4, Capacitor(110e-9)),
            b(4, 0, Inductor(160e-6)),
            b(
                4,
                0,
                Transformer {
                    c: 5,
                    d: 6,
                    ratio: 2.,
                    leakage_h: 8.4742385e-6,
                },
            ),
            b(5, 7, Diode(0.7)),
            b(8, 5, Diode(0.7)),
            b(6, 7, Diode(0.7)),
            b(8, 6, Diode(0.7)),
            b(7, 8, Capacitor(2.2e-6)),
            b(7, 8, Resistor(20.)),
        ],
    };
    let mut cfg = Config {
        duration_s: 200e-6,
        max_step_s: 1e-7,
        voltage: [(4, 0), (7, 8)],
        ..config(3)
    };
    let a = c.solve(cfg, |_| true).unwrap();
    cfg.max_step_s *= 0.5;
    let b = c.solve(cfg, |_| true).unwrap();
    near(a.rms_a, b.rms_a, 0.01 * b.rms_a);
    near(a.peak_a, b.peak_a, 0.01 * b.peak_a);
    near(a.trace.last().unwrap()[3], b.trace.last().unwrap()[3], 0.1);
    assert!((90.0..110.).contains(&a.trace.last().unwrap()[3]));
    assert!(a.trace.iter().all(|s| s[3] >= -1e-8));
}

#[test]
fn bad_netlists_budgets_and_cancellation() {
    let mut c = Circuit {
        nodes: 3,
        branches: vec![
            b(1, 0, Source(2.)),
            b(2, 1, Source(3.)),
            b(2, 0, Capacitor(2e-6)),
        ],
    };
    let mut cfg = config(0);
    assert!(c.validate(cfg).unwrap_err().contains("初压"));
    c.branches[2].kind = Source(5.);
    assert!(c.validate(cfg).unwrap_err().contains("闭环"));
    c.branches[2].kind = Resistor(2.);
    assert!(c
        .solve(cfg, |fraction| fraction == 0.)
        .unwrap_err()
        .contains("取消"));
    cfg.max_step_s = 1e-10;
    assert!(c.validate(cfg).unwrap_err().contains("200000"));
    cfg.current = usize::MAX;
    assert!(c.validate(cfg).unwrap_err().contains("越界"));
}

#[test]
fn igbt_full_bridge_commutates_without_inductor_current_jumps() {
    let switch = |inverted| {
        Igbt(Pwm {
            frequency_hz: 20e3,
            dead_s: 500e-9,
            on_ohm: 0.02,
            ..gate(inverted)
        })
    };
    let c = Circuit {
        nodes: 5,
        branches: vec![
            b(1, 0, Source(400.)),
            b(1, 2, switch(false)),
            b(2, 0, switch(true)),
            b(1, 3, switch(true)),
            b(3, 0, switch(false)),
            b(2, 4, Inductor(120e-6)),
            b(4, 3, Resistor(8.)),
        ],
    };
    // Deliberately round the requested end up by one ulp.
    let cfg = Config {
        duration_s: (6. / 20e3_f64).next_up(),
        max_step_s: 250e-9,
        voltage: [(2, 3), (4, 3)],
        ..config(5)
    };
    let out = c.solve(cfg, |_| true).unwrap();
    assert_eq!(out.steps, 1200);
    assert_eq!(out.trace.last().unwrap()[0], cfg.duration_s);
    let mut edges = 0;
    for rows in out.trace.windows(2) {
        let [t, i, _, load] = rows[0];
        near(load, i * 8., 1e-7);
        if rows[1][0] == t {
            near(i, rows[1][1], 1e-10);
            edges += 1;
        }
    }
    assert_eq!(edges, 24);
    assert!((39.0..41.).contains(&out.peak_a));
}

#[test]
fn validation_rejects_impossible_drive_and_excess_work() {
    let mut c = Circuit {
        nodes: 3,
        branches: vec![
            b(1, 0, Source(10.)),
            b(
                1,
                2,
                Mosfet(Pwm {
                    dead_s: 5e-6,
                    ..gate(false)
                }),
            ),
            b(2, 0, Resistor(1.)),
        ],
    };
    assert!(c.validate(config(1)).is_err());
    c.branches[1].kind = Resistor(f64::NAN);
    assert!(c.validate(config(1)).is_err());
    c.branches[1] = b(1, usize::MAX, Resistor(1.));
    assert!(c.validate(config(1)).is_err());
    let c = Circuit {
        nodes: 64,
        branches: (1..64).map(|i| b(i, 0, Resistor(1.))).collect(),
    };
    let cfg = Config {
        duration_s: 1.,
        max_step_s: 1e-5,
        ..config(0)
    };
    assert!(c.validate(cfg).unwrap_err().contains("矩阵"));
}

#[test]
fn continuation_retains_capacitor_charge_and_does_not_commit_a_cancelled_block() {
    let circuit = Circuit {
        nodes: 3,
        branches: vec![
            b(1, 0, Source(10.)),
            b(1, 2, Resistor(10.)),
            b(2, 0, Capacitor(100e-6)),
        ],
    };
    let cfg = config(1);
    let mut series = Transient::new(circuit.clone(), cfg).unwrap();
    let a = series.advance(|_| true).unwrap();
    assert!(series.advance(|x| x < 0.5).is_err());
    let second = series.advance(|_| true).unwrap();
    let whole = circuit
        .solve(
            Config {
                duration_s: 2. * cfg.duration_s,
                ..cfg
            },
            |_| true,
        )
        .unwrap();
    assert_eq!(a.trace.last(), second.trace.first());
    assert!(second.trace[0][3] > 6.);
    for (x, y) in second.trace.iter().zip(&whole.trace[a.trace.len() - 1..]) {
        for i in 0..4 {
            near(x[i], y[i], 1e-10);
        }
    }
}
