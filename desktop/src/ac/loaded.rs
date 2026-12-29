//! Equal-output-power comparison. Keep harmonic map selection separate
//! from the all-order comparison and from the physical winding ports.
use super::{band, fringing_plot, heat_plot::number, line_controls, note, row, Stage};
use crate::{i18n::tr, theme::*};
use eframe::egui::*;
use std::{fmt::Write, time::Duration};
use wl_studio::ac::loaded::Study;

pub(super) fn stage(s: &Stage, fine: usize) -> String {
    let title = if s.iteration == 1 {
        "绕组端口"
    } else {
        "合成场与损耗"
    };
    let mesh = if s.resolution == fine {
        "细网格"
    } else {
        "粗网格"
    };
    format!("{title}    ·    H{}    ·    {mesh}", s.order)
}

pub(super) fn history(ui: &mut Ui, data: &Study) {
    band(ui, "总铜损 · 粗 / 细网格");
    for (label, p) in [("无气隙", &data.closed), ("有气隙", &data.gapped)] {
        row(
            ui,
            label,
            &format!("{:.3} / {:.3} W", p.coarse_loss_w, p.loss_w),
        );
    }
    row(
        ui,
        "铜损差值",
        &format!(
            "{:+.3} / {:+.3} W",
            data.coarse_delta_loss_w, data.delta_loss_w
        ),
    );
    note(ui, "每组网格独立求解移相角。差值为有气隙减无气隙。", MUTED);
}

pub(super) fn summary(ui: &mut Ui, data: &Study, closed: bool) -> bool {
    let point = if closed { &data.closed } else { &data.gapped };
    band(
        ui,
        if closed {
            "无气隙 · 工作点"
        } else {
            "有气隙 · 工作点"
        },
    );
    row(ui, "输出功率", &format!("{:.3} kW", point.pout_w * 1e-3));
    row(ui, "移相角", &format!("{:.3}°", point.phase_deg));
    row(ui, "原边有效值", &format!("{:.3} A", point.primary_rms_a));
    row(ui, "副边有效值", &format!("{:.3} A", point.secondary_rms_a));
    row(ui, "原边峰值", &format!("{:.2} A", point.primary_peak_a));
    row(ui, "原边峰值上限", &format!("{:.2} A", data.peak_limit_a));
    if point.primary_peak_a > data.peak_limit_a {
        note(ui, "带限峰值超限", WARN);
    }
    band(ui, "直段铜损 · 全部阶次");
    row(ui, "总铜损", &format!("{:.4} W", point.loss_w));
    row(ui, "涡流损耗", &format!("{:.4} W", point.eddy_w));
    row(
        ui,
        "均匀电流铜损",
        &format!("{:.4} W", point.loss_w - point.eddy_w),
    );
    let export = line_controls(ui).button(tr("带载谐波 CSV")).clicked();
    band(ui, "两种磁芯对照");
    row(ui, "铜损变化", &format!("{:+.4} W", data.delta_loss_w));
    if let Some(i) = fringing_plot::largest_rise(data) {
        let turn = fringing_plot::turn_name(&data.harmonics[0].field, i);
        row(
            ui,
            "单匝最大增幅",
            &format!("{turn}  {:+.4} W", data.turns[i].delta_w),
        );
    }
    row(ui, "涡流增量", &format!("{:+.4} W", data.delta_eddy_w));
    row(
        ui,
        "最大网格变化",
        &format!("{:.2} %", data.mesh_change() * 100.),
    );
    row(ui, "端口功率残差", &format!("{:.2e} W", point.balance_w));
    note(
        ui,
        "带载时励磁与负载电流共同作用。请检查各匝增减，勿另加空载损耗。",
        MUTED,
    );
    export
}

pub(super) fn show(ui: &mut Ui, area: Rect, study: &Study, selected: &mut usize) {
    let strip = area.with_max_y(area.top() + 44.);
    let mut bar = ui.new_child(
        UiBuilder::new()
            .max_rect(strip.shrink2(vec2(12., 4.)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    bar.colored_label(TEAL, RichText::new(tr("带载气隙对照")).strong());
    bar.label(format!("{} kW", study.target_w * 1e-3));
    bar.separator();
    bar.label(tr("场图阶次"));
    for (i, h) in study.harmonics.iter().enumerate() {
        bar.selectable_value(selected, i, format!("H{}", h.order))
            .on_hover_text(tr("仅切换场图。下方柱状图和总铜损始终包含全部已求解阶次。"));
    }
    let f = &study.harmonics[*selected].field;
    let b = if fringing_plot::closed(ui) {
        f.closed.b_rms_mt
    } else {
        f.gapped.b_rms_mt
    };
    if bar.available_width() > 155. {
        bar.separator();
        bar.label(format!("B = {} mT RMS", number(b, 2)))
            .on_hover_text(tr("左柱中线截面平均磁密相量的模"));
    }
    fringing_plot::draw(ui, area.with_min_y(strip.bottom()), f, Some(study));
    line(
        ui.painter(),
        strip.left_bottom(),
        strip.right_bottom(),
        BORDER,
    );
}

pub(super) fn status(data: &Study, t: Duration) -> (Color32, String) {
    let mut text = tr(format!(
        "带载对照完成   {:.0} ms    ·    等输出功率    ·    无气隙 → 有气隙    ·    仅计所选谐波",
        t.as_secs_f64() * 1000.
    ));
    if data.peak_exceeded() {
        text.push_str(&tr("    ·    对照中存在原边峰值超限"));
    }
    let coarse = data.mesh_change() > 0.03;
    if coarse {
        text.push_str(&tr("    ·    建议加密网格复核"));
    }
    (
        if coarse || data.peak_exceeded() {
            WARN
        } else {
            TEAL
        },
        text,
    )
}

pub(super) fn turns_csv(data: &Study) -> Vec<u8> {
    let mut out=String::from("schema,source,turn,primary,clearance_mm,closed_w,gapped_w,delta_w,closed_eddy_w,gapped_eddy_w\n");
    for (i, t) in data.turns.iter().enumerate() {
        writeln!(
            out,
            "wl.loaded-gap-turns.v1,simulation,{},{},{},{},{},{},{},{}",
            i + 1,
            t.primary,
            t.clearance_mm,
            t.closed_w,
            t.gapped_w,
            t.delta_w,
            t.closed_eddy_w,
            t.gapped_eddy_w
        )
        .unwrap();
    }
    out.into_bytes()
}

pub(super) fn harmonics_csv(data: &Study) -> Vec<u8> {
    let mut out=String::from("schema,source,case,order,frequency_hz,primary_re_a,primary_im_a,secondary_re_a,secondary_im_a,b_rms_mt,loss_w,dc_w,eddy_w\n");
    for name in ["closed", "gapped"] {
        for h in &data.harmonics {
            let f = &h.field;
            let case = if name == "closed" {
                &f.closed
            } else {
                &f.gapped
            };
            let port = case.port.as_ref().unwrap();
            writeln!(
                out,
                "wl.loaded-gap-harmonics.v1,simulation,{name},{},{},{},{},{},{},{},{},{},{}",
                h.order,
                f.frequency_hz,
                port.primary_a[0],
                port.primary_a[1],
                port.secondary_a[0],
                port.secondary_a[1],
                case.b_rms_mt,
                case.loss_w,
                case.dc_w,
                case.eddy_w
            )
            .unwrap();
        }
    }
    out.into_bytes()
}
