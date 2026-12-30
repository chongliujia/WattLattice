use super::*;
use crate::i18n::{self, Language};
use std::{
    fs,
    time::{Duration, Instant},
};

fn render(ctx: &Context, s: &mut Studio, size: Vec2, events: Vec<Event>) {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
        events,
        ..Default::default()
    };
    let out = ctx.run(input, |ctx| {
        s.layout(ctx);
        s.dialogs(ctx);
    });
    assert!(!out.shapes.is_empty());
}
fn click(ctx: &Context, s: &mut Studio, pos: Pos2) {
    render(ctx, s, vec2(1440., 910.), vec![Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        render(
            ctx,
            s,
            vec2(1440., 910.),
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
}
fn solved(s: &mut Studio) {
    let start = Instant::now();
    while s.worker.is_some() {
        assert!(start.elapsed() < Duration::from_secs(30));
        s.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(s.current().is_some(), "{}", s.error);
}
// Start with a fresh profile, then use the visible language switch just as a user would.
fn in_both_languages(scenario: fn(Context, Studio)) {
    for language in [Language::English, Language::Chinese] {
        let ctx = Context::default();
        let mut studio = Studio::new(&ctx, None, None);
        assert_eq!(i18n::current(), Language::English);
        if language == Language::Chinese {
            click_text(&ctx, &mut studio, "中文");
        }
        assert_eq!(i18n::current(), language);
        assert!(!studio.dirty());
        scenario(ctx, studio);
    }
    i18n::set(Language::English);
}

#[test]
fn native_workflow() {
    in_both_languages(magnetic_workflow);
}

fn magnetic_workflow(ctx: Context, mut s: Studio) {
    s.perform(crate::files::Action::Magnetics, &ctx);
    solved(&mut s);
    assert_eq!(s.doc.font, 13);
    let button_height = ctx.style().spacing.interact_size.y;
    for (action, size) in [(Small, 12), (Normal, 14), (Compact, 13)] {
        s.perform(action, &ctx);
        typography(&ctx, s.doc.font);
        assert_eq!(s.doc.font, size);
        assert_eq!(s.dirty(), size != 13);
        assert_eq!(
            ctx.style().text_styles[&TextStyle::Body].size,
            f32::from(size)
        );
        assert_eq!(
            ctx.style().text_styles[&TextStyle::Button].size,
            f32::from(size)
        );
        assert_eq!(ctx.style().spacing.interact_size.y, button_height);
        assert_eq!(ctx.zoom_factor(), 1.);
    }
    let size = vec2(1440., 910.);
    for _ in 0..2 {
        render(&ctx, &mut s, size, vec![]);
    }
    click(&ctx, &mut s, pos2(405., 177.));
    assert_eq!(s.doc.view, View::Section);
    click(&ctx, &mut s, pos2(280., 177.));
    assert_eq!(s.doc.view, View::Model);
    click(&ctx, &mut s, pos2(1300., 405.));
    assert_ne!(s.doc.design.gap, 1.5);
    assert!(s.current().is_none() && s.dirty());
    let edited = s.doc.clone();
    let language = i18n::current();
    click_text(
        &ctx,
        &mut s,
        if language == Language::English {
            "中文"
        } else {
            "EN"
        },
    );
    assert_ne!(i18n::current(), language);
    assert_eq!(s.doc, edited);
    assert!(s.dirty());
    // Top bar, with the language switch to the right of the command icons.
    click(&ctx, &mut s, pos2(1274., 18.)); // Undo
    assert_eq!(s.doc.design.gap, 1.5);
    click(&ctx, &mut s, pos2(1305., 18.)); // Redo
    assert_eq!(s.doc.design.gap, edited.design.gap);
    assert!(s.current().is_none());
    click(&ctx, &mut s, pos2(476., 101.));
    solved(&mut s);
    assert_eq!(s.console, solver::MONITOR);
    assert_eq!(s.report.id, 2);
    assert!(s.logs.iter().any(|m| m.contains("Newton  03")));
    for size in [vec2(960., 630.), vec2(1280., 760.)] {
        render(&ctx, &mut s, size, vec![]);
    }
    s.perform(Wave, &ctx);
    render(&ctx, &mut s, size, vec![]);
    click(&ctx, &mut s, pos2(1260., 56.));
    assert_eq!(s.console, solver::MONITOR);
    s.perform(Winding, &ctx);
    assert!(s.doc.winding_mode);
    for size in [vec2(960., 630.), vec2(1280., 760.), vec2(1440., 910.)] {
        render(&ctx, &mut s, size, vec![]);
    }
    let d = s.doc.design;
    let dir = std::env::temp_dir().join(format!("wl-ui-test-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("测试.wlproj");
    s.file_action(SaveAs, file.clone(), &ctx);
    assert!(!s.dirty() && file.is_file());
    s.install(Project::default(), &ctx);
    s.file_action(Open, file.clone(), &ctx);
    solved(&mut s);
    assert_eq!(s.doc.design, d);
    assert!(s.doc.winding_mode);
    for (action, count) in [
        (
            CoreCsv,
            s.magnetic_field().unwrap().as_ref().unwrap().cells.len() + 1,
        ),
        (Flux, s.current().unwrap().fem.field.len() + 1),
        (Trace, 258),
        (Bh, 302),
    ] {
        let name = dir.join(action.filename());
        s.file_action(action, name.clone(), &ctx);
        assert_eq!(fs::read_to_string(&name).unwrap().lines().count(), count);
        fs::remove_file(name).unwrap();
    }
    s.cmd = "gap 5".into();
    s.command(&ctx);
    solved(&mut s);
    assert!(s.current().unwrap().fem.trace.is_empty());
    s.dispatch(New, &ctx);
    assert_eq!(s.pending, Some(New));
    s.pending = None;
    for (v, _, _) in design::VIEWS {
        s.select(v);
        render(&ctx, &mut s, vec2(960., 630.), vec![]);
        render(&ctx, &mut s, vec2(1280., 760.), vec![]);
    }
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn replay_navigation_across_sizes() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    s.perform(crate::files::Action::Magnetics, &ctx);
    solved(&mut s);
    let size = vec2(1440., 910.);
    for _ in 0..2 {
        render(&ctx, &mut s, size, vec![]);
    }
    s.solve(&ctx);
    solved(&mut s);
    render(&ctx, &mut s, size, vec![]);
    click(&ctx, &mut s, pos2(1085., 665.));
    assert!(s.tasks.open);
    for index in 0..7 {
        s.tasks.inspect_frame(&s.report, 1, index);
        for size in [
            vec2(840., 551.),
            vec2(960., 630.),
            vec2(1100., 760.),
            vec2(1440., 910.),
        ] {
            render(&ctx, &mut s, size, vec![]);
        }
    }
    click(&ctx, &mut s, pos2(51., 65.));
    assert!(!s.tasks.open);
    s.doc.design.grade = design::Grade::N97;
    s.solve(&ctx);
    solved(&mut s);
    s.perform(Playback, &ctx);
    render(&ctx, &mut s, size, vec![]);
    s.doc.design.gap = 100.;
    s.solve(&ctx);
    render(&ctx, &mut s, size, vec![]);
    assert!(s.tasks.open);
}

fn wait_for_ac(s: &mut Studio) {
    let start = Instant::now();
    while s.ac.running() {
        assert!(start.elapsed() < Duration::from_secs(30));
        s.poll_ac();
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn electrothermal_project_replays_and_invalidates_all_three_exports_together() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    let (project, _) =
        Project::parse(include_bytes!("../../fixtures/ac/dab-thermal.wlproj")).unwrap();
    assert!(project.ac_mode && project.ac.coupled && project.thermal.is_some());
    s.doc = project;
    assert_eq!(
        s.ac_export(AcInput).unwrap(),
        include_bytes!("../../fixtures/ac/thermal.json")
    );
    s.doc.ac.resolution = 2;
    s.doc.ac.max_order = 1;
    s.perform(AcLoss, &ctx);
    wait_for_ac(&mut s);
    let result: serde_json::Value =
        serde_json::from_slice(&s.ac_export(AcResults).unwrap()).unwrap();
    let steps = result["steps"].as_array().unwrap();
    assert!(steps.len() > 1);
    assert_eq!(steps[0]["winding_c"], result["settings"]["ambient_c"]);
    assert_eq!(steps.last().unwrap()["dc_w"], result["ac"]["dc_w"]);
    let history = s.ac_export(ThermalCsv).unwrap();
    let csv = std::str::from_utf8(&history).unwrap();
    assert_eq!(csv.lines().count(), steps.len() + 1);
    assert!(csv.lines().all(|l| l.split(',').count() == 12));
    assert!(String::from_utf8(s.ac_export(AcCsv).unwrap())
        .unwrap()
        .contains("wl.ac-loss.v3,simulation,1,"));
    let prev = s.edit();
    s.doc.thermal.as_mut().unwrap().winding_core_mk_w += 3.;
    s.record_edit(prev, false);
    assert!(s.ac_export(AcInput).is_ok());
    for action in [AcResults, AcCsv, ThermalCsv] {
        assert!(s.ac_export(action).is_err());
    }
    s.perform(Undo, &ctx);
    assert_eq!(s.ac_export(ThermalCsv).unwrap(), history);
    s.doc.design.grade = crate::design::Grade::N97;
    s.perform(Run, &ctx);
    wait_for_ac(&mut s);
    assert!(s.ac_export(ThermalCsv).is_err());
    s.doc.design.grade = crate::design::Grade::N87;
    assert!(s.ac_export(AcResults).is_err());
}

#[test]
fn thermal_settings_require_feedback_and_positive_resistances_on_load() {
    let bytes = include_bytes!("../../fixtures/ac/dab-thermal.wlproj");
    let (mut project, _) = Project::parse(bytes).unwrap();
    project.ac.coupled = false;
    assert!(Project::parse(&serde_json::to_vec(&project).unwrap()).is_err());
    project.ac.coupled = true;
    project.thermal.as_mut().unwrap().winding_ambient_mk_w = 0.;
    assert!(Project::parse(&serde_json::to_vec(&project).unwrap()).is_err());
    let (old, _) = Project::parse(include_bytes!("../../fixtures/ac/dab-foil.wlproj")).unwrap();
    assert!(old.thermal.is_none());
}

#[test]
fn window_temperatures_preserve_turn_identity_and_invalidate_on_boundary_edits() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    let (mut doc, _) = Project::parse(include_bytes!("../../fixtures/ac/dab-heat.wlproj")).unwrap();
    s.doc = doc.clone();
    assert_eq!(
        s.ac_export(AcInput).unwrap(),
        include_bytes!("../../fixtures/ac/dab-heat.json")
    );
    doc.heat.as_mut().unwrap().settings.h_w_m2k = 0.;
    assert!(Project::parse(&serde_json::to_vec(&doc).unwrap()).is_err());

    // An uncoupled sinusoid still produces a thermal map and a per-turn
    // table, without requiring a core-loss fit or a DAB operating point.
    s.doc.design.grade = crate::design::Grade::N97;
    s.doc.ac.dab = false;
    s.doc.ac.coupled = false;
    s.doc.thermal = None;
    s.doc.ac.resolution = 2;
    s.perform(AcLoss, &ctx);
    wait_for_ac(&mut s);
    let csv = String::from_utf8(s.ac_export(HeatCsv).unwrap()).unwrap();
    assert_eq!(csv.lines().count(), 31);
    assert!(csv.lines().all(|line| line.split(',').count() == 12));
    assert!(csv.contains("simulation,11,secondary,1,"));
    assert!(csv.contains("simulation,21,primary,11,"));
    assert!(s.ac_export(ThermalCsv).is_err());
    let old = s.edit();
    s.doc.heat.as_mut().unwrap().settings.insulation_w_mk *= 2.;
    s.record_edit(old, false);
    assert!(s.ac_export(HeatCsv).is_err());
    assert!(s.ac_export(AcResults).is_err());
    s.perform(Undo, &ctx);
    assert_eq!(s.ac_export(HeatCsv).unwrap(), csv.as_bytes());
}

#[test]
fn turn_feedback_roundtrip_and_exports_are_bound_to_the_current_project() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    let (project, _) =
        Project::parse(include_bytes!("../../fixtures/ac/turn-feedback.wlproj")).unwrap();
    s.doc = project;
    assert!(s.doc.heat.unwrap().feedback && s.doc.thermal.is_none());
    assert_eq!(
        s.ac_export(AcInput).unwrap(),
        include_bytes!("../../fixtures/ac/turn-feedback.json")
    );
    let mut conflict = s.doc.clone();
    conflict.thermal = Some(Default::default());
    assert!(Project::parse(&serde_json::to_vec(&conflict).unwrap()).is_err());
    conflict.thermal = None;
    conflict.ac.coupled = false;
    assert!(Project::parse(&serde_json::to_vec(&conflict).unwrap()).is_err());
    // A sine study has no phase or bridge current limit. Leave the two DAB
    // columns blank rather than supplying fictitious zero-valued readings.
    s.doc.ac.coupled = false;
    s.doc.ac.dab = false;
    s.doc.ac.resolution = 2;
    s.perform(AcLoss, &ctx);
    wait_for_ac(&mut s);
    let output = s.ac.current(&s.doc).unwrap();
    let fb = output.feedback.as_ref().unwrap();
    let iterations = fb.steps.len();
    assert!(iterations > 1 && output.conductivity_s_m.is_none());
    let history = String::from_utf8(s.ac_export(FeedbackCsv).unwrap()).unwrap();
    assert_eq!(history.lines().count(), 1 + 30 * iterations);
    for line in history.lines().skip(1) {
        let fields: Vec<_> = line.split(',').collect();
        assert_eq!(fields.len(), 16);
        assert_eq!(&fields[12..14], &["", ""]);
    }
    let rows = String::from_utf8(s.ac_export(HeatCsv).unwrap()).unwrap();
    assert!(rows.lines().all(|line| line.split(',').count() == 15));
    assert!(rows.contains("wl.turn-temperatures.v2,simulation,19,secondary,9,"));
    assert!(String::from_utf8(s.ac_export(AcCsv).unwrap())
        .unwrap()
        .contains("wl.ac-loss.v5,simulation,1,"));
    assert!(s.ac_export(ThermalCsv).is_err());
    let old = s.edit();
    s.doc.heat.as_mut().unwrap().feedback = false;
    s.record_edit(old, false);
    for action in [AcResults, AcCsv, HeatCsv, FeedbackCsv] {
        assert!(s.ac_export(action).is_err());
    }
    s.perform(Undo, &ctx);
    assert_eq!(s.ac_export(FeedbackCsv).unwrap(), history.as_bytes());
}

#[test]
fn turn_feedback_and_two_node_controls_switch_in_both_languages() {
    in_both_languages(|ctx, mut s| {
        (s.doc, _) =
            Project::parse(include_bytes!("../../fixtures/ac/turn-feedback.wlproj")).unwrap();
        s.doc.ac.resolution = 2;
        s.doc.ac.max_order = 1;
        s.perform(AcLoss, &ctx);
        wait_for_ac(&mut s);
        click_label(&ctx, &mut s, "电热迭代");
        assert!(s.doc.thermal.is_some() && !s.doc.heat.unwrap().feedback);
        click_label(&ctx, &mut s, "逐匝电热反馈");
        assert!(s.doc.thermal.is_none() && s.doc.heat.unwrap().feedback);
        click_label(&ctx, &mut s, "正弦电流");
        assert!(!s.doc.ac.dab && !s.doc.ac.coupled && s.doc.heat.unwrap().feedback);
        click_label(&ctx, &mut s, "DAB 电路谐波");
        assert!(s.doc.ac.dab && s.doc.ac.coupled && s.doc.heat.unwrap().feedback);
        click_label(&ctx, &mut s, "二维温度场");
        assert!(s.doc.heat.is_none());
        assert_eq!(s.doc.ac.temperature_c, 20.);
        click_label(&ctx, &mut s, "二维温度场");
        assert!(s.doc.heat.unwrap().feedback);
    });
}

#[test]
fn gap_comparison_defaults_to_loaded_and_preserves_results_after_invalid_f5() {
    in_both_languages(|ctx, mut s| {
        s.doc.ac.resolution = 2;
        s.doc.ac.max_order = 3;
        s.saved = s.doc.clone();
        s.perform(AcLoss, &ctx);
        wait_for_ac(&mut s);
        let baseline = s.ac_export(AcCsv).unwrap();
        let spacing = s.doc.design.gap;
        click_label(&ctx, &mut s, "对比磁芯气隙");
        assert!(s.doc.fringing.unwrap().loaded && s.doc.ac.coupled);
        assert_eq!(s.doc.design.geometry.gap_mm, 0.);

        // Exercise the actual shortcut handler at a width where settings are collapsible.
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 630.))),
            events: vec![Event::Key {
                key: Key::F5,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            eframe::App::update(&mut s, ctx, &mut eframe::Frame::_new_kittest());
        });
        assert!(!s.ac.running());
        assert!(out.shapes.iter().any(|item| {
            matches!(&item.shape, Shape::Text(t) if t.galley.text().trim() == i18n::tr("对比磁芯气隙"))
        }));
        for label in ["导出算例", "场数据", "带载逐匝 CSV"] {
            click_label(&ctx, &mut s, label);
            assert!(s.browser.is_none(), "{label}");
        }
        for action in [
            AcInput,
            AcResults,
            AcCsv,
            FringingCsv,
            LoadedTurnsCsv,
            LoadedHarmonicsCsv,
        ] {
            assert!(s.ac_export(action).is_err(), "{action:?}");
        }
        s.perform(Undo, &ctx);
        assert!(!s.dirty() && !s.ac.running());
        assert_eq!(s.ac_export(AcCsv).unwrap(), baseline);

        click_label(&ctx, &mut s, "对比磁芯气隙");
        click_label(&ctx, &mut s, "将磁芯气隙设为 1 mm");
        assert_eq!(s.doc.design.geometry.gap_mm, 1.);
        assert_eq!(s.doc.design.gap, spacing);
        assert!(s.ac_export(AcInput).is_ok());
        assert!(s.ac_export(AcResults).is_err());
        click_label(&ctx, &mut s, "重新求解");
        wait_for_ac(&mut s);
        let turns = s.ac_export(LoadedTurnsCsv).unwrap();
        let spectrum = s.ac_export(LoadedHarmonicsCsv).unwrap();
        assert!(s.ac_export(AcCsv).is_err() && s.ac_export(FringingCsv).is_err());
        click_label(&ctx, &mut s, "带载逐匝 CSV");
        assert_eq!(s.browser.take().unwrap().action, LoadedTurnsCsv);
        // The gap study holds copper temperature fixed. Neither heat option
        // may silently remove the comparison or invalidate the current CSV.
        click_label(&ctx, &mut s, "电热迭代");
        click_label(&ctx, &mut s, "二维温度场");
        assert!(s.doc.heat.is_none() && s.doc.thermal.is_none());
        assert_eq!(s.ac_export(LoadedTurnsCsv).unwrap(), turns);
        click_label(&ctx, &mut s, "空载");
        assert!(!s.doc.fringing.unwrap().loaded);
        for action in [AcResults, LoadedTurnsCsv, LoadedHarmonicsCsv, FringingCsv] {
            assert!(s.ac_export(action).is_err(), "{action:?}");
        }
        click_label(&ctx, &mut s, "撤销修改");
        assert!(s.doc.fringing.unwrap().loaded && !s.ac.running());
        assert_eq!(s.ac_export(LoadedTurnsCsv).unwrap(), turns);
        assert_eq!(s.ac_export(LoadedHarmonicsCsv).unwrap(), spectrum);
    });
}

#[test]
fn gap_example_can_be_cancelled_without_replacing_an_unsaved_project() {
    in_both_languages(|ctx, mut s| {
        let old = s.edit();
        s.doc.design.gap = 2.6;
        s.record_edit(old, false);
        let before = s.doc.clone();
        click_label(&ctx, &mut s, "带载气隙示例");
        assert_eq!(s.pending, Some(GapExample));
        click_label(&ctx, &mut s, "取消");
        assert!(s.pending.is_none() && s.dirty() && !s.ac.running());
        assert_eq!(s.doc, before);
        s.perform(Undo, &ctx);
        assert!(!s.dirty());
        click_label(&ctx, &mut s, "带载气隙示例");
        assert_eq!(s.workspace(), AcLoss);
        assert!(s.path.is_none() && !s.dirty());
        assert_eq!(
            s.ac_export(AcInput).unwrap(),
            include_bytes!("../../fixtures/ac/loaded-gap.json")
        );
        wait_for_ac(&mut s);
        assert!(s.ac_export(LoadedTurnsCsv).is_ok());
        assert!(s.ac_export(LoadedHarmonicsCsv).is_ok());
    });
}

#[test]
fn gap_comparison_is_a_saved_edit_and_cannot_export_stale_fields() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    (s.doc, _) = Project::parse(include_bytes!("../../fixtures/ac/fringing.wlproj")).unwrap();
    assert_eq!(
        s.ac_export(AcInput).unwrap(),
        include_bytes!("../../fixtures/ac/fringing.json")
    );
    s.doc.ac.resolution = 2;
    s.saved = s.doc.clone();
    s.perform(AcLoss, &ctx);
    wait_for_ac(&mut s);
    let csv = String::from_utf8(s.ac_export(FringingCsv).unwrap()).unwrap();
    assert_eq!(csv.lines().count(), 19);
    assert!(csv
        .lines()
        .last()
        .unwrap()
        .starts_with("wl.fringing-turns.v1,simulation,18,true,"));
    assert!(s.ac_export(LocalLossCsv).is_err());
    s.doc.fringing.as_mut().unwrap().padding_mm *= 2.;
    assert!(s.dirty());
    for action in [FringingCsv, AcResults, AcCsv] {
        assert!(s.ac_export(action).is_err());
    }
    s.doc.fringing = s.saved.fringing;
    click_label(&ctx, &mut s, "对比磁芯气隙");
    assert!(s.dirty() && s.doc.fringing.is_none());
    assert!(s.ac_export(FringingCsv).is_err());
    s.perform(Undo, &ctx);
    assert!(!s.dirty());
    assert_eq!(s.ac_export(FringingCsv).unwrap(), csv.as_bytes());
    let copy = Project::parse(&serde_json::to_vec(&s.doc).unwrap())
        .unwrap()
        .0;
    assert_eq!(s.doc.fringing, copy.fringing);
    s.doc.design.geometry.gap_mm = 0.;
    assert!(s.ac_export(AcInput).is_err());
    s.doc.design.geometry.gap_mm = 1.;
    s.doc.design.geometry.toroid = true;
    assert!(s.ac_export(AcInput).is_err());
}

#[test]
fn local_flux_mode_and_project_geometry_invalidate_the_same_exports() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    (s.doc, _) = Project::parse(include_bytes!("../../fixtures/ac/local-loss.wlproj")).unwrap();
    let expected = include_bytes!("../../fixtures/ac/local-loss.json");
    assert_eq!(s.ac_export(AcInput).unwrap(), expected);
    let copy = Project::parse(&serde_json::to_vec(&s.doc).unwrap())
        .unwrap()
        .0;
    assert_eq!(s.doc.heat.unwrap(), copy.heat.unwrap());
    s.doc.heat.as_mut().unwrap().transient = None;
    s.doc.ac.max_order = 1;
    s.perform(AcLoss, &ctx);
    wait_for_ac(&mut s);
    let table = String::from_utf8(s.ac_export(LocalLossCsv).unwrap()).unwrap();
    assert_eq!(table.lines().count(), 4601);
    assert!(table
        .lines()
        .nth(1)
        .unwrap()
        .starts_with("wl.local-core-loss.v1,simulation,0,"));
    let mesh = s.doc.design.geometry.mesh_mm;
    s.doc.design.geometry.mesh_mm = mesh * 0.5;
    for a in [LocalLossCsv, HeatCsv, MaterialsCsv, AcResults] {
        assert!(s.ac_export(a).is_err());
    }
    s.doc.design.geometry.mesh_mm = mesh;
    assert_eq!(s.ac_export(LocalLossCsv).unwrap(), table.as_bytes());
    click_label(&ctx, &mut s, "按局部磁密发热");
    let uniform: serde_json::Value =
        serde_json::from_slice(&s.ac_export(AcInput).unwrap()).unwrap();
    assert!(uniform["heat"]["assembly"].get("local_loss").is_none());
    assert!(uniform["core"].get("geometry").is_none());
    assert!(s.ac_export(LocalLossCsv).is_err());
    s.perform(AcLoss, &ctx);
    wait_for_ac(&mut s);
    assert!(s.ac_export(MaterialsCsv).is_ok());
    assert!(s.ac_export(LocalLossCsv).is_err());
    let msg = i18n::en("局部磁密为 17.200 至 64.500 mT，超出铁损模型的 15 至 60 mT 范围");
    assert!(msg.starts_with("Local flux spans 17.200 to 64.500 mT"));
}

#[test]
fn frame_controls_roundtrip_and_never_leave_orphaned_core_settings() {
    in_both_languages(|ctx, mut s| {
        (s.doc, _) = Project::parse(include_bytes!("../../fixtures/ac/assembly.wlproj")).unwrap();
        assert_eq!(
            s.ac_export(AcInput).unwrap(),
            include_bytes!("../../fixtures/ac/assembly.json")
        );
        let mut invalid = s.doc.clone();
        invalid.ac.dab = false;
        invalid.ac.coupled = false;
        assert!(Project::parse(&serde_json::to_vec(&invalid).unwrap()).is_err());
        let heat = s.doc.heat.as_mut().unwrap();
        heat.transient = None;
        heat.assembly.as_mut().unwrap().turn_w_mk = 1.79;
        let original = *heat;
        s.doc.ac.max_order = 1;
        s.perform(AcLoss, &ctx);
        wait_for_ac(&mut s);
        click_label(&ctx, &mut s, "材料分区");
        let table = String::from_utf8(s.ac_export(MaterialsCsv).unwrap()).unwrap();
        assert_eq!(table.lines().count(), 6);
        assert!(table.contains("simulation,2,turn,1.79,,"));
        let bytes = serde_json::to_vec(&s.doc).unwrap();
        assert_eq!(Project::parse(&bytes).unwrap().0.heat.unwrap(), original);
        click_label(&ctx, &mut s, "磁芯与绝缘");
        assert!(s.ac_export(MaterialsCsv).is_err());
        assert!(s.doc.heat.unwrap().assembly.is_none());
        click_label(&ctx, &mut s, "磁芯与绝缘");
        assert_eq!(s.doc.heat.unwrap(), original);
        assert_eq!(s.ac_export(MaterialsCsv).unwrap(), table.as_bytes());
        click_label(&ctx, &mut s, "正弦电流");
        assert!(s.doc.heat.unwrap().assembly.is_none());
        let input: serde_json::Value =
            serde_json::from_slice(&s.ac_export(AcInput).unwrap()).unwrap();
        assert!(input.get("core").is_none());
        click_label(&ctx, &mut s, "DAB 电路谐波");
        click_label(&ctx, &mut s, "磁芯与绝缘");
        assert_eq!(s.doc.heat.unwrap(), original);
        click_label(&ctx, &mut s, "电热迭代");
        assert!(s.doc.thermal.is_some() && s.doc.heat.unwrap().assembly.is_none());
        assert!(s.ac_export(AcInput).is_ok());
    });
}

#[test]
fn transient_profile_is_saved_and_only_converged_data_can_be_exported() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    (s.doc, _) = Project::parse(include_bytes!("../../fixtures/ac/transient.wlproj")).unwrap();
    assert_eq!(
        s.ac_export(AcInput).unwrap(),
        include_bytes!("../../fixtures/ac/transient.json")
    );
    let mut invalid = s.doc.clone();
    invalid.heat.as_mut().unwrap().feedback = false;
    assert!(Project::parse(&serde_json::to_vec(&invalid).unwrap()).is_err());
    let t = s.doc.heat.as_mut().unwrap().transient.as_mut().unwrap();
    t.steps = 2;
    t.initial_steps = 1;
    s.doc.ac.dab = false;
    s.doc.ac.coupled = false;
    s.doc.ac.sine_rms_a = 20.;
    s.perform(AcLoss, &ctx);
    assert!(s.ac_export(TransientCsv).is_err());
    wait_for_ac(&mut s);
    let time = String::from_utf8(s.ac_export(TransientCsv).unwrap()).unwrap();
    let turns = String::from_utf8(s.ac_export(TimeTurnsCsv).unwrap()).unwrap();
    assert_eq!(time.lines().count(), 3);
    assert_eq!(turns.lines().count(), 61);
    assert!(time
        .lines()
        .skip(1)
        .all(|line| line.contains(",,,") && line.split(',').count() == 20));
    let losses = String::from_utf8(s.ac_export(AcCsv).unwrap()).unwrap();
    let row = losses.lines().nth(1).unwrap();
    assert!(row.starts_with("wl.ac-loss.v7,simulation,") && row.ends_with(",20"));
    assert!(s.ac_export(HeatCsv).is_err() && s.ac_export(FeedbackCsv).is_err());
    let edit = s.edit();
    s.doc
        .heat
        .as_mut()
        .unwrap()
        .transient
        .as_mut()
        .unwrap()
        .copper_j_m3k *= 1.1;
    s.record_edit(edit, false);
    for action in [TransientCsv, TimeTurnsCsv, AcCsv, AcResults] {
        assert!(s.ac_export(action).is_err());
    }
    s.perform(Undo, &ctx);
    assert_eq!(s.ac_export(TransientCsv).unwrap(), time.as_bytes());
    assert_eq!(s.ac_export(TimeTurnsCsv).unwrap(), turns.as_bytes());
}

#[test]
fn thermal_modes_preserve_the_schedule_without_combining_network_and_transient() {
    in_both_languages(|ctx, mut s| {
        (s.doc, _) =
            Project::parse(include_bytes!("../../fixtures/ac/turn-feedback.wlproj")).unwrap();
        s.doc.ac.dab = false;
        s.doc.ac.coupled = false;
        s.doc.ac.sine_rms_a = 5.;
        s.doc.ac.resolution = 2;
        s.perform(AcLoss, &ctx);
        wait_for_ac(&mut s);
        click_label(&ctx, &mut s, "瞬态热仿真");
        let time = s.doc.heat.unwrap().transient.unwrap();
        click_label(&ctx, &mut s, "DAB 电路谐波");
        assert!(s.doc.ac.coupled && s.doc.heat.unwrap().feedback);
        click_label(&ctx, &mut s, "电热迭代");
        assert!(s.doc.thermal.is_some() && s.doc.heat.unwrap().transient.is_none());
        click_label(&ctx, &mut s, "逐匝电热反馈");
        click_label(&ctx, &mut s, "瞬态热仿真");
        assert!(s.doc.thermal.is_none());
        assert_eq!(s.doc.heat.unwrap().transient, Some(time));
        click_label(&ctx, &mut s, "二维温度场");
        assert!(s.doc.heat.is_none());
        click_label(&ctx, &mut s, "二维温度场");
        assert_eq!(s.doc.heat.unwrap().transient, Some(time));
        assert!(s.ac_export(AcInput).is_ok());
    });
}

#[test]
fn ac_panel_rejects_litz_and_stale_results() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    s.perform(crate::files::Action::Magnetics, &ctx);
    solved(&mut s);
    s.doc.design.winding.primary = wl_studio::winding::Conductor::Litz;
    s.perform(AcLoss, &ctx);
    assert!(s.doc.ac_mode && !s.ac.running());
    assert!(s.ac_export(AcInput).is_err());
    s.doc.design.winding.primary = wl_studio::winding::Conductor::Foil;
    s.doc.design.np = 2;
    s.doc.design.ns = 1;
    s.doc.design.tp = 0.6;
    s.doc.design.ts = 0.6;
    s.doc.design.khz = 1.;
    s.doc.ac.dab = false;
    s.doc.ac.resolution = 2;
    s.perform(Run, &ctx);
    let start = Instant::now();
    while s.ac.running() {
        assert!(start.elapsed() < Duration::from_secs(20));
        s.poll_ac();
        std::thread::yield_now();
    }
    assert!(s.ac_export(AcResults).is_ok());
    assert_eq!(
        String::from_utf8(s.ac_export(AcCsv).unwrap())
            .unwrap()
            .lines()
            .count(),
        2
    );
    for size in [
        vec2(840., 551.),
        vec2(960., 630.),
        vec2(1070., 670.),
        vec2(1440., 910.),
    ] {
        render(&ctx, &mut s, size, vec![]);
    }
    s.doc.ac.fill = 0.77;
    assert!(s.ac_export(AcResults).is_err());
    assert!(s.ac_export(AcCsv).is_err());
    let (d, _) = Project::parse(&serde_json::to_vec(&s.doc).unwrap()).unwrap();
    assert_eq!(d, s.doc);
    s.doc.ac.fill = 0.9;
    render(&ctx, &mut s, vec2(1440., 910.), vec![]);
    click(&ctx, &mut s, pos2(1244., 109.));
    assert!(s.ac.history);
    click(&ctx, &mut s, pos2(1170., 109.));
    assert!(!s.ac.history);
    click(&ctx, &mut s, pos2(1370., 64.));
    assert!(s.ac.running());
    s.ac.cancel();
    let start = Instant::now();
    while s.ac.running() {
        assert!(start.elapsed() < Duration::from_secs(20));
        s.poll_ac();
        std::thread::yield_now();
    }
    assert!(s.ac_export(AcCsv).is_err());
    s.perform(Winding, &ctx);
    assert!(s.doc.winding_mode && !s.doc.ac_mode);
}

fn circuit_solved(s: &mut Studio) -> wl_studio::circuit::Output {
    let start = Instant::now();
    while s.circuit.running() {
        assert!(start.elapsed() < Duration::from_secs(30));
        s.poll_circuit();
        std::thread::sleep(Duration::from_millis(2));
    }
    serde_json::from_slice(&s.circuit_export(CircuitOutput).unwrap()).unwrap()
}

fn drag(ctx: &Context, s: &mut Studio, from: Pos2, to: Pos2) {
    let size = vec2(1440., 910.);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    render(ctx, s, size, vec![Event::PointerMoved(from)]);
    render(ctx, s, size, vec![button(from, true)]);
    render(ctx, s, size, vec![Event::PointerMoved(from.lerp(to, 0.33))]);
    render(ctx, s, size, vec![Event::PointerMoved(to)]);
    render(ctx, s, size, vec![button(to, false)]);
}

#[test]
fn circuit_editor_rewires_and_recomputes_the_engineering_project() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    s.perform(crate::files::Action::Magnetics, &ctx);
    solved(&mut s);
    let size = vec2(1440., 910.);
    for _ in 0..2 {
        render(&ctx, &mut s, size, vec![]);
    }
    click(&ctx, &mut s, pos2(325., 18.));
    assert!(s.doc.circuit_mode);
    let base = circuit_solved(&mut s);
    assert_eq!(base.mode, "DAB");
    assert_eq!(
        base.leakage_uh.unwrap(),
        s.current().unwrap().fem.leakage_uh
    );
    for _ in 0..2 {
        render(&ctx, &mut s, size, vec![]);
    }
    let rect = Rect::from_min_max(pos2(208.8, 123.), pos2(1166.4, 551.49));
    let part = s.doc.circuit.parts[2].clone();
    let loc = s.circuit.canvas.project(rect, pos2(part.x, part.y));
    click(&ctx, &mut s, loc);
    assert_eq!(s.circuit.canvas.selected, Some(part.id));
    drag(&ctx, &mut s, loc, loc + vec2(0., 100.));
    assert_ne!(s.doc.circuit.parts[2].y, part.y);
    assert!(s.dirty() && s.circuit_export(CircuitCsv).is_ok());
    s.perform(Undo, &ctx);
    assert!(!s.dirty());
    let start = s.circuit.canvas.pin_pos(rect, &part, 0);
    let end = s.circuit.canvas.pin_pos(rect, &s.doc.circuit.parts[1], 2);
    click(&ctx, &mut s, start.lerp(end, 0.5));
    click(&ctx, &mut s, pos2(1016., 105.));
    assert_eq!(s.doc.circuit.wires.len(), 9);
    assert!(s.circuit_export(CircuitCsv).is_err());
    let (draft, _) = Project::parse(&serde_json::to_vec(&s.doc).unwrap()).unwrap();
    assert!(draft.circuit.check().is_err());
    click(&ctx, &mut s, start);
    click(&ctx, &mut s, end);
    s.doc.circuit.check().unwrap();
    s.perform(Undo, &ctx);
    assert_eq!(s.doc.circuit.wires.len(), 9);
    s.perform(Redo, &ctx);
    assert_eq!(s.doc.circuit.wires.len(), 10);
    s.doc.circuit.parts[2].value = 0.5;
    s.doc.design.gap = 1.6;
    assert!(s.circuit_export(CircuitOutput).is_err());
    click(&ctx, &mut s, pos2(1366., 65.));
    let edited = circuit_solved(&mut s);
    assert!(edited.leakage_uh.unwrap() > base.leakage_uh.unwrap());
    assert!((edited.series_uh - edited.leakage_uh.unwrap() - 0.5).abs() < 1e-10);
    assert!(edited.phase_deg.unwrap() > base.phase_deg.unwrap());
    let input = s.circuit_export(CircuitInput).unwrap();
    let from_engine: wl_studio::circuit::Output =
        serde_json::from_slice(&wl_studio::evaluate(&input)).unwrap();
    assert!((from_engine.rms_a - edited.rms_a).abs() < 1e-8);
    assert_eq!(from_engine.trace.len(), edited.trace.len());
    s.perform(Winding, &ctx);
    assert!(s.doc.winding_mode && !s.doc.circuit_mode);
    s.perform(Circuit, &ctx);
    for size in [vec2(840., 551.), vec2(960., 630.), vec2(1160., 670.), size] {
        render(&ctx, &mut s, size, vec![]);
    }
}

#[test]
fn circuit_drag_from_library_and_close_a_series_loop() {
    use wl_studio::circuit::{Graph, Kind};
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    s.doc.circuit = Graph::empty();
    s.perform(Circuit, &ctx);
    let size = vec2(1440., 910.);
    for _ in 0..2 {
        render(&ctx, &mut s, size, vec![]);
    }
    let rect = Rect::from_min_max(pos2(208.8, 123.), pos2(1166.4, 551.49));
    for (y, k, world) in [
        (175., Kind::Source, pos2(160., 170.)),
        (409., Kind::Inductor, pos2(470., 116.)),
        (479., Kind::Capacitor, pos2(700., 116.)),
    ] {
        let target = s.circuit.canvas.project(rect, world);
        drag(&ctx, &mut s, pos2(86., y), target);
        assert_eq!(s.doc.circuit.parts.last().map(|p| p.kind), Some(k));
    }
    for (a, i, b, j) in [(0, 0, 1, 0), (1, 1, 2, 0), (2, 1, 0, 1)] {
        let from = s.circuit.canvas.pin_pos(rect, &s.doc.circuit.parts[a], i);
        let to = s.circuit.canvas.pin_pos(rect, &s.doc.circuit.parts[b], j);
        drag(&ctx, &mut s, from, to);
    }
    s.doc.circuit.check().unwrap();
    s.perform(Run, &ctx);
    let o = circuit_solved(&mut s);
    assert_eq!(o.mode, "RLC");
    assert!((o.peak_a - 48. / 10f64.sqrt()).abs() < 1e-8);
    assert!(s.circuit_export(CircuitCsv).is_ok());
    let mut saved = serde_json::to_value(&s.doc).unwrap();
    let (copy, _) = Project::parse(&serde_json::to_vec(&saved).unwrap()).unwrap();
    assert_eq!(copy, s.doc);
    for key in ["circuit", "circuit_mode"] {
        saved.as_object_mut().unwrap().remove(key);
    }
    let (old, _) = Project::parse(&serde_json::to_vec(&saved).unwrap()).unwrap();
    assert!(!old.circuit_mode && old.circuit == Graph::default());
}

#[test]
fn startup_and_returns_land_at_the_project_without_starting_magnetics() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    let size = vec2(1440., 910.);
    for dims in [vec2(840., 551.), vec2(960., 630.), size, size] {
        render(&ctx, &mut s, dims, vec![]);
        assert_eq!(s.workspace(), Overview);
        assert!(s.worker.is_none() && !s.ac.running() && !s.circuit.running());
    }
    s.perform(Run, &ctx);
    assert_eq!(s.report.id, 0);
    click(&ctx, &mut s, pos2(388., 325.));
    assert_eq!(s.workspace(), Circuit);
    let selected = s.circuit.canvas.selected;
    assert!(selected.is_some());
    assert_eq!(circuit_solved(&mut s).mode, "DAB");
    click(&ctx, &mut s, pos2(50., 61.));
    assert_eq!(s.workspace(), Overview);
    assert_eq!(s.report.id, 0);
    click_text(&ctx, &mut s, "SST");
    assert_eq!(s.workspace(), Sst);
    assert!(s.worker.is_none());
    click(&ctx, &mut s, pos2(50., 61.));
    assert_eq!(s.workspace(), Overview);
    click_label(&ctx, &mut s, "求解任务");
    assert_eq!(s.workspace(), Tasks);
    assert!(s.worker.is_none());
    click(&ctx, &mut s, pos2(54., 65.));
    assert_eq!(s.workspace(), Overview);
    click(&ctx, &mut s, pos2(554., 18.));
    assert_eq!(s.workspace(), AcLoss);
    click(&ctx, &mut s, pos2(55., 63.));
    assert_eq!(s.workspace(), Overview);
    assert_eq!(s.report.id, 0);
    click(&ctx, &mut s, pos2(323., 19.));
    assert_eq!(s.workspace(), Circuit);
    assert_eq!(s.circuit.canvas.selected, selected);
    click(&ctx, &mut s, pos2(246., 64.));
    assert_eq!(s.workspace(), Magnetics);
    assert!(s.doc.winding_mode);
    assert_eq!(s.home.return_to, Some(Circuit));
    solved(&mut s);
    click(&ctx, &mut s, pos2(563., 56.));
    assert_eq!(s.workspace(), Circuit);
    assert_eq!(s.circuit.canvas.selected, selected);
    assert!(s.circuit_export(CircuitOutput).is_ok());
    click(&ctx, &mut s, pos2(554., 18.));
    assert_eq!(s.workspace(), AcLoss);
    let (reloaded, _) = Project::parse(&serde_json::to_vec(&s.doc).unwrap()).unwrap();
    assert!(reloaded.ac_mode && !reloaded.circuit_mode && !reloaded.overview);
    s.perform(Winding, &ctx);
    assert_eq!(s.home.return_to, Some(AcLoss));
    click(&ctx, &mut s, pos2(563., 56.));
    assert_eq!(s.workspace(), AcLoss);
    click(&ctx, &mut s, pos2(24., 19.));
    assert_eq!(s.workspace(), Overview);
    click(&ctx, &mut s, pos2(980., 320.));
    assert_eq!(s.workspace(), Magnetics);
    assert!(s.home.return_to.is_none());
    click(&ctx, &mut s, pos2(563., 56.));
    assert_eq!(s.workspace(), Overview);
    assert!(!s.dirty());
    s.perform(New, &ctx);
    assert_eq!(s.browser.as_ref().unwrap().action, New);
    assert!(s.current().is_some());
    assert_eq!(s.workspace(), Overview);
}
#[test]
fn templates_navigation_and_reopening_keep_the_right_circuit_and_page() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    let size = vec2(1440., 910.);
    render(&ctx, &mut s, size, vec![]);
    click(&ctx, &mut s, pos2(450., 704.));
    assert_eq!(s.workspace(), Circuit);
    let buck = wl_studio::circuit::Graph::buck();
    assert_eq!(s.doc.circuit, buck);
    let out = circuit_solved(&mut s);
    assert!(out.mode == "MNA" && out.channels.is_some());
    assert!(s.circuit_export(CircuitCsv).is_ok());
    s.doc.circuit.pwm.duty_pct += 1.;
    assert!(s.circuit_export(CircuitCsv).is_err());
    s.doc.circuit = buck.clone();
    let switch = s
        .doc
        .circuit
        .parts
        .iter_mut()
        .find(|p| p.kind.is_switch())
        .unwrap();
    switch.phase_deg = 18.;
    assert!(s.circuit_export(CircuitOutput).is_err());
    s.perform(Undo, &ctx);
    assert!(!s.dirty() && s.doc.circuit.is_dab());
    s.perform(Redo, &ctx);
    assert_eq!(s.doc.circuit.pwm, buck.pwm);
    s.doc.circuit = buck.clone();
    let dir = std::env::temp_dir().join(format!("wl-home-test-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("buck.wlproj");
    s.file_action(SaveAs, file.clone(), &ctx);
    assert!(!s.dirty());
    s.perform(Overview, &ctx);
    assert!(!s.dirty());
    let home = dir.join("工程总览.wlproj");
    s.file_action(SaveAs, home.clone(), &ctx);
    s.install(Project::default(), &ctx);
    assert_eq!(s.workspace(), Overview);
    s.dispatch(Recent(1), &ctx);
    assert_eq!(s.workspace(), Circuit);
    assert_eq!(s.doc.circuit, buck);
    assert_eq!(s.home.recent.len(), 2);
    s.use_template(overview::Template::Blank, &ctx);
    assert!(s.doc.circuit.parts.is_empty() && !s.circuit.running());
    s.dispatch(Recent(1), &ctx);
    assert_eq!(s.pending, Some(Recent(1)));
    s.pending = None;
    s.perform(Undo, &ctx);
    s.dispatch(Recent(1), &ctx);
    assert_eq!(s.workspace(), Overview);
    assert_eq!(s.doc.circuit, buck);
    assert!(s.worker.is_none() && !s.circuit.running());
    assert!(s.home.recent[0].ends_with("工程总览.wlproj"));
    s.perform(Tasks, &ctx);
    s.perform(Save, &ctx);
    let reopened = Studio::new(&ctx, None, Some(home.clone()));
    assert_eq!(reopened.workspace(), Overview);
    assert!(reopened.worker.is_none());
    fs::remove_file(file).unwrap();
    fs::remove_file(home).unwrap();
    fs::remove_dir(dir).unwrap();
}

fn click_label(ctx: &Context, s: &mut Studio, label: &str) {
    let translated = i18n::tr(label);
    if i18n::english() {
        assert_ne!(
            translated, label,
            "Missing English control label for {label}"
        );
    }
    click_text(ctx, s, &translated);
}

// Match file and directory names literally, independent of UI language.
fn click_text(ctx: &Context, s: &mut Studio, label: &str) {
    let size = vec2(1440., 910.);
    render(ctx, s, size, vec![]);
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
        ..Default::default()
    };
    let out = ctx.run(input, |ctx| {
        s.layout(ctx);
        s.dialogs(ctx);
    });
    let pos = out
        .shapes
        .iter()
        .rev()
        .find_map(|item| {
            if let Shape::Text(t) = &item.shape {
                if t.galley.text().trim() == label {
                    return Some(t.pos + t.galley.size() * 0.5);
                }
            }
            None
        })
        .unwrap_or_else(|| panic!("Missing {label}"));
    click(ctx, s, pos);
}

#[test]
fn new_project_form_creates_named_files_and_preserves_work_on_cancel_or_conflict() {
    in_both_languages(new_project_workflow);
}

fn new_project_workflow(ctx: Context, mut s: Studio) {
    let dir = std::env::temp_dir().join(format!("wl-create-ui-{}", std::process::id()));
    let sub = dir.join("子目录");
    fs::create_dir_all(&sub).unwrap();
    let original = dir.join("原工程.wlproj");
    s.file_action(SaveAs, original.clone(), &ctx);
    let size = vec2(1440., 910.);
    click_label(&ctx, &mut s, "新建工程");
    assert_eq!(s.browser.as_ref().unwrap().action, New);
    assert_eq!(s.path.as_ref(), Some(&original));
    render(&ctx, &mut s, size, vec![Event::Text("变压器 2.1".into())]);
    click_label(&ctx, &mut s, "浏览…");
    click_text(&ctx, &mut s, "子目录");
    click_label(&ctx, &mut s, "创建工程");
    let file = sub.join("变压器 2.1.wlproj");
    assert_eq!(s.path.as_ref(), Some(&file), "{}", s.error);
    assert_eq!(s.workspace(), Overview);
    assert_eq!(s.home.recent.first(), Some(&file));
    assert!(!s.dirty() && s.doc.circuit.parts.is_empty());
    assert!(s.worker.is_none() && !s.circuit.running());
    assert_eq!(Project::read(&file).unwrap().0, s.doc);
    let before = fs::read(&file).unwrap();

    s.doc.design.gap = 2.6;
    s.dispatch(New, &ctx);
    click_label(&ctx, &mut s, "丢弃并继续");
    render(&ctx, &mut s, size, vec![]);
    render(
        &ctx,
        &mut s,
        size,
        vec![Event::Text("变压器 2.1.wlproj".into())],
    );
    click_label(&ctx, &mut s, "创建工程");
    assert!(s.browser.is_some() && s.dirty());
    assert_eq!(fs::read(&file).unwrap(), before);
    click_label(&ctx, &mut s, "取消");
    assert!(s.browser.is_none() && s.dirty());
    assert_eq!(s.doc.design.gap, 2.6);

    s.dispatch(New, &ctx);
    click_label(&ctx, &mut s, "保存并继续");
    assert_eq!(Project::read(&file).unwrap().0.design.gap, 2.6);
    assert_eq!(s.browser.as_ref().unwrap().action, New);
    render(&ctx, &mut s, size, vec![]);
    render(&ctx, &mut s, size, vec![Event::Text("降压测试".into())]);
    click_label(&ctx, &mut s, "空白原理图");
    click_label(&ctx, &mut s, "Buck 降压");
    click_label(&ctx, &mut s, "创建工程");
    let buck = sub.join("降压测试.wlproj");
    assert_eq!(s.path.as_ref(), Some(&buck));
    assert_eq!(s.doc.circuit, wl_studio::circuit::Graph::buck());
    assert!(!s.dirty());
    s.doc.design.gap = 1.9;
    s.perform(Save, &ctx);
    let reopened = Studio::new(&ctx, None, Some(buck.clone()));
    assert_eq!(reopened.doc, s.doc);
    assert_eq!(reopened.workspace(), Overview);
    for f in [buck, file, original] {
        fs::remove_file(f).unwrap();
    }
    fs::remove_dir(sub).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn save_and_continue_keeps_the_selected_project_and_recovers_from_a_bad_file() {
    in_both_languages(save_and_continue_workflow);
}

fn save_and_continue_workflow(ctx: Context, mut s: Studio) {
    let dir = std::env::temp_dir().join(format!("wl-save-then-open-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let original = dir.join("当前.wlproj");
    let next = dir.join("下一项.wlproj");
    let invalid = dir.join("损坏.wlproj");
    fs::write(&invalid, b"invalid json").unwrap();
    assert!(s.file_action(SaveAs, original.clone(), &ctx));
    assert!(s.file_action(SaveAs, next.clone(), &ctx));
    s.path = Some(original.clone()); // Simulate recents reordered before a save.
    s.doc.design.gap = 2.2;
    s.dispatch(Recent(0), &ctx);
    click_label(&ctx, &mut s, "保存并继续");
    assert_eq!(s.path.as_ref(), Some(&next));
    assert_eq!(Project::read(&original).unwrap().0.design.gap, 2.2);
    assert_eq!(s.doc.design.gap, 1.5);

    s.doc.design.gap = 2.4;
    s.dispatch(Open, &ctx);
    click_label(&ctx, &mut s, "保存并继续");
    assert_eq!(s.browser.as_ref().unwrap().action, Open);
    assert_eq!(Project::read(&next).unwrap().0.design.gap, 2.4);
    click_text(&ctx, &mut s, "损坏.wlproj");
    click_label(&ctx, &mut s, "打开");
    assert_eq!(s.browser.as_ref().unwrap().action, Open);
    assert_eq!(s.path.as_ref(), Some(&next));
    click_text(&ctx, &mut s, "当前.wlproj");
    click_label(&ctx, &mut s, "打开");
    assert_eq!(s.path.as_ref(), Some(&original));
    assert!(s.browser.is_none() && s.error.is_empty() && !s.dirty());

    s.doc.design.gap = 2.8;
    s.dispatch(Close, &ctx);
    click_label(&ctx, &mut s, "保存并关闭");
    assert!(s.permit_close && !s.dirty());
    assert_eq!(Project::read(&original).unwrap().0.design.gap, 2.8);
    for path in [original, next, invalid] {
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

#[test]
fn ac_target_uses_the_dab_series_branch_and_rejects_disconnected_drawings() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    s.doc.circuit.parts[2].value = 4.;
    s.doc.circuit.parts[3].value = 12.;
    let input = |s: &Studio| {
        let json: serde_json::Value =
            serde_json::from_slice(&s.ac_export(AcInput).unwrap()).unwrap();
        let op = &json["window"]["dab"];
        (
            op["external_uh"].as_f64().unwrap(),
            op["resistance_mohm"].as_f64().unwrap(),
        )
    };
    assert_eq!(input(&s), (4., 12.));
    s.perform(Circuit, &ctx);
    let point = circuit_solved(&mut s);
    s.doc.ac.max_order = 1;
    s.doc.ac.resolution = 2;
    s.perform(AcLoss, &ctx);
    wait_for_ac(&mut s);
    let fields: serde_json::Value =
        serde_json::from_slice(&s.ac_export(AcResults).unwrap()).unwrap();
    assert!((fields["total_rms_a"].as_f64().unwrap() - point.rms_a).abs() < 1e-8);
    assert_eq!(fields["excitation_status"], point.status);
    assert!(s
        .ac_export(AcCsv)
        .unwrap()
        .windows(13)
        .any(|s| s == b"wl.ac-loss.v1"));
    s.doc.ac.coupled = true;
    assert!(s.ac_export(AcResults).is_err());
    s.perform(Run, &ctx);
    wait_for_ac(&mut s);
    let csv = String::from_utf8(s.ac_export(AcCsv).unwrap()).unwrap();
    let (header, line) = csv.trim_end().split_once('\n').unwrap();
    assert!(line.starts_with("wl.ac-loss.v2,simulation,1,"));
    assert_eq!(header.split(',').count(), line.split(',').count());
    let fields: serde_json::Value =
        serde_json::from_slice(&s.ac_export(AcResults).unwrap()).unwrap();
    let coupled = &fields["coupled"];
    assert_eq!(coupled["external_uh"], 4.);
    assert_eq!(coupled["resistance_mohm"], 12.);
    assert!((coupled["reference"]["rms_a"].as_f64().unwrap() - point.rms_a).abs() < 1e-8);
    s.doc.circuit.parts[2].x += 10.;
    assert!(s.ac_export(AcCsv).is_ok());
    s.doc.circuit.parts[3].value = 10.;
    assert!(s.ac_export(AcCsv).is_err());
    s.doc.circuit.manual_phase = true;
    assert_eq!(input(&s), (0., 0.));
    s.doc.circuit.manual_phase = false;
    s.doc.circuit.wires.pop();
    assert!(s.ac_export(AcInput).is_err());
    s.doc.ac.dab = false;
    s.doc.ac.coupled = false;
    assert_eq!(input(&s), (0., 0.));
}

#[test]
fn operating_point_edits_invalidate_only_affected_studies_and_undo_together() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    let mut doc = Project::default();
    doc.circuit.manual_phase = true;
    doc.design.limit = 10000.;
    doc.ac.resolution = 2;
    doc.ac.max_order = 1;
    s.install(doc, &ctx);
    s.perform(Circuit, &ctx);
    circuit_solved(&mut s);
    s.perform(Magnetics, &ctx);
    solved(&mut s);
    s.perform(AcLoss, &ctx);
    wait_for_ac(&mut s);
    s.perform(Overview, &ctx);
    let previous = s.doc.clone();
    let copper = s.ac_export(AcCsv).unwrap();
    let original = s.circuit_export(CircuitCsv).unwrap();
    assert!(!s.dirty());

    let size = vec2(1440., 910.);
    let edit = |s: &mut Studio, from: &str, to: &str| {
        click_text(&ctx, s, from);
        render(
            &ctx,
            s,
            size,
            vec![
                Event::Key {
                    key: Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::COMMAND,
                },
                Event::Text(to.into()),
            ],
        );
        assert!(s.targets.as_ref().unwrap().ready().is_none());
    };
    let apply = |s: &mut Studio, expected_kw| {
        let start = Instant::now();
        while s.targets.as_ref().unwrap().busy() {
            assert!(start.elapsed() < Duration::from_secs(15));
            std::thread::sleep(Duration::from_millis(8));
            render(&ctx, s, size, vec![]);
        }
        assert_eq!(s.targets.as_ref().unwrap().ready(), Some(expected_kw));
        click_label(&ctx, s, "应用工况");
        assert!(s.targets.is_none() && s.dirty());
        assert_eq!(s.undo.len(), 1);
    };
    // Only the schematic follows a signed phase in this mode.
    click_label(&ctx, &mut s, "编辑工况");
    edit(&mut s, "30", "-12");
    apply(&mut s, 100.);
    assert_eq!(s.doc.circuit.phase_deg, -12.);
    assert!(s.circuit_export(CircuitCsv).is_err());
    assert!(s.current().is_some());
    assert_eq!(s.ac_export(AcCsv).unwrap(), copper);
    s.perform(Undo, &ctx);
    assert_eq!(s.doc, previous);
    assert_eq!(s.circuit_export(CircuitCsv).unwrap(), original);

    // Change three fields before the preview debounce expires.
    click_label(&ctx, &mut s, "编辑工况");
    edit(&mut s, "100", "95");
    edit(&mut s, "50", "45");
    edit(&mut s, "30", "0");
    apply(&mut s, 95.);
    assert_eq!(s.doc.design.khz, 45.);
    assert_eq!(s.doc.circuit.phase_deg, 0.);
    assert_eq!(s.doc.reference, previous.reference);
    assert!(s.current().is_none() && s.reference().is_some());
    assert!(s.circuit_export(CircuitCsv).is_err());
    assert!(s.ac_export(AcResults).is_err());
    assert!(s.ac_export(AcCsv).is_err());
    s.perform(Undo, &ctx);
    assert_eq!(s.doc, previous);
    assert!(!s.dirty());
    assert!(s.current().is_some());
    assert_eq!(s.circuit_export(CircuitCsv).unwrap(), original);
    assert_eq!(s.ac_export(AcCsv).unwrap(), copper);
    s.install(
        Project::with_circuit(wl_studio::circuit::Graph::buck(), 13),
        &ctx,
    );
    s.perform(EditTargets, &ctx);
    assert!(s.targets.is_none());
}
