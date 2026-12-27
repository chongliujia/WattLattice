//! The bridge currents are signed by their contribution to commutation.
//! Both the current and its threshold are expressed on the indicated side.
use super::{plot::pretty, ui, Row, Settings, View};
use crate::{theme::*, workbench::band};
use eframe::egui::*;

impl View {
    /// Mutually exclusive table filters. Overlapping commutations prevent
    /// a ZVS decision, but never hide a known peak-current violation.
    pub(super) fn category(&self, r: &Row) -> usize {
        if !self.zvs || r.status != "PASS" {
            return ui::kind(r);
        }
        match r.zvs {
            Some(z) if !z.overlap && z.primary_ok && z.secondary_ok => 1,
            Some(z) if !z.overlap => 2,
            _ => 3,
        }
    }
    pub(super) fn titles(&self) -> [&'static str; 4] {
        if self.zvs {
            ["全部", "联合通过", "未通过", "待判定"]
        } else {
            ui::TITLES
        }
    }
}

pub(super) fn condition(r: &Row) -> &'static str {
    let Some(z) = r.zvs else {
        return "未找到解";
    };
    if z.overlap {
        return "死区重叠";
    }
    match (z.primary_ok, z.secondary_ok) {
        (true, true) => "双侧满足",
        (true, false) => "副边不足",
        (false, true) => "原边不足",
        (false, false) => "双侧不足",
    }
}

pub(super) fn tip(r: &Row) -> String {
    let Some(z) = r.zvs else { return String::new() };
    if z.overlap {
        return crate::i18n::tr("\n两桥死区重叠，独立换流近似无法判定 ZVS。");
    }
    [
        crate::i18n::tr(format!(
            "\nZVS 初筛    {}    ·    各桥本侧电流，正值有利",
            condition(r)
        )),
        crate::i18n::tr(format!(
            "\n原边 {:+.3} A    门槛 {:.3} A",
            z.primary_a, z.primary_min_a
        )),
        crate::i18n::tr(format!(
            "\n副边 {:+.3} A    门槛 {:.3} A",
            z.secondary_a, z.secondary_min_a
        )),
    ]
    .concat()
}

pub(super) fn inputs(ui: &mut Ui, settings: &mut Settings, view: &mut View, busy: bool) {
    band(ui, "ZVS 初筛依据");
    ui.add_enabled_ui(!busy, |ui| {
        let frame = Frame::NONE.inner_margin(Margin::symmetric(13, 8));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(6., 6.);
            let enabled = settings.charge.is_some();
            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_label(!enabled, crate::i18n::tr("仅判极性"))
                    .on_hover_text(crate::i18n::tr(
                        "仅检查换流电流正负，当前会话保留已输入的电荷参数",
                    ))
                    .clicked()
                    && enabled
                {
                    view.last_charge = settings.charge.take().unwrap_or_default();
                }
                if ui
                    .selectable_label(enabled, crate::i18n::tr("电荷估算"))
                    .on_hover_text(crate::i18n::tr("按死区内电流恒定估算换流电荷"))
                    .clicked()
                {
                    settings
                        .charge
                        .get_or_insert_with(|| view.last_charge.clone());
                }
            });
            if let Some(charge) = &mut settings.charge {
                let fields = [("原边 Cq", "pF"), ("副边 Cq", "pF"), ("死区时间", "ns")];
                let width = if crate::i18n::english() { 86. } else { 62. };
                for (idx, (name, unit)) in fields.into_iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add_sized([width, 24.], Label::new(crate::i18n::tr(name)));
                        let width = ui.available_width() - 44.;
                        ui.add(
                            TextEdit::singleline(&mut charge[idx])
                                .desired_width(width)
                                .id_salt(("zvs", idx))
                                .char_limit(24)
                                .margin(Margin::symmetric(5, 4)),
                        );
                        ui.colored_label(MUTED, crate::i18n::tr(unit));
                    });
                }
                let desc = "Cq = Qoss / V，单个开关位含并联。两桥共用死区，按恒流估算。";
                let help = format!(
                    "{}\n{}",
                    crate::i18n::tr("每个桥臂有两个开关位，门槛为 2 Cq V / 死区时间。"),
                    crate::i18n::tr("固定 Cq 近似，未模拟器件非线性和励磁电流。")
                );
                ui.add(Label::new(RichText::new(crate::i18n::tr(desc)).color(MUTED)).wrap())
                    .on_hover_text(help);
            } else {
                let desc = "仅检查两桥换流方向，未计器件电容和死区。";
                ui.add(Label::new(RichText::new(crate::i18n::tr(desc)).color(MUTED)).wrap());
            }
        });
    });
}

pub(super) fn detail(ui: &mut Ui, r: &Row, charge: bool) {
    let Some(z) = r.zvs else { return };
    band(
        ui,
        if charge {
            "ZVS 初筛    ·    电荷估算"
        } else {
            "ZVS 初筛    ·    仅判极性"
        },
    );
    if z.overlap {
        ui::note(
            ui,
            "两桥死区重叠，无法按独立换流判定。下列电流仅作参考。",
            WARN,
        );
    }
    for (name, a, minimum, ok) in [
        ("原边", z.primary_a, z.primary_min_a, z.primary_ok),
        ("副边", z.secondary_a, z.secondary_min_a, z.secondary_ok),
    ] {
        let area = spot(ui, ui.available_width(), if charge { 56. } else { 32. });
        let color = if z.overlap {
            MUTED
        } else if ok {
            TEAL
        } else {
            WARN
        };
        let state = if z.overlap {
            "待判定"
        } else if ok {
            "满足"
        } else if a <= 0. {
            "极性不足"
        } else {
            "不足"
        };
        let p = ui.painter_at(area);
        let left = area.left_top() + vec2(13., 16.);
        let right = pos2(area.right() - 14., left.y);
        label(
            &p,
            left,
            Align2::LEFT_CENTER,
            format!("{name}   {state}"),
            13.5,
            color,
        );
        label(
            &p,
            right,
            Align2::RIGHT_CENTER,
            format!("{} A", pretty(a)),
            14.5,
            color,
        );
        if charge {
            label(
                &p,
                left + vec2(0., 23.),
                Align2::LEFT_CENTER,
                format!("门槛 {} A", pretty(minimum)),
                12.5,
                MUTED,
            );
            let margin = if z.overlap {
                "—".into()
            } else {
                format!("{} A", pretty(a - minimum))
            };
            label(
                &p,
                right + vec2(0., 23.),
                Align2::RIGHT_CENTER,
                format!("裕量 {margin}"),
                12.5,
                color,
            );
        }
        line(&p, area.left_bottom(), area.right_bottom(), BAR);
    }
    ui::note(
        ui,
        "各桥本侧换流电流，正值有利。初筛结果不保证实际 ZVS。",
        MUTED,
    );
}
