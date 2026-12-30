//! Screen for a single-phase SST module. Plot cursors are view state only.
mod bridge;
mod devices;
mod editor;
pub(crate) use editor::LayoutSettings;
mod gates;
mod pages;
mod schematic;
mod scope;

use crate::{
    files::Action,
    i18n::tr,
    theme::*,
    workbench::{band, input as field},
};
use eframe::egui::*;
use pages::Page;
use wl_studio::sst::{Input, Output, Sample, Switching};

#[derive(Default)]
pub(super) struct State {
    tab: usize,
    cursor_ms: Option<f64>,
    zoom: bool,
    playing: bool,
    project_limit_a: Option<f64>,
    page: Page,
    editor: editor::Editor,
    magnetic: super::field::Panel,
    cached: Option<Switching>,
    pub(super) notice: Option<String>,
    window: gates::Window,
    device: usize,
}

const PARAMETERS: &str = "按设定电压折算电阻负载。匝比为 Np/Ns，串联参数为折算至原边的总值。";

const ASSUMPTIONS: &str = "单相预充电，理想电网同步。整流桥采用单极性 PWM，DAB 每周期按单移相求解。默认 T1 参数为示例，未计入器件开关损耗。";

fn settings(ui: &mut Ui, area: Rect, x: &mut Input, busy: bool) {
    let mut panel = ui.new_child(UiBuilder::new().max_rect(area).id_salt("sst-params"));
    panel.set_clip_rect(area);
    panel.spacing_mut().item_spacing = Vec2::ZERO;
    ScrollArea::vertical()
        .id_salt("sst-scroll")
        .show(&mut panel, |u| {
            if busy {
                u.disable();
            }
            band(u, "负载阶跃");
            field(u, "初始负载", &mut x.load_kw, "kW", 0.0..=150., 0.25);
            field(u, "阶跃后负载", &mut x.step_kw, "kW", 0.0..=150., 0.25);
            field(u, "阶跃时刻", &mut x.step_ms, "ms", 0.0..=500., 0.5);
            field(u, "仿真时长", &mut x.duration_ms, "ms", 1.0..=500., 1.);
            band(u, "电网与整流桥");
            field(u, "有效值电压", &mut x.grid_rms_v, "V", 100.0..=3500., 2.);
            field(u, "电网频率", &mut x.grid_hz, "Hz", 40.0..=70., 0.1);
            field(u, "输入电感", &mut x.grid_l_mh, "mH", 0.1..=50., 0.01);
            field(u, "输入电阻", &mut x.grid_r_ohm, "Ω", 0.0..=5., 0.001);
            field(u, "整流桥 PWM", &mut x.afe_khz, "kHz", 2.0..=40., 0.1);
            band(u, "中压直流母线");
            field(u, "母线设定值", &mut x.link_ref_v, "V", 100.0..=5000., 2.);
            field(u, "母线电容", &mut x.link_uf, "µF", 10.0..=5000., 1.);
            band(u, "隔离级与负载");
            field(u, "DAB SPS", &mut x.dab_khz, "kHz", 20.0..=250., 0.5);
            field(u, "原副边匝比", &mut x.ratio, "", 0.1..=10., 0.005);
            field(u, "总串联电感", &mut x.series_uh, "µH", 1.0..=1000., 0.1);
            field(u, "总串联电阻", &mut x.series_mohm, "mΩ", 0.0..=5000., 0.5);
            field(u, "输出设定值", &mut x.output_ref_v, "V", 100.0..=5000., 2.);
            field(u, "输出电容", &mut x.output_uf, "µF", 10.0..=5000., 1.);
            band(u, "仿真范围");
            Frame::NONE
                .inner_margin(Margin::symmetric(13, 8))
                .show(u, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.;
                    let assumptions = if x.switching.is_some() {
                        "两侧预充电，理想电网同步。逐管计算导通与死区续流，开关能量单独估算。"
                    } else {
                        ASSUMPTIONS
                    };
                    for text in [PARAMETERS, assumptions] {
                        ui.add(Label::new(RichText::new(tr(text)).color(MUTED)).wrap());
                    }
                });
        });
}

fn toolbar(ui: &mut Ui, area: Rect, valid: bool, results: bool, busy: bool) -> Option<Action> {
    use Action::*;
    let mut action = None;
    let mut bar = ui.new_child(
        UiBuilder::new()
            .max_rect(area.shrink2(vec2(10., 2.)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    if bar.button(tr("‹   工程总览")).clicked() {
        action = Some(Overview);
    }
    bar.separator();
    bar.label(
        RichText::new(tr("单相固态变压器"))
            .strong()
            .size(type_size(bar.painter(), 16.)),
    );
    if area.width() > 1110. {
        bar.colored_label(MUTED, tr("有源整流与隔离变换"));
    }
    bar.with_layout(Layout::right_to_left(Align::Center), |u| {
        let run = if busy {
            Button::new(RichText::new(tr("取消仿真")).color(WARN))
        } else {
            Button::new(RichText::new(tr("运行 SST    F5")).color(WHITE)).fill(TEAL)
        };
        if u.add_enabled(busy || valid, run.min_size(vec2(118., 30.)))
            .clicked()
        {
            action = Some(Run);
        }
        for (cmd, enabled, hint) in [
            (SstCsv, results, "导出全部采样点，包括限幅标志。"),
            (SstJson, valid, "导出 SST 参数，供 wl-engine 复算。"),
            (
                SstImport,
                true,
                "用当前 DAB 工程的匝比、窗口漏感和外接阻抗替换 SST 的匝比与总串联阻抗。",
            ),
        ] {
            if u.add_enabled(enabled && !busy, Button::new(tr(cmd.info().1)))
                .on_hover_text(tr(hint))
                .clicked()
            {
                action = Some(cmd);
            }
        }
    });
    action
}

fn stats(ui: &mut Ui, r: Rect, out: &Output, grid_hz: f64) {
    let p = ui.painter_at(r);
    let s = &out.summary;
    let mut values = vec![
        ("网侧有效值", format!("{:.2} A", s.grid_rms_a), BLUE),
        ("功率因数", format!("{:.4}", s.power_factor), INK),
        ("母线均值", format!("{:.1} V", s.link_mean_v), INK),
        (
            "母线峰峰值",
            format!("{:.1} V", s.link_max_v - s.link_min_v),
            COPPER,
        ),
        ("输出均值", format!("{:.1} V", s.output_mean_v), TEAL),
        ("平均负载", format!("{:.2} kW", s.load_kw), TEAL),
    ];
    if r.width() > 790. {
        values.insert(4, ("T1 峰值", format!("{:.2} A", s.dab_peak_a), INK));
    }
    if r.width() < 716. {
        values.remove(2);
    }
    values.insert(
        0,
        ("末工频周期", format!("{:.2} ms", 1000. / grid_hz), MUTED),
    );
    let w = r.width() / values.len() as f32;
    p.rect_filled(r.with_max_x(r.left() + w), 0, BG);
    let size = if w > 115. { 19. } else { 15. };
    for (i, (key, value, color)) in values.into_iter().enumerate() {
        let left = r.left() + i as f32 * w;
        if i > 0 {
            line(
                &p,
                pos2(left, r.top() + 10.),
                pos2(left, r.bottom() - 10.),
                BAR,
            );
        }
        let x = left + w * 0.5;
        label(
            &p,
            pos2(x, r.center().y - 11.),
            Align2::CENTER_CENTER,
            key,
            13.,
            MUTED,
        );
        plain_label(
            &p,
            pos2(x, r.center().y + 10.),
            Align2::CENTER_CENTER,
            value,
            size,
            color,
        );
    }
    line(&p, r.left_bottom(), r.right_bottom(), BORDER);
}

pub(super) fn diagnostic(error: &str) -> String {
    if crate::i18n::english() {
        return tr(error);
    }
    if error == "The boost link reference must exceed the AC peak voltage" {
        return "升压整流要求母线设定值高于电网峰值电压。".into();
    }
    if let Some(t) = error.strip_prefix("SST bus outside model range at ") {
        return format!("在 {t} 时母线电压超出了模型范围。请检查负载与变换器参数。");
    }
    if let Some((name, range)) = error.split_once(" must be in ") {
        let name = match name {
            "duration_ms" => "仿真时长 (ms)",
            "step_ms" => "阶跃时刻 (ms)",
            other => other,
        };
        return format!("{name} 需在 {range} 范围内。");
    }
    error.to_owned()
}

fn footer(
    ui: &mut Ui,
    area: Rect,
    output: Option<&Output>,
    error: &str,
    switched: bool,
    notice: Option<&str>,
) {
    let p = ui.painter_at(area);
    p.rect_filled(area, 0, BG);
    line(&p, area.left_top(), area.right_top(), BORDER);
    let mut strip = ui.new_child(
        UiBuilder::new()
            .max_rect(area.shrink2(vec2(10., 0.)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    if !error.is_empty() {
        strip
            .add(Label::new(RichText::new(error).color(WARN)).truncate())
            .on_hover_text(error);
        return;
    }
    let note = if switched {
        if area.width() > 1120. {
            "开关级   ·   示例 SiC 参数   ·   门极与续流事件   ·   开关能量不反馈至电路"
        } else {
            "开关级   ·   SiC 参数为示例"
        }
    } else if area.width() > 1120. {
        "预充电   ·   单相   ·   T1 默认值为示例   ·   未计开关损耗"
    } else {
        "T1 默认值为示例，未计开关损耗"
    };
    if let Some(msg) = notice {
        let w = (area.width() - 430.).max(180.);
        strip
            .add_sized(
                [w, 21.],
                Label::new(RichText::new(msg).color(TEAL)).truncate(),
            )
            .on_hover_text(msg);
    } else {
        strip.colored_label(MUTED, tr(note));
    }
    if let Some(o) = output {
        strip.with_layout(Layout::right_to_left(Align::Center), |u| {
            let s = &o.summary;
            let limited = s.afe_limited_cycles + s.dab_limited_cycles;
            u.colored_label(
                if limited > 0 { WARN } else { MUTED },
                format!(
                    "{}    AFE {}   DAB {}",
                    tr("限幅周期"),
                    s.afe_limited_cycles,
                    s.dab_limited_cycles
                ),
            );
            u.separator();
            u.colored_label(
                MUTED,
                format!("{}   {:.2e} J", tr("能量残差"), s.energy_error_j),
            );
        });
    }
}

pub(super) fn show(
    ui: &mut Ui,
    context: (&Icons, &crate::design::Project),
    input: &mut Input,
    output: Option<&Output>,
    progress: Option<f32>,
    error: &str,
    state: &mut State,
) -> Option<Action> {
    let (icons, doc) = context;
    state.project_limit_a = doc.circuit.is_dab().then_some(doc.design.limit);
    state.cached = doc.sst_inactive.clone();
    let area = ui.available_rect_before_wrap();
    let bar = area.with_max_y(area.top() + 43.);
    let strip = area.with_min_y(bar.bottom()).with_max_y(bar.bottom() + 37.);
    let foot = area.with_min_y(area.bottom() - 28.);
    let body = Rect::from_min_max(strip.left_bottom(), foot.right_top());
    let before = input.clone();
    let busy = progress.is_some();
    state.navigate(ui, strip, input, busy);
    let output = output.filter(|_| !busy && *input == before);
    if state.page != Page::Scope {
        state.playing = false;
        let mut detail_action = None;
        match state.page {
            Page::Editor => {
                state.editor.time_ms = state.cursor_ms;
                editor::show(ui, body, &mut state.editor, input, output, busy);
                if before.switching.is_none() && input.switching.is_some() {
                    if let Some(cached) = &state.cached {
                        input.switching = Some(cached.clone());
                    }
                }
            }
            Page::Gates => {
                if let Some(out) = output {
                    detail_action = gates::show(ui, body, state, input, out);
                }
            }
            Page::Devices => {
                detail_action = devices::show(ui, body, state, input, output, busy);
            }
            Page::Field => {
                if let Some(out) = output {
                    let top = body.with_max_y(body.top() + 36.);
                    let index = state.select_cycle(ui, top, input, out);
                    detail_action = super::field::show(
                        ui,
                        body.with_min_y(top.bottom()),
                        &mut state.magnetic,
                        doc,
                        Some(out),
                        index,
                    );
                }
            }
            Page::Scope => unreachable!(),
        }
        let valid = input.validate();
        let output = output.filter(|_| *input == before && valid.is_ok());
        let action = toolbar(ui, bar, valid.is_ok(), output.is_some(), busy);
        let err = diagnostic(valid.as_ref().err().map_or(error, String::as_str));
        if matches!(state.page, Page::Gates | Page::Field) && output.is_none() {
            pending(ui, body, icons, progress, &err);
        } else if let Some(t) = progress {
            ui.painter().rect_filled(
                strip
                    .with_max_x(strip.left() + strip.width() * t)
                    .with_min_y(strip.bottom() - 2.),
                0,
                TEAL,
            );
        }
        let note = if output.is_none() && !busy && err.is_empty() {
            tr("请先按 F5 求解当前 SST 工况。")
        } else {
            err
        };
        footer(
            ui,
            foot,
            output,
            &note,
            input.switching.is_some(),
            state.notice.as_deref(),
        );
        return action.or(detail_action);
    }
    let left = body.with_max_x(body.left() + (body.width() * 0.195).clamp(241., 290.));
    let main = body.with_min_x(left.right() + 1.);
    let schematic = main.with_max_y(main.top() + (main.height() * 0.234).clamp(104., 186.));
    let results = main.with_min_y(schematic.bottom());
    settings(ui, left, input, progress.is_some());
    let valid = input.validate();
    let output = output.filter(|_| *input == before && progress.is_none() && valid.is_ok());
    let action = toolbar(ui, bar, valid.is_ok(), output.is_some(), progress.is_some());
    let p = ui.painter_at(area);
    line(&p, left.right_top(), left.right_bottom(), BORDER);
    line(&p, bar.left_bottom(), bar.right_bottom(), BORDER);
    schematic::draw(ui, schematic, input);
    let message_text = diagnostic(valid.as_ref().err().map_or(error, String::as_str));
    let err = message_text.as_str();
    if let Some(out) = output {
        let row =
            results.with_max_y(results.top() + if results.height() < 385. { 54. } else { 67. });
        stats(ui, row, out, input.grid_hz);
        scope::show(ui, results.with_min_y(row.bottom()), input, out, state);
    } else {
        state.playing = false;
        pending(ui, results, icons, progress, err);
    }
    footer(
        ui,
        foot,
        output,
        err,
        input.switching.is_some(),
        state.notice.as_deref(),
    );
    action
}

fn pending(ui: &mut Ui, results: Rect, icons: &Icons, progress: Option<f32>, err: &str) {
    let mut message = ui.new_child(
        UiBuilder::new()
            .max_rect(results.shrink(20.))
            .layout(Layout::top_down(Align::Center)),
    );
    message.add_space((results.height() * 0.32).max(10.));
    let center = spot(&mut message, 34., 34.);
    icons.draw(
        message.painter(),
        center.center(),
        if err.is_empty() {
            "activity"
        } else {
            "circle-alert"
        },
        29.,
        if err.is_empty() { TEAL } else { WARN },
    );
    message.add_space(6.);
    if let Some(t) = progress {
        message.label(tr("正在求解 SST"));
        message.add(ProgressBar::new(t).desired_width(310.).show_percentage());
    } else if err.is_empty() {
        message.colored_label(MUTED, tr("按 F5 计算负载阶跃响应"));
    } else {
        message.colored_label(WARN, err);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{self, Language};

    #[test]
    fn sst_legends_and_actions_fit_compact_and_full_views() {
        let mut input = Input::default();
        let result = input.solve(|_, _| true).unwrap();
        let ctx = Context::default();
        setup(&ctx);
        typography(&ctx, 14);
        let icons = Icons::new(&ctx);
        let doc = crate::design::Project::default();
        for language in [Language::English, Language::Chinese] {
            i18n::set(language);
            for size in [vec2(840., 480.), vec2(1440., 870.)] {
                let screen = Rect::from_min_size(Pos2::ZERO, size);
                for tab in 0..5 {
                    let mut state = State {
                        tab,
                        project_limit_a: Some(50.),
                        ..Default::default()
                    };
                    let frame = ctx.run(
                        RawInput {
                            screen_rect: Some(screen),
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                                show(
                                    ui,
                                    (&icons, &doc),
                                    &mut input,
                                    Some(&result),
                                    None,
                                    "",
                                    &mut state,
                                );
                            });
                        },
                    );
                    let mut required = [
                        "运行 SST    F5",
                        "导入 T1",
                        "SST 波形 CSV",
                        "Q1–Q4",
                        "Q5–Q8",
                        "T1",
                        "Q9–Q12",
                        "交流侧",
                        "母线响应",
                        "功率传输",
                        "开关周期",
                        "回放波形",
                        "平均负载",
                    ]
                    .map(tr)
                    .to_vec();
                    let mut seen = Vec::new();
                    for item in frame.shapes {
                        let Shape::Text(t) = item.shape else { continue };
                        let s = t.galley.text().trim();
                        let r = t.visual_bounding_rect();
                        if s.is_empty() || !item.clip_rect.intersects(r) {
                            continue;
                        }
                        if language == Language::English {
                            assert!(
                                !s.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)),
                                "{s}"
                            );
                        }
                        if required.iter().any(|k| k == s) {
                            assert!(
                                screen.contains_rect(r) && item.clip_rect.contains_rect(r),
                                "clipped {s} {r:?}"
                            );
                            required.retain(|k| k != s);
                        }
                        if item.clip_rect.contains_rect(r) {
                            for (key, other) in &seen {
                                assert!(!r.shrink(1.5).intersects(*other),"{s} {r:?} collides with {key} {other:?} at {size:?}, tab {tab}");
                            }
                            seen.push((s.to_owned(), r.shrink(1.5)));
                        }
                    }
                    assert!(required.is_empty(), "missing {required:?}");
                }
            }
        }
        i18n::set(Language::English);
    }
}
