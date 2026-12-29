use super::*;
use crate::{
    theme::*,
    workbench::{band, row},
};
use eframe::egui::*;

pub(super) fn strip(ui: &mut Ui, rect: Rect, right: bool) -> Ui {
    let layout = if right {
        Layout::right_to_left(Align::Center)
    } else {
        Layout::left_to_right(Align::Center)
    };
    let mut u = ui.new_child(
        UiBuilder::new()
            .max_rect(rect.shrink2(vec2(12., 2.)))
            .layout(layout),
    );
    u.spacing_mut().item_spacing.x = 7.;
    u
}

pub(super) fn kind(r: &Row) -> usize {
    match r.status.as_str() {
        "PASS" => 1,
        "PEAK_LIMIT" => 2,
        _ => 3,
    }
}
pub(super) const TITLES: [&str; 4] = ["全部", "限值内", "峰值超限", "未找到解"];
pub(super) const COLORS: [Color32; 4] = [INK, TEAL, WARN, MUTED];

fn aside<T>(ui: &mut Ui, rect: Rect, id: &str, render: impl FnOnce(&mut Ui) -> T) -> T {
    let mut u = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
    u.set_clip_rect(rect);
    u.spacing_mut().item_spacing = Vec2::ZERO;
    ScrollArea::vertical()
        .id_salt(id)
        .show(&mut u, render)
        .inner
}
pub(super) fn note(ui: &mut Ui, text: &str, color: Color32) {
    Frame::NONE
        .inner_margin(Margin::symmetric(13, 9))
        .show(ui, |ui| {
            ui.add(Label::new(RichText::new(crate::i18n::tr(text)).color(color)).wrap());
        });
}
fn inputs(ui: &mut Ui, doc: &mut Project, view: &mut View, busy: bool) {
    let phase = doc.circuit.manual_phase;
    let mut axes = doc.sweep_settings.axes(doc);
    let nom = nominal(doc);
    band(ui, "扫描参数");
    let units = ["V", "V", "kHz", if phase { "°" } else { "kW" }];
    let names = names(phase);
    ui.add_enabled_ui(!busy, |ui| {
        Frame::NONE
            .inner_margin(Margin::symmetric(13, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = vec2(6., 5.);
                let mut edited = false;
                for j in 0..4 {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(crate::i18n::tr(names[j])).color(INK));
                        ui.label(RichText::new(crate::i18n::tr(units[j])).color(MUTED));
                    });
                    edited |= ui
                        .add(
                            TextEdit::singleline(&mut axes[j])
                                .id_salt(("axes", j, phase))
                                .char_limit(500)
                                .desired_width(f32::INFINITY)
                                .margin(Margin::symmetric(7, 6)),
                        )
                        .changed();
                    ui.add_space(3.);
                }
                let target = doc.sweep_settings.active(phase);
                if edited {
                    *target = Some(axes);
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(crate::i18n::tr("仅当前值"))
                        .on_hover_text(crate::i18n::tr("四个参数均使用当前原理图的值"))
                        .clicked()
                    {
                        *target = Some(nom.map(|v| v.to_string()));
                    }
                    if ui
                        .button(crate::i18n::tr("恢复默认"))
                        .on_hover_text(crate::i18n::tr("按当前原理图重新生成扫描范围"))
                        .clicked()
                    {
                        *target = None;
                    }
                });
                if !phase {
                    ui.add_space(4.);
                    if ui
                        .checkbox(
                            &mut doc.sweep_settings.foil,
                            crate::i18n::tr("计算频变铜损"),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "使用交流铜损页的铜温、厚度占比、网格和最高阶次。仅适用于铜箔绕组。",
                        ))
                        .changed()
                    {
                        view.foil = doc.sweep_settings.foil;
                        view.zvs = false;
                        view.filter = 0;
                    }
                }
                ui.add_space(3.);
                ui.add(
                    Label::new(
                        RichText::new(crate::i18n::tr(
                            "逗号或空格分隔，每项最多 24 个值，共计最多 4096 个工况。",
                        ))
                        .color(MUTED),
                    )
                    .wrap(),
                );
            });
    });
}
fn electrical(ui: &mut Ui, doc: &Project) {
    band(ui, "当前电路");
    let d = doc.design;
    row(ui, "绕组排列", &d.winding.sequence());
    if crate::i18n::english() {
        row(ui, "Turns (P / S)", &format!("{} / {}", d.np, d.ns));
    } else {
        row(ui, "原边 / 副边", &format!("{} / {} 匝", d.np, d.ns));
    }
    row(ui, "层间距", &format!("{} mm", d.gap));
    row(ui, "原边峰值限制", &format!("{} A", d.limit));
    if let Ok((l, r)) = doc.circuit.dab_series(d.np as f64 / d.ns as f64) {
        row(ui, "外接电感", &format!("{l:.4} µH"));
        row(ui, "外接电阻", &format!("{r:.3} mΩ"));
    }
    if doc.sweep_settings.foil && !doc.circuit.manual_phase {
        row(ui, "铜温", &format!("{} °C", doc.ac.temperature_c));
        row(ui, "最高阶", &doc.ac.max_order.to_string());
        note(
            ui,
            "铜损页采用各阶绕组阻抗。峰值筛选和 ZVS 初筛保留恒参时域模型。",
            MUTED,
        );
    } else {
        note(
            ui,
            "阻抗折算到原边。整组工况采用同一绕组的静磁场漏感，未计入频变阻抗和温升。",
            MUTED,
        );
    }
}
/// Across all voltage pairs and switching frequencies, not only the visible slice.
fn coverage(ui: &mut Ui, i: &Input, o: &Output, view: &mut View) {
    let unit = if o.manual_phase { "°" } else { "kW" };
    band(
        ui,
        if view.zvs {
            "峰值与 ZVS    ·    联合通过 / 总数"
        } else if o.manual_phase {
            "各移相角    ·    限值内 / 总数"
        } else {
            "各功率档    ·    限值内 / 总数"
        },
    );
    let n = i.demand.len();
    let total = o.rows.len() / n;
    for (j, x) in i.demand.iter().enumerate() {
        let mut counts = [0; 4];
        for sample in o.rows[j..].iter().step_by(n) {
            counts[view.category(sample)] += 1;
        }
        let rect = spot(ui, ui.available_width(), 26.);
        let hit = ui
            .interact(rect, ui.id().with(("level", j)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let p = ui.painter_at(rect);
        if hit.clicked() {
            view.select(view.selected / n * n + j);
        }
        let selected = view.selected % n == j;
        if hit.hovered() || selected {
            p.rect_filled(rect, 0, if selected { MINT } else { BG });
        }
        let left = rect.left_center() + vec2(13., 0.);
        label(
            &p,
            left,
            Align2::LEFT_CENTER,
            format!("{} {unit}", plot::pretty(*x)),
            13.,
            if selected { TEAL } else { INK },
        );
        let right = rect.right_center() - vec2(14., 0.);
        label(
            &p,
            right,
            Align2::RIGHT_CENTER,
            format!("{} / {total}", counts[1]),
            13.,
            INK,
        );
        let width = (rect.width() - 162.).max(20.);
        let mut at = left + vec2(65., -3.);
        for (num, c) in counts[1..].iter().zip([TEAL, rgb(0xe18b55), BORDER]) {
            let w = width * *num as f32 / total as f32;
            if w > 0. {
                p.rect_filled(Rect::from_min_size(at, vec2(w, 6.)), 0, c);
            }
            at.x += w;
        }
        let titles = view.titles();
        hit.on_hover_text(crate::i18n::tr(format!(
            "全部电压和频率组合    ·    {} {}    {} {}    {} {}
点击定位到该档位",
            titles[1], counts[1], titles[2], counts[2], titles[3], counts[3]
        )));
    }
    ui.add_space(5.);
}
fn foil_details(ui: &mut Ui, out: &Output, selected: usize, can_apply: bool) -> bool {
    let r = &out.rows[selected];
    band(ui, "所选工况");
    row(ui, "输入 / 输出", &format!("{} / {} V", r.vin_v, r.vout_v));
    row(ui, "开关频率", &format!("{} kHz", r.frequency_khz));
    row(ui, "目标功率", &format!("{} kW", r.demand));
    band(ui, "频变阻抗耦合");
    if let Some(p) = r.foil {
        row(ui, "铜损", &format!("{:.2} W", p.copper_w));
        row(ui, "移相角", &format!("{:.3}°", p.phase_deg));
        row(ui, "原边有效值", &format!("{:.2} A", p.rms_a));
        row(ui, "带限峰值", &format!("{:.2} A", p.peak_a));
        let margin = out.peak_limit_a - p.peak_a;
        row(
            ui,
            if margin >= 0. {
                "峰值裕量"
            } else {
                "峰值超限"
            },
            &format!("{:.2} A", margin.abs()),
        );
        if p.peak_limit_sensitive {
            note(ui, "不同阶次的峰值跨过限值，请复核波形。", WARN);
        }
    } else {
        note(ui, "此功率在所选谐波下不可达", WARN);
    }
    let button = spot(ui, ui.available_width(), 46.).shrink2(vec2(12., 7.));
    let mut actions = ui.new_child(UiBuilder::new().max_rect(button));
    let apply = actions
        .add_enabled(
            can_apply && r.foil.is_some(),
            Button::new(crate::i18n::tr("应用到交流铜损")).min_size(button.size()),
        )
        .clicked();
    if let Some(p) = r.foil {
        band(ui, "带限功率平衡");
        row(ui, "输入功率", &format!("{:.3} kW", p.pin_w * 1e-3));
        row(ui, "输出功率", &format!("{:.3} kW", p.pout_w * 1e-3));
        row(ui, "外接电阻损耗", &format!("{:.2} W", p.external_w));
    }
    band(ui, "恒参基准（时域）");
    if let (Some(peak), Some(phase)) = (r.peak_a, r.phase_deg) {
        row(ui, "移相角", &format!("{phase:.3}°"));
        row(ui, "原边峰值", &format!("{peak:.2} A"));
    } else {
        note(ui, "恒参工作点无可用解", MUTED);
    }
    note(ui, "差异包含谐波截断误差", MUTED);
    apply
}

fn foil_counts(ui: &mut Ui, o: &Output) {
    let mut solved = 0;
    let mut exceeded = 0;
    let mut sensitive = 0;
    for p in o.rows.iter().filter_map(|r| r.foil) {
        solved += 1;
        exceeded += usize::from(p.peak_a > o.peak_limit_a);
        sensitive += usize::from(p.peak_limit_sensitive);
    }
    band(ui, "铜损扫描统计");
    row(ui, "有解 / 全部", &format!("{} / {}", solved, o.rows.len()));
    row(ui, "功率不可达", &(o.rows.len() - solved).to_string());
    row(ui, "带限峰值超限", &exceeded.to_string());
    row(ui, "阶次改变超限判断", &sensitive.to_string());
}

fn detail(ui: &mut Ui, out: &Output, view: &mut View, can_apply: bool) -> bool {
    let r = &out.rows[view.selected];
    let k = kind(r);
    let color = COLORS[k];
    band(ui, "所选工况");
    let rect = spot(ui, ui.available_width(), 43.);
    let p = ui.painter();
    let (txt, v) = match r.peak_a {
        Some(peak) if k == 1 => ("峰值裕量", format!("+{:.2} A", out.peak_limit_a - peak)),
        Some(peak) => ("峰值超限", format!("{:.2} A", peak - out.peak_limit_a)),
        _ => ("目标功率", "未找到解".into()),
    };
    p.rect_filled(
        rect.shrink2(vec2(10., 5.)),
        4,
        [BG, MINT, rgb(0xffece1), BAR][k],
    );
    label(
        p,
        rect.left_center() + vec2(18., 0.),
        Align2::LEFT_CENTER,
        txt,
        14.,
        color,
    );
    label(
        p,
        rect.right_center() - vec2(18., 0.),
        Align2::RIGHT_CENTER,
        v,
        18.,
        color,
    );
    if view.zvs {
        zvs::detail(ui, r, out.charge.is_some());
    }
    row(ui, "输入 / 输出", &format!("{} / {} V", r.vin_v, r.vout_v));
    row(ui, "开关频率", &format!("{} kHz", r.frequency_khz));
    if !out.manual_phase {
        row(ui, "目标功率", &format!("{} kW", r.demand));
    }
    if let (Some(phase), Some(peak), Some(rms), Some(w)) =
        (r.phase_deg, r.peak_a, r.rms_a, r.pout_w)
    {
        row(ui, "移相角", &format!("{phase:.3} °"));
        row(ui, "输出功率", &format!("{:.3} kW", w / 1000.));
        row(ui, "原边峰值", &format!("{peak:.3} A"));
        row(ui, "原边有效值", &format!("{rms:.3} A"));
        if let Some(pin) = r.pin_w {
            row(ui, "串联电阻损耗", &format!("{:.2} W", (pin - w).max(0.)));
        }
    } else {
        note(
            ui,
            "目标功率不在 0° 和 90° 对应的输出功率之间。此工况没有可用的电流结果。",
            MUTED,
        );
    }
    row(ui, "+90° 输出", &format!("{:.3} kW", r.p90_w / 1000.));
    let rect = spot(ui, ui.available_width(), 53.);
    let mut u = strip(ui, rect, false);
    let apply = u
        .add_enabled(
            can_apply && r.phase_deg.is_some(),
            Button::new(RichText::new(crate::i18n::tr("应用到电路")).color(WHITE))
                .fill(TEAL)
                .min_size(vec2(u.available_width(), 31.)),
        )
        .on_hover_text(crate::i18n::tr("应用到当前工程并运行单点仿真，可撤销"))
        .on_disabled_hover_text(crate::i18n::tr(if can_apply {
            "未找到解的工况无法应用"
        } else {
            "请等待电路仿真完成"
        }))
        .clicked();
    if !out.manual_phase && view.category(r) != 1 {
        let best = out
            .rows
            .iter()
            .enumerate()
            .filter(|(_, candidate)| {
                view.category(candidate) == 1
                    && candidate.vin_v == r.vin_v
                    && candidate.vout_v == r.vout_v
                    && candidate.frequency_khz == r.frequency_khz
                    && candidate.demand < r.demand
            })
            .max_by(|(_, x), (_, y)| x.demand.total_cmp(&y.demand));
        if let Some((id, point)) = best {
            let rect = spot(ui, ui.available_width(), 36.);
            let mut u = strip(ui, rect, false);
            if u.button(crate::i18n::tr(format!(
                "查看{}采样点   {} kW",
                view.titles()[1],
                point.demand
            )))
            .on_hover_text(crate::i18n::tr(
                "同一电压、频率下，低于所选功率且通过当前筛选的最高已采样功率",
            ))
            .clicked()
            {
                view.select(id);
            }
        } else {
            note(ui, "同一电压、频率下，没有已通过的更低功率采样点。", MUTED);
        }
    }
    band(ui, "全局极值");
    let unit = if out.manual_phase { "°" } else { "kW" };
    for (peak, text) in [(true, "定位最大峰值"), (false, "定位最大有效值")] {
        let worst = out
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| Some((i, if peak { r.peak_a? } else { r.rms_a? })))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        let Some((ix, value)) = worst else {
            note(ui, "本次扫描没有可用的电流结果。", MUTED);
            break;
        };
        let entry = &out.rows[ix];
        let rect = spot(ui, ui.available_width(), 62.);
        let mut line_ui = strip(ui, rect.with_max_y(rect.top() + 36.), false);
        if line_ui.button(crate::i18n::tr(text)).clicked() {
            view.select(ix);
        }
        let painter = ui.painter_at(rect);
        label(
            &painter,
            rect.right_top() + vec2(-12., 18.),
            Align2::RIGHT_CENTER,
            format!("{value:.2} A"),
            14.,
            if peak && value > out.peak_limit_a {
                WARN
            } else {
                INK
            },
        );
        label(
            &painter,
            rect.left_bottom() + vec2(13., -15.),
            Align2::LEFT_CENTER,
            format!(
                "{} / {} V   ·   {} kHz   ·   {} {unit}",
                entry.vin_v, entry.vout_v, entry.frequency_khz, entry.demand
            ),
            12.5,
            MUTED,
        );
        line(&painter, rect.left_bottom(), rect.right_bottom(), BAR);
    }
    band(ui, "电路模型");
    row(ui, "FEM 漏感", &format!("{:.4} µH", out.leakage_uh));
    row(ui, "总串联电感", &format!("{:.4} µH", out.series_uh));
    row(ui, "总串联电阻", &format!("{:.3} mΩ", out.resistance_mohm));
    apply
}

impl Studio {
    pub fn show_operating(&mut self, ui: &mut Ui) {
        let area = ui.available_rect_before_wrap();
        let toolbar = Rect::from_min_size(area.min, vec2(area.width(), 48.));
        let footer =
            Rect::from_min_size(area.left_bottom() - vec2(0., 29.), vec2(area.width(), 29.));
        let body = Rect::from_min_max(toolbar.left_bottom(), footer.right_top());
        let wide = area.width() >= 1100.;
        let small = area.width() < 930.;
        let left = Rect::from_min_size(
            body.min,
            vec2((area.width() * 0.193).clamp(218., 295.), body.height()),
        );
        let right = Rect::from_min_max(
            body.right_top() - vec2((area.width() * 0.183).clamp(220., 284.), 0.),
            body.max,
        );
        let center = Rect::from_min_max(left.right_top(), right.left_bottom());
        let p = ui.painter_at(area);
        let mut command = None;
        let prev = self.edit();
        let busy = self.operating.running();
        let mut back = strip(ui, toolbar, false);
        let compact_toolbar = area.width() < 1000.;
        if compact_toolbar {
            back.spacing_mut().button_padding.x = 4.;
            back.spacing_mut().item_spacing.x = 4.;
        }
        let escape = self.browser.is_none()
            && !self.operating.archive_open()
            && self.pending.is_none()
            && self.search.is_none()
            && !self.help
            && !ui.ctx().wants_keyboard_input()
            && !Popup::is_any_open(ui.ctx())
            && ui.input(|i| i.key_pressed(Key::Escape));
        let (destination, caption) = if self.operating.from_ac {
            (AcLoss, "‹   返回交流铜损")
        } else {
            (Circuit, "‹   返回原理图")
        };
        if back.button(crate::i18n::tr(caption)).clicked() || escape {
            command = Some(destination);
        }
        back.separator();
        if !compact_toolbar {
            back.label(
                RichText::new(crate::i18n::tr("DAB 工况扫描"))
                    .size(type_size(&p, 16.))
                    .color(INK),
            );
        }
        let view = &mut self.operating.view;
        let with_foil = !self.doc.circuit.manual_phase && self.doc.sweep_settings.foil;
        view.foil &= with_foil;
        let old = (view.zvs, view.foil);
        if back
            .selectable_label(!view.foil && !view.zvs, crate::i18n::tr("峰值筛选"))
            .clicked()
        {
            view.zvs = false;
            view.foil = false;
        }
        if back
            .selectable_label(view.zvs, crate::i18n::tr("ZVS 初筛"))
            .on_hover_text(crate::i18n::tr("同时检查峰值与两侧换流条件"))
            .clicked()
        {
            view.zvs = true;
            view.foil = false;
        }
        if with_foil
            && back
                .selectable_label(view.foil, crate::i18n::tr("绕组铜损"))
                .clicked()
        {
            view.foil = true;
            view.zvs = false;
        }
        if old != (view.zvs, view.foil) {
            view.filter = 0;
            view.locate = true;
        }
        let mut apply = false;
        let request = aside(ui, left, "sweep-axes", |u| {
            if self.operating.view.zvs || self.doc.sweep_settings.charge.is_some() {
                zvs::inputs(
                    u,
                    &mut self.doc.sweep_settings,
                    &mut self.operating.view,
                    busy,
                );
            }
            inputs(u, &mut self.doc, &mut self.operating.view, busy);
            let check = request(&self.doc);
            let panel = &mut self.operating;
            if let (Ok(i), Some(o)) = (&check, &panel.result) {
                if panel.input.as_ref() == Some(i) {
                    if panel.view.foil {
                        foil_counts(u, o);
                        if small {
                            apply = foil_details(
                                u,
                                o,
                                panel.view.selected,
                                !self.ac.running() && !self.circuit.running(),
                            );
                        }
                    } else {
                        coverage(u, i, o, &mut panel.view);
                    }
                }
            }
            electrical(u, &self.doc);
            check
        });
        self.record_edit(prev, false);
        let phase = self.doc.circuit.manual_phase;
        let panel = &mut self.operating;
        let matches = panel
            .input
            .as_ref()
            .is_some_and(|i| request.as_ref().is_ok_and(|q| q == i));
        let valid = matches && panel.result.is_some();
        if !compact_toolbar && (!with_foil || wide) {
            back.colored_label(
                MUTED,
                crate::i18n::tr(if phase {
                    "指定移相角"
                } else {
                    "目标功率"
                }),
            );
        }
        if area.width() >= 1190. {
            if let Ok(i) = &request {
                back.colored_label(BLUE, crate::i18n::tr(format!("{} 个工况", count(i))));
            }
        }
        let mut controls = strip(ui, toolbar, true);
        if compact_toolbar {
            controls.spacing_mut().button_padding.x = 4.;
            controls.spacing_mut().item_spacing.x = 4.;
        }
        if busy {
            if controls
                .button(RichText::new(crate::i18n::tr("取消扫描")).color(WARN))
                .clicked()
            {
                panel.cancel();
            }
        } else if controls
            .add_enabled(
                request.is_ok(),
                Button::new(RichText::new(crate::i18n::tr("运行扫描    F5")).color(WHITE))
                    .fill(TEAL)
                    .min_size(vec2(114., 30.)),
            )
            .clicked()
        {
            command = Some(Run);
        }
        for a in [OperatingCsv, OperatingJson] {
            let enabled = if a == OperatingCsv {
                valid
            } else {
                request.is_ok()
            };
            if controls
                .add_enabled(enabled, Button::new(crate::i18n::tr(a.info().1)))
                .on_hover_text(crate::i18n::tr(if a == OperatingCsv {
                    "导出全部扫描行，包含超限及未找到解的工况"
                } else {
                    "导出可供 wl-engine 重放的输入"
                }))
                .clicked()
            {
                command = Some(a);
            }
        }
        if controls
            .button(RichText::new(crate::i18n::tr("数据集")).color(TEAL))
            .on_hover_text(crate::i18n::tr(
                "将整组工况存为 Parquet，查看并校验本地归档。",
            ))
            .clicked()
        {
            panel.archive.open(ui.ctx(), self.path.as_deref());
        }
        let mut status = String::new();
        let mut color = MUTED;
        if let (Some(output), Ok(i)) = (panel.result.as_ref().filter(|_| valid), &request) {
            let view = &mut panel.view;
            let t = panel.duration.as_secs_f64() * 1000.;
            if view.foil {
                let canvas = if small {
                    Rect::from_min_max(center.min, body.max)
                } else {
                    center
                };
                foil::show(ui, canvas, i, output, view);
                if !small {
                    apply = aside(ui, right, "foil-inspect", |u| {
                        foil_details(
                            u,
                            output,
                            view.selected,
                            !self.ac.running() && !self.circuit.running(),
                        )
                    });
                }
                status = format!(
                    "扫描完成    ·    {} 个工况    ·    {} 组频域场    ·    {t:.0} ms",
                    output.rows.len(),
                    i.frequency_khz.len()
                );
            } else {
                aside(ui, right, "sweep-inspect", |u| {
                    apply = detail(u, output, view, !self.circuit.running())
                });
                plot::show(ui, center, i, output, view);
                status = format!(
                    "扫描完成    ·    {} 个工况    ·    窗口漏感求解 1 次    ·    {t:.2} ms",
                    output.rows.len()
                );
            }
            color = TEAL;
        } else {
            let blank = Rect::from_min_max(center.min, body.max);
            p.rect_filled(blank, 0, BG);
            let origin = blank.center();
            if let Some(worker) = &panel.worker {
                ui.ctx().request_repaint_after(Duration::from_millis(40));
                let total = count(panel.input.as_ref().unwrap());
                let done = worker.done.load(Ordering::Relaxed);
                let field = worker.field.load(Ordering::Relaxed);
                let frequencies = panel.input.as_ref().unwrap().frequency_khz.len();
                let done_fraction = done as f32 / total as f32;
                let fraction = if panel.input.as_ref().unwrap().foil.is_none() {
                    done_fraction
                } else if field > 0 {
                    (field as f32 - 0.5) / (frequencies as f32 + 1.)
                } else if done == 0 {
                    0.
                } else {
                    (frequencies as f32 + done_fraction) / (frequencies as f32 + 1.)
                };
                let progress =
                    Rect::from_center_size(origin, vec2(blank.width().min(420.) * 0.9, 8.));
                p.rect_filled(progress, 4, BORDER);
                p.rect_filled(
                    progress.with_max_x(progress.left() + progress.width() * fraction),
                    4,
                    TEAL,
                );
                status = if field > 0 {
                    let khz = panel.input.as_ref().unwrap().frequency_khz[field - 1];
                    format!("正在求解铜箔交流场    {field} / {frequencies}    ·    {khz} kHz")
                } else if done == 0 {
                    "正在计算绕组漏感…".into()
                } else {
                    format!("正在求解 DAB 工作点    {done} / {total}")
                };
                label(
                    &p,
                    origin - vec2(0., 27.),
                    Align2::CENTER_CENTER,
                    &status,
                    15.,
                    INK,
                );
            } else {
                let problem = request
                    .as_ref()
                    .err()
                    .or_else(|| (!panel.error.is_empty() && matches).then_some(&panel.error));
                if let Some(reason) = problem {
                    status.clone_from(reason);
                    color = WARN;
                } else {
                    status.push_str("参数已更改，请按 F5 重新扫描");
                }
                self.icons.draw(
                    &p,
                    origin - vec2(0., 33.),
                    if problem.is_some() {
                        "triangle-alert"
                    } else {
                        "grid-3x3"
                    },
                    28.,
                    color,
                );
                label(&p, origin, Align2::CENTER_CENTER, &status, 15., color);
                if request.is_ok() {
                    let rect = Rect::from_center_size(origin + vec2(0., 40.), vec2(112., 30.));
                    if ui
                        .put(rect, Button::new(crate::i18n::tr("运行扫描")))
                        .clicked()
                    {
                        command = Some(Run);
                    }
                }
            }
        }
        line(&p, toolbar.left_bottom(), toolbar.right_bottom(), BORDER);
        line(&p, left.right_top(), left.right_bottom(), BORDER);
        if valid && !(panel.view.foil && small) {
            line(&p, right.left_top(), right.left_bottom(), BORDER);
        }
        p.rect_filled(footer, 0, if color == WARN { rgb(0xffeee3) } else { BG });
        line(&p, footer.left_top(), footer.right_top(), BORDER);
        if !self.error.is_empty() {
            status.clone_from(&self.error);
            color = WARN;
        } else if valid {
            if let Some((msg, time)) = panel
                .note
                .as_ref()
                .filter(|(_, t)| t.elapsed().as_secs_f64() < 4.)
            {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs(4).saturating_sub(time.elapsed()));
                status.clone_from(msg);
            }
        }
        label(
            &p,
            footer.left_center() + vec2(12., 0.),
            Align2::LEFT_CENTER,
            status,
            13.,
            color,
        );
        if wide {
            label(
                &p,
                footer.right_center() - vec2(13., 0.),
                Align2::RIGHT_CENTER,
                if panel.view.foil {
                    "带限峰值仅供初筛"
                } else if panel.view.zvs {
                    "联合通过需峰值合格且两桥满足换流初筛    ·    未校核磁饱和及温升"
                } else {
                    "本视图仅检查原边峰值    ·    点击「ZVS 初筛」检查两侧换流条件"
                },
                13.,
                MUTED,
            );
        }
        if panel.archive_open() && self.pending.is_none() && self.browser.is_none() {
            let current = panel
                .input
                .as_ref()
                .zip(panel.result.as_ref())
                .filter(|_| valid && !busy);
            panel.archive.show(ui.ctx(), &self.icons, current);
        } else if let Some(action) = command {
            self.perform(action, ui.ctx());
        } else if apply {
            if let Err(e) = self.apply_operating(ui.ctx()) {
                self.fail(e);
            }
        }
    }
}
