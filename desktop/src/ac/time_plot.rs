//! Physical-time probes for the backward-Euler thermal envelope. Each sample
//! owns its preceding interval, including the right endpoint.
use crate::{i18n::tr, theme::*};
use eframe::egui::*;
use wl_studio::ac::TimeStep;

const HOW_TO: &str = "瞬态图以秒为横轴。温度从环境温度起算，读数为每步末值。悬停可预览，单击曲线或表格锁定该步，再次单击恢复最新一步。";
const POWER: &str =
    "每段功率使用该步末值。铜损等于边界散热与储热功率之和。储热功率为负表示窗口正在释放热量。";
const ASSEMBLY_POWER: &str =
    "总热源为铜损与铁损之和，等于外表面散热与储热功率之和。负储热功率表示整体正在释放热量。";

fn number(x: f64) -> String {
    if x == 0. {
        "0".into()
    } else if !(0.001..1e6).contains(&x.abs()) {
        format!("{x:.2e}")
    } else {
        let digits = if x.abs() < 10. {
            3
        } else if x.abs() < 1000. {
            2
        } else if x.abs() < 10000. {
            1
        } else {
            0
        };
        if digits == 0 {
            return format!("{x:.0}");
        }
        format!("{x:.digits$}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .into()
    }
}

fn toggle(selected: &mut Option<usize>, k: usize) {
    *selected = (*selected != Some(k)).then_some(k);
}

struct Chart {
    header: Rect,
    plot: Rect,
    end_s: f64,
    low: f64,
    high: f64,
}

impl Chart {
    fn new(area: Rect, end_s: f64, min_pad: f64, values: impl Iterator<Item = f64>) -> Self {
        let header = area.with_max_y(area.top() + (area.height() * 0.15).clamp(24., 35.));
        let plot = Rect::from_min_max(
            header.left_bottom() + vec2(58., 8.),
            area.right_bottom() - vec2(37., 23.),
        );
        let (low, high) = values.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(v), hi.max(v))
        });
        let pad = ((high - low) * 0.06).max(min_pad);
        Self {
            header,
            plot,
            end_s,
            low: low - pad,
            high: high + pad,
        }
    }
    fn x(&self, time: f64) -> f32 {
        lerp(self.plot.x_range(), (time / self.end_s) as f32)
    }
    fn y(&self, value: f64) -> f32 {
        lerp(
            self.plot.y_range(),
            ((self.high - value) / (self.high - self.low)) as f32,
        )
    }
    fn legend(&self, p: &Painter, fraction: f32, text: String, color: Color32) {
        let mut at = self
            .header
            .shrink2(vec2(10., 0.))
            .lerp_inside(vec2(fraction, 0.5));
        if color != INK {
            let end = at + vec2(12., 0.);
            if color == TEAL {
                p.extend(Shape::dashed_line(&[at, end], (1.7, color), 4., 3.));
            } else {
                p.line_segment([at, end], (2., color));
            }
            at.x += 16.;
        }
        label(p, at, Align2::LEFT_CENTER, text, 12.5, color);
    }
    fn probe(
        &self,
        ui: &Ui,
        lane: &str,
        steps: &[TimeStep],
        selected: &mut Option<usize>,
    ) -> Option<usize> {
        let hit = ui
            .interact(self.plot.expand(4.), ui.id().with(lane), Sense::click())
            .on_hover_cursor(CursorIcon::Crosshair);
        let x = hit.hover_pos()?.x;
        let i = steps
            .partition_point(|s| self.x(s.time_s) < x)
            .min(steps.len() - 1);
        if hit.clicked() {
            toggle(selected, i);
        }
        Some(i)
    }
    fn grid(&self, p: &Painter, steps: &[TimeStep], k: usize) {
        let area = self.plot;
        let end = self.x(steps[k].time_s);
        let start = if k == 0 {
            area.left()
        } else {
            self.x(steps[k - 1].time_s)
        };
        p.rect_filled(area.with_min_x(start).with_max_x(end), 0, BG);
        let stride = ((steps.len() as f32 * 74. / area.width()).ceil() as usize).max(1);
        // Leave room for the active time even when it falls between ticks.
        let mut last = f32::NEG_INFINITY;
        for i in 0..=steps.len() {
            let time = if i == 0 { 0. } else { steps[i - 1].time_s };
            let x = self.x(time);
            let active = i == k + 1;
            if !active && (i % stride != 0 || (x - end).abs() < 68. || x - last < 68.) {
                continue;
            }
            let bottom = pos2(x, area.bottom());
            line(
                p,
                pos2(x, area.top()),
                bottom,
                if active { MUTED } else { BAR },
            );
            label(
                p,
                bottom + vec2(0., 12.),
                Align2::CENTER_CENTER,
                format!("{} s", number(time)),
                12.,
                if active { INK } else { MUTED },
            );
            last = x;
        }
        let target = (area.height() / 33.).clamp(2., 6.) as f64;
        let span = (self.high - self.low) / target;
        let base = 10f64.powf(span.log10().floor());
        let dy = [1., 2., 2.5, 5., 10.]
            .into_iter()
            .find(|v| v * base >= span)
            .unwrap_or(10.)
            * base;
        for i in (self.low / dy).ceil() as i64..=(self.high / dy).floor() as i64 {
            let value = i as f64 * dy;
            let y = self.y(value);
            line(
                p,
                pos2(area.left(), y),
                pos2(area.right(), y),
                if i == 0 { MUTED } else { BAR },
            );
            // The steps can differ by fractions of a milliwatt even when
            // the tick value itself exceeds one milliwatt.
            let tick = if dy < 0.001 && value != 0. {
                format!("{value:.2e}")
            } else {
                number(value)
            };
            label(
                p,
                pos2(area.left() - 6., y),
                Align2::RIGHT_CENTER,
                tick,
                12.,
                MUTED,
            );
        }
        for pair in steps.windows(2) {
            if pair[0].load_pct != pair[1].load_pct {
                let x = self.x(pair[0].time_s);
                p.extend(Shape::dashed_line(
                    &[pos2(x, area.top()), pos2(x, area.bottom())],
                    (1.5, TEAL),
                    4.,
                    4.,
                ));
            }
        }
    }

    fn loads(&self, p: &Painter, area: Rect, steps: &[TimeStep]) {
        label(
            p,
            pos2(self.plot.left() - 6., area.center().y),
            Align2::RIGHT_CENTER,
            "负载段",
            12.,
            MUTED,
        );
        let mut left = self.plot.left();
        for group in steps.chunk_by(|a, b| a.load_pct == b.load_pct) {
            let right = self.x(group.last().unwrap().time_s);
            let rect = area
                .with_min_x(left)
                .with_max_x(right)
                .shrink2(vec2(0., 2.));
            let load = group[0].load_pct;
            p.rect_filled(rect, 1, if load == 100. { MINT } else { BAR });
            if rect.width() > 54. {
                label(
                    p,
                    rect.center(),
                    Align2::CENTER_CENTER,
                    format!("{}%", number(load)),
                    12.,
                    if load == 100. { TEAL } else { INK },
                );
            }
            left = right;
        }
    }

    fn temperatures(&self, p: &Painter, steps: &[TimeStep], ambient: f64, k: usize) {
        let s = &steps[k];
        // Both x axes already mark the probed time. On narrow views give
        // the whole legend to the three temperature readouts.
        let compact = s.core.is_some() && self.header.width() < 600.;
        if !compact {
            self.legend(p, 0., format!("t = {} s", number(s.time_s)), INK);
        }
        let (peak_title, fractions) = if s.core.is_some() {
            (
                "铜箔峰值",
                if compact {
                    [0., 0.33, 0.67]
                } else {
                    [0.2, 0.46, 0.74]
                },
            )
        } else {
            ("热点", [0.30, 0.65, 0.])
        };
        self.legend(
            p,
            fractions[0],
            format!("{peak_title} {:.2} °C", s.peak_c),
            COPPER,
        );
        self.legend(
            p,
            fractions[1],
            format!("铜区均温 {:.2} °C", s.copper_mean_c),
            BLUE,
        );
        if let Some(core) = s.core {
            self.legend(
                p,
                fractions[2],
                format!("磁芯峰值 {:.2} °C", core.peak_c),
                TEAL,
            );
        }
        let draw = |color, field: fn(&TimeStep) -> Option<f64>| {
            let mut pts = Vec::with_capacity(steps.len() + 1);
            pts.push(pos2(self.plot.left(), self.y(ambient)));
            for step in steps {
                let Some(value) = field(step) else { return };
                pts.push(pos2(self.x(step.time_s), self.y(value)));
            }
            if color == TEAL {
                p.extend(Shape::dashed_line(&pts, (1.9, color), 6., 3.));
            } else {
                p.add(Shape::line(pts.clone(), (1.9, color)));
            }
            for (i, pt) in pts.into_iter().enumerate() {
                let current = i == k + 1;
                if !current && self.plot.width() < 10. * steps.len() as f32 {
                    continue;
                }
                let radius = if current { 4. } else { 2.3 };
                let fill = if current { color } else { WHITE };
                if color == COPPER {
                    p.circle(pt, radius, fill, (1.4, color));
                } else if color == TEAL {
                    let x = vec2(radius + 1., 0.);
                    let y = vec2(0., radius + 1.);
                    p.add(Shape::convex_polygon(
                        vec![pt - x, pt - y, pt + x, pt + y],
                        fill,
                        (1.4, color),
                    ));
                } else {
                    p.rect(
                        Rect::from_center_size(pt, Vec2::splat(radius * 2. + 1.)),
                        1,
                        fill,
                        (1.4, color),
                        StrokeKind::Middle,
                    );
                }
            }
        };
        draw(BLUE, |s| Some(s.copper_mean_c));
        draw(COPPER, |s| Some(s.peak_c));
        draw(TEAL, |s| s.core.map(|c| c.peak_c));
    }

    fn power(&self, p: &Painter, steps: &[TimeStep], k: usize) {
        let source = if steps[k].core.is_some() {
            "总热源"
        } else {
            "铜损"
        };
        for (fraction, name, color, field) in [
            (
                0.,
                source,
                COPPER,
                TimeStep::source_w as fn(&TimeStep) -> f64,
            ),
            (0.34, "散热功率", BLUE, |s: &TimeStep| s.outward_w),
            (0.67, "储热功率", TEAL, |s: &TimeStep| s.storage_w),
        ] {
            self.legend(
                p,
                fraction,
                format!("{name} {} W", number(field(&steps[k]))),
                color,
            );
            let mut points = Vec::with_capacity(2 * steps.len());
            let mut x = self.plot.left();
            for s in steps {
                let y = self.y(field(s));
                points.push(pos2(x, y));
                x = self.x(s.time_s);
                points.push(pos2(x, y));
            }
            p.circle_filled(points[2 * k + 1], 3.8, color);
            if color == TEAL {
                p.extend(Shape::dashed_line(&points, (1.9, color), 6., 3.));
            } else {
                p.add(Shape::line(points, (1.9, color)));
            }
        }
    }
}

fn history(
    ui: &mut Ui,
    area: Rect,
    steps: &[TimeStep],
    height: f32,
    k: &mut usize,
    selected: &mut Option<usize>,
) {
    let heading = area.with_max_y(area.top() + height);
    let body = area.with_min_y(heading.bottom());
    let core = steps[0].core.is_some();
    let available = area.width() - if core { 90. } else { 0. };
    let show_mean = available >= 605.;
    let show_load = available >= 510.;
    let show_energy = available >= 700.;
    let cols = [
        true,
        show_load,
        true,
        show_mean,
        core,
        true,
        true,
        true,
        show_energy,
    ];
    let count = cols.iter().filter(|v| **v).count() as f32;
    let row = |p: &Painter, r: Rect, text: [String; 9], color| {
        let inner = r.shrink2(vec2(14., 0.));
        let mut j = 0.;
        for (value, visible) in text.into_iter().zip(cols) {
            if visible {
                j += 1.;
                label(
                    p,
                    inner.lerp_inside(vec2(j / count, 0.5)),
                    Align2::RIGHT_CENTER,
                    value,
                    12.5,
                    color,
                );
            }
        }
    };
    ui.painter().rect_filled(heading, 0, BAR);
    row(
        ui.painter(),
        heading,
        [
            "时间 s",
            "负载 %",
            if core { "铜峰值 °C" } else { "热点 °C" },
            "铜均温 °C",
            "芯峰值 °C",
            if core { "总热源 W" } else { "铜损 W" },
            "散热 W",
            "储热 W",
            "储能 kJ",
        ]
        .map(String::from),
        MUTED,
    );
    let mut list = ui.new_child(UiBuilder::new().max_rect(body).id_salt("time-table"));
    list.set_clip_rect(body.intersect(ui.clip_rect()));
    list.spacing_mut().item_spacing = Vec2::ZERO;
    let mut scroll = ScrollArea::vertical();
    if !ui.rect_contains_pointer(area) {
        let rows = (body.height() / height).round() as usize;
        let first = k
            .saturating_sub(rows / 2)
            .min(steps.len().saturating_sub(rows));
        scroll = scroll.vertical_scroll_offset(first as f32 * height);
    }
    scroll.show_rows(&mut list, height, steps.len(), |ui, range| {
        let mut visible = Vec::with_capacity(range.len());
        for i in range {
            let (r, hit) =
                ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
            let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
            if hit.hover_pos().is_some() {
                *k = i;
            }
            if hit.clicked() {
                toggle(selected, i);
            }
            visible.push((i, r));
        }
        for (i, r) in visible {
            let p = ui.painter();
            let color = if i == *k {
                p.rect_filled(r, 0, MINT);
                TEAL
            } else {
                INK
            };
            if *selected == Some(i) {
                p.rect_filled(r.with_max_x(r.left() + 3.), 0, TEAL);
            }
            let s = &steps[i];
            row(
                p,
                r,
                [
                    s.time_s,
                    s.load_pct,
                    s.peak_c,
                    s.copper_mean_c,
                    s.core.map_or(0., |c| c.peak_c),
                    s.source_w(),
                    s.outward_w,
                    s.storage_w,
                    s.stored_j * 1e-3,
                ]
                .map(number),
                color,
            );
            line(p, r.left_bottom(), r.right_bottom(), BAR);
        }
    });
}

pub(super) fn show(
    ui: &mut Ui,
    area: Rect,
    steps: &[TimeStep],
    ambient_c: f64,
    selected: &mut Option<usize>,
) {
    let p = ui.painter_at(area);
    if selected.is_some_and(|k| k >= steps.len()) {
        *selected = None;
    }
    if steps.is_empty() || area.width() < 425. || area.height() < 310. {
        crate::plots::empty(&p, area, "请加大视图区");
        return;
    }
    p.rect_filled(area, 0, WHITE);
    let height = (area.height() * 0.043).clamp(22., 31.);
    let rows = ((area.height() * 0.32 / height) as usize - 1).clamp(1, steps.len());
    let table = area.with_min_y(area.bottom() - height * (rows + 1) as f32);
    let bar = area.with_max_y(area.top() + height);
    let upper = area
        .with_min_y(bar.bottom())
        .with_max_y((table.top() + bar.bottom()) * 0.5);
    let lower = Rect::from_min_max(upper.left_bottom(), table.right_top());
    let end = steps.last().unwrap().time_s;
    let temperature = Chart::new(
        upper,
        end,
        0.05, // Preserve distinct 0.01 °C ticks for very slow changes.
        std::iter::once(ambient_c).chain(steps.iter().flat_map(|s| {
            [s.peak_c, s.copper_mean_c]
                .into_iter()
                .chain(s.core.map(|c| c.peak_c))
        })),
    );
    let power = Chart::new(
        lower,
        end,
        f64::EPSILON,
        std::iter::once(0.).chain(
            steps
                .iter()
                .flat_map(|s| [s.source_w(), s.outward_w, s.storage_w]),
        ),
    );
    ui.interact(
        temperature.header,
        ui.id().with("temperature-units"),
        Sense::hover(),
    )
    .on_hover_text(tr(HOW_TO));
    ui.interact(power.header, ui.id().with("power-units"), Sense::hover())
        .on_hover_text(tr(if steps[0].core.is_some() {
            ASSEMBLY_POWER
        } else {
            POWER
        }));
    let mut k = temperature
        .probe(ui, "temperature-t", steps, selected)
        .or(power.probe(ui, "heat-t", steps, selected))
        .or(*selected)
        .unwrap_or(steps.len() - 1);
    history(ui, table, steps, height, &mut k, selected);
    temperature.loads(&p, bar, steps);
    temperature.grid(&p, steps, k);
    temperature.temperatures(&p, steps, ambient_c, k);
    line(&p, upper.left_bottom(), upper.right_bottom(), BORDER);
    power.grid(&p, steps, k);
    power.power(&p, steps, k);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{self, Language};

    fn sample(n: usize, dt: f64) -> Vec<TimeStep> {
        (1..=n)
            .map(|i| {
                let high = i <= n / 2;
                let storage_w = if high { 1234. } else { -720.5 };
                TimeStep {
                    time_s: dt * i as f64,
                    load_pct: if high { 150. } else { 100. },
                    copper_mean_c: 99.5 + i as f64 * 0.1,
                    peak_c: 110. + i as f64 * 0.1,
                    loss_w: 2000. + storage_w,
                    outward_w: 2000.,
                    storage_w,
                    stored_j: 20395.,
                    ..Default::default()
                }
            })
            .collect()
    }

    fn render(
        ctx: &Context,
        size: Vec2,
        steps: &[TimeStep],
        selected: &mut Option<usize>,
        events: Vec<Event>,
    ) -> Vec<(String, Rect)> {
        let area = Rect::from_min_size(Pos2::ZERO, size);
        let out = ctx.run(
            RawInput {
                screen_rect: Some(area),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| show(ui, area, steps, 25., selected));
            },
        );
        let mut labels = vec![];
        for shape in out.shapes {
            let Shape::Text(t) = shape.shape else {
                continue;
            };
            let rect = t.visual_bounding_rect();
            if !rect.intersects(shape.clip_rect) {
                continue;
            }
            let text = t.galley.text();
            if i18n::english() {
                assert!(
                    !text.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)),
                    "{text}"
                );
            }
            assert!(area.contains_rect(rect), "{text} {rect:?} outside {area:?}");
            for (other, r) in &labels {
                assert!(
                    !rect.intersects(*r),
                    "{other} {r:?} overlaps {text} {rect:?} in {area:?}"
                );
            }
            labels.push((text.to_owned(), rect));
        }
        labels
    }

    #[test]
    fn time_power_and_cooling_readouts_fit_both_languages() {
        let ctx = Context::default();
        setup(&ctx);
        typography(&ctx, 14);
        let old = i18n::current();
        for lang in [Language::English, Language::Chinese] {
            i18n::set(lang);
            for (w, h, n, dt) in [
                (425., 310., 1, 0.001),
                (425., 310., 120, 86400.),
                (510., 405., 6, 15.),
                (605., 515., 12, 10.),
                (700., 620., 120, 0.001),
                (865., 740., 12, 10.),
            ] {
                let steps = sample(n, dt);
                let mut selected = Some(n);
                let labels = render(
                    &ctx,
                    vec2(w, h),
                    &steps,
                    &mut selected,
                    vec![Event::PointerGone],
                );
                assert_eq!(selected, None);
                for expected in [
                    "100%".to_string(),
                    tr("储热功率 -720.5 W"),
                    format!("t = {} s", number(n as f64 * dt)),
                ] {
                    assert!(
                        labels.iter().any(|(s, _)| *s == expected),
                        "missing {expected}"
                    );
                }
                assert_eq!(labels.iter().any(|(s, _)| s == "150%"), n > 1);
            }
        }
        i18n::set(old);
    }

    #[test]
    fn core_peak_and_total_source_follow_the_probe_at_all_widths() {
        let ctx = Context::default();
        setup(&ctx);
        typography(&ctx, 14);
        let old = i18n::current();
        for lang in [Language::English, Language::Chinese] {
            i18n::set(lang);
            for (w, h, n, dt) in [
                (425., 310., 1, 0.001),
                (425., 310., 120, 86400.),
                (600., 405., 120, 86400.),
                (695., 515., 6, 10.),
                (790., 620., 12, 10.),
                (865., 740., 12, 10.),
            ] {
                let mut steps = sample(n, dt);
                for (i, s) in steps.iter_mut().enumerate() {
                    s.core = Some(wl_studio::heat::CoreStats {
                        peak_c: 160. + i as f64 * 0.1,
                        ..Default::default()
                    });
                    s.core_w = Some(6.);
                    s.outward_w += 6.;
                }
                for index in [0, n - 1] {
                    let labels = render(
                        &ctx,
                        vec2(w, h),
                        &steps,
                        &mut Some(index),
                        vec![Event::PointerGone],
                    );
                    let step = &steps[index];
                    for expected in [
                        tr(format!("磁芯峰值 {:.2} °C", 160. + index as f64 * 0.1)),
                        tr(format!("总热源 {} W", number(step.loss_w + 6.))),
                        tr("芯峰值 °C"),
                        tr("总热源 W"),
                    ] {
                        assert!(
                            labels.iter().any(|(s, _)| *s == expected),
                            "missing {expected}"
                        );
                    }
                    assert!(labels.iter().any(|(s, _)| *s == number(step.loss_w + 6.)));
                }
            }
        }
        i18n::set(old);
    }

    #[test]
    fn a_constant_load_near_ambient_keeps_power_signs_and_distinct_temperatures() {
        let ctx = Context::default();
        setup(&ctx);
        typography(&ctx, 14);
        let steps: Vec<_> = (1..=6)
            .map(|i| TimeStep {
                time_s: i as f64 * 0.001,
                load_pct: 100.,
                peak_c: 25.000_001,
                copper_mean_c: 25.000_000_1,
                loss_w: 1.2e-10,
                outward_w: 2.3e-10,
                storage_w: -1.1e-10,
                ..Default::default()
            })
            .collect();
        for size in [vec2(425., 310.), vec2(865., 740.)] {
            let labels = render(&ctx, size, &steps, &mut None, vec![]);
            assert!(labels.iter().any(|(s, _)| s.ends_with("-1.10e-10 W")));
            let mut ticks = std::collections::HashSet::new();
            for (s, r) in labels {
                if r.max.x <= 55. && r.top() < size.y * 0.35 && s.parse::<f64>().is_ok() {
                    assert!(ticks.insert(s.clone()), "repeated tick {s}");
                }
            }
        }
    }

    #[test]
    fn probe_uses_right_endpoint_and_selection_survives_hover() {
        let ctx = Context::default();
        setup(&ctx);
        let steps = sample(6, 10.);
        let mut selected = None;
        let frame = |selected: &mut Option<usize>, events| {
            render(&ctx, vec2(865., 740.), &steps, selected, events)
        };
        frame(&mut selected, vec![]);
        let click = |pos| {
            let mut events = vec![Event::PointerMoved(pos)];
            events.extend([true, false].map(|pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }));
            events
        };
        // Exactly at the load transition (30 s), the interval ending here still owns the sample.
        let edge = pos2(443., 145.);
        let labels = frame(&mut selected, click(edge));
        assert_eq!(selected, Some(2));
        assert!(labels.iter().any(|(s, _)| s == "t = 30 s"));
        let labels = frame(&mut selected, vec![Event::PointerMoved(pos2(444., 350.))]);
        assert_eq!(selected, Some(2));
        assert!(labels.iter().any(|(s, _)| s == "t = 40 s"));
        let labels = frame(&mut selected, vec![Event::PointerGone]);
        assert!(labels.iter().any(|(s, _)| s == "t = 30 s"));
        let row = labels
            .iter()
            .find(|(s, _)| s == "110.3")
            .unwrap()
            .1
            .center();
        frame(&mut selected, click(row));
        assert_eq!(selected, None);
        let labels = frame(&mut selected, vec![Event::PointerGone]);
        assert!(labels.iter().any(|(s, _)| s == "t = 60 s"));
    }
}
