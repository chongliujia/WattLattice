use super::{
    index, position,
    ui::{kind, strip, COLORS},
    zvs, Input, Output, Row, View,
};
use crate::theme::*;
use eframe::egui::*;

pub(super) fn pretty(x: f64) -> String {
    if x.abs() >= 1e5 || (x != 0. && x.abs() < 0.001) {
        format!("{x:.2e}")
    } else {
        format!("{x:.3}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    }
}
fn color_pair(r: &Row, out: &Output, view: &View) -> (Color32, Color32) {
    if view.zvs {
        return match view.category(r) {
            1 => (MINT, rgb(0x07594e)),
            2 if kind(r) == 2 => (rgb(0xffd5bc), rgb(0x9a3818)),
            2 => (rgb(0xffefd5), rgb(0x975112)),
            _ => (BAR, MUTED),
        };
    }
    let Some(peak) = r.peak_a else {
        return (BAR, MUTED);
    };
    let f = (peak / out.peak_limit_a).min(2.) as f32;
    if r.status == "PEAK_LIMIT" {
        (
            rgb(0xffe9db).lerp_to_gamma(rgb(0xf4ac7c), (f - 1.) * 0.9),
            rgb(0x9a3818),
        )
    } else {
        (
            rgb(0xe5f6f2).lerp_to_gamma(rgb(0x8ed6c7), f * f * 0.86),
            rgb(0x07594e),
        )
    }
}
pub(super) fn tip(r: &Row, out: &Output) -> String {
    let unit = if out.manual_phase { "°" } else { "kW" };
    let point = format!(
        "{} / {} V    {} kHz    {} {unit}",
        r.vin_v, r.vout_v, r.frequency_khz, r.demand
    );
    let text = if let (Some(peak), Some(rms), Some(power), Some(phi)) =
        (r.peak_a, r.rms_a, r.pout_w, r.phase_deg)
    {
        format!("{point}\n原边峰值 {peak:.3} A    裕量 {:+.3} A\n有效值 {rms:.3} A    移相 {phi:.3}°    输出 {:.3} kW{}",out.peak_limit_a-peak,power/1000.,zvs::tip(r))
    } else {
        format!("{point}\n未找到解    +90° 输出 {:.3} kW", r.p90_w / 1000.)
    };
    crate::i18n::tr(text)
}

pub(super) fn show(ui: &mut Ui, area: Rect, input: &Input, out: &Output, view: &mut View) {
    let mut root = ui.new_child(UiBuilder::new().id_salt("dab-map").max_rect(area));
    root.set_clip_rect(area);
    let ui = &mut root;
    let p = ui.painter_at(area);
    // Keep all four filters available at narrow widths, including four-digit
    // totals and the largest font setting.
    let stacked = area.width() < if crate::i18n::english() { 540. } else { 480. };
    let top = area.with_max_y(area.top() + if stacked { 78. } else { 47. });
    let mut bar = strip(
        ui,
        if stacked {
            top.with_max_y(top.center().y)
        } else {
            top
        },
        false,
    );
    if bar
        .selectable_label(!view.table, crate::i18n::tr("工况图"))
        .clicked()
    {
        view.table = false;
        view.locate = true;
    }
    if bar
        .selectable_label(view.table, crate::i18n::tr("数据表"))
        .clicked()
    {
        view.table = true;
        view.locate = true;
        view.filter = 0;
    }
    let mut counts = [out.rows.len(), 0, 0, 0];
    for r in &out.rows {
        counts[view.category(r)] += 1;
    }
    let narrow = area.width() < if crate::i18n::english() { 650. } else { 578. };
    let mut filters = if stacked {
        strip(ui, top.with_min_y(top.center().y), false)
    } else {
        strip(ui, top, true)
    };
    if narrow {
        filters.spacing_mut().button_padding.x = 4.;
        filters.spacing_mut().item_spacing.x = 2.;
    }
    for j in 0..4 {
        let k = if stacked { j } else { 3 - j };
        let name = if narrow && view.zvs {
            ["全部", "联合", "未过", "待判"][k]
        } else if narrow {
            ["全部", "通过", "超限", "未找到解"][k]
        } else {
            view.titles()[k]
        };
        let text = format!("{name}  {}", counts[k]);
        if filters
            .add_enabled(
                counts[k] > 0,
                Button::selectable(
                    view.table && view.filter == k,
                    RichText::new(crate::i18n::tr(text)).color(COLORS[k]),
                ),
            )
            .on_hover_text(crate::i18n::tr(match (view.zvs, k) {
                (true, 1) => "峰值限值内，且原副边均满足换流初筛",
                (true, 2) => "峰值超限，或有一侧未满足换流初筛",
                (true, 3) => "未找到解，或峰值合格但两桥死区重叠",
                _ => "在数据表中查看这些工况",
            }))
            .clicked()
        {
            view.table = true;
            view.filter = k;
            view.locate = true;
            if k != 0 && view.category(&out.rows[view.selected]) != k {
                if let Some(ix) = out.rows.iter().position(|r| view.category(r) == k) {
                    view.selected = ix;
                }
            }
        }
    }
    line(&p, top.left_bottom(), top.right_bottom(), BORDER);
    let body = area.with_min_y(top.bottom() + 1.);
    if view.table {
        table(ui, body, out, view);
    } else {
        let controls = body.with_max_y(body.top() + 45.);
        let [v, mut w, mut f, d] = position(input, view.selected);
        let mut left = strip(ui, controls, false);
        if !narrow {
            left.colored_label(MUTED, crate::i18n::tr("输出电压"));
        }
        for (ix, values, selected, unit) in [
            (0, &input.vout_v, &mut w, "V"),
            (1, &input.frequency_khz, &mut f, "kHz"),
        ] {
            if ix == 1 && !narrow {
                left.colored_label(MUTED, crate::i18n::tr("开关频率"));
            }
            ComboBox::from_id_salt(("slice", ix))
                .width(if narrow { 88. } else { 101. })
                .selected_text(crate::i18n::tr(format!(
                    "{} {unit}",
                    pretty(values[*selected])
                )))
                .show_ui(&mut left, |ui| {
                    for (i, x) in values.iter().enumerate() {
                        ui.selectable_value(selected, i, format!("{x} {unit}"));
                    }
                });
        }
        view.selected = index(input, v, w, f, d);
        let mut right = strip(ui, controls, true);
        if view.zvs {
            right.colored_label(
                MUTED,
                crate::i18n::tr(if out.charge.is_some() {
                    "两桥换流    ·    电荷估算"
                } else {
                    "两桥换流    ·    极性条件"
                }),
            );
        } else {
            right.selectable_value(&mut view.margin, true, crate::i18n::tr("裕量 A"));
            right.selectable_value(&mut view.margin, false, crate::i18n::tr("峰值 A"));
        }
        let chart_h = if body.height() >= 530. && (input.demand.len() > 1 || input.vin_v.len() > 1)
        {
            (body.height() * 0.32).min(268.)
        } else {
            0.
        };
        let bottom = body.bottom() - chart_h;
        let map = Rect::from_min_max(
            controls.left_bottom() + vec2(12., 0.),
            pos2(body.right() - 12., bottom - 37.),
        );
        grid(ui, map, input, out, view);
        let unit = if out.manual_phase {
            "移相角 (°)"
        } else {
            "目标功率 (kW)"
        };
        label(
            &p,
            pos2(body.center().x + 31., bottom - 19.),
            Align2::CENTER_CENTER,
            unit,
            13.,
            MUTED,
        );
        if chart_h > 0. {
            chart(ui, body.with_min_y(bottom), input, out, view);
        }
    }
}

fn grid(ui: &mut Ui, rect: Rect, i: &Input, out: &Output, view: &mut View) {
    let mut u = ui.new_child(UiBuilder::new().id_salt("grid").max_rect(rect));
    u.set_clip_rect(rect);
    let [_, w, f, _] = position(i, view.selected);
    let cols = i.demand.len();
    let rows = i.vin_v.len();
    let header = if rect.width() < 550. { 62. } else { 82. };
    // Keep the full status visible inside each cell. The map scrolls when
    // the available width cannot fit all columns.
    let (min_width, large_width, detail_width) = if crate::i18n::english() {
        (78., 98., 106.)
    } else {
        (if view.zvs { 72. } else { 57. }, 90., 88.)
    };
    let cw = ((rect.width() - header - 1.) / cols as f32).max(min_width);
    let size = if cw < large_width { 13.5 } else { 17. };
    let ch = ((rect.height() - 32.) / rows as f32).max(36.);
    let scroll = std::mem::take(&mut view.locate);
    ScrollArea::both().id_salt("cells").show(&mut u, |ui| {
        let area = spot(ui, header + cols as f32 * cw, 31. + rows as f32 * ch);
        let p = ui.painter_at(area);
        let [sv, _, _, sd] = position(i, view.selected);
        label(
            &p,
            area.min + vec2(header / 2., 15.),
            Align2::CENTER_CENTER,
            "输入 V",
            13.,
            MUTED,
        );
        for (col, x) in i.demand.iter().enumerate() {
            let pos = area.min + vec2(header + (col as f32 + 0.5) * cw, 15.);
            label(
                &p,
                pos,
                Align2::CENTER_CENTER,
                pretty(*x),
                14.,
                if col == sd { TEAL } else { INK },
            );
        }
        for (row, y) in i.vin_v.iter().enumerate() {
            let left = area.min + vec2(0., 31. + ch * row as f32);
            let anchor = left + vec2(header / 2., ch / 2.);
            label(
                &p,
                anchor,
                Align2::CENTER_CENTER,
                pretty(*y),
                14.,
                if row == sv { TEAL } else { INK },
            );
            for col in 0..cols {
                let num = index(i, row, w, f, col);
                let r = &out.rows[num];
                let cell =
                    Rect::from_min_size(left + vec2(header + col as f32 * cw, 0.), vec2(cw, ch))
                        .shrink(2.);
                let chosen = num == view.selected;
                if chosen && scroll {
                    ui.scroll_to_rect(cell, None);
                }
                if !ui.is_rect_visible(cell) {
                    continue;
                }
                let hit = ui
                    .interact(cell, ui.id().with(num), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                let (fill, ink) = color_pair(r, out, view);
                p.rect_filled(cell, 4, fill);
                let focus = ui
                    .ctx()
                    .animate_bool_with_time(hit.id.with("focus"), chosen, 0.16);
                if chosen || hit.hovered() || focus > 0. {
                    p.rect_stroke(
                        cell,
                        4,
                        (
                            if chosen {
                                2.3 + (1. - focus) * 2.
                            } else if hit.hovered() {
                                1.
                            } else {
                                1.8 * focus
                            },
                            NAVY,
                        ),
                        StrokeKind::Inside,
                    );
                }
                let val = if view.zvs {
                    zvs::condition(r).into()
                } else {
                    match r.peak_a {
                        Some(a) if view.margin => format!("{:+.1}", out.peak_limit_a - a),
                        Some(a) => format!("{a:.1}"),
                        None => "未找到解".into(),
                    }
                };
                let c = p.with_clip_rect(cell.intersect(p.clip_rect()));
                let extra = cell.height() >= 60. && cell.width() >= detail_width;
                label(
                    &c,
                    cell.center() - vec2(0., if extra { 10. } else { 0. }),
                    Align2::CENTER_CENTER,
                    val,
                    size,
                    ink,
                );
                if extra {
                    let sub = match r.peak_a {
                        Some(a)
                            if (view.zvs && a <= out.peak_limit_a)
                                || (!view.zvs && view.margin) =>
                        {
                            format!("峰值 {a:.1} A")
                        }
                        Some(a) if a > out.peak_limit_a => {
                            format!("超限 {:.1} A", a - out.peak_limit_a)
                        }
                        Some(a) => format!("余量 {:.1} A", out.peak_limit_a - a),
                        None => format!("90°  {:.1} kW", r.p90_w / 1000.),
                    };
                    label(
                        &c,
                        cell.center() + vec2(0., 11.),
                        Align2::CENTER_CENTER,
                        sub,
                        12.,
                        ink,
                    );
                } else if kind(r) == 2 {
                    p.circle_filled(cell.left_top() + vec2(7., 7.), 2.3, WARN);
                }
                if hit.clicked() {
                    view.selected = num;
                }
                hit.on_hover_text(tip(r, out));
            }
        }
    });
}

fn chart(ui: &mut Ui, area: Rect, i: &Input, out: &Output, view: &mut View) {
    let p = ui.painter_at(area);
    line(&p, area.left_top(), area.right_top(), BORDER);
    let [vin, vout, freq, d] = position(i, view.selected);
    let by_voltage = i.demand.len() == 1;
    let (axis, offset, step, desc) = if by_voltage {
        let unit = if out.manual_phase { "°" } else { "kW" };
        (
            &i.vin_v,
            index(i, 0, vout, freq, d),
            i.vout_v.len() * i.frequency_khz.len(),
            format!("{} {unit}", pretty(i.demand[d])),
        )
    } else {
        (
            &i.demand,
            index(i, vin, vout, freq, 0),
            1,
            crate::i18n::tr(format!("输入 {} V", pretty(i.vin_v[vin]))),
        )
    };
    let series = || {
        (0..axis.len()).map(|j| {
            let ix = offset + j * step;
            (j, ix, &out.rows[ix])
        })
    };
    let top = area.left_top() + vec2(16., 20.);
    let (heading, legend) = if view.zvs {
        (
            if out.charge.is_some() {
                "换流裕量"
            } else {
                "换流电流"
            },
            ["原边", "副边", "零线"],
        )
    } else {
        ("原边电流", ["峰值", "有效值", "限值"])
    };
    let mut x = area.right();
    for (what, col) in legend.into_iter().zip([TEAL, BLUE, WARN]).rev() {
        let text = p.layout_no_wrap(
            crate::i18n::tr(what),
            FontId::proportional(type_size(&p, 12.8)),
            col,
        );
        x -= 32. + text.size().x;
        p.line_segment([pos2(x, top.y), pos2(x + 15., top.y)], (2., col));
        p.galley(pos2(x + 20., top.y - text.size().y / 2.), text, col);
    }
    let heading = crate::i18n::tr(heading);
    let title = p.layout_no_wrap(
        format!("{desc}    ·    {heading} (A)"),
        FontId::proportional(type_size(&p, 14.)),
        INK,
    );
    if top.x + title.size().x + 8. <= x {
        p.galley(top - vec2(0., title.size().y / 2.), title, INK);
    } else {
        label(
            &p,
            top,
            Align2::LEFT_CENTER,
            format!("{heading} (A)"),
            14.,
            INK,
        );
    }
    let g = Rect::from_min_max(
        area.left_top() + vec2(59., 47.),
        area.right_bottom() - vec2(35., 44.),
    );
    let values = |r: &Row| {
        if view.zvs {
            r.zvs
                .filter(|z| !z.overlap)
                .map(|z| {
                    [
                        Some(z.primary_a - z.primary_min_a),
                        Some(z.secondary_a - z.secondary_min_a),
                    ]
                })
                .unwrap_or_default()
        } else {
            [r.peak_a, r.rms_a]
        }
    };
    let threshold = if view.zvs { 0. } else { out.peak_limit_a };
    let (mut min, mut max) = (0f64, threshold);
    for (_, _, r) in series() {
        for a in values(r).into_iter().flatten() {
            max = max.max(a);
            min = min.min(a);
        }
    }
    let tick = 10f64.powf((max - min).max(0.001).log10().floor()) / 5.;
    let upper = (max * 1.06 / tick).ceil().max(1.) * tick;
    let lower = (min * 1.06 / tick).floor() * tick;
    let first = axis[0];
    let last = axis[axis.len() - 1];
    let x = |v: f64| g.left() + ((v - first) / (last - first)) as f32 * g.width();
    let y = |v: f64| g.bottom() - ((v - lower) / (upper - lower)) as f32 * g.height();
    for j in 0..=4 {
        let val = lower + (upper - lower) * j as f64 / 4.;
        let at = pos2(g.left(), y(val));
        line(&p, at, pos2(g.right(), at.y), BAR);
        label(
            &p,
            at - vec2(9., 0.),
            Align2::RIGHT_CENTER,
            pretty(val),
            12.,
            MUTED,
        );
    }
    let h = y(threshold);
    p.extend(Shape::dashed_line(
        &[pos2(g.left(), h), pos2(g.right(), h)],
        (1.4, WARN),
        6.,
        4.,
    ));
    let cx = x(axis[if by_voltage { vin } else { d }]);
    line(&p, pos2(cx, g.top()), pos2(cx, g.bottom()), MUTED);
    for (k, col) in [(1, BLUE), (0, TEAL)] {
        let mut prev = None;
        for (j, ix, r) in series() {
            if let Some(a) = values(r)[k] {
                let pos = pos2(x(axis[j]), y(a));
                if let Some(old) = prev {
                    p.line_segment([old, pos], (1.8, col));
                }
                let violation = if view.zvs {
                    r.zvs.is_some_and(|z| ![z.primary_ok, z.secondary_ok][k])
                } else {
                    k == 0 && kind(r) == 2
                };
                p.circle(
                    pos,
                    if ix == view.selected { 4.7 } else { 3.3 },
                    WHITE,
                    (2., if violation { WARN } else { col }),
                );
                prev = Some(pos);
            } else {
                prev = None;
            }
        }
    }
    let mut previous = f32::NEG_INFINITY;
    for (j, &demand) in axis.iter().enumerate() {
        let xx = x(demand);
        if j == axis.len() - 1 || (xx > previous + 48. && xx < g.right() - 48.) {
            label(
                &p,
                pos2(xx, g.bottom() + 12.),
                Align2::CENTER_CENTER,
                pretty(demand),
                12.,
                MUTED,
            );
            previous = xx;
        }
    }
    let resp = ui
        .interact(g, ui.id().with("curve"), Sense::click())
        .on_hover_cursor(CursorIcon::Crosshair);
    if let Some(at) = resp.hover_pos() {
        let idx = offset
            + step
                * super::nearest(
                    axis,
                    first + (last - first) * ((at.x - g.left()) / g.width()) as f64,
                );
        if resp.clicked() {
            view.selected = idx;
        }
        resp.on_hover_text(tip(&out.rows[idx], out));
    }
    label(
        &p,
        pos2(g.center().x, g.bottom() + 31.),
        Align2::CENTER_CENTER,
        if by_voltage {
            "输入电压 (V)"
        } else if out.manual_phase {
            "移相角 (°)"
        } else {
            "目标功率 (kW)"
        },
        13.,
        MUTED,
    );
}

fn table(ui: &mut Ui, area: Rect, out: &Output, view: &mut View) {
    let mut u = ui.new_child(UiBuilder::new().id_salt("table").max_rect(area));
    u.set_clip_rect(area);
    u.spacing_mut().item_spacing = Vec2::ZERO;
    let cols = [
        "输入 V",
        "输出 V",
        "频率 kHz",
        if out.manual_phase {
            "指定 °"
        } else {
            "目标 kW"
        },
        "移相 °",
        "峰值 A",
        if view.zvs { "原换流 A" } else { "裕量 A" },
        if view.zvs {
            "副换流 A"
        } else {
            "有效值 A"
        },
        if view.zvs {
            "换流初筛"
        } else {
            "输出 kW"
        },
        if view.zvs { "联合判定" } else { "状态" },
    ];
    let rows: Vec<_> = out
        .rows
        .iter()
        .enumerate()
        .filter(|(_, r)| view.filter == 0 || view.filter == view.category(r))
        .collect();
    if rows.is_empty() {
        label(
            u.painter(),
            area.center(),
            Align2::CENTER_CENTER,
            "没有符合该条件的工况",
            14.,
            MUTED,
        );
        return;
    }
    let scroll = std::mem::take(&mut view.locate);
    let width = (area.width() - 12.).max(748.);
    ScrollArea::horizontal()
        .id_salt("columns")
        .show(&mut u, |ui| {
            ui.set_min_width(width);
            let header = spot(ui, width, 34.);
            ui.painter().rect_filled(header, 0, BG);
            let cx = |j: usize| header.left() + (j as f32 + 0.5) * width / 10.;
            for (j, title) in cols.iter().enumerate() {
                label(
                    ui.painter(),
                    pos2(cx(j), header.center().y),
                    Align2::CENTER_CENTER,
                    title,
                    13.,
                    MUTED,
                );
            }
            let mut scroll_area = ScrollArea::vertical()
                .id_salt(("rows", view.filter))
                .max_height(area.height() - 45.);
            if scroll {
                if let Some(ix) = rows.iter().position(|(k, _)| *k == view.selected) {
                    scroll_area = scroll_area
                        .vertical_scroll_offset((ix as f32 * 31. - area.height() * 0.4).max(0.));
                }
            }
            scroll_area.show_rows(ui, 31., rows.len(), |ui, range| {
                for (ix, r) in rows[range].iter().copied() {
                    let rect = spot(ui, width, 31.);
                    let hit = ui
                        .interact(rect, ui.id().with(ix), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    if hit.clicked() {
                        view.selected = ix;
                    }
                    let p = ui.painter();
                    if ix == view.selected || hit.hovered() {
                        p.rect_filled(rect, 0, if ix == view.selected { MINT } else { BG });
                    }
                    line(p, rect.left_bottom(), rect.right_bottom(), BAR);
                    let values = [
                        Some(r.vin_v),
                        Some(r.vout_v),
                        Some(r.frequency_khz),
                        Some(r.demand),
                        r.phase_deg,
                        r.peak_a,
                        if view.zvs {
                            r.zvs.map(|z| z.primary_a)
                        } else {
                            r.peak_a.map(|a| out.peak_limit_a - a)
                        },
                        if view.zvs {
                            r.zvs.map(|z| z.secondary_a)
                        } else {
                            r.rms_a
                        },
                        r.pout_w.map(|w| w / 1000.),
                    ];
                    for (j, v) in values.iter().enumerate() {
                        let violation = if view.zvs {
                            match j {
                                5 => kind(r) == 2,
                                6 | 7 => r.zvs.is_some_and(|z| {
                                    !z.overlap && ![z.primary_ok, z.secondary_ok][j - 6]
                                }),
                                _ => false,
                            }
                        } else {
                            j == 6 && kind(r) == 2
                        };
                        let col = if violation { WARN } else { INK };
                        label(
                            p,
                            pos2(cx(j), rect.center().y),
                            Align2::CENTER_CENTER,
                            if j == 8 && view.zvs {
                                zvs::condition(r).into()
                            } else {
                                v.map_or("—".into(), pretty)
                            },
                            13.,
                            col,
                        );
                    }
                    label(
                        p,
                        pos2(cx(9), rect.center().y),
                        Align2::CENTER_CENTER,
                        view.titles()[view.category(r)],
                        13.,
                        COLORS[view.category(r)],
                    );
                    hit.on_hover_text(tip(r, out));
                }
            });
        });
}
