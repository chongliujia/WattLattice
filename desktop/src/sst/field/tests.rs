use super::*;
use crate::i18n::{self, Language};
use std::time::{Duration, Instant};

#[test]
fn sst_field_view_and_export_follow_the_selected_interval_and_geometry() {
    let (mut doc, _) =
        Project::parse(include_bytes!("../../../../fixtures/sst/v1/50kw.wlproj")).unwrap();
    let x = doc.sst.as_mut().unwrap();
    x.switching = Some(Default::default());
    let out = x.solve(|_, _| true).unwrap();
    let index = out
        .samples
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.dab_peak_a.total_cmp(&b.1.dab_peak_a))
        .unwrap()
        .0;
    let ctx = Context::default();
    setup(&ctx);
    typography(&ctx, 14);
    let mut state = Panel::default();
    assert!(state.csv(&doc, &out, index).is_err());
    let start = Instant::now();
    for language in [Language::English, Language::Chinese] {
        i18n::set(language);
        for size in [vec2(840., 360.), vec2(1440., 720.)] {
            let rect = Rect::from_min_size(Pos2::ZERO, size);
            let frame = loop {
                let frame = ctx.run(
                    RawInput {
                        screen_rect: Some(rect),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                            show(ui, rect, &mut state, &doc, Some(&out), index);
                        });
                    },
                );
                if !state.check.busy() {
                    break frame;
                }
                assert!(start.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(8));
            };
            let mut keys = [
                "T1 场 CSV",
                "电流密度",
                "铜损 W",
                "周期首尾差",
                "带内总铜损",
                "H1",
                "H3",
            ]
            .map(tr)
            .to_vec();
            for s in frame.shapes {
                if let Shape::Text(t) = s.shape {
                    let name = t.galley.text();
                    if keys.iter().any(|v| v == name) {
                        let bounds = t.visual_bounding_rect();
                        assert!(
                            s.clip_rect.contains_rect(bounds) && rect.contains_rect(bounds),
                            "{name}, {bounds:?}"
                        );
                        keys.retain(|v| v != name);
                    }
                    if language == Language::English {
                        assert!(
                            !name.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)),
                            "{name}"
                        );
                    }
                }
            }
            assert!(keys.is_empty(), "missing {keys:?}");
        }
    }
    i18n::set(Language::English);
    let csv = String::from_utf8(state.csv(&doc, &out, index).unwrap()).unwrap();
    let r = state
        .check
        .result((doc.design, doc.ac))
        .unwrap()
        .as_ref()
        .unwrap();
    assert_eq!(
        csv.lines().count(),
        1 + (r.harmonics.len() + 2) * r.turn_loss_w.len()
    );
    let mut losses = [0., 0.];
    for line in csv.lines().skip(1) {
        let row: Vec<_> = line.split(',').collect();
        assert_eq!(row.len(), 15);
        losses[usize::from(row[8] == "band_total")] += row[14].parse::<f64>().unwrap();
    }
    assert!(losses.iter().all(|&v| (v - r.loss_w).abs() < 1e-9));
    assert!(state.csv(&doc, &out, index - 1).is_err());
    doc.design.gap += 0.1;
    assert!(state.csv(&doc, &out, index).is_err());
}
