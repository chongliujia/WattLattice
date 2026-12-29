//! DAB power sweep with AC impedance feedback. Fixed-parameter results on
//! the same rows are deliberately excluded, including their feasibility flags.
use super::{index, nearest, plot::pretty, position, ui::strip, Input, Output, Row, View};
use crate::{i18n::tr, plots::caption_width, theme::*};
use eframe::egui::*;

fn state(r: &Row, limit: f64) -> (&'static str, Color32) {
    let Some(a) = r.foil else {
        return ("功率不可达", MUTED);
    };
    match (a.peak_a > limit, a.peak_limit_sensitive) {
        (true, true) => ("超限 · 阶次跨限", WARN),
        (false, true) => ("限内 · 阶次跨限", COPPER),
        (true, false) => ("峰值超限", WARN),
        (false, false) => ("限值内", TEAL),
    }
}

fn value(v: f64) -> String {
    if v.abs() >= 1e5 || (v != 0. && v.abs() < 0.01) {
        format!("{v:.2e}")
    } else {
        format!("{v:.2}")
    }
}

fn slice(ui: &mut Ui, area: Rect, input: &Input, view: &mut View) -> usize {
    let [mut vin, mut vout, mut freq, d] = position(input, view.selected);
    let mut bar = strip(ui, area, false);
    let long = ["输入电压 (V)", "输出电压 (V)", "开关频率 (kHz)"];
    let names = if area.width() >= 700. {
        long
    } else {
        ["输入 V", "输出 V", "频率 kHz"]
    };
    let captions: f32 = names
        .iter()
        .map(|s| caption_width(bar.painter(), s, 14.))
        .sum();
    let width = ((bar.available_width() - captions - 42.) / 3.).clamp(78., 205.);
    for (j, values, chosen) in [
        (0, &input.vin_v, &mut vin),
        (1, &input.vout_v, &mut vout),
        (2, &input.frequency_khz, &mut freq),
    ] {
        bar.colored_label(MUTED, tr(names[j]));
        ComboBox::from_id_salt(("foil-slice", j))
            .width(width)
            .selected_text(pretty(values[*chosen]))
            .show_ui(&mut bar, |ui| {
                for (k, v) in values.iter().enumerate() {
                    ui.selectable_value(chosen, k, v.to_string());
                }
            })
            .response
            .on_hover_text(tr(long[j]));
    }
    let base = index(input, vin, vout, freq, 0);
    if view.selected != base + d {
        view.selected = base + d;
        view.locate = true;
    }
    base
}

struct Profile<'a> {
    rows: &'a [Row],
    x: Vec<f32>,
    limit: f64,
    selected: usize,
    cursor: usize,
}

const LEFT: f32 = 64.;
const RIGHT: f32 = 53.;

impl Profile<'_> {
    fn panel(&self, p: &Painter, area: Rect, peak: bool) {
        let (name, color, unit) = if peak {
            ("原边带限峰值 (A)", TEAL, "A")
        } else {
            ("窗口铜损 (W)", COPPER, "W")
        };
        let get = |r: &Row| r.foil.map(|a| if peak { a.peak_a } else { a.copper_w });
        let current = &self.rows[self.cursor];
        let title = area.left_top() + vec2(15., 14.);
        label(p, title, Align2::LEFT_CENTER, name, 13.5, INK);
        let reading = get(current).map_or_else(|| "—".into(), |v| format!("{} {unit}", value(v)));
        let ink = if peak && get(current).is_some_and(|a| a > self.limit) {
            WARN
        } else {
            color
        };
        label(
            p,
            title + vec2(caption_width(p, name, 13.5) + 12., 0.),
            Align2::LEFT_CENTER,
            reading,
            14.,
            ink,
        );
        let right = area.right_top() + vec2(-15., 14.);
        if peak {
            let caption = format!("限值 {} A", pretty(self.limit));
            let end = right - vec2(caption_width(p, &caption, 12.5) + 8., 0.);
            p.extend(Shape::dashed_line(
                &[end - vec2(21., 0.), end],
                (1.4, WARN),
                5.,
                3.,
            ));
            label(p, right, Align2::RIGHT_CENTER, caption, 12.5, WARN);
        } else {
            label(
                p,
                right,
                Align2::RIGHT_CENTER,
                format!("目标 {} kW", pretty(current.demand)),
                13.,
                MUTED,
            );
        }

        let g = Rect::from_min_max(area.min + vec2(LEFT, 32.), area.max - vec2(RIGHT, 8.));
        let max = self
            .rows
            .iter()
            .filter_map(get)
            .fold(if peak { self.limit } else { 0. }, f64::max)
            .max(1e-9);
        let step = 10f64.powf((max * 0.5).log10().floor() - 1.);
        let upper = (1.08 * max / step).ceil() * step;
        let y = |v: f64| g.bottom() - (v / upper) as f32 * g.height();
        let ticks = if g.height() >= 104. { 4 } else { 2 };
        for j in 0..=ticks {
            let v = upper * f64::from(j) / f64::from(ticks);
            let left = pos2(g.left(), y(v));
            line(
                p,
                left,
                pos2(g.right(), left.y),
                if j == 0 { BORDER } else { BAR },
            );
            label(
                p,
                left - vec2(8., 0.),
                Align2::RIGHT_CENTER,
                pretty(v),
                12.,
                MUTED,
            );
        }
        for (j, &x) in self.x.iter().enumerate() {
            let guide = if j == self.cursor {
                MUTED
            } else if j == self.selected {
                TEAL
            } else {
                BAR
            };
            line(p, pos2(x, g.top()), pos2(x, g.bottom()), guide);
        }
        if peak {
            let h = y(self.limit);
            p.extend(Shape::dashed_line(
                &[pos2(g.left(), h), pos2(g.right(), h)],
                (1.3, WARN),
                6.,
                4.,
            ));
        }
        // A missing solution must not register as zero or join disjoint segments.
        let mut prev = None;
        for (r, &x) in self.rows.iter().zip(&self.x) {
            let point = get(r).map(|v| pos2(x, y(v)));
            if let (Some(a), Some(b)) = (prev, point) {
                p.line_segment([a, b], (2., color));
            }
            prev = point;
        }
        for (j, r) in self.rows.iter().enumerate() {
            let Some(v) = get(r) else { continue };
            let pos = pos2(self.x[j], y(v));
            let ink = if peak && v > self.limit { WARN } else { color };
            if j == self.cursor || j == self.selected {
                p.circle(pos, 6.7, WHITE, (1., ink));
            }
            let fill = if j == self.selected { ink } else { WHITE };
            if peak && r.foil.is_some_and(|a| a.peak_limit_sensitive) {
                p.add(Shape::convex_polygon(
                    [Vec2::UP, Vec2::RIGHT, Vec2::DOWN, Vec2::LEFT]
                        .map(|v| pos + v * 4.8)
                        .to_vec(),
                    fill,
                    (2., WARN),
                ));
            } else {
                p.circle(pos, 3.5, fill, (1.8, ink));
            }
        }
    }

    fn ticks(&self, p: &Painter, area: Rect) {
        let last = self.x.len() - 1;
        let y = area.bottom() - 14.;
        let mut previous = f32::NEG_INFINITY;
        for (j, &x) in self.x.iter().enumerate() {
            if j != last && (x < previous + 67. || x > self.x[last] - 67.) {
                continue;
            }
            let mut tick = pretty(self.rows[j].demand);
            if self.rows[j].foil.is_none() {
                tick.push_str(" ×");
            }
            label(
                p,
                pos2(x, y),
                Align2::CENTER_CENTER,
                tick,
                12.,
                if j == self.cursor { TEAL } else { MUTED },
            );
            previous = x;
        }
        label(
            p,
            pos2(area.right() - 9., y),
            Align2::RIGHT_CENTER,
            "kW",
            12.,
            MUTED,
        );
    }
}

fn status_tip(hit: Response, r: &Row) {
    if let Some(a) = r.foil {
        if a.peak_limit_sensitive {
            hit.on_hover_text(tr("不同阶次的峰值跨过限值，请复核波形。"));
        }
    } else {
        hit.on_hover_text(tr("频变阻抗模型无法达到该目标功率。"));
    }
}

fn curves(
    ui: &Ui,
    area: Rect,
    rows: &[Row],
    input: &Input,
    limit: f64,
    selected: usize,
) -> Option<usize> {
    let p = ui.painter_at(area);
    let g = area
        .shrink2(vec2(0., 1.))
        .with_min_x(area.left() + LEFT)
        .with_max_x(area.right() - RIGHT);
    let first = rows[0].demand;
    let span = rows[rows.len() - 1].demand - first;
    let x = rows
        .iter()
        .map(|r| {
            if span == 0. {
                g.center().x
            } else {
                g.left() + ((r.demand - first) / span) as f32 * g.width()
            }
        })
        .collect();
    let hit = ui
        .interact(
            g.expand2(vec2(8., 0.)),
            ui.id().with("power-curves"),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::Crosshair);
    let cursor = hit.hover_pos().map_or(selected, |pt| {
        nearest(
            &input.demand,
            first + f64::from((pt.x - g.left()) / g.width()) * span,
        )
    });
    let profile = Profile {
        rows,
        x,
        limit,
        selected,
        cursor,
    };
    if rows.iter().all(|r| r.foil.is_none()) {
        crate::plots::empty(&p, area, "此切片没有可达的目标功率");
    } else {
        let split = area.center().y - 12.;
        profile.panel(&p, area.with_max_y(split), true);
        profile.panel(
            &p,
            area.with_min_y(split).with_max_y(area.bottom() - 24.),
            false,
        );
    }
    profile.ticks(&p, area);
    let clicked = hit.clicked();
    status_tip(hit, &rows[cursor]);
    clicked.then_some(cursor)
}

fn table(
    ui: &mut Ui,
    area: Rect,
    rows: &[Row],
    limit: f64,
    row_h: f32,
    base: usize,
    view: &mut View,
) {
    let head = area.with_max_y(area.top() + row_h);
    let columns = [0.135, 0.285, 0.435, 0.585, 0.75, 1.];
    let draw = |p: &Painter, rect: Rect, j: usize, text: &str, color| {
        let pos = rect
            .shrink2(vec2(13., 0.))
            .lerp_inside(vec2(columns[j], 0.5));
        label(p, pos, Align2::RIGHT_CENTER, text, 12.5, color);
    };
    let p = ui.painter_at(head);
    p.rect_filled(head, 0, BAR);
    for (j, title) in [
        "目标 kW",
        "移相 °",
        "峰值 A",
        "RMS (A)",
        "铜损 W",
        "带限判定",
    ]
    .iter()
    .enumerate()
    {
        draw(&p, head, j, title, MUTED);
    }
    ui.interact(head, ui.id().with("foil-check"), Sense::hover())
        .on_hover_text(tr(
            "比较各谐波截断阶次的峰值。菱形表示改变阶次后超限判断会发生变化。",
        ));
    let body = area.with_min_y(head.bottom());
    let mut list = ui.new_child(UiBuilder::new().id_salt("foil-rows").max_rect(body));
    list.set_clip_rect(body);
    list.spacing_mut().item_spacing = Vec2::ZERO;
    let mut scroll = ScrollArea::vertical()
        .id_salt("points")
        .max_height(body.height());
    if std::mem::take(&mut view.locate) {
        scroll = scroll.vertical_scroll_offset(
            ((view.selected - base) as f32 * row_h - body.height() * 0.4).max(0.),
        );
    }
    scroll.show_rows(&mut list, row_h, rows.len(), |ui, range| {
        for j in range {
            let r = &rows[j];
            let (rect, hit) =
                ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
            let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
            if hit.clicked() {
                view.selected = base + j;
            }
            let p = ui.painter();
            if view.selected == base + j {
                p.rect_filled(rect, 0, MINT);
                p.rect_filled(rect.with_max_x(rect.left() + 3.), 0, TEAL);
            } else if hit.hovered() {
                p.rect_filled(rect, 0, BG);
            }
            let (text, color) = state(r, limit);
            draw(p, rect, 0, &pretty(r.demand), INK);
            if let Some(a) = r.foil {
                let ink = if a.peak_a > limit { WARN } else { INK };
                draw(p, rect, 1, &format!("{:.3}", a.phase_deg), INK);
                draw(p, rect, 2, &value(a.peak_a), ink);
                draw(p, rect, 3, &value(a.rms_a), INK);
                draw(p, rect, 4, &value(a.copper_w), INK);
            } else {
                for k in 1..=4 {
                    draw(p, rect, k, "—", MUTED);
                }
            }
            draw(p, rect, 5, text, color);
            line(p, rect.left_bottom(), rect.right_bottom(), BAR);
            status_tip(hit, r);
        }
    });
}

pub(super) fn show(ui: &mut Ui, area: Rect, input: &Input, out: &Output, view: &mut View) {
    let mut child = ui.new_child(UiBuilder::new().max_rect(area).id_salt("foil-sweep"));
    child.set_clip_rect(area);
    let ui = &mut child;
    let top = area.with_max_y(area.top() + 42.);
    let base = slice(ui, top, input, view);
    let rows = &out.rows[base..base + input.demand.len()];
    let body = area.with_min_y(top.bottom());
    let row_h = (area.height() * 0.054).clamp(24., 32.);
    let visible = ((body.height() * 0.46 / row_h).floor() as usize)
        .saturating_sub(1)
        .clamp(1, rows.len());
    let table_top = body.bottom() - row_h * (visible + 1) as f32;
    let p = ui.painter_at(top);
    line(&p, top.left_bottom(), top.right_bottom(), BORDER);
    if let Some(j) = curves(
        ui,
        body.with_max_y(table_top),
        rows,
        input,
        out.peak_limit_a,
        view.selected - base,
    ) {
        view.selected = base + j;
        view.locate = true;
    }
    table(
        ui,
        body.with_min_y(table_top),
        rows,
        out.peak_limit_a,
        row_h,
        base,
        view,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{self, Language};

    #[test]
    fn foil_selection_preserves_slice_and_shows_coupled_status_in_both_languages() {
        let mut project = crate::design::Project::default();
        project.ac.max_order = 1;
        project.ac.resolution = 2;
        project.sweep_settings.foil = true;
        project.sweep_settings.power =
            Some(["720,800", "288,320", "45,50", "25,50,75,100,125,150"].map(String::from));
        let input = super::super::request(&project).unwrap();
        let mut out = input.solve(|_, _| true).unwrap();
        let base = index(&input, 1, 1, 1, 0);
        // Deliberately give the same baseline row different coupled outcomes.
        let sample = out.rows[base].foil.unwrap();
        for (j, r) in out.rows[base..].iter_mut().enumerate() {
            let mut a = sample;
            a.copper_w = 12519.56;
            a.peak_a = out.peak_limit_a + j as f64 - 2.;
            a.peak_limit_sensitive = matches!(j, 2 | 3);
            r.foil = (j != 1).then_some(a);
            r.status = "PASS".into();
        }
        let ctx = Context::default();
        setup(&ctx);
        typography(&ctx, 14);
        let original = i18n::current();
        for lang in [Language::English, Language::Chinese] {
            i18n::set(lang);
            for size in [vec2(490., 412.), vec2(700., 540.), vec2(900., 720.)] {
                let area = Rect::from_min_size(Pos2::ZERO, size);
                let mut view = View {
                    foil: true,
                    selected: base + 3,
                    ..Default::default()
                };
                let frame = |events, view: &mut View| {
                    ctx.run(
                        RawInput {
                            screen_rect: Some(area),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                                show(ui, area, &input, &out, view);
                            });
                        },
                    )
                };
                let mut seen = vec![];
                for s in frame(vec![Event::PointerGone], &mut view).shapes {
                    if let Shape::Text(t) = s.shape {
                        let text = t.galley.text().to_owned();
                        let r = t.visual_bounding_rect();
                        if lang == Language::English {
                            assert!(
                                !text.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)),
                                "{text}"
                            );
                        }
                        assert!(
                            ctx.fonts(|f| f.has_glyphs(&FontId::proportional(13.), &text)),
                            "missing glyph in {text}"
                        );
                        assert!(area.contains_rect(r), "{text} clipped at {size:?}: {r:?}");
                        for (other, bounds) in &seen {
                            assert!(
                                !r.intersects(*bounds),
                                "{text} overlaps {other} at {size:?}"
                            );
                        }
                        seen.push((text, r));
                    }
                }
                for text in [
                    "12519.56",
                    "限值内",
                    "限内 · 阶次跨限",
                    "超限 · 阶次跨限",
                    "峰值超限",
                ] {
                    assert!(seen.iter().any(|(s, _)| s == &tr(text)), "{text}");
                }
                let missing = seen
                    .iter()
                    .find(|(s, _)| s == &tr("功率不可达"))
                    .unwrap()
                    .1
                    .center();
                for (pos, j) in [(missing, 1), (pos2(65., 94.), 0)] {
                    frame(vec![Event::PointerMoved(pos)], &mut view);
                    for pressed in [true, false] {
                        frame(
                            vec![Event::PointerButton {
                                pos,
                                pressed,
                                button: PointerButton::Primary,
                                modifiers: Modifiers::NONE,
                            }],
                            &mut view,
                        );
                    }
                    assert_eq!(view.selected, base + j);
                    assert!(view.foil);
                }
            }
        }
        i18n::set(original);
    }
}
