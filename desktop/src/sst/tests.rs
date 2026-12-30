use super::*;
use crate::design::Project;

fn finished(s: &mut Studio) {
    let since = Instant::now();
    while s.sst.running() {
        assert!(since.elapsed() < Duration::from_secs(15));
        s.sst.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(s.sst.error.is_empty(), "{}", s.sst.error);
}

#[test]
fn project_runs_without_changing_original_circuit_and_reopens_at_sst() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    let before = s.doc.clone();
    assert!(s.doc.sst.is_none());
    assert!(!serde_json::to_string(&s.doc).unwrap().contains("sst_mode"));
    s.perform(Sst, &ctx);
    assert_eq!(s.workspace(), Sst);
    assert!(s.sst.running());
    assert!(s.sst_export(SstCsv).is_err());
    finished(&mut s);
    assert!(!s.dirty());
    assert_eq!(s.doc.circuit, before.circuit);
    let csv = s.sst_export(SstCsv).unwrap();
    assert_eq!(csv.iter().filter(|&&ch| ch == b'\n').count(), 16002);
    let case: Input = serde_json::from_slice(&s.sst_export(SstJson).unwrap()).unwrap();
    assert_eq!(case, Input::default());
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("开关模块.wlproj");
    assert!(s.file_action(SaveAs, file.clone(), &ctx));
    assert_eq!(s.doc.sst.as_ref(), Some(&case));
    assert!(!s.dirty());
    s.perform(Overview, &ctx);
    assert_eq!(s.workspace(), Overview);
    assert!(s.file_action(Open, file, &ctx));
    assert_eq!(s.workspace(), Sst);
    finished(&mut s);
    assert_eq!(s.sst_export(SstCsv).unwrap(), csv);
    let edit = s.edit();
    s.doc.sst.as_mut().unwrap().link_uf *= 2.;
    s.record_edit(edit, false);
    assert!(s.dirty() && s.sst_export(SstCsv).is_err());
    s.perform(Undo, &ctx);
    assert!(!s.dirty());
    assert_eq!(s.sst_export(SstCsv).unwrap(), csv);
    s.perform(Redo, &ctx);
    s.perform(Run, &ctx);
    s.perform(Run, &ctx);
    assert!(!s.sst.running() && s.sst_export(SstCsv).is_err());
    s.perform(Run, &ctx);
    finished(&mut s);
    let out = s.sst.current(s.doc.sst.as_ref().unwrap()).unwrap();
    assert!((out.summary.link_max_v - out.summary.link_min_v) < 260.);
    s.perform(Circuit, &ctx);
    assert!(!s.doc.sst_mode && s.doc.circuit_mode);
    s.perform(Sst, &ctx);
    assert!(!s.sst.running() && s.doc.sst_mode && !s.doc.circuit_mode);
}

#[test]
fn new_project_matches_example_and_import_includes_external_components_once() {
    let (mut p, legacy) =
        Project::parse(include_bytes!("../../../fixtures/sst/v1/50kw.wlproj")).unwrap();
    let case: Input =
        serde_json::from_slice(include_bytes!("../../../fixtures/sst/v1/case.json")).unwrap();
    assert!(!legacy && p.sst_mode && !p.overview && !p.circuit_mode);
    assert_eq!(p.sst.as_ref(), Some(&case));
    assert_eq!(case, Input::default());
    let point = crate::targets::point(&p).solve(|_, _| true).unwrap();
    assert!((point.series_uh - case.series_uh).abs() < 1e-8);
    assert!(point.leakage_uh < point.series_uh && point.leakage_uh > 0.);
    assert_eq!(point.resistance_mohm, case.series_mohm);
    assert_eq!(point.ratio, case.ratio);
    p.circuit_mode = true;
    assert!(Project::parse(&serde_json::to_vec(&p).unwrap()).is_err());
    p.circuit_mode = false;
    p.sst.as_mut().unwrap().output_uf = 0.;
    assert!(Project::parse(&serde_json::to_vec(&p).unwrap()).is_err());
}

#[test]
fn cancelled_or_changed_sst_cannot_replace_another_projects_results() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    s.perform(Sst, &ctx);
    s.install(Project::default(), &ctx);
    assert!(!s.sst.running() && s.sst_export(SstCsv).is_err());
    s.perform(Sst, &ctx);
    s.doc.sst = Some(Input {
        step_kw: 10.,
        ..Default::default()
    });
    s.sst.sync_input(s.doc.sst.as_ref());
    s.sst.poll();
    assert!(!s.sst.running() && s.sst_export(SstCsv).is_err());
    s.perform(Run, &ctx);
    finished(&mut s);
    assert!((s.sst.output.as_ref().unwrap().summary.load_kw - 10.).abs() < 0.05);
}

#[test]
fn templates_solver_layout_and_dormant_parameters_roundtrip() {
    for (project, input) in [
        (
            include_str!("../../../fixtures/sst/v1/50kw-switched.wlproj"),
            include_str!("../../../fixtures/sst/v1/switched.json"),
        ),
        (
            include_str!("../../../fixtures/sst/v1/50kw-bench.wlproj"),
            include_str!("../../../fixtures/sst/v1/bench.json"),
        ),
    ] {
        let (mut p, _) = Project::parse(project.as_bytes()).unwrap();
        let case: Input = serde_json::from_str(input).unwrap();
        assert_eq!(p.sst.as_ref(), Some(&case));
        assert!(p.sst_mode);
        assert_eq!(p.design.vin, case.link_ref_v);
        let mut layout = serde_json::to_value(LayoutSettings::default()).unwrap();
        layout["dx"][6] = serde_json::json!(6);
        p.sst_layout = Some(serde_json::from_value(layout.clone()).unwrap());
        p.sst_inactive = p.sst.as_mut().unwrap().switching.take();
        p.sst_inactive.as_mut().unwrap().ron_mohm[5] = 18.;
        let (reopened, _) = Project::parse(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!(reopened.sst_inactive, p.sst_inactive);
        assert_eq!(reopened.sst_layout, p.sst_layout);
        layout["dx"][6] = serde_json::json!(20);
        p.sst_layout = Some(serde_json::from_value(layout).unwrap());
        assert!(Project::parse(&serde_json::to_vec(&p).unwrap()).is_err());
    }
}

#[test]
fn device_estimates_are_optional_and_stale_event_exports_fail() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    let (p, _) = Project::parse(include_bytes!(
        "../../../fixtures/sst/v1/50kw-switched.wlproj"
    ))
    .unwrap();
    s.install(p, &ctx);
    finished(&mut s);
    let early = s.sst_export(SstCsv).unwrap();
    assert!(
        early.starts_with(b"time_ms,grid_v")
            && early
                .split(|&b| b == b'\n')
                .next()
                .unwrap()
                .ends_with(b"primary_end_a")
    );
    let before = s.sst_export(SstDevices).unwrap();
    let edges = s.sst_export(SstEdges).unwrap();
    let sw = s.doc.sst.as_mut().unwrap().switching.as_mut().unwrap();
    sw.e_on_mj = 0.25;
    sw.e_off_mj = 1.0;
    for action in [SstEdges, SstCsv, SstDevices, SstField] {
        assert!(s.sst_export(action).is_err());
    }
    s.perform(Run, &ctx);
    finished(&mut s);
    assert_eq!(s.sst_export(SstCsv).unwrap(), early);
    assert_eq!(s.sst_export(SstEdges).unwrap(), edges);
    assert_ne!(s.sst_export(SstDevices).unwrap(), before);
    let report = s.sst.output.as_ref().unwrap().switching.as_ref().unwrap();
    assert!(report
        .devices
        .iter()
        .all(|d| d.estimated_switching_j.unwrap() >= 0.));
    assert!(report
        .devices
        .iter()
        .any(|d| d.estimated_switching_j.unwrap() > 0.));
}
