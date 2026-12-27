//! The trigger observes the selected signal. It never edits a project.
use super::{noise::Signal, trigger::Trigger};
use crate::{theme::*, workbench::input};
use eframe::egui::*;

impl Trigger {
    pub fn menu(&mut self, bar: &mut Ui, signal: Signal<'_>, compact: bool) {
        let edit = bar
            .add(Button::new(crate::i18n::tr("触发")).selected(self.enabled))
            .on_hover_text(crate::i18n::tr("设置触发通道、边沿、电平和余辉"));
        Popup::from_toggle_button_response(&edit)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .layout(Layout::top_down(Align::Min))
            .width(292.)
            .show(|ui| {
                ui.set_width(292.);
                ui.spacing_mut().item_spacing = vec2(5., 5.);
                ui.horizontal(|ui| {
                    ui.strong(crate::i18n::tr("边沿触发"));
                    ui.colored_label(MUTED, crate::i18n::tr("预触发 20%"));
                });
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(!self.enabled, crate::i18n::tr("自由滚动"))
                        .clicked()
                    {
                        self.enabled = false;
                    }
                    for (up, name) in [(true, "上升沿"), (false, "下降沿")] {
                        if ui
                            .selectable_label(
                                self.enabled && self.rising == up,
                                crate::i18n::tr(name),
                            )
                            .clicked()
                        {
                            self.enabled = true;
                            self.rising = up;
                        }
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("触发源"));
                    for i in 1..=3 {
                        if ui
                            .selectable_value(
                                &mut self.channel,
                                i,
                                crate::i18n::tr(["I", "V1", "V2"][i - 1]),
                            )
                            .on_hover_text(crate::i18n::tr(signal.channels[i - 1]))
                            .changed()
                        {
                            self.level = 0.;
                        }
                    }
                    ui.colored_label(MUTED, crate::i18n::tr(signal.channels[self.channel - 1]));
                });
                let unit = if self.channel == 1 { "A" } else { "V" };
                input(ui, "触发电平", &mut self.level, unit, -1e9..=1e9, 0.1);
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("零电平")).clicked() {
                        self.level = 0.;
                    }
                    if ui
                        .button(crate::i18n::tr("幅值中点"))
                        .on_hover_text(crate::i18n::tr("取单次仿真所选通道最大值与最小值的中点"))
                        .clicked()
                    {
                        let (lo, hi) = signal
                            .trace
                            .iter()
                            .map(|r| r[self.channel])
                            .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| {
                                (l.min(x), h.max(x))
                            });
                        self.level = (0.5 * lo + 0.5 * hi).clamp(-1e9, 1e9);
                    }
                });
                ui.separator();
                ui.add_enabled(
                    self.enabled,
                    Checkbox::new(&mut self.persistence, crate::i18n::tr("保留余辉")),
                );
                ui.add(
                    Label::new(
                        RichText::new(crate::i18n::tr(
                            "余辉叠加最近的触发记录。窗口 CSV 只保存当前帧，时间为绝对仿真时间。",
                        ))
                        .size(12.)
                        .color(MUTED),
                    )
                    .wrap(),
                );
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            Button::new(RichText::new(crate::i18n::tr("完成")).color(WHITE))
                                .fill(TEAL),
                        )
                        .clicked()
                    {
                        ui.close();
                    }
                });
            });
        if !compact
            && bar
                .add_enabled(
                    self.enabled,
                    Button::selectable(self.persistence && self.enabled, crate::i18n::tr("余辉")),
                )
                .on_hover_text(crate::i18n::tr("叠加最近的触发记录，越早的记录越淡"))
                .on_disabled_hover_text(crate::i18n::tr("先选择上升沿或下降沿触发"))
                .clicked()
        {
            self.persistence = !self.persistence;
        }
    }
}
