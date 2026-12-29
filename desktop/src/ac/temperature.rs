//! Additional inputs and results for the window heat solver.
use super::{band, input, line_controls, note, row, HeatRequest};
use crate::{i18n::tr, theme::*};
use eframe::egui::*;
use std::fmt::Write;
use wl_studio::{ac::Feedback, heat::Output};

pub(super) fn coefficient(ui: &mut Ui, key: &str, value: &mut f64, film: bool, speed: f64) {
    let rect = spot(ui, ui.available_width(), 31.);
    label(
        ui.painter(),
        rect.left_center() + vec2(13., 0.),
        Align2::LEFT_CENTER,
        key,
        13.5,
        MUTED,
    );
    let unit = if film { "W/(m²·K)" } else { "W/(m·K)" };
    label(
        ui.painter(),
        rect.right_center() - vec2(9., 0.),
        Align2::RIGHT_CENTER,
        unit,
        12.,
        MUTED,
    );
    let edit = Rect::from_center_size(rect.right_center() - vec2(101., 0.), vec2(73., 24.));
    ui.push_id(("conductivity", key), |ui| {
        ui.place(
            edit,
            DragValue::new(value)
                .range(0.001..=if film { 1e6 } else { 1e4 })
                .speed(speed)
                .max_decimals(3)
                .clamp_existing_to_range(false),
        )
    });
}

pub(super) fn controls(ui: &mut Ui, field: &mut HeatRequest, ambient_c: Option<f64>) {
    band(ui, "导热与边界条件");
    if let Some(ambient) = ambient_c {
        field.ambient_c = ambient;
    } else {
        input(
            ui,
            "环境温度",
            &mut field.ambient_c,
            "°C",
            0.0..=179.99,
            0.5,
        );
    }
    let s = &mut field.settings;
    coefficient(ui, "铜导热系数", &mut s.copper_w_mk, false, 1.);
    coefficient(
        ui,
        if field.assembly.is_some() {
            "窗口填充"
        } else {
            "绝缘导热系数"
        },
        &mut s.insulation_w_mk,
        false,
        0.01,
    );
    coefficient(ui, "边界换热系数", &mut s.h_w_m2k, true, 10.);
    note(
        ui,
        if field.assembly.is_some() {
            super::assembly::CONTACT
        } else {
            "示例参数。非铜区按同一种填充材料处理，窗口四边与环境换热。"
        },
        MUTED,
    );
}

fn turn_id(field: &Output, turn: usize) -> (bool, usize) {
    let primary = field.primary[turn];
    let index = field.primary[..=turn]
        .iter()
        .filter(|&&v| v == primary)
        .count();
    (primary, index)
}

pub(super) fn summary(
    ui: &mut Ui,
    f: &Output,
    electrical_c: f64,
    iterated: bool,
    feedback: Option<&Feedback>,
) -> bool {
    band(ui, "铜箔热点");
    let (primary, index) = turn_id(f, f.peak_turn);
    let r = spot(ui, ui.available_width(), 48.);
    label(
        ui.painter(),
        r.left_center() + vec2(13., 0.),
        Align2::LEFT_CENTER,
        format!("{}{index}", if primary { "P" } else { "S" }),
        17.,
        INK,
    );
    label(
        ui.painter(),
        r.right_center() - vec2(14., 0.),
        Align2::RIGHT_CENTER,
        format!("{:.2} °C", f.peak_c),
        21.,
        COPPER,
    );
    row(ui, "热点坐标 x", &format!("{:.3} mm", f.peak_x_mm));
    row(ui, "热点坐标 y", &format!("{:.3} mm", f.peak_y_mm));
    row(ui, "铜区平均温度", &format!("{:.2} °C", f.copper_mean_c));
    row(ui, "热点温升", &format!("{:.2} K", f.peak_c - f.ambient_c));
    if f.peak_c > 180. {
        note(
            ui,
            "热点超过铜电导率模型的 180 °C 上限。请复核散热、材料参数与电流。",
            WARN,
        );
    }
    if let Some(a) = &f.assembly {
        band(ui, "磁芯与绕组热平衡");
        super::assembly::core_rows(
            ui,
            &a.core,
            a.core_w,
            f.source_w - a.core_w,
            a.local.is_some(),
        );
    } else {
        band(ui, "窗口热平衡");
    }
    row(
        ui,
        "窗口铜损",
        &format!("{:.3} W", f.turn_loss_w.iter().sum::<f64>()),
    );
    row(
        ui,
        "边界散热",
        &format!("{:.3} W", f.outward_w.iter().sum::<f64>()),
    );
    row(ui, "热平衡残差", &format!("{:.2e} W", f.balance_w));
    row(ui, "环境温度", &format!("{:.2} °C", f.ambient_c));
    if let Some(fb) = feedback {
        super::feedback::sigma_range(ui, fb);
    } else {
        row(
            ui,
            if iterated {
                "交流场用铜温"
            } else {
                "固定铜温"
            },
            &format!("{electrical_c:.2} °C"),
        );
    }
    let export = line_controls(ui).button(tr("逐匝温度 CSV")).clicked();
    if iterated {
        note(
            ui,
            "交流场使用双节点热网络的铜温。二维热场独立使用四边换热条件，两种模型的温升不可相加。",
            BLUE,
        );
    }
    note(
        ui,
        if let Some(a) = &f.assembly {
            super::assembly::model(a)
        } else if feedback.is_some() {
            "每匝用一个平均温度更新电导率。热源仅含窗口直段铜损，未计铁损和端部传热。"
        } else {
            "热源仅含窗口直段铜损。二维温度场单独求解，不反馈到交流场，未计铁损和端部传热。"
        },
        MUTED,
    );
    band(ui, "四边散热功率");
    for (label, value) in ["x = 0", "x = W", "y = 0", "y = H"]
        .into_iter()
        .zip(f.outward_w)
    {
        row(ui, label, &format!("{value:.2} W"));
    }
    export
}

pub(super) fn csv(f: &Output, feedback: Option<&Feedback>) -> Vec<u8> {
    let mut text = String::from("schema,source,turn,winding,winding_turn,loss_w,mean_c,peak_c,ambient_c,copper_w_mk,insulation_w_mk,h_w_m2k");
    let version = if feedback.is_some() {
        text.push_str(",ac_temperature_c,conductivity_s_m,residual_k");
        2
    } else {
        1
    };
    text.push('\n');
    let settings = f.settings;
    for i in 0..f.primary.len() {
        let (primary, index) = turn_id(f, i);
        write!(
            &mut text,
            "wl.turn-temperatures.v{version},simulation,{},{},{},{},{},{},{},{},{},{}",
            i + 1,
            if primary { "primary" } else { "secondary" },
            index,
            f.turn_loss_w[i],
            f.turn_mean_c[i],
            f.turn_peak_c[i],
            f.ambient_c,
            settings.copper_w_mk,
            settings.insulation_w_mk,
            settings.h_w_m2k
        )
        .unwrap();
        if let Some(fb) = feedback {
            let input = fb.turn_temperature_c[i];
            write!(
                &mut text,
                ",{input},{},{}",
                fb.turn_conductivity_s_m[i],
                (input - f.turn_mean_c[i]).abs()
            )
            .unwrap();
        }
        text.push('\n');
    }
    text.into_bytes()
}
