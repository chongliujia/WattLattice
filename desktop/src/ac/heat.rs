//! Controls and result rail for the steady-state winding/core thermal network.
use super::{band, input, line_controls, note, row, thermal, Output};
use crate::{i18n::tr, theme::*};
use eframe::egui::*;

pub(super) fn controls(ui: &mut Ui, t: &mut thermal::Settings) {
    band(ui, "稳态热网络");
    input(ui, "环境温度", &mut t.ambient_c, "°C", 0.0..=179.99, 0.5);
    input(
        ui,
        "绕组至环境",
        &mut t.winding_ambient_mk_w,
        "mK/W",
        0.001..=1e6,
        0.1,
    );
    input(
        ui,
        "磁芯至环境",
        &mut t.core_ambient_mk_w,
        "mK/W",
        0.001..=1e6,
        0.1,
    );
    input(
        ui,
        "绕组与磁芯",
        &mut t.winding_core_mk_w,
        "mK/W",
        0.001..=1e6,
        0.1,
    );
    note(
        ui,
        "默认热阻仅作示例，请按实际散热条件修改。1 mK/W = 0.001 K/W。",
        MUTED,
    );
}

pub(super) fn copper_comparison(
    ui: &mut Ui,
    [cold_dc, cold_total]: [f64; 2],
    [dc, total]: [f64; 2],
) {
    let header = spot(ui, ui.available_width(), 30.);
    let left = header.left() + 13.;
    let right = header.right() - 15.;
    let middle = right - 0.32 * header.width();
    let p = ui.painter();
    p.rect_filled(header, 0, BG);
    line(p, header.left_top(), header.right_top(), BORDER);
    for (title, x, align) in [
        ("铜损 W", left, Align2::LEFT_CENTER),
        ("环境温度下", middle, Align2::RIGHT_CENTER),
        ("稳态值", right, Align2::RIGHT_CENTER),
    ] {
        label(p, pos2(x, header.center().y), align, title, 13., INK);
    }
    ui.interact(header, ui.id().with("copper-terms"), Sense::hover())
        .on_hover_text(tr(
            "均匀电流损耗按该步各匝有效值和直流电阻计算，其余为附加铜损。两列使用相同激励设置。",
        ));
    for (key, initial, final_w) in [
        ("均匀电流损耗", cold_dc, dc),
        ("附加铜损", cold_total - cold_dc, total - dc),
        ("合计", cold_total, total),
    ] {
        let r = spot(ui, ui.available_width(), 26.);
        let y = r.center().y;
        label(
            ui.painter(),
            pos2(left, y),
            Align2::LEFT_CENTER,
            key,
            13.,
            MUTED,
        );
        for (watts, x, color) in [(initial, middle, MUTED), (final_w, right, INK)] {
            let text = if watts.abs() >= 1e5 {
                format!("{watts:.2e}")
            } else {
                format!("{watts:.2}")
            };
            ui.painter().text(
                pos2(x, y),
                Align2::RIGHT_CENTER,
                text,
                TextStyle::Monospace.resolve(ui.style()),
                color,
            );
        }
    }
}

pub(super) fn summary(ui: &mut Ui, t: &thermal::Output, o: &Output) -> bool {
    band(ui, "稳态平均温度");
    let rect = spot(ui, ui.available_width(), 51.);
    label(
        ui.painter(),
        rect.left_center() + vec2(13., 0.),
        Align2::LEFT_CENTER,
        "绕组",
        14.,
        INK,
    );
    label(
        ui.painter(),
        rect.right_center() - vec2(14., 0.),
        Align2::RIGHT_CENTER,
        format!("{:.2} °C", t.winding_c),
        21.,
        COPPER,
    );
    row(ui, "磁芯", &format!("{:.2} °C", t.core_c));
    row(
        ui,
        "绕组温升",
        &format!("{:.2} K", t.winding_c - t.settings.ambient_c),
    );
    row(
        ui,
        "磁芯温升",
        &format!("{:.2} K", t.core_c - t.settings.ambient_c),
    );
    if let Some(sigma) = o.conductivity_s_m {
        row(ui, "电导率", &format!("{:.2} MS/m", sigma * 1e-6));
    }
    if let Some(cold) = t.steps.first() {
        copper_comparison(ui, [cold.dc_w, cold.winding_w], [o.dc_w, t.winding_w]);
    }
    band(ui, "损耗与散热");
    row(ui, "N87 参考铁损", &format!("{:.3} W", t.core_w));
    row(ui, "峰值磁密", &format!("{:.2} mT", t.peak_mt));
    row(
        ui,
        "总散热",
        &format!("{:.2} W", t.winding_to_air_w + t.core_to_air_w),
    );
    row(ui, "热平衡残差", &format!("{:.2e} W", t.balance_w));
    if let Some(pt) = &o.coupled {
        band(ui, "耦合工作点");
        row(ui, "移相角", &format!("{:.3}°", pt.phase_deg));
        row(ui, "原边有效值", &format!("{:.2} A", pt.rms_a));
        row(ui, "带限峰值", &format!("{:.2} A", pt.peak_a));
    }
    let export = line_controls(ui).button(tr("电热迭代 CSV")).clicked();
    note(
        ui,
        "铁损固定采用 N87 近室温估算。仅含窗口直段铜损，不含端部和外接电阻发热。节点平均温度不能代表热点。",
        MUTED,
    );
    export
}
