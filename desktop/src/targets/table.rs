use super::model::{Point, Preview, Targets};
use crate::{
    design::{Grade, Project},
    i18n::tr,
    theme::*,
};
use eframe::egui::*;

fn status(point: Point, limit: f64) -> (&'static str, Color32) {
    match point.peak_a {
        None => ("功率不可达", WARN),
        Some(a) if a > limit => ("峰值超限", WARN),
        Some(_) => ("峰值未超限", TEAL),
    }
}

fn number(value: f64, digits: usize, unit: &str) -> String {
    let text = format!("{value:.digits$}");
    if text.len() > 9 || (value != 0. && value.abs() < 0.5 * 10f64.powi(-(digits as i32))) {
        format!("{value:.2e} {unit}")
    } else {
        format!("{text} {unit}")
    }
}

pub(super) fn render(ui: &mut Ui, area: Rect, doc: &Project, t: Targets, v: &Preview) {
    let p = ui.painter_at(area);
    let at = |x, y| area.min + vec2(x, y);
    let right = area.width();
    let rule = |y| line(&p, at(0., y), at(right, y), BORDER);
    label(&p, at(0., 17.), Align2::LEFT_CENTER, "单移相预览", 14., INK);
    rule(35.);
    let c = v.circuit;
    let m = v.magnetic;
    let columns = [(right - 126., "电力电子", c), (right, "磁件设计", m)];
    for (x, name, point) in columns {
        label(&p, at(x, 17.), Align2::RIGHT_CENTER, name, 14., INK);
        let (text, color) = status(point, t.limit);
        label(&p, at(x, 234.), Align2::RIGHT_CENTER, text, 13., color);
    }
    let margin = |point: Point| point.peak_a.map(|a| t.limit - a);
    let pair = |a, b| [Some(a), Some(b)];
    let rows = [
        ("总串联电感", pair(v.series_uh, v.leakage_uh), 3, "µH"),
        ("外接电感", pair(v.series_uh - v.leakage_uh, 0.), 3, "µH"),
        ("外接电阻", pair(v.resistance_mohm, 0.), 2, "mΩ"),
        ("输出功率", [c.pout_kw, m.pout_kw], 3, "kW"),
        ("移相角", [c.phase_deg, m.phase_deg], 2, "°"),
        ("原边有效值", [c.rms_a, m.rms_a], 2, "A"),
        ("原边峰值", [c.peak_a, m.peak_a], 2, "A"),
        ("峰值裕量", [margin(c), margin(m)], 2, "A"),
        ("90° 时的输出功率", pair(c.p90_kw, m.p90_kw), 3, "kW"),
    ];
    for (i, (name, values, digits, unit)) in rows.into_iter().enumerate() {
        let y = 48. + i as f32 * 20.5;
        label(&p, at(0., y), Align2::LEFT_CENTER, name, 13.5, MUTED);
        for ((x, _, point), value) in columns.into_iter().zip(values) {
            let color = match (point.peak_a, name) {
                (Some(_), "原边峰值" | "峰值裕量") => status(point, t.limit).1,
                (None, "90° 时的输出功率") => WARN,
                _ => INK,
            };
            let s = value.map_or_else(|| "—".into(), |n| number(n, digits, unit));
            plain_label(&p, at(x, y), Align2::RIGHT_CENTER, s, 14., color);
        }
    }
    rule(249.);
    let outside = doc.design.grade == Grade::N87
        && wl_materials::n87_specific_w_kg(t.khz * 1000., v.peak_mt).is_none();
    label(
        &p,
        at(0., 268.),
        Align2::LEFT_CENTER,
        "方波峰值磁密",
        13.5,
        MUTED,
    );
    if outside {
        label(
            &p,
            at(right - 110., 268.),
            Align2::RIGHT_CENTER,
            "超出 N87 铁损拟合范围",
            13.,
            WARN,
        );
    }
    plain_label(
        &p,
        at(right, 268.),
        Align2::RIGHT_CENTER,
        number(v.peak_mt, 2, "mT"),
        14.,
        INK,
    );
    ui.interact(
        area.with_min_y(area.top() + 249.),
        ui.id().with("peak-guide"),
        Sense::hover(),
    )
    .on_hover_text(tr(
        "按理想方波估算峰值磁密。N87 铁损拟合仅限 10–200 kHz、15–60 mT，超出范围时不估算铁损。",
    ));
}
