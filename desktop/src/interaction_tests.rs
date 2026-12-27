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
    click(&ctx, &mut s, pos2(667., 20.));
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
    let start = Instant::now();
    while s.ac.running() {
        assert!(start.elapsed() < Duration::from_secs(30));
        s.poll_ac();
        std::thread::sleep(Duration::from_millis(2));
    }
    let fields: serde_json::Value =
        serde_json::from_slice(&s.ac_export(AcResults).unwrap()).unwrap();
    assert!((fields["total_rms_a"].as_f64().unwrap() - point.rms_a).abs() < 1e-8);
    assert_eq!(fields["excitation_status"], point.status);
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
    assert_eq!(input(&s), (0., 0.));
}
