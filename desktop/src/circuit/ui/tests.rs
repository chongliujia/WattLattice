use super::*;
use crate::i18n::{self, Language};
use eframe::egui::Event;

fn frame(s: &mut Studio, ctx: &Context, events: Vec<Event>) -> Vec<String> {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 630.))),
        events,
        ..Default::default()
    };
    let out = ctx.run(input, |ctx| s.layout(ctx));
    out.shapes
        .into_iter()
        .filter_map(|item| {
            if let Shape::Text(t) = item.shape {
                Some(t.galley.text().to_owned())
            } else {
                None
            }
        })
        .collect()
}

fn click(s: &mut Studio, ctx: &Context, pos: Pos2) {
    frame(s, ctx, vec![Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        frame(
            s,
            ctx,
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
fn compact_drawing_keeps_library_until_clicking_an_existing_part() {
    let original = i18n::current();
    for language in [Language::English, Language::Chinese] {
        let ctx = Context::default();
        let mut s = Studio::new(&ctx, None, None);
        i18n::set(language);
        s.doc.circuit = Template::Blank.graph();
        s.perform(Circuit, &ctx);
        let text = frame(&mut s, &ctx, vec![]);
        let (heading, warning) = match language {
            Language::English => (
                "Start from a template",
                "The first source's negative terminal",
            ),
            Language::Chinese => ("从模板开始", "缺少直流电源"),
        };
        assert!(text.iter().any(|t| t == heading), "{language:?}");
        assert!(text
            .iter()
            .all(|t| !t.contains("#000") && !t.contains(warning)));
        s.perform(Run, &ctx);
        assert!(s.circuit.run.submitted.is_none());
        for (row, at) in [(171., pos2(310., 240.)), (442., pos2(660., 240.))] {
            click(&mut s, &ctx, pos2(86., row));
            click(&mut s, &ctx, at);
            assert_eq!(s.circuit.hide_library, Some(false));
        }
        assert_eq!(s.doc.circuit.parts.len(), 2);
        assert_eq!(s.doc.circuit.parts[1].kind, Kind::Resistor);
        click(&mut s, &ctx, pos2(660., 240.));
        assert_eq!(s.circuit.hide_library, Some(true));
        assert!(!s.circuit.hide_properties);
        s.perform(Overview, &ctx);
        s.perform(Circuit, &ctx);
        assert!(s.circuit.run.submitted.is_none());
        assert_eq!(s.circuit.status(&s.doc).1, BLUE);
        s.perform(Run, &ctx);
        assert_eq!(s.circuit.status(&s.doc).1, WARN);
    }
    i18n::set(original);
}

#[test]
fn starter_template_loads_a_runnable_graph_and_undo_restores_blank() {
    let original = i18n::current();
    for language in [Language::English, Language::Chinese] {
        let ctx = Context::default();
        let mut s = Studio::new(&ctx, None, None);
        i18n::set(language);
        let empty = Template::Blank.graph();
        s.doc.circuit = empty.clone();
        s.perform(Circuit, &ctx);
        frame(&mut s, &ctx, vec![]);
        click(&mut s, &ctx, pos2(555., 477.));
        assert_eq!(s.doc.circuit, Graph::buck());
        assert!(s.circuit.run.matches(&s.doc));
        s.perform(Undo, &ctx);
        assert_eq!(s.doc.circuit, empty);
        assert_eq!(s.circuit.status(&s.doc).1, BLUE);
        let library = match language {
            Language::English => "Library",
            Language::Chinese => "元件库",
        };
        assert!(
            frame(&mut s, &ctx, vec![]).iter().any(|t| t == library),
            "{language:?}"
        );
    }
    i18n::set(original);
}

#[test]
fn time_cursor_tracks_dead_time_and_both_pwm_diagonals() {
    let graph = Graph::inverter();
    let active = |us| {
        graph
            .parts
            .iter()
            .filter(|p| p.gate_high(graph.pwm, us) == Some(true))
            .map(|part| part.label())
            .collect::<Vec<_>>()
    };
    for t in [0., 0.499, 25., 25.499, 50.] {
        assert!(active(t).is_empty(), "dead time at {t} µs");
    }
    assert_eq!(active(0.5), ["Q1", "Q4"]);
    assert_eq!(active(25.5), ["Q2", "Q3"]);
    assert_eq!(active(50.5), ["Q1", "Q4"]);
}

#[test]
fn noise_edit_and_undo_preserve_raw_trace_and_refuse_stale_csv() {
    let ctx = Context::default();
    let mut s = Studio::new(&ctx, None, None);
    s.doc.circuit = Graph::inverter();
    s.doc.overview = false;
    s.doc.circuit_mode = true;
    let out = request(&s.doc).solve(|_| true).unwrap();
    s.circuit.run.submitted = Some((s.doc.design, s.doc.circuit.clone()));
    s.circuit.run.result = Some(out);
    let bytes = s.circuit_export(CircuitCsv).unwrap();
    let edit = s.edit();
    s.doc.measurement = Some(Default::default());
    s.record_edit(edit, false);
    frame(&mut s, &ctx, vec![]);
    let paired = s.circuit_export(MeasurementCsv).unwrap();
    assert_ne!(bytes, paired);
    assert_eq!(s.circuit_export(CircuitCsv).unwrap(), bytes);
    s.perform(Undo, &ctx);
    assert!(s.doc.measurement.is_none() && s.circuit_export(MeasurementCsv).is_err());
    s.perform(Redo, &ctx);
    frame(&mut s, &ctx, vec![]);
    assert_eq!(paired, s.circuit_export(MeasurementCsv).unwrap());
    s.doc.circuit.pwm.duty_pct = 42.;
    assert!(s.circuit_export(MeasurementCsv).is_err());
    assert!(s.circuit_export(CircuitCsv).is_err());
}

#[test]
fn scrolling_the_library_does_not_move_inspector_or_progress() {
    let ctx = Context::default();
    let draw = |events| {
        let mut top = [0.; 3];
        let out = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 320.))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    for (i, id) in ["circuit-library", "circuit-inspector", "circuit-progress"]
                        .into_iter()
                        .enumerate()
                    {
                        let rect =
                            Rect::from_min_size(pos2(20. + i as f32 * 240., 20.), vec2(210., 200.));
                        rail(ui, id, rect, |ui| {
                            top[i] = ui.cursor().top();
                            ui.allocate_space(vec2(180., 600.));
                        });
                    }
                });
            },
        );
        for shape in out.shapes {
            if let Shape::Text(t) = shape.shape {
                assert!(!t.galley.text().contains("use of ScrollArea ID"));
            }
        }
        top
    };
    let pos = pos2(80., 98.);
    let before = draw(vec![Event::PointerMoved(pos)]);
    draw(vec![
        Event::PointerMoved(pos),
        Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0., -60.),
            modifiers: Modifiers::NONE,
        },
    ]);
    let after = draw(vec![]);
    assert!(after[0] < before[0], "{before:?} -> {after:?}");
    assert_eq!(&after[1..], &before[1..]);
}
