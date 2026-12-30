//! Device stress accumulated over the complete simulated record.
//! Linear switching-energy estimates are reported separately from energy
//! dissipated by the switched circuit, never inserted back into the model.
use super::*;
use std::fmt::Write;

pub(super) fn csv(x: &Input, out: &Output) -> Result<Vec<u8>, String> {
    let model = x.switching.as_ref().ok_or("Select 12 switches")?;
    let report = out.switching.as_ref().ok_or("Select 12 switches")?;
    let mut text=String::from("device,duration_ms,ron_mohm,peak_a,rms_a,blocking_v,turn_ons,turn_offs,channel_j,diode_j,channel_w,diode_w,on_va,off_va,e_on_mj_at_2kv_50a,e_off_mj_at_2kv_50a,estimated_switching_w\n");
    let scale = 1e3 / x.duration_ms;
    for (n, d) in report.devices.iter().enumerate() {
        let estimate = if model.e_on_mj + model.e_off_mj > 0. {
            (model.switching_j(d) * scale).to_string()
        } else {
            String::new()
        };
        writeln!(
            text,
            "Q{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            n + 1,
            x.duration_ms,
            model.ron_mohm[n],
            d.peak_a,
            d.rms_a,
            d.blocking_v,
            d.turn_ons,
            d.turn_offs,
            d.conduction_j,
            d.diode_j,
            d.conduction_j * scale,
            d.diode_j * scale,
            d.on_va,
            d.off_va,
            model.e_on_mj,
            model.e_off_mj,
            estimate
        )
        .unwrap();
    }
    Ok(text.into_bytes())
}

fn parameters(ui: &mut Ui, area: Rect, selected: usize, x: &mut Input, busy: bool) {
    let mut side = ui.new_child(UiBuilder::new().id_salt("sic-values").max_rect(area));
    side.set_clip_rect(area);
    side.spacing_mut().item_spacing = Vec2::ZERO;
    ScrollArea::vertical()
        .id_salt("sic-scroll")
        .show(&mut side, |u| {
            let Some(model) = x.switching.as_mut() else {
                return;
            };
            if busy {
                u.disable();
            }
            band(u, &format!("Q{}   ·   SiC MOSFET", selected + 1));
            field(
                u,
                "RDS(on)",
                &mut model.ron_mohm[selected],
                "mΩ",
                0.0..=500.,
                0.1,
            );
            Frame::NONE
                .inner_margin(Margin::symmetric(12, 7))
                .show(u, |u| {
                    if u.button(tr("将此电阻应用至全部器件")).clicked() {
                        let value = model.ron_mohm[selected];
                        model.ron_mohm.fill(value);
                    }
                });
            band(u, "公共驱动与二极管");
            let dead_max = (200000. / x.afe_khz.max(x.dab_khz)).min(2000.);
            field(u, "死区时间", &mut model.dead_ns, "ns", 0.0..=dead_max, 1.);
            field(u, "二极管压降", &mut model.diode_v, "V", 0.0..=10., 0.025);
            band(u, "开关能量参考值");
            field(u, "Eon", &mut model.e_on_mj, "mJ", 0.0..=1000., 0.01);
            field(u, "Eoff", &mut model.e_off_mj, "mJ", 0.0..=1000., 0.01);
            Frame::NONE
                .inner_margin(Margin::symmetric(12, 9))
                .show(u, |u| {
                    u.spacing_mut().item_spacing.y = 10.;
                    for note in [
                "参考点为 2 kV、50 A。零表示未提供。按各次换流的电压和电流线性缩放，仅作估算。",
                "开关能量不参与母线求解。未模拟寄生过冲、反向恢复、结温或驱动波形。",
                "选中器件行可修改导通电阻。电流有效值包含关断时段。"
            ] {u.colored_label(MUTED,tr(note));}
                });
        });
}

fn group(i: usize) -> (&'static str, Color32) {
    match i / 4 {
        0 => ("AFE", BLUE),
        1 => ("MV", COPPER),
        _ => ("LV", TEAL),
    }
}

pub(super) fn show(
    ui: &mut Ui,
    area: Rect,
    state: &mut State,
    x: &mut Input,
    out: Option<&Output>,
    busy: bool,
) -> Option<Action> {
    let left = area.with_max_x(area.left() + if area.width() < 1020. { 235. } else { 268. });
    let body = area.with_min_x(left.right() + 1.);
    let old = x.switching.clone();
    let mut selection = state.device;
    parameters(ui, left, selection, x, busy);
    let p = ui.painter_at(area);
    line(&p, left.right_top(), left.right_bottom(), BORDER);
    let Some((model, report)) = x
        .switching
        .as_ref()
        .zip(out.and_then(|o| o.switching.as_ref()))
        .filter(|_| x.switching == old)
    else {
        label(
            &p,
            body.center(),
            Align2::CENTER_CENTER,
            if busy {
                "正在求解 SST"
            } else {
                "请先按 F5 求解当前 SST 工况。"
            },
            15.,
            TEAL,
        );
        return None;
    };
    let scale = 1e3 / x.duration_ms;
    let values = &report.devices;
    let mut top = ui.new_child(
        UiBuilder::new()
            .max_rect(body.with_max_y(body.top() + 42.).shrink2(vec2(15., 0.)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    top.strong(format!(
        "{}    ·    {:.2} ms",
        tr("全程器件应力"),
        x.duration_ms
    ));
    let export = top
        .with_layout(Layout::right_to_left(Align::Center), |row| {
            row.button(tr("器件应力 CSV")).clicked()
        })
        .inner;
    let totals = values.iter().fold([0.; 3], |[a, b, c], d| {
        [
            a + d.conduction_j * scale,
            b + d.diode_j * scale,
            c + model.switching_j(d) * scale,
        ]
    });
    let using_estimate = model.e_on_mj + model.e_off_mj > 0.;
    let cards = body
        .with_min_y(body.top() + 42.)
        .with_max_y(body.top() + 105.)
        .shrink2(vec2(12., 0.));
    p.rect_filled(cards, 4, BG);
    for (i, (title, color)) in [
        ("沟道导通损耗", BLUE),
        ("二极管损耗", COPPER),
        ("开关损耗估算", TEAL),
    ]
    .into_iter()
    .enumerate()
    {
        let x = cards.left() + cards.width() * (i as f32 + 0.5) / 3.;
        let val = if i == 2 && !using_estimate {
            tr("缺少参考能量")
        } else {
            format!("{:.2} W", totals[i])
        };
        label(
            &p,
            pos2(x, cards.center().y - 12.),
            Align2::CENTER_CENTER,
            title,
            13.,
            MUTED,
        );
        plain_label(
            &p,
            pos2(x, cards.center().y + 10.),
            Align2::CENTER_CENTER,
            val,
            16.,
            color,
        );
    }
    let table = body.with_min_y(cards.bottom() + 10.).shrink2(vec2(12., 0.));
    let h = ((table.height() - 12.) / 13.5).clamp(23., 40.);
    let mut grid = ui.new_child(UiBuilder::new().max_rect(table).id_salt("sic-rows"));
    grid.set_clip_rect(table);
    grid.spacing_mut().item_spacing = Vec2::ZERO;
    ScrollArea::vertical().show(&mut grid, |u| {
        let cols = [0.018, 0.205, 0.329, 0.447, 0.56, 0.70, 0.835, 0.982];
        let width = u.available_width();
        let r = spot(u, width, h);
        let p = u.painter();
        let font = if width < 740. { 11.5 } else { 13. };
        for (i, s) in [
            "器件编号",
            "mΩ",
            "A RMS",
            "峰值 A",
            "Vpk",
            "沟道 W",
            "二极管 W",
            "E_sw/t (W)",
        ]
        .iter()
        .enumerate()
        {
            label(
                p,
                pos2(r.left() + width * cols[i], r.center().y),
                if i == 0 {
                    Align2::LEFT_CENTER
                } else {
                    Align2::RIGHT_CENTER
                },
                s,
                font,
                MUTED,
            );
        }
        for (n, d) in values.iter().enumerate() {
            let (r, res) = u.allocate_exact_size(vec2(width, h), Sense::click());
            if res.clicked() {
                selection = n
            }
            let p = u.painter();
            let (name, color) = group(n);
            let hover = res.hovered();
            if n == selection || hover || n % 2 == 1 {
                p.rect_filled(
                    r,
                    0,
                    if n == selection {
                        MINT
                    } else if hover {
                        BAR
                    } else {
                        BG
                    },
                );
            }
            if n % 4 == 0 {
                line(p, r.left_top(), r.right_top(), BORDER);
            }
            p.rect_filled(r.with_max_x(r.left() + 3.).shrink2(vec2(0., 2.)), 0, color);
            let cols_text = [
                format!("Q{}  {name}", n + 1),
                format!("{:.1}", model.ron_mohm[n]),
                format!("{:.2}", d.rms_a),
                format!("{:.2}", d.peak_a),
                format!("{:.0}", d.blocking_v),
                format!("{:.3}", d.conduction_j * scale),
                format!("{:.3}", d.diode_j * scale),
                if using_estimate {
                    format!("{:.3}", model.switching_j(d) * scale)
                } else {
                    "—".into()
                },
            ];
            for (i, s) in cols_text.iter().enumerate() {
                plain_label(
                    p,
                    pos2(r.left() + width * cols[i], r.center().y),
                    if i == 0 {
                        Align2::LEFT_CENTER
                    } else {
                        Align2::RIGHT_CENTER
                    },
                    s,
                    font,
                    if i == 0 { color } else { INK },
                );
            }
            res.on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(format!(
                    "Q{}   {} {}    {} {}",
                    n + 1,
                    tr("开通次数"),
                    d.turn_ons,
                    tr("关断次数"),
                    d.turn_offs
                ));
        }
    });
    state.device = selection;
    export.then_some(Action::SstDevices)
}
