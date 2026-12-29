//! Inspect the steady-state iteration separately from the final temperature map.
use crate::{i18n::tr, theme::*};
use eframe::egui::*;
use wl_studio::ac::FeedbackStep;

fn number(x: f64, digits: usize) -> String {
    if x == 0. {
        "0".into()
    } else if x.abs() >= 1e5 || x.abs() < 10f64.powi(-(digits as i32)) {
        format!("{x:.2e}")
    } else {
        format!("{x:.digits$}")
    }
}

struct Graph {
    head: Rect,
    plot: Rect,
    count: usize,
}

impl Graph {
    fn new(area: Rect, count: usize) -> Self {
        let head = area.with_max_y(area.top() + (area.height() * 0.16).clamp(24., 36.));
        let plot = Rect::from_min_max(
            head.left_bottom() + vec2(56., 7.),
            area.right_bottom() - vec2(21., 24.),
        );
        Self { head, plot, count }
    }

    fn x(&self, i: usize) -> f32 {
        if self.count == 1 {
            self.plot.center().x
        } else {
            lerp(self.plot.x_range(), i as f32 / (self.count - 1) as f32)
        }
    }

    fn probe(&self, hit: &Response) -> Option<usize> {
        let t = remap_clamp(hit.hover_pos()?.x, self.plot.x_range(), 0.0..=1.0);
        Some((t * (self.count - 1) as f32).round() as usize)
    }

    fn legend(&self, p: &Painter, u: f32, text: String, ink: Color32) {
        let mut at = self.head.shrink2(vec2(10., 0.)).lerp_inside(vec2(u, 0.5));
        if u > 0. {
            let end = at + vec2(12., 0.);
            if ink == TEAL || ink == MUTED {
                p.extend(Shape::dashed_line(&[at, end], (1.6, ink), 4., 3.));
            } else {
                p.line_segment([at, end], (2., ink));
            }
            at.x += 17.;
        }
        label(p, at, Align2::LEFT_CENTER, text, 12.5, ink);
    }

    fn grid_y(&self, p: &Painter, y: f32, text: String) {
        let left = pos2(self.plot.left(), y);
        line(p, left, pos2(self.plot.right(), y), BAR);
        label(
            p,
            left - vec2(7., 0.),
            Align2::RIGHT_CENTER,
            text,
            12.,
            MUTED,
        );
    }

    fn grid_x(&self, p: &Painter, active: usize) {
        let spacing = ((30. * (self.count - 1) as f32 / self.plot.width()).ceil() as usize).max(1);
        for i in 0..self.count {
            if i != active && (i % spacing != 0 || i.abs_diff(active) < spacing) {
                continue;
            }
            let pos = pos2(self.x(i), self.plot.bottom());
            line(
                p,
                pos,
                pos2(pos.x, self.plot.top()),
                if i == active { MUTED } else { BAR },
            );
            label(
                p,
                pos + vec2(0., 11.),
                Align2::CENTER_CENTER,
                i + 1,
                12.,
                if i == active { INK } else { MUTED },
            );
        }
    }

    fn trace(&self, p: &Painter, active: usize, ink: Color32, y: impl Fn(usize) -> f32) {
        let points: Vec<_> = (0..self.count).map(|i| pos2(self.x(i), y(i))).collect();
        // Different marker shapes keep nearly coincident residuals visible.
        if self.count > 1 {
            if ink == MUTED {
                p.extend(Shape::dashed_line(&points, (1.6, ink), 5., 3.));
            } else {
                p.add(Shape::line(points.clone(), (1.9, ink)));
            }
        }
        for (i, pt) in points.into_iter().enumerate() {
            if i != active && self.plot.width() < 9. * self.count as f32 {
                continue;
            }
            let r = if i == active { 4. } else { 2.5 };
            if ink == BLUE || ink == MUTED {
                let square = Rect::from_center_size(pt, Vec2::splat(2. * r + 2.));
                p.rect(square, 1, WHITE, (1.5, ink), StrokeKind::Middle);
            } else {
                p.circle(pt, r, if i == active { ink } else { WHITE }, (1.5, ink));
            }
        }
    }
}

const CRITERIA: &str = "匝差是逐匝均温与本轮电磁计算输入温度的最大绝对差。场差是相邻两轮温度场的最大节点温差，首轮相对环境温度。两者均应达到绿色区域。";

fn convergence(p: &Painter, g: &Graph, steps: &[FeedbackStep], tolerance_k: f64, k: usize) {
    let s = &steps[k];
    let wide = g.head.width() >= 660.;
    g.legend(p, 0., format!("第 {} 次迭代", k + 1), INK);
    let delta = |v: f64| number(v, if v >= 1. { 3 } else { 5 });
    let turn = delta(s.residual_k);
    let field = delta(s.field_change_k);
    g.legend(
        p,
        0.20,
        if wide {
            format!("逐匝残差 {turn} K")
        } else {
            format!("匝差 {turn} K")
        },
        COPPER,
    );
    g.legend(
        p,
        0.48,
        if wide {
            format!("温度场变化 {field} K")
        } else {
            format!("场差 {field} K")
        },
        BLUE,
    );
    g.legend(p, 0.76, format!("限值 {} K", number(tolerance_k, 3)), TEAL);
    let threshold = tolerance_k.log10();
    let mut low = (threshold - 1.).floor();
    let mut high = (threshold + 1.).ceil();
    let mut zero = false;
    for v in steps.iter().flat_map(|s| [s.residual_k, s.field_change_k]) {
        if v > 0. {
            low = low.min(v.log10().floor());
            high = high.max(v.log10().ceil());
        } else {
            zero = true;
        }
    }
    // A true zero has no log coordinate. Place it at the lower bound and
    // retain its exact value in the legend and history.
    let y = |v: f64| {
        lerp(
            g.plot.y_range(),
            ((high - v.max(low)) / (high - low)) as f32,
        )
    };
    let limit = g.plot.with_min_y(y(threshold));
    p.rect_filled(limit, 0, MINT);
    let stride = (18. * (high - low) / f64::from(g.plot.height())).ceil() as usize;
    for e in (low as i32..=high as i32).step_by(stride) {
        let sign = if zero && e == low as i32 { "≤" } else { "" };
        g.grid_y(p, y(f64::from(e)), format!("{sign}1e{e}"));
    }
    g.grid_x(p, k);
    p.extend(Shape::dashed_line(
        &[limit.left_top(), limit.right_top()],
        (1.5, TEAL),
        5.,
        3.,
    ));
    g.trace(p, k, BLUE, |i| y(steps[i].field_change_k.log10()));
    g.trace(p, k, COPPER, |i| y(steps[i].residual_k.log10()));
}

fn temperatures(
    ui: &Ui,
    p: &Painter,
    area: Rect,
    steps: &[FeedbackStep],
    k: usize,
    primary: &[bool],
) {
    let s = &steps[k];
    let g = Graph::new(area, s.turn_mean_c.len());
    ui.interact(g.head, ui.id().with("turn-means"), Sense::hover())
        .on_hover_text(tr(
            "对照首轮和所选轮的逐匝平均温度。P、S 分别为原、副边匝号，# 为全局匝号。悬停查看各匝温度和铜损，默认显示均温最高的匝。",
        ));
    let hit = ui
        .interact(
            g.plot.expand(5.),
            ui.id().with("turn-probe"),
            Sense::hover(),
        )
        .on_hover_cursor(CursorIcon::Crosshair);
    let turn = g.probe(&hit).unwrap_or_else(|| {
        (0..g.count)
            .max_by(|&a, &b| s.turn_mean_c[a].total_cmp(&s.turn_mean_c[b]))
            .unwrap()
    });
    let name = if let Some(&winding) = primary.get(turn) {
        let n = primary[..=turn].iter().filter(|&&p| p == winding).count();
        format!("{}{n} · #{}", if winding { "P" } else { "S" }, turn + 1)
    } else {
        tr(format!("第 {} 匝", turn + 1))
    };
    let watts = s.turn_loss_w[turn];
    let loss = number(watts, if watts >= 1e3 { 1 } else { 3 });
    g.legend(p, 0., format!("{name}    {loss} W"), INK);
    let wide = g.head.width() >= 660.;
    if k > 0 {
        let mean = steps[0].turn_mean_c[turn];
        g.legend(
            p,
            0.34,
            if wide {
                format!("首轮均温 {mean:.3} °C")
            } else {
                format!("首轮 {mean:.3} °C")
            },
            MUTED,
        );
    }
    let mean = s.turn_mean_c[turn];
    g.legend(
        p,
        0.65,
        if wide {
            format!("第 {} 轮均温 {mean:.3} °C", k + 1)
        } else {
            format!("第 {} 轮 {mean:.3} °C", k + 1)
        },
        COPPER,
    );
    // Keep the temperature axis fixed as the pointer sweeps through iterations.
    let (min, max) = steps
        .iter()
        .flat_map(|s| &s.turn_mean_c)
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &t| {
            (a.min(t), b.max(t))
        });
    let margin = ((max - min) * 0.08).max(0.005);
    let (low, high) = (min - margin, max + margin);
    let y = |v| lerp(g.plot.y_range(), ((high - v) / (high - low)) as f32);
    let n = (g.plot.height() / 37.).clamp(1., 5.) as usize;
    for i in 0..=n {
        let v = low + (high - low) * (i as f64 / n as f64);
        let digits = if high - low > 1. { 1 } else { 3 };
        g.grid_y(p, y(v), format!("{v:.digits$}"));
    }
    g.grid_x(p, turn);
    if k > 0 {
        g.trace(p, turn, MUTED, |i| y(steps[0].turn_mean_c[i]));
    }
    g.trace(p, turn, COPPER, |i| y(s.turn_mean_c[i]));
}

fn history(
    ui: &mut Ui,
    p: &Painter,
    area: Rect,
    steps: &[FeedbackStep],
    h: f32,
    k: &mut usize,
    id: Id,
) {
    let heading = area.with_max_y(area.top() + h);
    p.rect_filled(heading, 0, BAR);
    let columns = if area.width() >= 680. && steps[0].phase_deg.is_some() {
        [0.20, 0.33, 0.46, 0.59, 0.72, 0.86, 1.]
    } else if area.width() >= 520. {
        [0.24, 0.43, 0.62, 0., 0., 0.81, 1.]
    } else {
        [0.30, 0.53, 0., 0., 0., 0.76, 1.]
    };
    let row = |p: &Painter, r: Rect, name: &str, values: [String; 7], ink| {
        let inner = r.shrink2(vec2(13., 0.));
        label(p, inner.left_center(), Align2::LEFT_CENTER, name, 12.5, ink);
        for (x, v) in columns.into_iter().zip(values) {
            if x != 0. {
                label(
                    p,
                    inner.lerp_inside(vec2(x, 0.5)),
                    Align2::RIGHT_CENTER,
                    v,
                    12.5,
                    ink,
                );
            }
        }
    };
    row(
        p,
        heading,
        "迭代步",
        [
            "热点 °C",
            "铜损 W",
            "RMS (A)",
            "移相 °",
            "峰值 A",
            "匝差 K",
            "场差 K",
        ]
        .map(String::from),
        MUTED,
    );
    ui.interact(heading, ui.id().with("feedback-table"), Sense::hover())
        .on_hover_text(tr(CRITERIA));
    let body = area.with_min_y(heading.bottom());
    let mut list = ui.new_child(UiBuilder::new().max_rect(body).id_salt("feedback-steps"));
    list.set_clip_rect(body.intersect(ui.clip_rect()));
    list.spacing_mut().item_spacing = Vec2::ZERO;
    let mut scroll = ScrollArea::vertical();
    if !ui.rect_contains_pointer(area) {
        // Follow the chart probe even in short windows. Inside the table the
        // user can scroll freely, without the preview moving the row under it.
        let count = (body.height() / h).round() as usize;
        let first = k
            .saturating_sub(count / 2)
            .min(steps.len().saturating_sub(count));
        scroll = scroll.vertical_scroll_offset(first as f32 * h);
    }
    scroll.show_rows(&mut list, h, steps.len(), |ui, range| {
        let mut visible = Vec::with_capacity(range.len());
        for i in range {
            let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
            let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
            if hit.hovered() {
                *k = i;
                if hit.clicked() {
                    select(ui, id, i, steps.len() - 1);
                }
            }
            visible.push((i, r));
        }
        for (i, r) in visible {
            let s = &steps[i];
            let ink = if i == *k {
                ui.painter().rect_filled(r, 0, MINT);
                TEAL
            } else {
                INK
            };
            row(
                ui.painter(),
                r,
                &(i + 1).to_string(),
                [
                    number(s.peak_c, 3),
                    number(s.loss_w, 3),
                    number(s.rms_a, 2),
                    s.phase_deg.map(|v| number(v, 3)).unwrap_or_default(),
                    s.peak_a.map(|v| number(v, 2)).unwrap_or_default(),
                    number(s.residual_k, 5),
                    number(s.field_change_k, 5),
                ],
                ink,
            );
            line(ui.painter(), r.left_bottom(), r.right_bottom(), BAR);
        }
    });
}

fn select(ui: &Ui, id: Id, i: usize, last: usize) {
    ui.data_mut(|d| {
        let next = if d.get_temp::<usize>(id) == Some(i) {
            last
        } else {
            i
        };
        d.insert_temp(id, next);
    });
}

pub(super) fn show(
    ui: &mut Ui,
    area: Rect,
    steps: &[FeedbackStep],
    tolerance_k: f64,
    primary: &[bool],
) {
    let p = ui.painter_at(area);
    if area.width() < 435.
        || area.height() < 310.
        || steps.is_empty()
        || steps[0].turn_mean_c.is_empty()
    {
        crate::plots::empty(&p, area, "请加大视图区");
        return;
    }
    p.rect_filled(area, 0, WHITE);
    let h = (area.height() * 0.042).clamp(22., 31.);
    let rows = ((area.height() * 0.34 / h) as usize - 1).clamp(1, steps.len());
    let table = area.with_min_y(area.bottom() - h * (rows + 1) as f32);
    let top = area.with_max_y(area.top() + (table.top() - area.top()) * 0.54);
    let middle = Rect::from_min_max(top.left_bottom(), table.right_top());
    line(&p, top.left_bottom(), top.right_bottom(), BORDER);
    let g = Graph::new(top, steps.len());
    let last = steps.len() - 1;
    let id = ui
        .id()
        .with(("feedback-step", last, steps[last].loss_w.to_bits()));
    let mut k = ui.data(|d| d.get_temp::<usize>(id)).unwrap_or(last);
    ui.interact(g.head, ui.id().with("feedback-readout"), Sense::hover())
        .on_hover_text(format!(
            "{}\n{}",
            tr(CRITERIA),
            tr("横轴为稳态求解迭代步。悬停预览，点击选定，再次点击恢复末轮。")
        ));
    let hit = ui
        .interact(
            g.plot.expand(5.),
            ui.id().with("feedback-chart"),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::Crosshair);
    if let Some(i) = g.probe(&hit) {
        k = i;
        if hit.clicked() {
            select(ui, id, i, last);
        }
    }
    history(ui, &p, table, steps, h, &mut k, id);
    convergence(&p, &g, steps, tolerance_k, k);
    temperatures(ui, &p, middle, steps, k, primary);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{self, Language};
    use wl_studio::ac::Feedback;

    fn sample(n: usize, turns: usize) -> Feedback {
        let steps = (0..n)
            .map(|i| {
                let residual = if i + 1 == n {
                    0.
                } else {
                    130. * 0.11f64.powi(i as i32)
                };
                let mean = |t: usize| 155. + (t + i) as f64 * 0.1;
                FeedbackStep {
                    turn_temperature_c: (0..turns).map(|t| mean(t) - residual).collect(),
                    turn_mean_c: (0..turns).map(mean).collect(),
                    turn_loss_w: vec![12835.5; turns],
                    residual_k: residual,
                    field_change_k: if i + 1 == n { 0.00062 } else { residual + 0.01 },
                    peak_c: 171. + i as f64 * 0.1,
                    loss_w: turns as f64 * 12835.5,
                    dc_w: 0.,
                    rms_a: 1285.5,
                    phase_deg: Some(42.746),
                    peak_a: Some(2495.75),
                }
            })
            .collect();
        Feedback {
            steps,
            turn_temperature_c: vec![155.; turns],
            turn_conductivity_s_m: vec![4e7; turns],
            tolerance_k: 1e-3,
        }
    }

    fn frame(ctx: &Context, area: Rect, o: &Feedback, events: Vec<Event>) -> Vec<(String, Rect)> {
        let primary: Vec<_> = (0..o.turn_temperature_c.len())
            .map(|i| i % 2 == 0)
            .collect();
        let output = ctx.run(
            RawInput {
                screen_rect: Some(area),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| show(ui, area, &o.steps, o.tolerance_k, &primary));
            },
        );
        let mut labels = Vec::new();
        for shape in output.shapes {
            let Shape::Text(t) = shape.shape else {
                continue;
            };
            let r = t.visual_bounding_rect();
            if !shape.clip_rect.intersects(r) {
                continue;
            }
            let text = t.galley.text();
            if i18n::english() {
                assert!(
                    !text.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)),
                    "{text}"
                );
            }
            assert!(area.contains_rect(r), "{text} at {r:?} outside {area:?}");
            for (prev, bounds) in &labels {
                assert!(
                    !r.intersects(*bounds),
                    "{prev} and {text} overlap in {area:?}"
                );
            }
            labels.push((text.to_owned(), r));
        }
        labels
    }

    #[test]
    fn dual_residual_and_turn_readouts_fit_both_languages() {
        let ctx = Context::default();
        setup(&ctx);
        typography(&ctx, 14);
        let old = i18n::current();
        for language in [Language::English, Language::Chinese] {
            i18n::set(language);
            for (size, n, turns) in [
                (vec2(440., 315.), 32, 128),
                (vec2(440., 315.), 1, 1),
                (vec2(520., 360.), 7, 24),
                (vec2(680., 530.), 9, 16),
                (vec2(865., 740.), 6, 12),
            ] {
                let area = Rect::from_min_size(Pos2::ZERO, size);
                let report = sample(n, turns);
                let labels = frame(&ctx, area, &report, vec![Event::PointerGone]);
                let last_peak = format!("{:.3}", report.steps[n - 1].peak_c);
                assert!(labels.iter().any(|(s, _)| *s == last_peak));
                if turns == 128 {
                    assert!(labels.iter().any(|(s, _)| s.starts_with("S64 · #128 ")));
                }
                for expected in [
                    format!("第 {n} 次迭代"),
                    if size.x < 660. {
                        "匝差 0 K"
                    } else {
                        "逐匝残差 0 K"
                    }
                    .into(),
                    if size.x < 660. {
                        "场差 0.00062 K"
                    } else {
                        "温度场变化 0.00062 K"
                    }
                    .into(),
                    "限值 0.001 K".into(),
                ] {
                    assert!(
                        labels.iter().any(|(s, _)| *s == tr(&expected)),
                        "{expected}"
                    );
                }
                let labels = frame(
                    &ctx,
                    area,
                    &report,
                    vec![Event::PointerMoved(pos2(56., 54.))],
                );
                assert!(labels.iter().any(|(s, _)| *s == tr("第 1 次迭代")));
                assert!(labels.iter().any(|(s, _)| s == "171.000"));
            }
        }
        i18n::set(old);
    }

    #[test]
    fn table_selection_survives_moving_to_another_turn() {
        let ctx = Context::default();
        setup(&ctx);
        let o = sample(5, 12);
        let area = Rect::from_min_size(Pos2::ZERO, vec2(865., 740.));
        let labels = frame(&ctx, area, &o, vec![]);
        let button = labels
            .iter()
            .find(|(s, _)| s == "171.100")
            .unwrap()
            .1
            .center();
        let click = |pressed| Event::PointerButton {
            pos: button,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let labels = frame(
            &ctx,
            area,
            &o,
            vec![Event::PointerMoved(button), click(true), click(false)],
        );
        assert!(labels.iter().any(|(s, _)| *s == tr("第 2 次迭代")));
        let labels = frame(&ctx, area, &o, vec![Event::PointerMoved(pos2(56., 415.))]);
        assert!(labels.iter().any(|(s, _)| s.starts_with("P1 · #1 ")));
        assert!(labels
            .iter()
            .any(|(s, _)| *s == tr("第 2 轮均温 155.100 °C")));
        assert!(labels.iter().any(|(s, _)| *s == tr("首轮均温 155.000 °C")));
    }
}
