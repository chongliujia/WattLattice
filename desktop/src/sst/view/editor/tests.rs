use super::*;
use crate::i18n::{self, Language};

#[test]
fn drawing_offsets_stay_bounded_and_roundtrip_independently_of_physics() {
    let mut a = LayoutSettings::default();
    a.shift(Part::Q(4), &LayoutSettings::default(), vec2(1288., -90.));
    assert_eq!(a.dx[6], 9);
    assert_eq!(a.dy[4], -10);
    assert_eq!(a.dy[5], 0);
    assert_eq!(Part::Q(4).column(), Part::Q(5).column());
    assert!(a.validate().is_ok());
    let b: LayoutSettings = serde_json::from_str(&serde_json::to_string(&a).unwrap()).unwrap();
    assert_eq!(a, b);
    a.dx[0] = i16::MIN;
    assert!(a.validate().is_err());
}

fn paint(
    ctx: &Context,
    size: Vec2,
    state: &mut Editor,
    x: &mut Input,
    out: &Output,
    events: Vec<Event>,
) -> FullOutput {
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    ctx.run(
        RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                show(ui, screen, state, x, Some(out), false);
            });
        },
    )
}

#[test]
fn dual_language_sheet_shows_all_components_and_supports_selection_and_drag() {
    let ctx = Context::default();
    setup(&ctx);
    typography(&ctx, 14);
    let mut x = Input {
        switching: Some(Default::default()),
        ..Default::default()
    };
    let out = x.solve(|_, _| true).unwrap();
    let baseline = x.clone();
    for lang in [Language::English, Language::Chinese] {
        i18n::set(lang);
        for size in [vec2(840., 360.), vec2(960., 480.), vec2(1440., 770.)] {
            let mut state = Editor::default();
            let frame = paint(&ctx, size, &mut state, &mut x, &out, vec![]);
            let mut required: Vec<_> = Part::all().map(|p| p.name()).collect();
            let mut q9 = None;
            let mut seen = Vec::new();
            for shape in frame.shapes {
                let Shape::Text(text) = shape.shape else {
                    continue;
                };
                let s = text.galley.text().trim();
                let rect = text.visual_bounding_rect();
                if !shape.clip_rect.contains_rect(rect) || s.is_empty() {
                    continue;
                }
                if lang == Language::English {
                    assert!(
                        !s.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)),
                        "{s}"
                    );
                }
                if s == "Q9" {
                    q9 = Some(rect.center());
                }
                required.retain(|name| name != s);
                for (name, r) in &seen {
                    assert!(
                        !rect.shrink(1.).intersects(*r),
                        "{name} and {s} collide at {size:?}"
                    );
                }
                seen.push((s.to_owned(), rect.shrink(1.)));
            }
            assert!(required.is_empty(), "sheet labels missing {required:?}");
            let at = q9.unwrap();
            let button = |pos, pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            };
            let to = at + vec2(20., 8.);
            for event in [
                Event::PointerMoved(at),
                button(at, true),
                button(at, false),
                button(at, true),
                Event::PointerMoved(to),
                button(to, false),
            ] {
                paint(&ctx, size, &mut state, &mut x, &out, vec![event]);
            }
            assert_eq!(state.selected, Part::Q(8));
            assert!(state.layout.dx[11] > 0);
            assert_eq!(x, baseline);
        }
    }
    i18n::set(Language::English);
}

#[test]
fn resistance_field_applies_only_to_the_selected_channel() {
    let ctx = Context::default();
    setup(&ctx);
    let mut x = Input {
        switching: Some(Default::default()),
        ..Default::default()
    };
    let output = x.solve(|_, _| true).unwrap();
    let mut editor = Editor {
        selected: Part::Q(8),
        ..Default::default()
    };
    let size = vec2(1440., 762.);
    let frame = paint(&ctx, size, &mut editor, &mut x, &output, vec![]);
    let y = frame
        .shapes
        .iter()
        .find_map(|item| {
            if let Shape::Text(text) = &item.shape {
                if text.galley.text() == tr("导通电阻") {
                    return Some(text.visual_bounding_rect().center().y);
                }
            }
            None
        })
        .unwrap();
    let at = pos2(size.x - 85., y);
    let event = |pressed| Event::PointerButton {
        pos: at,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    for event in [
        Event::PointerMoved(at),
        event(true),
        event(false),
        Event::Text("31".into()),
        Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        },
    ] {
        paint(&ctx, size, &mut editor, &mut x, &output, vec![event]);
    }
    let mut expected = Input {
        switching: Some(Default::default()),
        ..Default::default()
    };
    expected.switching.as_mut().unwrap().ron_mohm[8] = 31.;
    assert_eq!(x, expected);
}
