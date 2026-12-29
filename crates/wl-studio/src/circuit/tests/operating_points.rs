use super::{close, input, insert, sweep, Graph, Kind};
use serde_json::json;

fn case() -> sweep::Input {
    sweep::Input {
        schema: "wl.dab-sweep.v1".into(),
        circuit: input(Graph::default()),
        vin_v: vec![800.],
        vout_v: vec![320.],
        frequency_khz: vec![50.],
        demand: vec![100., 120., 180.],
        charge: None,
        foil: None,
    }
}

#[test]
fn native_and_json_sweep_include_unreachable_targets_without_inventing_points() {
    let req = case();
    let out = req.solve(|_, _| true).unwrap();
    let raw = crate::evaluate(&serde_json::to_vec(&req).unwrap());
    assert_eq!(raw, serde_json::to_vec(&out).unwrap());
    assert_eq!(out.schema, "wl.dab-sweep-results.v1");
    assert_eq!(out.source, "simulation");
    assert!(!out.manual_phase);
    assert_eq!(out.peak_limit_a, 260.);
    let status: Vec<_> = out.rows.iter().map(|row| row.status.as_str()).collect();
    assert_eq!(status, ["PASS", "PEAK_LIMIT", "NO_PHASE_BRACKET"]);
    close(out.rows[0].peak_a.unwrap(), 252.49805388);
    let missed = &out.rows[2];
    assert_eq!(missed.demand, 180.);
    assert_eq!(missed.phase_deg, None);
    assert_eq!(missed.peak_a, None);
    assert_eq!(missed.rms_a, None);
    assert_eq!(missed.pout_w, None);
    assert_eq!(missed.pin_w, None);
    let p90 = 800. * 320. * out.ratio / (8. * 50_000. * out.series_uh * 1e-6);
    close(missed.p90_w, p90);
    assert!(p90 < missed.demand * 1000.);
    // A failed bracket must not abort the rest of the grid.
    let mut reversed = req;
    reversed.demand.reverse();
    let result = reversed.solve(|_, _| true).unwrap();
    assert!(result.rows.iter().eq(out.rows.iter().rev()));
}

#[test]
fn saved_wiring_and_grid_order_match_single_point_simulations() {
    let mut req = case();
    let graph = &mut req.circuit.graph;
    graph.parts[2].value = 0.3;
    graph.parts[3].value = 5.;
    insert(graph, 6, Kind::Inductor, 0.5);
    insert(graph, 7, Kind::Resistor, 3.);
    graph.wires.reverse();
    req.circuit.window["mesh_mm"] = json!(1.);
    req.vin_v = vec![900., 800.];
    req.vout_v = vec![350., 320.];
    req.frequency_khz = vec![50., 40.];
    req.demand = vec![75., 25.];
    let saved = serde_json::to_vec(&req).unwrap();
    let req: sweep::Input = serde_json::from_slice(&saved).unwrap();
    let mut progress = vec![];
    let result = req
        .solve(|done, total| {
            assert_eq!(total, 16);
            progress.push(done);
            true
        })
        .unwrap();
    // The only two zero callbacks are the coarse and fine mesh stages.
    assert!(progress.into_iter().eq(std::iter::once(0).chain(0..=16)));
    assert_eq!(result.rows.len(), 16);
    assert_eq!(result.ratio, 2.);
    close(result.series_uh, result.leakage_uh + 0.3 + 4. * 0.5);
    close(result.resistance_mohm, 5. + 4. * 3.);
    for (i, row) in result.rows.iter().enumerate() {
        assert_eq!(row.vin_v, req.vin_v[i / 8]);
        assert_eq!(row.vout_v, req.vout_v[i / 4 % 2]);
        assert_eq!(row.frequency_khz, req.frequency_khz[i / 2 % 2]);
        assert_eq!(row.demand, req.demand[i % 2]);
        let mut single = req.circuit.clone();
        let op = &mut single.window["dab"];
        op["vin_v"] = json!(row.vin_v);
        op["vout_v"] = json!(row.vout_v);
        op["frequency_hz"] = json!(row.frequency_khz * 1000.);
        op["target_w"] = json!(row.demand * 1000.);
        let point = single.solve(|_| true).unwrap();
        assert_eq!(point.status, row.status);
        assert_eq!(point.phase_deg, row.phase_deg);
        assert_eq!(point.pout_w, row.pout_w);
        assert_eq!(point.pin_w, row.pin_w);
        assert_eq!(Some(point.peak_a), row.peak_a);
        assert_eq!(Some(point.rms_a), row.rms_a);
        close(
            point.pin_w.unwrap() - point.pout_w.unwrap(),
            point.rms_a.powi(2) * 0.017,
        );
    }
}

#[test]
fn signed_manual_phases_and_both_endpoints_match_the_circuit() {
    let mut req = case();
    req.circuit.graph.manual_phase = true;
    req.demand = vec![-90., -45., 0., 45., 90.];
    req.circuit.graph.parts[3].value = 10.;
    let out = req.solve(|_, _| true).unwrap();
    assert!(out.manual_phase);
    assert!(out.rows[1].pout_w.unwrap() < 0.);
    assert!(out.rows[3].pout_w.unwrap() > 0.);
    for (i, row) in out.rows.iter().enumerate() {
        req.circuit.graph.phase_deg = req.demand[i];
        let point = req.circuit.solve(|_| true).unwrap();
        assert_eq!(row.demand, req.demand[i]);
        assert_eq!(row.phase_deg, point.phase_deg);
        assert_eq!(row.pout_w, point.pout_w);
        assert_eq!(row.peak_a, Some(point.peak_a));
        assert_eq!(row.rms_a, Some(point.rms_a));
        assert_eq!(row.p90_w, out.rows[4].pout_w.unwrap());
    }
}

#[test]
fn rejects_invalid_axes_bad_topologies_and_double_counted_impedance() {
    let mut req = case();
    for invalid in [
        vec![],
        vec![1., 1.],
        vec![-1.],
        vec![0.],
        vec![f64::NAN],
        vec![1e6 + 1.],
    ] {
        req.demand = invalid;
        assert!(req.validate().is_err());
    }
    req.demand = vec![0.001, 1e6];
    req.vin_v = vec![1., 1e6];
    req.vout_v = vec![0.001, 1e6];
    req.frequency_khz = vec![0.001, 1e4];
    assert_eq!(req.validate(), Ok(16));
    req.frequency_khz.push(1e4 + 1.);
    assert!(req.validate().is_err());
    req = case();
    req.circuit.graph.manual_phase = true;
    for d in [vec![-0., 0.], vec![91.], vec![-91.], vec![f64::INFINITY]] {
        req.demand = d;
        assert!(req.validate().is_err());
    }
    req = case();
    let range = |n: u32| (1..=n).map(f64::from).collect();
    req.vin_v = range(24);
    assert_eq!(req.validate(), Ok(72));
    req.vin_v = range(25);
    assert!(req.validate().is_err());
    req.vin_v = range(8);
    req.vout_v = range(8);
    req.frequency_khz = range(8);
    req.demand = range(8);
    assert_eq!(req.validate(), Ok(4096));
    req.demand.push(9.);
    assert!(req.validate().is_err());
    req = case();
    req.circuit.window["dab"]["external_uh"] = json!(1.);
    assert!(req.solve(|_, _| true).unwrap_err().contains("重复计算"));
    req.circuit.graph.wires.pop();
    assert!(req.validate().is_err());
    for other in [Graph::rlc(), Graph::buck(), Graph::llc(), Graph::empty()] {
        req.circuit.graph = other;
        assert!(req.validate().unwrap_err().contains("DAB"));
    }
}

#[test]
fn cancelling_a_mesh_or_any_point_does_not_return_a_partial_sweep() {
    let req = case();
    for stop in 1..=5 {
        let mut calls = 0;
        let err = req
            .solve(|_, _| {
                calls += 1;
                calls != stop
            })
            .unwrap_err();
        assert_eq!(err, "求解已取消");
        assert_eq!(calls, stop);
    }
}

#[test]
fn charge_screen_uses_each_bus_and_keeps_current_limit_status_independent() {
    let mut req = case();
    req.vin_v.push(720.);
    req.vout_v.push(350.);
    let old_input = serde_json::to_value(&req).unwrap();
    assert!(old_input.get("charge").is_none());
    let polarity = req.solve(|_, _| true).unwrap();
    assert_eq!(polarity.rows[0].zvs.unwrap().primary_min_a, 0.);
    assert_eq!(polarity.rows[0].zvs.unwrap().secondary_min_a, 0.);
    assert!(polarity.rows[0].zvs.unwrap().primary_ok);
    assert!(polarity.rows[2].zvs.is_none());
    // Existing v1 outputs had no ZVS assessment.
    let mut legacy = serde_json::to_value(&polarity).unwrap();
    assert!(legacy.get("charge").is_none());
    legacy["rows"][0].as_object_mut().unwrap().remove("zvs");
    let parsed: sweep::Output = serde_json::from_value(legacy).unwrap();
    assert!(parsed.rows[0].zvs.is_none());

    req.charge = Some(sweep::Charge {
        primary_pf: 40_000.,
        secondary_pf: 2_000.,
        dead_ns: 200.,
    });
    let raw = crate::evaluate(&serde_json::to_vec(&req).unwrap());
    let out: sweep::Output = serde_json::from_slice(&raw).unwrap();
    assert_eq!(out.charge, req.charge);
    let first = out.rows[0].zvs.unwrap();
    assert!(!first.primary_ok && first.secondary_ok);
    assert_eq!(out.rows[0].status, "PASS");
    for (row, reference) in out.rows.iter().zip(&polarity.rows) {
        assert_eq!(row.status, reference.status);
        if let Some(s) = row.zvs {
            close(s.primary_min_a, 0.4 * row.vin_v);
            close(s.secondary_min_a, 0.02 * row.vout_v);
            close(s.primary_a, reference.zvs.unwrap().primary_a);
            close(s.secondary_a, reference.zvs.unwrap().secondary_a);
        } else {
            assert_eq!(row.status, "NO_PHASE_BRACKET");
        }
    }
}

#[test]
fn charge_parameters_must_be_positive_and_fit_the_fastest_frequency() {
    let mut req = case();
    req.frequency_khz = vec![50., 100., 40.];
    let q = sweep::Charge {
        primary_pf: 10.,
        secondary_pf: 50.,
        dead_ns: 100.,
    };
    for invalid in [0., -1., f64::NAN, f64::INFINITY] {
        for bad in [
            sweep::Charge {
                primary_pf: invalid,
                ..q
            },
            sweep::Charge {
                secondary_pf: invalid,
                ..q
            },
            sweep::Charge {
                dead_ns: invalid,
                ..q
            },
        ] {
            req.charge = Some(bad);
            assert!(req.validate().is_err());
        }
    }
    req.charge = Some(sweep::Charge {
        primary_pf: f64::from_bits(1),
        ..q
    });
    assert!(req.validate().is_err());
    req.charge = Some(sweep::Charge {
        dead_ns: f64::from_bits(1),
        ..q
    });
    assert!(req.validate().is_err());
    req.charge = Some(sweep::Charge {
        dead_ns: 5_000.,
        ..q
    });
    assert!(req.validate().unwrap_err().contains("半周期"));
    req.charge = Some(sweep::Charge {
        dead_ns: 4_999.,
        ..q
    });
    assert_eq!(req.validate(), Ok(9));
}

#[test]
fn foil_grid_reuses_each_frequency_and_preserves_the_baseline() {
    let mut req = case();
    // Keep the mesh small while exercising a nonzero external L and R.
    req.circuit.window["width_mm"] = json!(2.);
    req.circuit.window["height_mm"] = json!(2.);
    req.circuit.window["mesh_mm"] = json!(0.1);
    for (i, n) in [1, -1].iter().enumerate() {
        req.circuit.window["layers"][i] =
            json!({"turns":n,"gap_before_mm":0.2,"thickness_mm":0.3,"height_mm":2.,"bottom_mm":0.});
    }
    req.circuit.graph.parts[2].value = 5.;
    req.circuit.graph.parts[3].value = 12.;
    req.vout_v = vec![800., 740.];
    req.frequency_khz = vec![35., 50.];
    req.demand = vec![40., 90., 1000.];
    let fixed = req.solve(|_, _| true).unwrap();
    let settings = crate::ac::Settings {
        coupled: true,
        resolution: 2,
        ..Default::default()
    };
    req.foil = Some(settings);
    let mut stages = vec![];
    let out = req
        .solve_with_stage(|_, _, field| {
            if field > 0 && stages.last() != Some(&field) {
                stages.push(field);
            }
            true
        })
        .unwrap();
    assert_eq!(stages, [1, 2]);
    assert_eq!(out.schema, "wl.dab-sweep-results.v2");
    assert_eq!(out.rows.len(), 12);
    let replay = crate::evaluate(&serde_json::to_vec(&req).unwrap());
    assert_eq!(out, serde_json::from_slice(&replay).unwrap());
    for (row, base) in out.rows.iter().zip(&fixed.rows) {
        let mut without_foil = row.clone();
        without_foil.foil = None;
        assert_eq!(&without_foil, base);
        if row.demand == 1000. {
            assert!(row.foil.is_none());
            continue;
        }
        let p = row.foil.unwrap();
        close(p.pout_w, row.demand * 1e3);
        close(p.external_w, p.rms_a.powi(2) * 0.012);
        close(p.pin_w - p.pout_w, p.copper_w + p.external_w);
    }
    let mut window = req.circuit.window.clone();
    window["dab"]["vout_v"] = json!(800.);
    window["dab"]["target_w"] = json!(40_000.);
    window["dab"]["frequency_hz"] = json!(35000.);
    window["dab"]["external_uh"] = json!(5.);
    window["dab"]["resistance_mohm"] = json!(12.);
    let one = crate::ac::Input {
        schema: "wl.ac-foil.v1".into(),
        core: None,
        fringing: None,
        heat: None,
        window,
        settings,
    }
    .solve(|_, _| true)
    .unwrap();
    let p = out.rows[0].foil.unwrap();
    close(one.loss_w, p.copper_w);
    close(one.coupled.unwrap().peak_a, p.peak_a);
    assert_eq!(
        req.solve_with_stage(|_, _, field| field != 2).unwrap_err(),
        "求解已取消"
    );
    req.circuit.graph.manual_phase = true;
    assert!(req.validate().is_err());
    req.circuit.graph.manual_phase = false;
    req.foil.as_mut().unwrap().coupled = false;
    assert!(req.validate().is_err());
}
