//! Compare one electrical period at the same DAB output power. The reference
//! is a time-domain solution, not a second truncated Fourier reconstruction.
use crate::{i18n::tr, theme::*};
use eframe::egui::*;
use std::f64::consts::TAU;
use wl_studio::ac::{Coupled, Output};

fn number(v: f64, digits: usize) -> String {
    if v == 0. {
        return "0".into();
    }
    if v.abs() >= 1e5 || v.abs() < 10f64.powi(-(digits as i32)) {
        return format!("{v:.2e}");
    }
    format!("{v:.digits$}")
}

fn tick(v: f64) -> String {
    let n = number(v, 3);
    if n.contains('e') || v == 0. {
        n
    } else {
        n.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

fn key(p: &Painter, pos: Pos2, reference: bool) {
    let ends = [pos, pos + vec2(21., 0.)];
    if reference {
        p.extend(Shape::dashed_line(&ends, (1.8, BLUE), 5., 3.));
    } else {
        p.line_segment(ends, (2.2, TEAL));
    }
}

fn comparison(p: &Painter, area: Rect, c: &Coupled) {
    let row_h = area.height() / 3.;
    let row = |i: usize| {
        Rect::from_min_size(
            area.min + vec2(0., row_h * i as f32),
            vec2(area.width(), row_h),
        )
    };
    let head = row(0);
    p.rect_filled(head, 0, BG);
    let left = head.left() + 15.;
    let x = |j: usize| area.right() - 15. - (2 - j) as f32 * area.width() * 0.19;
    label(
        p,
        pos2(left, head.center().y),
        Align2::LEFT_CENTER,
        "原边电流 (A)",
        14.,
        INK,
    );
    for (j, title) in ["移相角 (°)", "RMS (A)", "峰值 A"].iter().enumerate() {
        label(
            p,
            pos2(x(j), head.center().y),
            Align2::RIGHT_CENTER,
            title,
            12.5,
            MUTED,
        );
    }
    for (i, title) in ["频变阻抗（带限）", "恒参基准（时域）"].iter().enumerate() {
        let r = row(i + 1);
        let y = r.center().y;
        let color = if i == 0 { TEAL } else { BLUE };
        let point = if i == 0 {
            Some([c.phase_deg, c.rms_a, c.peak_a])
        } else {
            c.reference
                .as_ref()
                .map(|b| [b.phase_deg, b.rms_a, b.peak_a])
        };
        label(
            p,
            pos2(left + 30., y),
            Align2::LEFT_CENTER,
            title,
            13.,
            if point.is_some() { color } else { MUTED },
        );
        if let Some(values) = point {
            key(p, pos2(left, y), i == 1);
            for (j, value) in values.into_iter().enumerate() {
                let ink = if j == 2 && value > c.peak_limit_a {
                    WARN
                } else {
                    color
                };
                label(
                    p,
                    pos2(x(j), y),
                    Align2::RIGHT_CENTER,
                    number(value, if j == 0 { 3 } else { 2 }),
                    14.,
                    ink,
                );
            }
        } else {
            label(
                p,
                pos2(x(2), y),
                Align2::RIGHT_CENTER,
                "恒参工作点无可用解",
                13.,
                MUTED,
            );
        }
        line(p, r.left_bottom(), r.right_bottom(), BAR);
    }
}

// The SPS trace samples each switching interval separately. Interpolate on
// its original nonuniform time grid so the cursor follows the drawn segments.
fn reference_at(trace: &[(f64, f64)], t: f64) -> Option<f64> {
    let j = trace.partition_point(|&(time, _)| time <= t);
    if j == 0 {
        return trace.first().map(|p| p.1);
    }
    let (a, ia) = trace[j - 1];
    Some(match trace.get(j) {
        Some(&(b, ib)) => ia + (ib - ia) * (t - a) / (b - a),
        None => ia,
    })
}

fn waveform(ui: &Ui, p: &Painter, area: Rect, c: &Coupled, period: f64) {
    let plot = Rect::from_min_max(area.min + vec2(62., 12.), area.max - vec2(54., 49.));
    let peak = c
        .reference
        .as_ref()
        .map_or(c.peak_a, |b| c.peak_a.max(b.peak_a));
    // Include a nearby current limit without flattening small signals.
    let peak = peak.max(c.peak_limit_a.min(peak * 1.12)).max(1e-9);
    let increment = 10f64.powf((peak / 2.).log10().floor() - 1.);
    let extent = 2. * (peak * 0.53 / increment).ceil() * increment;
    let xy = |time: f64, current: f64| {
        plot.lerp_inside(vec2(
            (time / period) as f32,
            (0.5 - current / (2. * extent)) as f32,
        ))
    };
    p.rect_filled(plot, 0, WHITE);
    for j in 0..=4 {
        let f = f64::from(j) / 4.;
        let t = period * f;
        let a = (1. - 2. * f) * extent;
        let pos = xy(t, a);
        line(p, pos2(pos.x, plot.top()), pos2(pos.x, plot.bottom()), BAR);
        line(
            p,
            pos2(plot.left(), pos.y),
            pos2(plot.right(), pos.y),
            if j == 2 { BORDER } else { BAR },
        );
        label(
            p,
            pos2(plot.left() - 8., pos.y),
            Align2::RIGHT_CENTER,
            tick(a),
            12.,
            MUTED,
        );
        label(
            p,
            pos2(pos.x, plot.bottom() + 13.),
            Align2::CENTER_CENTER,
            tick(t),
            12.,
            MUTED,
        );
    }
    label(
        p,
        pos2(area.right() - 10., plot.bottom() + 13.),
        Align2::RIGHT_CENTER,
        "µs",
        12.,
        MUTED,
    );
    if c.peak_limit_a < extent {
        for limit in [-c.peak_limit_a, c.peak_limit_a] {
            p.extend(Shape::dashed_line(
                &[xy(0., limit), xy(period, limit)],
                (1., COPPER),
                6.,
                5.,
            ));
        }
    }
    if let Some(b) = &c.reference {
        let points: Vec<_> = b.trace.iter().map(|&(t, a)| xy(t, a)).collect();
        p.extend(Shape::dashed_line(&points, (1.8, BLUE), 6., 3.));
    }
    let n = plot.width().ceil() as usize;
    let points = (0..=n)
        .map(|j| {
            let fraction = j as f64 / n as f64;
            xy(fraction * period, c.current_a(fraction * TAU))
        })
        .collect();
    p.add(Shape::line(points, (2.1, TEAL)));
    let info = area.with_min_y(plot.bottom() + 22.).shrink2(vec2(14., 0.));
    let hit = ui
        .interact(plot, ui.id().with("coupled-period"), Sense::hover())
        .on_hover_cursor(CursorIcon::Crosshair);
    if let Some(pos) = hit.hover_pos() {
        let fraction = f64::from((pos.x - plot.left()) / plot.width()).clamp(0., 1.);
        let time = fraction * period;
        let amps = c.current_a(TAU * fraction);
        line(
            p,
            pos2(pos.x, plot.top()),
            pos2(pos.x, plot.bottom()),
            MUTED,
        );
        let at = |f| info.lerp_inside(vec2(f, 0.5));
        label(
            p,
            at(0.),
            Align2::LEFT_CENTER,
            format!("{} µs", number(time, 3)),
            13.,
            INK,
        );
        let sample = |f, a, color, reference| {
            p.circle(
                xy(time, a),
                if reference { 4.5 } else { 2.9 },
                WHITE,
                (1.8, color),
            );
            key(p, at(f), reference);
            label(
                p,
                at(f) + vec2(27., 0.),
                Align2::LEFT_CENTER,
                format!("{} A", number(a, 2)),
                13.,
                color,
            );
        };
        if let Some(a) = c
            .reference
            .as_ref()
            .and_then(|b| reference_at(&b.trace, time))
        {
            sample(0.48, a, BLUE, true);
            label(
                p,
                at(1.),
                Align2::RIGHT_CENTER,
                format!("ΔI  {} A", number(amps - a, 2)),
                13.,
                INK,
            );
        }
        sample(0.22, amps, TEAL, false);
    } else {
        label(
            p,
            info.left_center(),
            Align2::LEFT_CENTER,
            if c.reference.is_some() {
                "差异包含谐波截断误差"
            } else {
                "带限峰值仅代表所选谐波"
            },
            12.5,
            MUTED,
        );
        label(
            p,
            info.right_center(),
            Align2::RIGHT_CENTER,
            format!("峰值限值 ±{} A", tick(c.peak_limit_a)),
            12.5,
            COPPER,
        );
    }
}

fn harmonics(ui: &Ui, p: &Painter, area: Rect, o: &Output, c: &Coupled, selected: &mut usize) {
    let row_h = area.height() / (o.harmonics.len() + 1) as f32;
    let head = area.with_max_y(area.top() + row_h);
    let wide = area.width() >= 660.;
    let columns = if wide {
        [0.19, 0.34, 0.49, 0.64, 0.78, 1.]
    } else {
        [0.26, 0.445, 0.63, 0.815, 0., 1.]
    };
    let draw = |r: Rect, first: &str, values: [String; 6], color| {
        let content = r.shrink2(vec2(15., 0.));
        label(
            p,
            content.left_center(),
            Align2::LEFT_CENTER,
            first,
            13.,
            color,
        );
        for (j, v) in values.iter().enumerate() {
            if columns[j] > 0. {
                label(
                    p,
                    content.lerp_inside(vec2(columns[j], 0.5)),
                    Align2::RIGHT_CENTER,
                    v,
                    12.8,
                    color,
                );
            }
        }
    };
    p.rect_filled(head, 0, BAR);
    draw(
        head,
        "阶次",
        [
            "f (kHz)",
            "Rac (mΩ)",
            "Lσ (µH)",
            "RMS (A)",
            "电流相角 (°)",
            "铜损 W",
        ]
        .map(String::from),
        MUTED,
    );
    ui.interact(head, ui.id().with("impedance-units"), Sense::hover())
        .on_hover_text(tr(
            "绕组阻抗折算至原边，不含外接电阻和电感。电流相角以原边桥上升沿为正弦零点。",
        ));
    for (i, h) in o.harmonics.iter().enumerate() {
        let row = head.translate(vec2(0., (i + 1) as f32 * row_h));
        let hit = ui
            .interact(
                row,
                ui.id().with(("coupled-order", h.order)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if hit.clicked() {
            *selected = i;
        }
        if *selected == i {
            p.rect_filled(row, 0, MINT);
            p.rect_filled(row.with_max_x(row.left() + 3.), 0, TEAL);
        } else if hit.hovered() {
            p.rect_filled(row, 0, BG);
        }
        let [re, im] = c.currents_a[i];
        let angle = if h.rms_a > 0. {
            number(im.atan2(re).to_degrees(), 2)
        } else {
            "—".into()
        };
        draw(
            row,
            &format!("{} 次", h.order),
            [
                tick(h.frequency_hz * 1e-3),
                number(h.rac_mohm, 3),
                number(h.leakage_uh, 3),
                number(h.rms_a, 3),
                angle,
                number(h.loss_w, 2),
            ],
            if *selected == i { TEAL } else { INK },
        );
        let share = if o.loss_w > 0. {
            h.loss_w / o.loss_w
        } else {
            0.
        };
        if wide {
            let track = Rect::from_min_max(
                pos2(
                    row.left() + 15. + (row.width() - 30.) * columns[4] + 14.,
                    row.center().y - 2.,
                ),
                pos2(row.right() - 90., row.center().y + 2.),
            );
            p.rect_filled(track, 2, BORDER);
            p.rect_filled(
                track.with_max_x(track.left() + track.width() * share as f32),
                2,
                COPPER,
            );
        }
        line(p, row.left_bottom(), row.right_bottom(), BAR);
        hit.on_hover_text(format!(
            "{}\n{}",
            tr(format!("本阶占总铜损的 {:.2}%", share * 100.)),
            tr("点击查看本阶磁场与损耗")
        ));
    }
}

pub(super) fn show(ui: &mut Ui, area: Rect, o: &Output, selected: &mut usize) {
    let (Some(c), Some(first)) = (o.coupled.as_ref(), o.harmonics.first()) else {
        return;
    };
    let p = ui.painter_at(area);
    if area.width() < 440. || area.height() < 310. {
        crate::plots::empty(&p, area, "请加大视图区");
        return;
    }
    let row_h = (area.height() * 0.062).clamp(22., 34.);
    let summary = area.with_max_y(area.top() + row_h * 3.);
    let table = area.with_min_y(area.bottom() - row_h * (o.harmonics.len() + 1) as f32);
    let chart = Rect::from_min_max(summary.left_bottom(), table.right_top());
    p.rect_filled(area, 0, WHITE);
    comparison(&p, summary, c);
    waveform(ui, &p, chart, c, 1e6 / first.frequency_hz);
    harmonics(ui, &p, table, o, c, selected);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{self, Language};

    #[test]
    fn ordinary_winding_losses_keep_hundredths_of_a_watt() {
        assert_eq!(number(12519.5571084405, 2), "12519.56");
        assert_eq!(tick(0.), "0");
    }

    #[test]
    fn cursor_interpolates_the_actual_switching_intervals() {
        let samples = [(0., -5.), (0.5, 2.), (4., 9.)];
        assert_eq!(reference_at(&samples, 0.), Some(-5.));
        assert_eq!(reference_at(&samples, 0.25), Some(-1.5));
        assert_eq!(reference_at(&samples, 1.), Some(3.));
        assert_eq!(reference_at(&samples, 4.), Some(9.));
        assert_eq!(reference_at(&[], 1.), None);
    }

    #[test]
    fn compact_current_plot_supports_both_languages_and_harmonic_selection() {
        let mut project = crate::design::Project::default();
        let d = &mut project.design;
        d.winding.primary = wl_studio::winding::Conductor::Foil;
        d.np = 2;
        d.ns = 1;
        d.tp = 0.6;
        d.ts = 0.6;
        d.vin = 640.;
        d.khz = 10.;
        project.ac.coupled = true;
        project.ac.resolution = 2;
        project.ac.max_order = 7;
        let mut o = super::super::case(&project)
            .unwrap()
            .solve(|_, _, _, _| true, |_, _| {}, |_| {})
            .unwrap()
            .ac;
        assert!(o.coupled.as_ref().unwrap().reference.is_some());
        let ctx = Context::default();
        setup(&ctx);
        typography(&ctx, 14);
        let original = i18n::current();
        for baseline in [true, false] {
            if !baseline {
                o.coupled.as_mut().unwrap().reference = None;
            }
            for lang in [Language::English, Language::Chinese] {
                i18n::set(lang);
                for size in [vec2(470., 350.), vec2(660., 445.), vec2(950., 700.)] {
                    let area = Rect::from_min_size(Pos2::ZERO, size);
                    let mut selected = 0;
                    let mut frame = |events| {
                        ctx.run(
                            RawInput {
                                screen_rect: Some(area),
                                events,
                                ..Default::default()
                            },
                            |ctx| {
                                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                                    show(ui, area, &o, &mut selected);
                                });
                            },
                        )
                    };
                    let mut target = None;
                    for hover in [false, true] {
                        let events = if hover {
                            vec![Event::PointerMoved(area.lerp_inside(vec2(0.35, 0.4)))]
                        } else {
                            vec![Event::PointerGone]
                        };
                        let mut seen = vec![];
                        for s in frame(events).shapes {
                            if let Shape::Text(t) = s.shape {
                                let text = t.galley.text().to_owned();
                                let r = t.visual_bounding_rect();
                                if lang == Language::English {
                                    assert!(
                                        !text
                                            .chars()
                                            .any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)),
                                        "{text}"
                                    );
                                }
                                assert!(
                                    ctx.fonts(|f| f.has_glyphs(&FontId::proportional(13.), &text)),
                                    "missing glyph in {text}"
                                );
                                assert!(area.contains_rect(r), "{text} clipped at {size:?}");
                                for (name, bounds) in &seen {
                                    assert!(
                                        !r.intersects(*bounds),
                                        "{text} overlaps {name} at {size:?}"
                                    );
                                }
                                if text == tr("7 次") && r.left() < 30. {
                                    target = Some(r.center());
                                }
                                seen.push((text, r));
                            }
                        }
                        assert_eq!(
                            seen.iter().any(|(s, _)| s.starts_with("ΔI")),
                            baseline && hover
                        );
                    }
                    let pos = target.unwrap();
                    frame(vec![Event::PointerMoved(pos)]);
                    for pressed in [true, false] {
                        frame(vec![Event::PointerButton {
                            pos,
                            pressed,
                            button: PointerButton::Primary,
                            modifiers: Modifiers::NONE,
                        }]);
                    }
                    assert_eq!(selected, 3);
                }
            }
        }
        i18n::set(original);
    }
}
