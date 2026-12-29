//! Result rail and iteration log for turn-resolved conductivity feedback.
use super::{band, heat, line_controls, note, row};
use crate::{i18n::tr, theme::MUTED};
use eframe::egui::Ui;
use std::fmt::Write;
use wl_studio::ac::{conductivity, Feedback, Harmonic};

pub(super) fn max_skin(h: &Harmonic) -> f64 {
    h.turn_skin_mm.iter().copied().fold(h.skin_mm, f64::max)
}

pub(super) fn sigma_range(ui: &mut Ui, fb: &Feedback) {
    let values = &fb.turn_conductivity_s_m;
    let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = values.iter().copied().fold(0., f64::max);
    row(
        ui,
        "逐匝 σ",
        &format!("{:.2} – {:.2} MS/m", lo * 1e-6, hi * 1e-6),
    );
}

pub(super) fn summary(
    ui: &mut Ui,
    fb: &Feedback,
    assembly: Option<&wl_studio::heat::Assembly>,
) -> bool {
    let Some(last) = fb.steps.last() else {
        return false;
    };
    let cold = &fb.steps[0];
    band(ui, "稳态收敛检查");
    row(ui, "迭代次数", &fb.steps.len().to_string());
    row(ui, "最大匝温残差", &format!("{:.3e} K", last.residual_k));
    row(
        ui,
        "最大节点变化",
        &format!("{:.3e} K", last.field_change_k),
    );
    row(ui, "收敛阈值", &format!("≤ {:.3} K", fb.tolerance_k));
    let export = line_controls(ui).button(tr("逐匝迭代 CSV")).clicked();
    heat::copper_comparison(ui, [cold.dc_w, cold.loss_w], [last.dc_w, last.loss_w]);
    band(ui, "首轮与稳态");
    row(
        ui,
        "热点",
        &format!("{:.2} → {:.2} °C", cold.peak_c, last.peak_c),
    );
    row(
        ui,
        "原边有效值",
        &format!("{:.2} → {:.2} A", cold.rms_a, last.rms_a),
    );
    if let (Some(a), Some(b)) = (cold.phase_deg, last.phase_deg) {
        row(ui, "移相角", &format!("{a:.3} → {b:.3}°"));
    }
    if let (Some(a), Some(b)) = (cold.peak_a, last.peak_a) {
        row(ui, "带限峰值", &format!("{a:.2} → {b:.2} A"));
    }
    sigma_range(ui, fb);
    note(
        ui,
        if let Some(a) = assembly {
            super::assembly::model(a)
        } else {
            "每匝用一个平均温度更新电导率。热源仅含窗口直段铜损，未计铁损和端部传热。"
        },
        MUTED,
    );
    export
}

pub(super) fn csv(fb: &Feedback) -> Vec<u8> {
    let mut text = String::from("schema,source,iteration,turn,ac_temperature_c,mean_c,conductivity_s_m,residual_k,peak_c,loss_w,dc_w,rms_a,phase_deg,peak_a,field_change_k,turn_loss_w\n");
    for (index, step) in fb.steps.iter().enumerate() {
        let phase = step.phase_deg.map(|v| v.to_string()).unwrap_or_default();
        let peak = step.peak_a.map(|v| v.to_string()).unwrap_or_default();
        for (id, &input) in step.turn_temperature_c.iter().enumerate() {
            let mean = step.turn_mean_c[id];
            writeln!(&mut text, "wl.turn-feedback.v1,simulation,{},{},{input},{mean},{},{},{},{},{},{},{phase},{peak},{},{}",
                index+1, id+1, conductivity(input), (input-mean).abs(), step.peak_c, step.loss_w, step.dc_w,
                step.rms_a, step.field_change_k, step.turn_loss_w[id]).unwrap();
        }
    }
    text.into_bytes()
}
