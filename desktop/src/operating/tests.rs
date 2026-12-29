use super::*;
use crate::design::Project;
use crate::i18n::{self, tr, Language};
use eframe::egui::*;
use std::time::Duration;

fn finish(s: &mut Studio) {
    let start = Instant::now();
    while s.operating.running() {
        assert!(start.elapsed() < Duration::from_secs(20));
        s.operating.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(s.operating.error.is_empty(), "{}", s.operating.error);
}

#[test]
fn sweep_axes_are_mode_specific_and_bounded() {
    let mut doc = Project::default();
    let base = request(&doc).unwrap();
    assert_eq!(count(&base), 270);
    assert!(doc.sweep_settings.empty());
    let settings = &mut doc.sweep_settings;
    settings.power = Some([
        "880，800;720".into(),
        "320".into(),
        "50".into(),
        "100 25".into(),
    ]);
    let custom = request(&doc).unwrap();
    assert_eq!(custom.vin_v, [720., 800., 880.]);
    assert_eq!(custom.demand, [25., 100.]);
    let restored = Project::parse(&serde_json::to_vec(&doc).unwrap())
        .unwrap()
        .0;
    assert_eq!(request(&restored).unwrap(), custom);
    doc.circuit.manual_phase = true;
    assert!(request(&doc).unwrap().demand.contains(&-30.));
    doc.circuit.manual_phase = false;
    for bad in ["0", "800,800", "", "NaN", "inf", "1e300", "4k", "-1"] {
        doc.sweep_settings.power.as_mut().unwrap()[0] = bad.to_owned();
        assert!(request(&doc).is_err(), "{bad}");
    }
    doc.sweep_settings.power = Some(std::array::from_fn(|_| "1 2 3 4 5 6 7 8 9".into()));
    assert!(request(&doc).is_err());
    doc.circuit = wl_studio::circuit::Graph::buck();
    assert!(request(&doc).is_err());
}

#[test]
fn selecting_a_point_does_not_change_the_project_until_apply_and_undo_restores_it() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    s.perform(Operating, &ctx);
    finish(&mut s);
    let output = s.operating.result.as_ref().unwrap();
    let good = output
        .rows
        .iter()
        .position(|r| r.status == "PEAK_LIMIT")
        .unwrap();
    let bad = output
        .rows
        .iter()
        .position(|r| r.status == "NO_PHASE_BRACKET")
        .unwrap();
    let target = output.rows[good].clone();
    s.operating.view.selected = bad;
    assert!(s.apply_operating(&ctx).is_err());
    assert!(!s.dirty() && s.doc.operating_view);
    s.operating.view.selected = good;
    s.apply_operating(&ctx).unwrap();
    assert_eq!(
        nominal(&s.doc),
        [
            target.vin_v,
            target.vout_v,
            target.frequency_khz,
            target.demand
        ]
    );
    assert!(s.dirty() && !s.doc.operating_view);
    s.perform(Undo, &ctx);
    assert!(!s.dirty());
    assert!(s.operating_export(OperatingCsv).is_ok());
    s.doc.design.gap += 0.2;
    assert!(s.operating_export(OperatingCsv).is_err());
    s.doc.design.gap -= 0.2;
    s.doc.circuit.parts[2].value = 4.;
    assert!(s.operating_export(OperatingCsv).is_err());
    s.perform(Operating, &ctx);
    s.operating.cancel();
    assert!(!s.operating.running() && s.operating_export(OperatingCsv).is_err());
}

fn has_han(text: &str) -> bool {
    text.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
}

#[test]
fn compact_and_normal_views_keep_grid_and_filtered_rows_accessible() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    s.perform(Operating, &ctx);
    finish(&mut s);
    crate::theme::typography(&ctx, 14);
    for lang in [Language::English, Language::Chinese] {
        i18n::set(lang);
        let controls = [
            "峰值筛选",
            "ZVS 初筛",
            "工况算例 JSON",
            "工况结果 CSV",
            "数据集",
            "运行扫描    F5",
            "‹   返回原理图",
        ]
        .map(tr);
        let unsolved = tr("未找到解");
        for size in [
            vec2(840., 551.),
            vec2(960., 630.),
            vec2(1024., 930.),
            vec2(1100., 830.),
            vec2(1440., 910.),
        ] {
            for (table, zvs) in [(false, false), (true, false), (false, true), (true, true)] {
                s.operating.view.table = table;
                s.operating.view.zvs = zvs;
                s.operating.view.filter = 2;
                let out = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |c| s.layout(c),
                );
                let target = tr(if table { "输入 V" } else { "320 V" });
                let mut seen = false;
                let mut buttons = vec![];
                let mut visible = Vec::new();
                for shape in out.shapes {
                    if let Shape::Text(t) = shape.shape {
                        let label = t.galley.text();
                        let rect = t.visual_bounding_rect();
                        if controls.iter().any(|a| a == label) {
                            assert!(
                                shape.clip_rect.expand(2.).contains_rect(rect),
                                "clip {label} at {size:?}"
                            );
                            assert!(
                                buttons.iter().all(|b| !rect.intersects(*b)),
                                "overlap {label} at {size:?}"
                            );
                            buttons.push(rect);
                        }
                        if target == label {
                            seen = true;
                        }
                        // The language switch in the title bar always offers 中文.
                        if rect.top() < 38. || label.is_empty() || !rect.intersects(shape.clip_rect)
                        {
                            continue;
                        }
                        if lang == Language::English {
                            assert!(!has_han(label), "untranslated {label} at {size:?}");
                        }
                        // Smaller windows can show a partial column at the scroll edge.
                        if !table && label == unsolved && size.x >= 1024. {
                            assert!(
                                shape.clip_rect.expand(1.).contains_rect(rect),
                                "clipped {label} at {size:?}"
                            );
                        }
                        let cropped = rect.intersect(shape.clip_rect);
                        for (other, r) in &visible {
                            assert!(
                                !cropped.shrink(1.).intersects(*r),
                                "{label} overlaps {other} at {size:?}"
                            );
                        }
                        visible.push((label.to_owned(), cropped));
                    }
                }
                assert!(seen, "{target} not shown at {size:?} for {lang:?}");
                assert_eq!(buttons.len(), controls.len(), "{size:?} {lang:?}");
            }
        }
    }
}

#[test]
fn charge_settings_persist_and_invalidate_stale_data() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    s.perform(Operating, &ctx);
    finish(&mut s);
    let check_csv = |s: &Studio, params: [&str; 3]| {
        let csv = String::from_utf8(s.operating_export(OperatingCsv).unwrap()).unwrap();
        let mut lines = csv.lines();
        assert_eq!(lines.next().unwrap().split(',').count(), 31);
        let out = s.operating.result.as_ref().unwrap();
        for (line, r) in lines.zip(&out.rows) {
            let cols: Vec<_> = line.split(',').collect();
            assert_eq!(cols.len(), 31);
            assert_eq!(&cols[21..24], params);
            assert_eq!(cols[13], r.status);
            if let Some(z) = r.zvs {
                for (k, x) in [
                    z.primary_a,
                    z.secondary_a,
                    z.primary_min_a,
                    z.secondary_min_a,
                ]
                .into_iter()
                .enumerate()
                {
                    assert_eq!(cols[24 + k].parse::<f64>().unwrap(), x);
                }
                assert_eq!(
                    &cols[28..],
                    [z.primary_ok, z.secondary_ok, z.overlap].map(|v| v.to_string())
                );
            } else {
                assert_eq!(&cols[24..], [""; 7]);
            }
        }
    };
    check_csv(&s, [""; 3]);
    s.doc.sweep_settings.charge = Some(Default::default());
    assert!(request(&s.doc).is_err());
    let v = ["1000", "2000", "120"];
    s.doc.sweep_settings.charge = Some(v.map(String::from));
    assert!(s.operating_export(OperatingCsv).is_err());
    let restored = Project::parse(&serde_json::to_vec(&s.doc).unwrap())
        .unwrap()
        .0;
    assert_eq!(request(&restored), request(&s.doc));
    assert!(!restored.sweep_settings.empty());
    s.start_operating(&ctx);
    finish(&mut s);
    check_csv(&s, v);
}

#[test]
fn joint_screen_distinguishes_unknown_direction_and_peak_violations() {
    let mut doc = Project::default();
    doc.circuit.manual_phase = true;
    doc.sweep_settings.charge = Some(["1000", "2000", "120"].map(String::from));
    doc.sweep_settings.phase = Some(["800", "320", "50", "-30 0 5 30 90"].map(String::from));
    let out = request(&doc).unwrap().solve(|_, _| true).unwrap();
    let mut view = View::default();
    assert_eq!(
        out.rows
            .iter()
            .map(|r| view.category(r))
            .collect::<Vec<_>>(),
        [1, 1, 1, 1, 2]
    );
    view.zvs = true;
    assert_eq!(
        out.rows
            .iter()
            .map(|r| view.category(r))
            .collect::<Vec<_>>(),
        [1, 3, 2, 1, 2]
    );
    assert_eq!(zvs::condition(&out.rows[1]), "死区重叠");
    assert_eq!(zvs::condition(&out.rows[2]), "副边不足");
    i18n::set(Language::English);
    for r in &out.rows {
        let tip = plot::tip(r, &out);
        assert!(!has_han(&tip), "{tip}");
    }
    let mut over = out.rows[1].clone();
    over.status = "PEAK_LIMIT".into();
    assert_eq!(view.category(&over), 2);
}

fn compact_frame(ctx: &Context, s: &mut Studio, events: Vec<Event>) -> FullOutput {
    ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 630.))),
            events,
            ..Default::default()
        },
        |c| s.layout(c),
    )
}
fn click(ctx: &Context, s: &mut Studio, name: &str, offset: f32) {
    let name = tr(name);
    let pos = compact_frame(ctx, s, vec![])
        .shapes
        .iter()
        .rev()
        .find_map(|item| {
            if let Shape::Text(t) = &item.shape {
                if t.galley.text() == name {
                    return Some(t.visual_bounding_rect().center() + vec2(offset, 0.));
                }
            }
            None
        })
        .unwrap_or_else(|| panic!("missing {name}"));
    compact_frame(ctx, s, vec![Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        compact_frame(
            ctx,
            s,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
}

#[test]
fn compact_zvs_controls_switch_model_without_losing_device_values() {
    for lang in [Language::Chinese, Language::English] {
        let ctx = Context::default();
        let mut s = Studio::new(&ctx, None, None);
        s.perform(Operating, &ctx);
        finish(&mut s);
        i18n::set(lang);
        click(&ctx, &mut s, "ZVS 初筛", 0.);
        assert!(s.operating.view.zvs && !s.dirty());
        click(&ctx, &mut s, "电荷估算", 0.);
        assert!(request(&s.doc).is_err());
        for (name, value) in [
            ("原边 Cq", "1000"),
            ("副边 Cq", "2000"),
            ("死区时间", "100"),
        ] {
            click(&ctx, &mut s, name, 76.);
            compact_frame(&ctx, &mut s, vec![Event::Text(value.to_owned())]);
        }
        let preset = request(&s.doc).unwrap().charge.unwrap();
        assert_eq!(
            [preset.primary_pf, preset.secondary_pf, preset.dead_ns],
            [1000., 2000., 100.]
        );
        click(&ctx, &mut s, "运行扫描    F5", 0.);
        finish(&mut s);
        assert_eq!(s.operating.result.as_ref().unwrap().charge, Some(preset));
        click(&ctx, &mut s, "仅判极性", 0.);
        assert!(request(&s.doc).unwrap().charge.is_none());
        assert!(!s.dirty() && s.operating_export(OperatingCsv).is_err());
        click(&ctx, &mut s, "电荷估算", 0.);
        assert_eq!(request(&s.doc).unwrap().charge, Some(preset));
        assert!(s.operating_export(OperatingCsv).is_ok());
    }
}

#[test]
fn applying_a_fixed_temperature_point_preserves_thermal_settings_for_undo() {
    for local in [false, true] {
        let ctx = Context::default();
        let mut s = Studio::new(&ctx, None, None);
        s.doc.ac.coupled = true;
        s.doc.ac.max_order = 1;
        s.doc.ac.resolution = 2;
        s.doc.ac.temperature_c = 70.;
        let thermal = wl_studio::thermal::Settings {
            ambient_c: 35.,
            ..Default::default()
        };
        let heat = wl_studio::ac::HeatRequest {
            feedback: true,
            ..Default::default()
        };
        s.doc.heat = local.then_some(heat);
        s.doc.thermal = (!local).then_some(thermal);
        s.doc.sweep_settings.foil = true;
        s.doc.sweep_settings.power = Some(["800", "320", "50", "75"].map(String::from));
        s.perform(Operating, &ctx);
        finish(&mut s);
        assert_eq!(request(&s.doc).unwrap().foil.unwrap().temperature_c, 70.);
        s.operating.view.foil = true;
        s.operating.view.selected = 0;
        s.apply_operating(&ctx).unwrap();
        assert!(s.doc.thermal.is_none());
        assert_eq!(s.doc.heat.map(|h| h.feedback), local.then_some(false));
        assert_eq!(s.doc.ac.temperature_c, 70.);
        s.ac.cancel();
        s.perform(Undo, &ctx);
        assert_eq!(s.doc.thermal, (!local).then_some(thermal));
        assert_eq!(s.doc.heat, local.then_some(heat));
        assert_eq!(s.doc.design.kw, 100.);
    }
}

#[test]
fn foil_axis_edits_invalidate_exports_and_apply_goes_to_ac_loss() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    s.doc.ac.max_order = 1;
    s.doc.ac.resolution = 2;
    s.doc.sweep_settings.power = Some(["800", "320", "50", "75,1000"].map(String::from));
    s.open_foil_sweep(&ctx);
    finish(&mut s);
    assert!(s.operating.view.foil);
    let data = String::from_utf8(s.operating_export(OperatingCsv).unwrap()).unwrap();
    let cols = data.lines().next().unwrap().split(',').count();
    assert!(data.lines().all(|l| l.split(',').count() == cols));
    assert!(data.contains("UNREACHABLE,"));
    let restored = Project::parse(&serde_json::to_vec(&s.doc).unwrap())
        .unwrap()
        .0;
    assert!(restored.sweep_settings.foil);
    s.doc.ac.temperature_c += 1.;
    assert!(s.operating_export(OperatingCsv).is_err());
    s.doc.ac.temperature_c -= 1.;
    s.operating.view.selected = 1;
    assert!(s.apply_operating(&ctx).is_err());
    s.operating.view.selected = 0;
    let point = s.operating.result.as_ref().unwrap().rows[0].foil.unwrap();
    s.apply_operating(&ctx).unwrap();
    assert!(s.workspace() == AcLoss && s.doc.ac.coupled && !s.doc.operating_view);
    assert_eq!(s.doc.design.kw, 75.);
    let start = std::time::Instant::now();
    while s.ac.running() {
        assert!(start.elapsed() < Duration::from_secs(30));
        s.poll_ac();
        std::thread::sleep(Duration::from_millis(2));
    }
    let o: serde_json::Value = serde_json::from_slice(&s.ac_export(AcResults).unwrap()).unwrap();
    assert!((o["loss_w"].as_f64().unwrap() - point.copper_w).abs() < 1e-7);
    s.perform(Undo, &ctx);
    assert_eq!(s.doc.design.kw, 100.);
    assert!(!s.doc.ac.coupled);
}

fn wait_for_archive(ctx: &Context, s: &mut Studio) {
    let start = Instant::now();
    while s.operating.archive_busy() {
        assert!(start.elapsed() < Duration::from_secs(20));
        compact_frame(ctx, s, vec![]);
        std::thread::sleep(Duration::from_millis(3));
    }
    compact_frame(ctx, s, vec![]);
}

fn check_archive_layout(ctx: &Context, s: &mut Studio) {
    // The minimum window with 16 px type has 840 x 551 logical points.
    crate::theme::typography(ctx, 14);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(840., 551.));
    let frame = |s: &mut Studio| {
        ctx.run(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| s.layout(ctx),
        )
    };
    frame(s);
    let output = frame(s);
    let mut expected = [
        "归档扫描",
        "校验文件",
        "复算核对",
        "复制目录",
        "关闭",
        "归档时间 (UTC)",
        "DAB 扫描数据集",
    ]
    .map(tr)
    .to_vec();
    for item in output.shapes {
        if let Shape::Text(t) = item.shape {
            let text = t.galley.text().trim();
            if expected.iter().any(|x| x == text) {
                let bounds = t.visual_bounding_rect();
                assert!(
                    screen.contains_rect(bounds) && item.clip_rect.contains_rect(bounds),
                    "clipped {text} at {bounds:?}"
                );
                expected.retain(|x| x != text);
            }
        }
    }
    assert!(expected.is_empty(), "{expected:?}");
    compact_frame(ctx, s, vec![]);
}

#[test]
fn dataset_modal_archives_the_full_sweep_and_checks_it_even_with_stale_inputs() {
    for lang in [Language::English, Language::Chinese] {
        let ctx = Context::default();
        let mut s = Studio::new(&ctx, None, None);
        i18n::set(lang);
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("交错绕组.wlproj");
        let root = file.with_extension("wldata");
        s.perform(Operating, &ctx);
        finish(&mut s);
        s.operating.view.filter = 1;
        assert!(s.file_action(SaveAs, file.clone(), &ctx));
        let original = std::fs::read(&file).unwrap();
        let csv = s.operating_export(OperatingCsv).unwrap();
        click(&ctx, &mut s, "数据集", 0.);
        assert!(s.operating.archive_open());
        wait_for_archive(&ctx, &mut s);
        assert!(
            !root.exists(),
            "viewing the dialog should not create a dataset"
        );
        click(&ctx, &mut s, "归档扫描", 0.);
        wait_for_archive(&ctx, &mut s);
        assert_eq!(s.operating.archive_status(), Some("归档完成"));
        let rows = wl_dataset::list(&root).unwrap();
        assert_eq!(rows.len(), 1);
        let run = &rows[0];
        assert_eq!(run.rows, 270);
        assert!(run.unreachable > 0 && run.peak_limit > 0);
        assert_eq!(run.rows, run.passed + run.peak_limit + run.unreachable);
        click(&ctx, &mut s, "校验文件", 0.);
        wait_for_archive(&ctx, &mut s);
        assert_eq!(s.operating.archive_status(), Some("校验通过"));
        click(&ctx, &mut s, "复算核对", 0.);
        wait_for_archive(&ctx, &mut s);
        assert_eq!(s.operating.archive_status(), Some("复算一致"));
        check_archive_layout(&ctx, &mut s);
        click(&ctx, &mut s, "关闭", 0.);
        assert!(!s.operating.archive_open() && !s.dirty());
        assert_eq!(s.operating_export(OperatingCsv).unwrap(), csv);
        s.doc.design.gap += 0.25;
        assert!(s.operating_export(OperatingCsv).is_err());
        click(&ctx, &mut s, "数据集", 0.);
        wait_for_archive(&ctx, &mut s);
        click(&ctx, &mut s, "归档扫描", 0.);
        assert!(!s.operating.archive_busy());
        assert_eq!(wl_dataset::list(&root).unwrap().len(), 1);
        click(&ctx, &mut s, "复算核对", 0.);
        wait_for_archive(&ctx, &mut s);
        assert_eq!(s.operating.archive_status(), Some("复算一致"));
        std::fs::write(
            root.join("runs").join(&run.id).join("points.parquet"),
            b"truncated",
        )
        .unwrap();
        click(&ctx, &mut s, "校验文件", 0.);
        wait_for_archive(&ctx, &mut s);
        assert_eq!(s.operating.archive_status(), Some("数据集操作失败"));
        click(&ctx, &mut s, "关闭", 0.);
        assert!(s.doc.operating_view && s.dirty());
        assert_eq!(std::fs::read(file).unwrap(), original);
    }
}

#[test]
fn archive_without_a_saved_project_waits_for_a_path_and_owns_shortcuts() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    s.perform(Operating, &ctx);
    finish(&mut s);
    click(&ctx, &mut s, "数据集", 0.);
    assert!(s.operating.archive_open() && !s.operating.archive_busy());
    click(&ctx, &mut s, "归档扫描", 0.);
    assert!(!s.operating.archive_busy());
    assert!(s.operating.archive_status().is_none());

    let key = |s: &mut Studio, key: Key, modifiers: Modifiers| {
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 630.))),
                events: vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            },
            |ctx| eframe::App::update(s, ctx, &mut eframe::Frame::_new_kittest()),
        );
    };
    key(&mut s, Key::S, Modifiers::COMMAND);
    assert!(s.operating.archive_open() && s.browser.is_none());
    key(&mut s, Key::Escape, Modifiers::NONE);
    assert!(!s.operating.archive_open());
    assert!(s.doc.operating_view && !s.dirty());
}
