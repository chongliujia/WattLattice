//! Snapshot the selected T1 interval only. Dragging the period slider cancels
//! the preceding harmonic solve and debounces the next one.
use crate::{
    ac_plot::{self, Mode},
    design::{Design, Project},
    files::Action,
    i18n::tr,
    preview::Check,
    theme::*,
    workbench::{band, row},
};
use eframe::egui::*;
use std::fmt::Write;
use wl_studio::{
    ac::Settings,
    sst::Output,
    sst_field::{Cycle, Report},
    winding::Conductor,
};

#[derive(Default)]
pub(super) struct Panel {
    drive: Option<Cycle>,
    check: Check<(Design, Settings), Report>,
    cutoff: Option<u32>,
    resolution: Option<usize>,
    order: u32,
    mode: Option<Mode>,
    mesh: bool,
}
impl Panel {
    #[cfg(feature = "walkthrough")]
    pub(super) fn busy(&self) -> bool {
        self.check.busy()
    }
    fn settings(&self, doc: &Project) -> Settings {
        Settings {
            max_order: self.cutoff.unwrap_or(doc.ac.max_order),
            resolution: self.resolution.unwrap_or(doc.ac.resolution),
            ..doc.ac
        }
    }
    pub(super) fn csv(&self, doc: &Project, out: &Output, index: usize) -> Result<Vec<u8>, String> {
        let current = prepare(doc, out, index)?;
        let settings = self.settings(doc);
        let pending = "请先计算所选周期的 T1 场。";
        if self.drive.as_ref() != Some(&current) {
            return Err(pending.into());
        }
        let r = self
            .check
            .result((doc.design, settings))
            .ok_or(pending)?
            .as_ref()
            .map_err(Clone::clone)?;
        Ok(csv(r, settings))
    }
}

fn csv(r: &Report, settings: Settings) -> Vec<u8> {
    let mut text=String::from("source,time_ms,fundamental_hz,max_order,temperature_c,fill,resolution,included_i2_fraction,component,order,frequency_hz,primary_rms_a,winding,turn,turn_loss_w\n");
    let mut turns = [0, 0];
    for (j, &is_primary) in r.primary.iter().enumerate() {
        let side = if is_primary { "P" } else { "S" };
        let n = &mut turns[usize::from(is_primary)];
        *n += 1;
        let mut emit = |kind: &str, order: &str, freq: &str, rms: f64, w: f64| {
            writeln!(
                text,
                "{},{},{},{},{},{},{},{},{kind},{order},{freq},{rms},{side},{n},{w}",
                r.source,
                r.time_ms,
                r.frequency_hz,
                settings.max_order,
                settings.temperature_c,
                settings.fill,
                settings.resolution,
                r.included_i2_fraction
            )
            .unwrap();
        };
        emit("dc", "0", "0", r.dc_a.abs(), r.dc_turn_loss_w[j]);
        for h in &r.harmonics {
            emit(
                "harmonic",
                &h.order.to_string(),
                &h.frequency_hz.to_string(),
                h.rms_a,
                h.turn_loss_w[j],
            );
        }
        emit(
            "band_total",
            "",
            "",
            r.rms_a * r.included_i2_fraction.sqrt(),
            r.turn_loss_w[j],
        );
    }
    text.into_bytes()
}

const NOTE: &str = "选定周期作周期延拓，按各阶电流求窗口直段铜损。仅单向分析，未加回电路。";
const LIMITS: &str =
    "I² 覆盖率包含直流分量，不代表铜损覆盖率。周期首尾电流差较大时，请谨慎使用周期近似。";

fn fmt(x: f64) -> String {
    if x != 0. && (x.abs() < 0.001 || x.abs() >= 1e4) {
        format!("{x:.1e}")
    } else {
        format!("{x:.3}")
    }
}

fn metrics(ui: &Ui, r: Rect, report: &Report) {
    let p = ui.painter_at(r);
    let mut slots = vec![
        ("带内总铜损", format!("{} W", fmt(report.loss_w)), INK),
        ("原边铜损", format!("{} W", fmt(report.primary_w)), COPPER),
        ("副边铜损", format!("{} W", fmt(report.secondary_w)), TEAL),
        (
            "I² 覆盖率",
            format!("{:.2} %", report.included_i2_fraction * 100.),
            BLUE,
        ),
        (
            "周期首尾差",
            format!("{} A", fmt(report.closure_a)),
            if report.closure_a.abs() > report.rms_a * 0.05 {
                WARN
            } else {
                MUTED
            },
        ),
    ];
    if r.width() > 900. {
        let change = report
            .harmonics
            .iter()
            .map(|h| h.mesh_change())
            .fold(0., f64::max);
        slots.push((
            "最大网格变化",
            format!("{:.2} %", 100. * change),
            if change > 0.05 { WARN } else { MUTED },
        ));
    }
    let w = r.width() / slots.len() as f32;
    for (i, (title, value, color)) in slots.into_iter().enumerate() {
        let left = r.left() + i as f32 * w;
        if i > 0 {
            line(
                &p,
                pos2(left, r.top() + 6.),
                pos2(left, r.bottom() - 6.),
                BAR,
            );
        }
        let center = pos2(left + w * 0.5, r.center().y);
        label(
            &p,
            center - vec2(0., 10.),
            Align2::CENTER_CENTER,
            title,
            13.,
            MUTED,
        );
        plain_label(
            &p,
            center + vec2(0., 10.),
            Align2::CENTER_CENTER,
            value,
            if w > 137. { 18. } else { 15. },
            color,
        );
    }
    line(&p, r.left_bottom(), r.right_bottom(), BORDER);
}

fn component(
    ui: &mut Ui,
    index: Option<u32>,
    order: &mut u32,
    current: f64,
    loss: f64,
    total: f64,
) {
    let r = spot(ui, ui.available_width(), 30.);
    let mut active = false;
    let mut hover = false;
    if let Some(n) = index {
        let hit = ui
            .interact(r, ui.id().with(n), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if hit.clicked() {
            *order = n;
        }
        active = *order == n;
        hover = hit.hovered();
    }
    let p = ui.painter();
    if active || hover {
        p.rect_filled(r, 0, if active { MINT } else { BG });
    }
    let y = r.center().y;
    for (x, align, name, color) in [
        (
            r.left() + 13.,
            Align2::LEFT_CENTER,
            index.map_or_else(|| "DC".into(), |n| format!("H{n}")),
            if active { TEAL } else { MUTED },
        ),
        (
            r.left() + r.width() * 0.54,
            Align2::RIGHT_CENTER,
            fmt(current),
            INK,
        ),
        (
            r.right() - 13.,
            Align2::RIGHT_CENTER,
            fmt(loss),
            if active { TEAL } else { INK },
        ),
    ] {
        plain_label(p, pos2(x, y), align, name, 13.5, color);
    }
    if total > 0. {
        let width = (r.width() - 26.) * (loss / total).clamp(0., 1.) as f32;
        let start = r.left_bottom() + vec2(13., -2.);
        p.line_segment(
            [start, start + vec2(width, 0.)],
            (2., if active { TEAL } else { BORDER }),
        );
    }
}

fn note(ui: &mut Ui, text: &str) {
    Frame::NONE
        .inner_margin(Margin::symmetric(13, 6))
        .show(ui, |u| {
            u.add(Label::new(RichText::new(tr(text)).color(MUTED)).wrap());
        });
}

fn rail(
    ui: &mut Ui,
    doc: &Project,
    settings: Settings,
    report: Option<&Report>,
    selected: &mut u32,
) {
    let input = doc.sst.clone().unwrap_or_default();
    if let Some(r) = report {
        band(ui, "T1 电流频谱");
        let rect = spot(ui, ui.available_width(), 27.);
        ui.painter().rect_filled(rect, 0, BAR);
        for (x, align, name) in [
            (rect.left() + 13., Align2::LEFT_CENTER, "阶次"),
            (
                rect.left() + rect.width() * 0.54,
                Align2::RIGHT_CENTER,
                "电流 A",
            ),
            (rect.right() - 13., Align2::RIGHT_CENTER, "铜损 W"),
        ] {
            label(
                ui.painter(),
                pos2(x, rect.center().y),
                align,
                name,
                12.5,
                MUTED,
            );
        }
        component(ui, None, selected, r.dc_a, r.dc_w, r.loss_w);
        for h in &r.harmonics {
            component(ui, Some(h.order), selected, h.rms_a, h.loss_w, r.loss_w);
        }
        if r.loss_w > r.rms_a.powi(2) * input.series_mohm * 1e-3 {
            Frame::NONE.fill(rgb(0xfff3e8)).inner_margin(Margin::symmetric(13,7)).show(ui,|u|{
                u.add(Label::new(RichText::new(tr("本周期窗口铜损超过总串联电阻模型的损耗。请核对绕组及阻抗，勿重复相加。")).color(WARN)).wrap());
            });
        }
        note(ui, "选中阶次查看该阶场图与逐匝铜损。");
    }
    band(ui, "T1 窗口与铜箔");
    row(
        ui,
        "原边 / 副边",
        &format!("{} / {}", doc.design.np, doc.design.ns),
    );
    row(ui, "窗口直段", &format!("{} mm", doc.design.length));
    row(ui, "基波频率", &format!("{} kHz", input.dab_khz));
    row(ui, "铜温", &format!("{} °C", settings.temperature_c));
    row(ui, "铜厚占比", &format!("{:.1} %", settings.fill * 100.));
    note(ui, NOTE);
    note(ui, LIMITS);
}

fn prepare(doc: &Project, out: &Output, index: usize) -> Result<Cycle, String> {
    doc.design.check()?;
    let w = doc.design.winding;
    if w.primary != Conductor::Foil || w.secondary != Conductor::Foil {
        return Err(
            "逐匝模型仅支持铜箔，请在绕组设计器中检查两侧导体。利兹线需要独立的股线模型。".into(),
        );
    }
    Cycle::at(&doc.sst.clone().unwrap_or_default(), out, index)
}

pub(super) fn show(
    ui: &mut Ui,
    area: Rect,
    state: &mut Panel,
    doc: &Project,
    out: Option<&Output>,
    index: usize,
) -> Option<Action> {
    let Some(out) = out else {
        state.check.clear();
        return None;
    };
    let p = ui.painter_at(area);
    let left = area.with_max_x(area.left() + (area.width() * 0.205).clamp(238., 290.));
    let main = area.with_min_x(left.right() + 1.);
    let header = left.with_max_y(left.top() + 68.);
    line(&p, area.left_top(), area.right_top(), BORDER);
    line(&p, left.right_top(), left.right_bottom(), BORDER);
    line(&p, header.left_bottom(), header.right_bottom(), BORDER);

    let mut settings = state.settings(doc);
    let mut controls = ui.new_child(
        UiBuilder::new()
            .max_rect(header.with_max_y(header.center().y).shrink2(vec2(12., 1.)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    controls.spacing_mut().item_spacing.x = 4.;
    controls
        .label(tr("最高阶"))
        .on_hover_text(tr("阶次与网格仅在此页调整。铜温、填充率来自交流铜损。"));
    for n in [1, 3, 5, 7] {
        controls.selectable_value(&mut settings.max_order, n, n.to_string());
    }
    let mut res = ui.new_child(
        UiBuilder::new()
            .max_rect(header.with_min_y(header.center().y).shrink2(vec2(12., 1.)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    res.spacing_mut().item_spacing.x = 4.;
    res.label(tr("趋肤网格")).on_hover_text(tr(
        "每个趋肤深度的单元数。若超出网格预算，请选 2 或降低最高阶次。",
    ));
    for n in [2, 4] {
        res.selectable_value(&mut settings.resolution, n, format!("{n} / δ"));
    }
    state.cutoff = (settings.max_order != doc.ac.max_order).then_some(settings.max_order);
    state.resolution = (settings.resolution != doc.ac.resolution).then_some(settings.resolution);
    let key = (doc.design, settings);
    let current = prepare(doc, out, index);
    if state.drive.as_ref() != current.as_ref().ok() {
        state.check.clear();
        state.drive = current.as_ref().ok().cloned();
    }
    if let Ok(cycle) = &current {
        state.check.update(
            ui.ctx(),
            key,
            ui.input(|i| i.pointer.primary_down()),
            || {
                let window = doc.design.window();
                let cycle = cycle.clone();
                move |active| cycle.solve(&window, settings, |_, _| active())
            },
        );
    }
    let report = state.check.result(key);
    let solved = report.and_then(|r| r.as_ref().ok());
    if let Some(r) = solved {
        if !r.harmonics.iter().any(|h| h.order == state.order) {
            state.order = r.harmonics.first().map_or(0, |h| h.order);
        }
    }
    let side = left.with_min_y(header.bottom());
    let mut sidebar = ui.new_child(UiBuilder::new().max_rect(side).id_salt("sst-field-rail"));
    sidebar.set_clip_rect(side);
    sidebar.spacing_mut().item_spacing = Vec2::ZERO;
    ScrollArea::vertical().show(&mut sidebar, |u| {
        rail(u, doc, settings, solved, &mut state.order)
    });

    let Some(r) = solved else {
        let mut info = ui.new_child(
            UiBuilder::new()
                .max_rect(main.shrink(22.))
                .layout(Layout::top_down(Align::Center)),
        );
        info.add_space((main.height() * 0.36).max(0.));
        if let Some(error) = current
            .as_ref()
            .err()
            .or_else(|| report.and_then(|s| s.as_ref().err()))
        {
            info.colored_label(WARN, tr(error));
        } else {
            info.spinner();
            info.colored_label(MUTED, tr("正在计算 T1 各阶铜箔电流与损耗…"));
        }
        return None;
    };
    let stats = main.with_max_y(main.top() + if main.height() < 400. { 49. } else { 61. });
    metrics(ui, stats, r);
    let tabs = main
        .with_min_y(stats.bottom())
        .with_max_y(stats.bottom() + 36.);
    let mut bar = ui.new_child(
        UiBuilder::new()
            .max_rect(tabs.shrink2(vec2(10., 1.)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    bar.spacing_mut().item_spacing.x = 4.;
    if tabs.width() < 670. {
        bar.spacing_mut().button_padding.x = 3.;
    }
    let action = bar
        .button(tr("T1 场 CSV"))
        .on_hover_text(tr("导出各阶及频带合计的逐匝损耗。"))
        .clicked()
        .then_some(Action::SstField);
    let Some(h) = r.harmonics.iter().find(|h| h.order == state.order) else {
        crate::plots::empty(&p, main, "本频段仅有直流损耗，无交流场图。");
        return action;
    };
    bar.separator();
    for (mode, name) in [
        (Mode::Loss, "损耗密度"),
        (Mode::Current, "电流密度"),
        (Mode::Eddy, "涡流分量"),
        (Mode::Flux, "磁通密度"),
    ] {
        bar.selectable_value(state.mode.get_or_insert(Mode::Loss), mode, tr(name));
    }
    bar.separator();
    bar.checkbox(&mut state.mesh, tr("网格"));
    if bar.available_width() > 225. {
        bar.with_layout(Layout::right_to_left(Align::Center), |b| {
            b.colored_label(
                MUTED,
                format!(
                    "H{}    ·    δ {:.3} mm    ·    {:.3} mΩ",
                    h.order, h.skin_mm, h.rac_mohm
                ),
            );
        });
    }
    ac_plot::plot(
        ui,
        main.with_min_y(tabs.bottom()),
        h,
        state.mode.unwrap_or(Mode::Loss),
        state.mesh,
    );
    action
}

#[cfg(test)]
mod tests;
