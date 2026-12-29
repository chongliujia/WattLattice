//! Review the shared DAB inputs of an existing project. The modal owns the
//! draft. Only Apply touches the project, as one reversible edit.
mod model;
mod table;

use self::model::{Preview, Targets};
use crate::{
    ac::{self, Excitation},
    design::Project,
    i18n::tr,
    preview::Check,
    theme::*,
    Studio,
};
use eframe::egui::*;
pub(crate) use model::point;

const FIELDS: [(&str, &str); 6] = [
    ("输入电压", "V"),
    ("输出电压", "V"),
    ("目标功率", "kW"),
    ("开关频率", "kHz"),
    ("原边峰值上限", "A"),
    ("电路移相角", "°"),
];

pub(crate) struct Editor {
    original: Targets,
    manual: bool,
    values: [String; 6],
    check: Check<Targets, Preview>,
}

fn numbers(t: Targets) -> [f64; 6] {
    [t.vin, t.vout, t.kw, t.khz, t.limit, t.phase_deg]
}

impl Editor {
    pub fn new(doc: &Project) -> Self {
        let original = Targets::from_project(doc);
        Self {
            original,
            manual: doc.circuit.manual_phase,
            values: numbers(original).map(|v| v.to_string()),
            check: Check::default(),
        }
    }

    fn draft(&self) -> Result<Targets, usize> {
        let read = |i: usize| {
            self.values[i]
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite() && (i == 5 || *x > 0.))
                .ok_or(i)
        };
        Ok(Targets {
            vin: read(0)?,
            vout: read(1)?,
            kw: read(2)?,
            khz: read(3)?,
            limit: read(4)?,
            phase_deg: if self.manual {
                read(5)?
            } else {
                self.original.phase_deg
            },
        })
    }

    fn checked(&self) -> Option<(Targets, &Preview)> {
        let key = self.draft().ok()?;
        Some((key, self.check.result(key)?.as_ref().ok()?))
    }

    #[cfg(any(test, feature = "walkthrough"))]
    pub fn busy(&self) -> bool {
        self.check.busy()
    }

    #[cfg(any(test, feature = "walkthrough"))]
    pub fn ready(&self) -> Option<f64> {
        self.checked().map(|(t, _)| t.kw)
    }

    fn fields(&mut self, ui: &mut Ui, r: Rect) -> bool {
        let p = ui.painter_at(r);
        let current = r.right() - 148.;
        let input = r.right() - 126.;
        for (x, alignment, name) in [
            (r.left(), Align2::LEFT_CENTER, "工况参数"),
            (current, Align2::RIGHT_CENTER, "当前值"),
            (input + 43., Align2::CENTER_CENTER, "新值"),
        ] {
            label(&p, pos2(x, r.top() + 17.), alignment, name, 14., INK);
        }
        line(
            &p,
            r.min + vec2(0., 35.),
            r.right_top() + vec2(0., 35.),
            BORDER,
        );
        let old = numbers(self.original);
        let invalid = self.draft().err();
        let mut editing = false;
        let rows = if self.manual { 6 } else { 5 };
        let height = (r.height() - 37.) / rows as f32;
        for (i, &(field, unit)) in FIELDS[..rows].iter().enumerate() {
            let y = r.top() + 37. + (i as f32 + 0.5) * height;
            let name = if self.manual && i == 2 {
                "磁件目标功率"
            } else {
                field
            };
            let changed = self.values[i].trim().parse::<f64>().ok() != Some(old[i]);
            let color = if invalid == Some(i) {
                WARN
            } else if changed {
                TEAL
            } else {
                INK
            };
            label(&p, pos2(r.left(), y), Align2::LEFT_CENTER, name, 14., color);
            let cell = Rect::from_min_max(pos2(current - 62., y - 14.), pos2(current, y + 14.));
            // Keep the exact value in the editable field even for long decimal inputs.
            let display = old[i].to_string();
            let text = if display.len() > 7 {
                format!("{:.2e}", old[i])
            } else {
                display.clone()
            };
            label(
                &p,
                cell.right_center(),
                Align2::RIGHT_CENTER,
                text,
                14.,
                MUTED,
            );
            ui.interact(cell, ui.id().with(("original", i)), Sense::hover())
                .on_hover_text(display);
            let rect = Rect::from_center_size(pos2(input + 43., y), vec2(86., 30.));
            let edit = ui.put(
                rect,
                TextEdit::singleline(&mut self.values[i])
                    .id(ui.id().with(("target-field", i)))
                    .desired_width(72.)
                    .margin(Margin::symmetric(7, 6)),
            );
            if changed {
                p.rect_stroke(edit.rect, 3, (1., color), StrokeKind::Inside);
            }
            editing |= edit.changed();
            label(
                &p,
                pos2(rect.right() + 7., y),
                Align2::LEFT_CENTER,
                unit,
                13.,
                MUTED,
            );
        }
        editing
    }

    fn preview(&mut self, ui: &mut Ui, doc: &Project, r: Rect, editing: bool) {
        let p = ui.painter_at(r);
        p.rect_filled(r, 6, BG);
        p.rect_stroke(r, 6, (1., BORDER), StrokeKind::Inside);
        let panel = r.shrink2(vec2(15., 0.));
        let error = match self.draft() {
            Ok(key) => {
                self.check.update(ui.ctx(), key, editing, || {
                    let doc = doc.clone();
                    move |active| key.preview(&doc, active)
                });
                match self.check.result(key) {
                    Some(Ok(v)) => return table::render(ui, panel, doc, key, v),
                    Some(Err(error)) => tr(error),
                    None => {
                        Spinner::new().color(TEAL).paint_at(
                            ui,
                            Rect::from_center_size(
                                panel.center() - vec2(0., 15.),
                                Vec2::splat(23.),
                            ),
                        );
                        label(
                            &p,
                            panel.center() + vec2(0., 16.),
                            Align2::CENTER_CENTER,
                            "正在计算漏感与移相角",
                            14.,
                            MUTED,
                        );
                        return;
                    }
                }
            }
            Err(i) => {
                self.check.clear();
                let hint = if i == 5 {
                    "请输入 −90° 至 90° 的移相角"
                } else {
                    "请输入大于零的数值"
                };
                format!("{}  ·  {}", tr(FIELDS[i].0), tr(hint))
            }
        };
        ui.new_child(UiBuilder::new().max_rect(panel.shrink2(vec2(5., 25.))))
            .colored_label(WARN, error);
    }

    fn show(&mut self, ctx: &Context, doc: &Project, icons: &Icons) -> Option<Option<Targets>> {
        let id = Id::new("dab-targets");
        let mut choice = None;
        let modal = Modal::new(id)
            .area(Modal::default_area(id).fade_in(false))
            .frame(Frame::popup(&ctx.style()).inner_margin(20).corner_radius(9))
            .show(ctx, |ui| {
                ui.set_width(760.);
                ui.spacing_mut().item_spacing = vec2(8., 10.);
                let title = spot(ui, ui.available_width(), 30.);
                icons.draw(
                    ui.painter(),
                    title.left_center() + vec2(11., 0.),
                    "sliders-horizontal",
                    21.,
                    TEAL,
                );
                label(
                    ui.painter(),
                    title.left_center() + vec2(33., 0.),
                    Align2::LEFT_CENTER,
                    "DAB 工况预览",
                    20.,
                    INK,
                );
                let d = doc.design;
                let mode = tr(if self.manual {
                    "手动移相"
                } else {
                    "目标功率"
                });
                let detail = format!(
                    "{mode}    ·    {} ∶ {}    ·    {}    ·    {:?}",
                    d.np,
                    d.ns,
                    d.winding.sequence(),
                    d.grade
                );
                plain_label(
                    ui.painter(),
                    title.right_center(),
                    Align2::RIGHT_CENTER,
                    detail,
                    14.,
                    MUTED,
                );

                let area = spot(ui, ui.available_width(), 288.);
                let left = area.with_max_x(area.left() + 322.);
                let mut inputs = ui.new_child(UiBuilder::new().max_rect(left));
                let editing = self.fields(&mut inputs, left);
                self.preview(ui, doc, area.with_min_x(left.right() + 20.), editing);
                let notes = spot(ui, ui.available_width(), 45.);
                for (i, hint) in [
                    if self.manual {
                        "电路按手动移相计算。磁件按目标功率计算，忽略外接电感和电阻。"
                    } else {
                        "电路计入折算到原边的外接电感和电阻。磁件仅使用 FEM 漏感。"
                    },
                    ac_hint(doc),
                ]
                .into_iter()
                .enumerate()
                {
                    let pos = notes.left_top() + vec2(9., 11. + i as f32 * 22.);
                    icons.draw(
                        ui.painter(),
                        pos,
                        if i == 0 { "info" } else { "zap" },
                        15.,
                        BLUE,
                    );
                    label(
                        ui.painter(),
                        pos + vec2(17., 0.),
                        Align2::LEFT_CENTER,
                        hint,
                        13.5,
                        MUTED,
                    );
                }

                ui.separator();
                let checked = self.checked();
                // Only the actual circuit determines the draft action. A high
                // transformer-only peak can be the reason for adding series L.
                let warning = checked.and_then(|(t, p)| match p.circuit.peak_a {
                    None => Some("目标超出移相 0° 至 90° 的输出范围。"),
                    Some(a) if a > t.limit => Some("电路原边峰值超出设定上限。"),
                    Some(_) => None,
                });
                let warn = warning.is_some();
                let enabled = checked.is_some_and(|(t, _)| t != self.original);
                let mut reset = false;
                ui.horizontal(|ui| {
                    reset = ui
                        .add_enabled(
                            self.draft() != Ok(self.original),
                            Button::new(tr("恢复当前值")).min_size(vec2(88., 32.)),
                        )
                        .clicked();
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let action = if warn { "应用草稿" } else { "应用工况" };
                        let button = Button::new(RichText::new(tr(action)).color(WHITE))
                            .min_size(vec2(120., 32.))
                            .fill(if warn { WARN } else { TEAL });
                        if ui.add_enabled(enabled, button).clicked() {
                            choice = self.checked().map(|(key, _)| Some(key));
                        }
                        if ui.add_sized([80., 32.], Button::new(tr("取消"))).clicked() {
                            choice = Some(None);
                        }
                        ui.colored_label(
                            if warn { WARN } else { MUTED },
                            tr(warning.unwrap_or("应用后保留基准，可一步撤销。")),
                        );
                    });
                });
                if reset {
                    *self = Self::new(doc);
                    ctx.request_repaint();
                }
            });
        if modal.should_close() {
            Some(None)
        } else {
            choice
        }
    }
}

fn ac_hint(doc: &Project) -> &'static str {
    match ac::excitation(doc) {
        Excitation::Sine => "交流铜损沿用独立的正弦电流设定，频率与本工程同步。",
        Excitation::Reference => "交流铜损使用磁件目标功率，不跟随手动移相。请单独求解。",
        Excitation::Circuit { .. } if doc.ac.coupled => {
            "交流铜损沿用电路目标和外接阻抗，按频变阻抗重新计算工作点。"
        }
        Excitation::Circuit { .. } => "交流铜损沿用电路目标和外接阻抗，需单独求解各次谐波。",
        Excitation::Invalid => "请先检查 DAB 电路连线，或切换到正弦电流",
    }
}

impl Studio {
    pub(super) fn targets_dialog(&mut self, ctx: &Context) {
        let Some(editor) = self.targets.as_mut() else {
            return;
        };
        match editor.show(ctx, &self.doc, &self.icons) {
            None => {}
            Some(None) => self.targets = None,
            Some(Some(key)) => {
                let prev = self.edit();
                self.targets = None;
                match key.apply(&mut self.doc) {
                    Ok(()) => {
                        self.record_edit(prev, false);
                        self.home
                            .note("已更新工况。进入工作区复算，或撤销本次修改。");
                    }
                    Err(e) => self.fail(e),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{self, Language};
    use std::time::{Duration, Instant};

    #[test]
    fn current_project_drafts_fit_the_smallest_window_in_both_languages() {
        // The minimum 960 x 630 window at 16 px uses 840 x 551 logical points.
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(840., 551.));
        for lang in [Language::English, Language::Chinese] {
            i18n::set(lang);
            let ctx = Context::default();
            setup(&ctx);
            typography(&ctx, 14);
            let icons = Icons::new(&ctx);
            let (mut doc, _) =
                Project::parse(include_bytes!("../../../fixtures/ac/loaded-gap.wlproj")).unwrap();
            for manual in [false, true] {
                doc.circuit.manual_phase = manual;
                let mut editor = Editor::new(&doc);
                editor.values[2] = "10".into();
                editor.values[5] = "-12".into();
                let start = Instant::now();
                let mut frames = 0;
                loop {
                    let out = ctx.run(
                        RawInput {
                            screen_rect: Some(screen),
                            ..Default::default()
                        },
                        |ctx| {
                            assert!(editor.show(ctx, &doc, &icons).is_none());
                        },
                    );
                    frames += 1;
                    assert!(start.elapsed() < Duration::from_secs(15));
                    if editor.busy() || frames < 4 {
                        std::thread::sleep(Duration::from_millis(4));
                        continue;
                    }
                    assert_eq!(editor.ready(), Some(10.));
                    let mut labels = [
                        "恢复当前值",
                        "应用工况",
                        "取消",
                        ac_hint(&doc),
                        if manual {
                            "电路移相角"
                        } else {
                            "目标功率"
                        },
                    ]
                    .map(tr)
                    .to_vec();
                    for shape in out.shapes {
                        if let Shape::Text(t) = shape.shape {
                            let caption = t.galley.text().trim();
                            if labels.iter().any(|s| s == caption) {
                                let bounds = t.visual_bounding_rect();
                                assert!(
                                    screen.contains_rect(bounds)
                                        && shape.clip_rect.contains_rect(bounds),
                                    "{caption} at {bounds:?} outside {:?}",
                                    shape.clip_rect
                                );
                                labels.retain(|s| s != caption);
                            }
                        }
                    }
                    assert!(labels.is_empty(), "{labels:?}");
                    break;
                }
            }
        }
        i18n::set(Language::English);
    }
}
