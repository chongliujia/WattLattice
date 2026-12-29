//! Steady-state heat flow plus a linked trace of the nonlinear solver iterations.
use crate::{i18n::tr, theme::*};
use eframe::egui::*;
use wl_studio::thermal::{Output, Step};

fn number(x: f64, digits: usize) -> String {
    if x == 0. {
        "0".into()
    } else if x.abs() >= 1e5 || x.abs() < 10f64.powi(-(digits as i32)) {
        format!("{x:.2e}")
    } else {
        format!("{x:.digits$}")
    }
}

/// Conductive path with a resistor symbol and a signed flow arrow. The
/// winding and core can exchange heat in either direction.
fn path(p: &Painter, start: Pos2, end: Pos2, watts: f64, resistance: f64, color: Color32) {
    let (from, to) = if watts < 0. {
        (end, start)
    } else {
        (start, end)
    };
    let center = start.lerp(end, 0.5);
    let dir = (to - from).normalized();
    let length = from.distance(to);
    let half = (length * 0.22).clamp(6., 21.);
    let across = dir.rot90() * (half * 0.43).clamp(3., 5.);
    let mut vertices = vec![from, center - dir * half];
    for j in 0..6 {
        let offset = if j % 2 == 0 { across } else { -across };
        vertices.push(center + dir * ((2. * j as f32 - 5.) * half / 6.) + offset);
    }
    vertices.extend([center + dir * half, to]);
    p.add(Shape::line(vertices, (1.6, color)));
    if watts != 0. {
        let apex = to - dir * 2.;
        let tail = apex - dir * 7.;
        let wing = dir.rot90() * 3.8;
        p.add(Shape::convex_polygon(
            vec![apex, tail + wing, tail - wing],
            color,
            Stroke::NONE,
        ));
    }
    let power = format!("{} W", number(watts.abs(), 2));
    let resistance = format!("{} mK/W", number(resistance, 2));
    if start.y == end.y {
        label(
            p,
            center - vec2(0., 17.),
            Align2::CENTER_CENTER,
            power,
            13.5,
            color,
        );
        label(
            p,
            center + vec2(0., 17.),
            Align2::CENTER_CENTER,
            resistance,
            12.5,
            MUTED,
        );
    } else {
        let (left, right) = if color == COPPER {
            ((power, color), (resistance, MUTED))
        } else {
            ((resistance, MUTED), (power, color))
        };
        label(
            p,
            center - vec2(12., 0.),
            Align2::RIGHT_CENTER,
            left.0,
            13.,
            left.1,
        );
        label(
            p,
            center + vec2(12., 0.),
            Align2::LEFT_CENTER,
            right.0,
            13.,
            right.1,
        );
    }
}

fn node(p: &Painter, r: Rect, title: &str, celsius: f64, watts: f64, color: Color32) {
    let fill = if color == COPPER {
        rgb(0xfff4e9)
    } else {
        rgb(0xeaf3fa)
    };
    p.rect_filled(r, 4, fill);
    p.rect_stroke(r, 4, (1., color), StrokeKind::Inside);
    let at = |y| r.lerp_inside(vec2(0.5, y));
    label(p, at(0.19), Align2::CENTER_CENTER, title, 13., INK);
    label(
        p,
        at(0.50),
        Align2::CENTER_CENTER,
        format!("{} °C", number(celsius, 2)),
        (r.height() * 0.30).clamp(16., 23.),
        color,
    );
    label(
        p,
        at(0.81),
        Align2::CENTER_CENTER,
        format!("+{} W", number(watts, 2)),
        13.,
        INK,
    );
}

fn network(ui: &Ui, p: &Painter, area: Rect, o: &Output) {
    let s = o.settings;
    let head = area.with_max_y(area.top() + (area.height() * 0.14).clamp(24., 34.));
    p.rect_filled(head, 0, BG);
    label(
        p,
        head.left_center() + vec2(14., 0.),
        Align2::LEFT_CENTER,
        "稳态热流",
        14.,
        INK,
    );
    label(
        p,
        head.right_center() - vec2(14., 0.),
        Align2::RIGHT_CENTER,
        format!("热源合计 {} W", number(o.winding_w + o.core_w, 2)),
        13.,
        MUTED,
    );
    let body = area.with_min_y(head.bottom());
    let size = vec2(
        (area.width() * 0.30).min(220.),
        (body.height() * 0.43).clamp(56., 99.),
    );
    let center_y = body.top() + (body.height() * 0.07).clamp(7., 21.) + size.y / 2.;
    let at = |x| Rect::from_center_size(pos2(body.lerp_inside(vec2(x, 0.)).x, center_y), size);
    let winding = at(0.21);
    let core = at(0.79);
    let bus_y = body.bottom() - (body.height() * 0.135).clamp(18., 27.);
    let left = pos2(winding.center().x, bus_y);
    let right = pos2(core.center().x, bus_y);
    p.line_segment([left, right], (1.6, TEAL));
    path(
        p,
        winding.right_center(),
        core.left_center(),
        o.winding_to_core_w,
        s.winding_core_mk_w,
        INK,
    );
    path(
        p,
        winding.center_bottom(),
        left,
        o.winding_to_air_w,
        s.winding_ambient_mk_w,
        COPPER,
    );
    path(
        p,
        core.center_bottom(),
        right,
        o.core_to_air_w,
        s.core_ambient_mk_w,
        BLUE,
    );
    for port in [left, right] {
        p.circle_filled(port, 2.6, TEAL);
    }
    node(p, winding, "绕组", o.winding_c, o.winding_w, COPPER);
    node(p, core, "磁芯", o.core_c, o.core_w, BLUE);
    let ambient = Rect::from_center_size(left.lerp(right, 0.5), vec2(172., 26.));
    p.rect_filled(ambient, 3, MINT);
    label(
        p,
        ambient.center(),
        Align2::CENTER_CENTER,
        format!("{}   {:.2} °C", tr("环境温度"), s.ambient_c),
        13.5,
        TEAL,
    );
    ui.interact(head, ui.id().with("heat-units"), Sense::hover())
        .on_hover_text(tr("热流箭头由高温指向低温。热阻的单位为毫开尔文每瓦。"));
}

fn chart(ui: &Ui, p: &Painter, chart: Rect, steps: &[Step], hovered: Option<usize>) {
    let plot = Rect::from_min_max(chart.min + vec2(47., 34.), chart.max - vec2(20., 21.));
    let last = steps.len() - 1;
    let x = |i: usize| {
        if last == 0 {
            plot.center().x
        } else {
            plot.left() + plot.width() * i as f32 / last as f32
        }
    };
    let lo = steps
        .iter()
        .map(|s| s.winding_c.min(s.core_c))
        .fold(f64::INFINITY, f64::min);
    let hi = steps
        .iter()
        .map(|s| s.winding_c.max(s.core_c))
        .fold(f64::NEG_INFINITY, f64::max);
    let min = lo.floor();
    let max = hi.ceil().max(min + 1.);
    let y = |temp: f64| plot.bottom() - plot.height() * ((temp - min) / (max - min)) as f32;
    let hover = ui
        .interact(
            plot.expand(4.),
            ui.id().with("thermal-curve"),
            Sense::hover(),
        )
        .on_hover_cursor(CursorIcon::Crosshair)
        .hover_pos()
        .map(|pos| {
            let t = ((pos.x - plot.left()) / plot.width()).clamp(0., 1.);
            (t * last as f32).round() as usize
        });
    let k = hover.or(hovered).unwrap_or(last);
    let s = &steps[k];
    let head = chart.with_max_y(chart.top() + 24.);
    p.rect_filled(head, 0, BG);
    label(
        p,
        head.left_center() + vec2(14., 0.),
        Align2::LEFT_CENTER,
        format!("第 {} 次迭代", k + 1),
        13.5,
        INK,
    );
    for (u, title, ink) in [
        (0.33, format!("绕组  {} °C", number(s.winding_c, 2)), COPPER),
        (0.69, format!("磁芯  {} °C", number(s.core_c, 2)), BLUE),
    ] {
        let at = head.lerp_inside(vec2(u, 0.5));
        p.line_segment([at, at + vec2(16., 0.)], (2., ink));
        label(p, at + vec2(22., 0.), Align2::LEFT_CENTER, title, 13., ink);
    }
    ui.interact(head, ui.id().with("thermal-convergence"), Sense::hover())
        .on_hover_text(tr("曲线按求解迭代步排列，不表示升温过程。上图保持稳态解。"));
    let divisions = if plot.height() > 85. {
        4
    } else if plot.height() > 38. {
        2
    } else {
        1
    };
    for j in 0..=divisions {
        let value = min + (max - min) * f64::from(j) / f64::from(divisions);
        let left = pos2(plot.left(), y(value));
        line(p, left, pos2(plot.right(), left.y), BAR);
        label(
            p,
            left - vec2(7., 0.),
            Align2::RIGHT_CENTER,
            if value < 1000. {
                format!("{value:.1}")
            } else {
                format!("{value:.0e}")
            },
            12.,
            MUTED,
        );
    }
    for i in 0..=last {
        let left = pos2(x(i), plot.bottom());
        line(
            p,
            left,
            pos2(x(i), plot.top()),
            if i == k { MUTED } else { BAR },
        );
        if last == 0
            || plot.width() / last as f32 >= 24.
            || i == k
            || (i.abs_diff(k) > 1 && i % 2 == 0)
        {
            label(
                p,
                left + vec2(0., 11.),
                Align2::CENTER_CENTER,
                i + 1,
                12.,
                if i == k { TEAL } else { MUTED },
            );
        }
    }
    for (winding, ink) in [(true, COPPER), (false, BLUE)] {
        let values: Vec<_> = steps
            .iter()
            .enumerate()
            .map(|(i, s)| pos2(x(i), y(if winding { s.winding_c } else { s.core_c })))
            .collect();
        if last > 0 {
            p.add(Shape::line(values.clone(), (1.8, ink)));
        }
        for (i, v) in values.into_iter().enumerate() {
            p.circle(
                v,
                if k == i { 3.8 } else { 2.5 },
                if k == i { ink } else { WHITE },
                (1.5, ink),
            );
        }
    }
}

fn history(ui: &mut Ui, p: &Painter, area: Rect, steps: &[Step], row_h: f32) -> Option<usize> {
    let head = area.with_max_y(area.top() + row_h);
    p.rect_filled(head, 0, BAR);
    let wide = area.width() >= 680.;
    let columns = if wide {
        [0.18, 0.31, 0.45, 0.58, 0.71, 0.84, 1.]
    } else {
        [0.28, 0.45, 0.64, 0., 0.80, 0., 1.]
    };
    let row = |p: &Painter, r: Rect, index: &str, cells: [String; 7], ink| {
        let inner = r.shrink2(vec2(13., 0.));
        label(
            p,
            inner.left_center(),
            Align2::LEFT_CENTER,
            index,
            12.5,
            ink,
        );
        for (j, cell) in cells.into_iter().enumerate() {
            if columns[j] > 0. {
                label(
                    p,
                    inner.lerp_inside(vec2(columns[j], 0.5)),
                    Align2::RIGHT_CENTER,
                    cell,
                    12.5,
                    ink,
                );
            }
        }
    };
    row(
        p,
        head,
        "迭代步",
        [
            "绕组 °C",
            "磁芯 °C",
            "铜损 W",
            "移相 °",
            "RMS (A)",
            "峰值 A",
            "温差残差 K",
        ]
        .map(String::from),
        MUTED,
    );
    ui.interact(head, ui.id().with("thermal-step-heading"), Sense::hover())
        .on_hover_text(tr(
            "温差残差为热网络预测的绕组温度减去该步交流场采用的铜温。",
        ));
    let body = area.with_min_y(head.bottom());
    let mut list = ui.new_child(UiBuilder::new().max_rect(body).id_salt("thermal-steps"));
    list.set_clip_rect(body);
    list.spacing_mut().item_spacing = Vec2::ZERO;
    let mut hovered = None;
    ScrollArea::vertical()
        .id_salt("history")
        .stick_to_bottom(true)
        .show_rows(&mut list, row_h, steps.len(), |ui, range| {
            for i in range {
                let (r, hit) =
                    ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::hover());
                let s = &steps[i];
                if hit.hovered() {
                    hovered = Some(i);
                }
                let ink = if i + 1 == steps.len() || hit.hovered() {
                    ui.painter()
                        .rect_filled(r, 0, if hit.hovered() { BAR } else { MINT });
                    TEAL
                } else {
                    INK
                };
                row(
                    ui.painter(),
                    r,
                    &(i + 1).to_string(),
                    [
                        number(s.winding_c, 2),
                        number(s.core_c, 2),
                        number(s.winding_w, 2),
                        number(s.phase_deg, 3),
                        number(s.rms_a, 2),
                        number(s.peak_a, 2),
                        number(s.residual_c, 4),
                    ],
                    ink,
                );
                line(ui.painter(), r.left_bottom(), r.right_bottom(), BAR);
            }
        });
    hovered
}

pub(super) fn show(ui: &mut Ui, area: Rect, o: &Output) {
    let p = ui.painter_at(area);
    if area.width() < 455. || area.height() < 338. || o.steps.is_empty() {
        crate::plots::empty(&p, area, "请加大视图区");
        return;
    }
    let row_h = (area.height() * 0.054).clamp(22., 34.);
    let rows = ((area.height() * 0.32 / row_h).floor() as usize)
        .saturating_sub(1)
        .clamp(1, o.steps.len());
    let table = area.with_min_y(area.bottom() - (rows + 1) as f32 * row_h);
    let net = area.with_max_y(area.top() + area.height() * 0.43);
    let trace = Rect::from_min_max(net.left_bottom(), table.right_top());
    p.rect_filled(area, 0, WHITE);
    network(ui, &p, net, o);
    let hovered = history(ui, &p, table, &o.steps, row_h);
    chart(ui, &p, trace, &o.steps, hovered);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{self, Language};

    fn sample() -> Output {
        let steps = [25., 104., 92., 93.]
            .into_iter()
            .map(|winding_c| Step {
                winding_c,
                core_c: (winding_c - 25.) * 0.75 + 25.,
                winding_w: 18000.,
                dc_w: 339.,
                phase_deg: 34.502,
                rms_a: 180.,
                peak_a: 261.,
                residual_c: 93. - winding_c + 1e-7,
            })
            .collect();
        Output {
            schema: "wl.electrothermal-results.v1",
            source: "simulation",
            settings: Default::default(),
            peak_mt: 50.,
            core_w: 6.,
            winding_w: 18000.,
            winding_c: 93.,
            core_c: 76.,
            winding_to_air_w: 17000.,
            core_to_air_w: 1006.,
            winding_to_core_w: 1000.,
            balance_w: 0.,
            steps,
        }
    }

    #[test]
    fn thermal_legend_tracks_table_hover_in_both_languages() {
        let o = sample();
        let ctx = Context::default();
        setup(&ctx);
        typography(&ctx, 14);
        let old = i18n::current();
        for lang in [Language::English, Language::Chinese] {
            i18n::set(lang);
            for size in [vec2(470., 350.), vec2(660., 445.), vec2(860., 700.)] {
                let area = Rect::from_min_size(Pos2::ZERO, size);
                let frame = |event| {
                    ctx.run(
                        RawInput {
                            screen_rect: Some(area),
                            events: vec![event],
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default()
                                .frame(Frame::NONE)
                                .show(ctx, |ui| show(ui, area, &o));
                        },
                    )
                };
                // Reset the pointer left on the prior layout before checking the default row.
                let _ = frame(Event::PointerGone);
                let mut pos = Pos2::ZERO;
                for hover in [false, true] {
                    let result = frame(if hover {
                        Event::PointerMoved(pos)
                    } else {
                        Event::PointerGone
                    });
                    let mut labels = vec![];
                    for clipped in result.shapes {
                        if let Shape::Text(t) = clipped.shape {
                            let text = t.galley.text();
                            if lang == Language::English {
                                assert!(
                                    !text.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)),
                                    "{text}"
                                );
                            }
                            let r = t.visual_bounding_rect();
                            assert!(area.contains_rect(r), "{text} clipped at {size:?}");
                            for (prev, bounds) in &labels {
                                assert!(
                                    !r.intersects(*bounds),
                                    "{prev} and {text} overlap at {size:?}"
                                );
                            }
                            if text == "104.00" {
                                pos = r.center();
                            }
                            labels.push((text.to_owned(), r));
                        }
                    }
                    let step = if hover { 2 } else { 4 };
                    let legend = tr(format!("第 {step} 次迭代"));
                    assert!(
                        labels.iter().any(|(s, _)| *s == legend),
                        "missing {legend} at {size:?}"
                    );
                }
            }
        }
        i18n::set(old);
    }
}
