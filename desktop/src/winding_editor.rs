//! Series-layer editor. The shared CAD stack supplies dimensions and turn counts.
use crate::{design::Design, theme::*, Studio};
use eframe::egui::*;
use wl_studio::winding::{
    Conductor,
    Side::{self, Primary as P, Secondary as S},
    Winding, MAX_LAYERS,
};

const PRESETS: &[(&str, &[Side])] = &[
    ("P-S", &[P, S]),
    ("S-P", &[S, P]),
    ("P-S-P", &[P, S, P]),
    ("S-P-S", &[S, P, S]),
    ("P-S-P-S", &[P, S, P, S]),
    ("S-P-S-P", &[S, P, S, P]),
];

fn side_name(side: Side) -> &'static str {
    match side {
        P => "原边",
        S => "副边",
    }
}
fn accent(side: Side) -> Color32 {
    match side {
        P => COPPER,
        S => GOLD,
    }
}
fn layer_name(w: &Winding, i: usize) -> String {
    let side = w.order[i];
    let n = w.order[..=i].iter().filter(|&&other| other == side).count();
    format!("{}{n}", if side == P { "P" } else { "S" })
}

fn presets(ui: &mut Ui, w: &mut Winding) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(5., 4.);
        ui.colored_label(MUTED, crate::i18n::tr("排列"));
        for &(title, order) in PRESETS {
            if ui
                .selectable_label(w.sides() == order, crate::i18n::tr(title))
                .on_hover_text(crate::i18n::tr("由内到外排列，保留两侧的总匝数和总厚度"))
                .clicked()
            {
                w.set_sequence(order);
            }
        }
        ui.separator();
        for side in [P, S] {
            if ui
                .add_enabled(
                    w.count < MAX_LAYERS,
                    Button::new(crate::i18n::tr(format!("+ {}层", side_name(side)))),
                )
                .on_disabled_hover_text(crate::i18n::tr("最多可布置 8 层"))
                .on_hover_text(crate::i18n::tr("添加至最外层"))
                .clicked()
            {
                w.order[w.count] = side;
                w.count += 1;
            }
        }
    });
}

fn preview(ui: &mut Ui, d: Design) {
    let layers = d.layers();
    let stack = d.stack();
    let occupied = stack.end();
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(
            INK,
            crate::i18n::tr(format!("由内到外    ·    {} 层", d.winding.count)),
        );
        ui.colored_label(
            MUTED,
            crate::i18n::tr(format!("    窗口占用  {occupied:.2} / {:.2} mm", d.width)),
        );
        if d.width >= occupied {
            ui.colored_label(
                TEAL,
                crate::i18n::tr(format!("    余量  {:.2} mm", d.width - occupied)),
            );
        } else {
            ui.colored_label(
                WARN,
                crate::i18n::tr(format!("    超出  {:.2} mm", occupied - d.width)),
            );
        }
    });
    let bar = spot(ui, ui.available_width(), 44.);
    let p = ui.painter();
    p.rect_filled(bar, 2, BAR);
    let k = bar.width() / d.width.max(occupied) as f32;
    for (i, (side, layer)) in layers.iter().enumerate() {
        let r = Rect::from_min_size(
            bar.min + vec2(layer.offset as f32 * k, 0.),
            vec2(layer.thickness as f32 * k, bar.height()),
        );
        let color = accent(*side);
        p.rect_filled(r, 0, color);
        line(p, r.left_top(), r.left_bottom(), WHITE);
        let id = layer_name(&d.winding, i);
        let conductor = d.winding.conductor(*side);
        let title = if r.width() > 104. && layer.turns < 100 || r.width() > 130. {
            format!("{id}   {} 匝   {}", layer.turns, conductor.label())
        } else if r.width() > 84. {
            format!("{id}   {} 匝", layer.turns)
        } else {
            id.clone()
        };
        if r.width() > 26. {
            label(
                p,
                r.center(),
                Align2::CENTER_CENTER,
                title,
                13.,
                if *side == P { WHITE } else { INK },
            );
        }
        ui.interact(r, ui.id().with(("layer-tip", i)), Sense::hover())
            .on_hover_text(crate::i18n::tr(format!(
                "{id}  {}  {} 匝   ·   {:.3} 至 {:.3} mm",
                conductor.label(),
                layer.turns,
                layer.offset,
                layer.end()
            )));
    }
    if layers.is_empty() {
        label(
            p,
            bar.center(),
            Align2::CENTER_CENTER,
            d.winding.sequence(),
            13.,
            INK,
        );
    }
    if occupied > d.width {
        let edge = bar.left_top() + vec2(d.width as f32 * k, 0.);
        p.line_segment([edge, edge + vec2(0., bar.height())], (2., WARN));
    }
    inside(p, bar, BORDER);
}

fn header(ui: &mut Ui, columns: &[(f32, &str)]) {
    let r = spot(ui, ui.available_width(), 29.);
    let p = ui.painter();
    p.rect_filled(r, 1, BAR);
    for &(x, text) in columns {
        label(
            p,
            r.lerp_inside(vec2(x, 0.5)),
            Align2::CENTER_CENTER,
            text,
            13.,
            MUTED,
        );
    }
}

fn order_table(ui: &mut Ui, d: &mut Design, icons: &Icons) {
    let layers = d.layers();
    let w = &mut d.winding;
    let mut next = w.sides().to_vec();
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    header(
        ui,
        &[
            (0.11, "层序"),
            (0.31, "匝数"),
            (0.52, "厚度 mm"),
            (0.83, "调整"),
        ],
    );
    for (i, &side) in w.sides().iter().enumerate() {
        let r = spot(ui, ui.available_width(), 33.);
        let p = ui.painter();
        line(p, r.left_bottom(), r.right_bottom(), BAR);
        p.rect_filled(
            Rect::from_min_size(r.left_center() + vec2(8., -7.), vec2(4., 14.)),
            1,
            accent(side),
        );
        label(
            p,
            r.left_center() + vec2(19., 0.),
            Align2::LEFT_CENTER,
            layer_name(w, i),
            13.5,
            INK,
        );
        if let Some((_, layer)) = layers.get(i) {
            label(
                p,
                r.lerp_inside(vec2(0.31, 0.5)),
                Align2::CENTER_CENTER,
                layer.turns,
                13.5,
                INK,
            );
            label(
                p,
                r.lerp_inside(vec2(0.52, 0.5)),
                Align2::CENTER_CENTER,
                format!("{:.3}", layer.thickness),
                13.5,
                INK,
            );
        }
        let remove = w.sides().iter().filter(|&&s| s == side).count() > 1;
        for (step, icon, hint, enabled) in [
            (
                -1,
                "chevron-up",
                "向内移动",
                i > 0 && w.order[i - 1] != side,
            ),
            (
                1,
                "chevron-down",
                "向外移动",
                i + 1 < w.sides().len() && w.order[i + 1] != side,
            ),
            (0, "x", "移除这一层", remove),
        ] {
            let center = r.lerp_inside(vec2(0.83, 0.5))
                + vec2(
                    match step {
                        -1 => -28.,
                        1 => 0.,
                        _ => 28.,
                    },
                    0.,
                );
            let target = Rect::from_center_size(center, Vec2::splat(26.));
            let mut col = if enabled { MUTED } else { BORDER };
            if enabled {
                let re = ui
                    .interact(target, ui.id().with(("order", i, step)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(crate::i18n::tr(hint));
                if re.hovered() {
                    p.rect_filled(target, 3, BG);
                    col = if step == 0 { WARN } else { TEAL };
                }
                if re.clicked() {
                    if step == 0 {
                        next.remove(i);
                    } else {
                        next.swap(i, if step < 0 { i - 1 } else { i + 1 });
                    }
                }
            }
            icons.draw(p, center, icon, 16., col);
        }
    }
    if next != w.sides() {
        w.set_sequence(&next);
    }
    ui.add_space(10.);
    ui.colored_label(
        MUTED,
        crate::i18n::tr("P 为原边，S 为副边。余匝优先分给内层。"),
    );
    ui.add_space(5.);
    ui.colored_label(MUTED, crate::i18n::tr("各层厚度按匝数比例分配。"));
}

fn construction(ui: &mut Ui, d: &mut Design) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    header(
        ui,
        &[
            (0.08, "绕组"),
            (0.335, "导体"),
            (0.63, "总匝数"),
            (0.87, "总厚度 mm"),
        ],
    );
    for (side, wire, turns, thickness) in [
        (P, &mut d.winding.primary, &mut d.np, &mut d.tp),
        (S, &mut d.winding.secondary, &mut d.ns, &mut d.ts),
    ] {
        let r = spot(ui, ui.available_width(), 36.);
        let at = |x| r.lerp_inside(vec2(x, 0.5));
        label(
            ui.painter(),
            at(0.08),
            Align2::CENTER_CENTER,
            side_name(side),
            13.5,
            INK,
        );
        line(ui.painter(), r.left_bottom(), r.right_bottom(), BAR);
        let mut choices = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_center_size(at(0.335), vec2(109., 28.)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        choices.spacing_mut().item_spacing.x = 2.;
        for variant in [Conductor::Foil, Conductor::Litz] {
            choices.selectable_value(wire, variant, crate::i18n::tr(variant.label()));
        }
        ui.place(
            Rect::from_center_size(at(0.63), vec2(56., 24.)),
            DragValue::new(turns).speed(0.1).range(1..=1000),
        );
        ui.place(
            Rect::from_center_size(at(0.87), vec2(70., 24.)),
            DragValue::new(thickness)
                .speed(0.01)
                .range(0.01..=10000.)
                .max_decimals(3)
                .clamp_existing_to_range(false),
        );
    }
    let r = spot(ui, ui.available_width(), 40.);
    label(
        ui.painter(),
        r.left_center() + vec2(12., 0.),
        Align2::LEFT_CENTER,
        "绝缘间距",
        13.5,
        INK,
    );
    ui.place(
        Rect::from_center_size(r.left_center() + vec2(118., 0.), vec2(76., 24.)),
        DragValue::new(&mut d.gap)
            .range(0.0..=1000.)
            .speed(0.01)
            .max_decimals(3)
            .clamp_existing_to_range(false),
    );
    label(
        ui.painter(),
        r.left_center() + vec2(163., 0.),
        Align2::LEFT_CENTER,
        "mm",
        13.,
        MUTED,
    );
    label(
        ui.painter(),
        r.right_center() - vec2(10., 0.),
        Align2::RIGHT_CENTER,
        format!("上限 {:.3} mm", d.max_gap()),
        13.,
        MUTED,
    );
    line(ui.painter(), r.left_bottom(), r.right_bottom(), BAR);
    ui.add_space(10.);
    ui.colored_label(MUTED, crate::i18n::tr("所有相邻层共用同一绝缘间距。"));
    ui.add_space(5.);
    ui.colored_label(
        MUTED,
        crate::i18n::tr("静态漏感按均匀电流层计算。交流铜损仅支持铜箔。"),
    );
}

impl Studio {
    pub fn winding_editor(&mut self, ui: &mut Ui, area: Rect) {
        let prev = self.doc.design;
        let mut body = ui.new_child(UiBuilder::new().max_rect(area.shrink2(vec2(14., 8.))));
        ScrollArea::vertical()
            .id_salt("winding-editor")
            .auto_shrink([false, false])
            .show(&mut body, |ui| {
                let d = &mut self.doc.design;
                ui.spacing_mut().item_spacing = vec2(4., 6.);
                presets(ui, &mut d.winding);
                preview(ui, *d);
                if let Err(e) = d.check() {
                    ui.colored_label(WARN, crate::i18n::tr(e));
                } else if let Some(clearance) = d.stack().clearance(&d.core_input()) {
                    if clearance < -1e-9 {
                        ui.colored_label(
                            WARN,
                            crate::i18n::tr(format!(
                                "绕组与内圆角干涉 {:.3} mm，请调整边距或高度。",
                                -clearance
                            )),
                        );
                    }
                } else {
                    ui.colored_label(MUTED, crate::i18n::tr("独立矩形窗口，环形磁芯未映射绕组。"));
                }
                ui.add_space(4.);
                ui.spacing_mut().item_spacing.x = 16.;
                if ui.available_width() >= 700. {
                    ui.columns(2, |cols| {
                        order_table(&mut cols[0], d, &self.icons);
                        construction(&mut cols[1], d);
                    });
                } else {
                    ui.scope(|ui| order_table(ui, d, &self.icons));
                    ui.add_space(9.);
                    ui.scope(|ui| construction(ui, d));
                }
            });
        self.changed(prev, ui.input(|i| i.pointer.primary_down()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer_controls_reorder_and_preserve_both_windings() {
        let ctx = Context::default();
        setup(&ctx);
        let icons = Icons::new(&ctx);
        let mut d = Design::default();
        d.winding.set_sequence(&[P, S, P]);
        let draw = |d: &mut Design, events| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 256.))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| order_table(ui, d, &icons));
            });
        };
        let click = |d: &mut Design, pos| {
            draw(d, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                draw(
                    d,
                    vec![Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    }],
                );
            }
        };
        draw(&mut d, vec![]);
        click(&mut d, pos2(332., 45.));
        assert_eq!(d.winding.sides(), &[S, P, P]);
        click(&mut d, pos2(360., 78.));
        assert_eq!(d.winding.sides(), &[S, P]);
        click(&mut d, pos2(360., 45.));
        assert_eq!(d.winding.sides(), &[S, P]);
        assert!(d.check().is_ok());
    }
}
