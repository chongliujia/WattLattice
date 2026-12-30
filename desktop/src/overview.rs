//! Project-level navigation. The magnetic view is retained independently of the current workspace.
use crate::i18n::{self, Language};
use crate::{
    design,
    files::Action::{self, *},
    model::{self, Camera},
    theme::*,
    Studio,
};
use eframe::egui::*;
use std::{
    env, fs,
    path::{Path, PathBuf},
    time::Instant,
};
use wl_studio::circuit::Graph;

pub struct Home {
    pub recent: Vec<PathBuf>,
    pub return_to: Option<Action>,
    pub example_name: Option<&'static str>,
    thumbnail: Camera,
    note: Option<(String, Instant)>,
    storage: Option<PathBuf>,
}

fn recent_path() -> Option<PathBuf> {
    let base = if cfg!(target_os = "macos") {
        PathBuf::from(env::var_os("HOME")?).join("Library/Application Support")
    } else if cfg!(windows) {
        PathBuf::from(env::var_os("LOCALAPPDATA")?)
    } else {
        env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".local/state")))?
    };
    Some(base.join("WattLattice/recent.json"))
}
impl Home {
    pub fn new(persist: bool) -> Self {
        let storage = if persist && !cfg!(test) {
            recent_path()
        } else {
            None
        };
        let lang = storage.as_ref().map(|p| p.with_file_name("language.txt"));
        i18n::set(Language::load(lang.as_deref()));
        let mut recent: Vec<PathBuf> = storage
            .as_ref()
            .filter(|p| fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() < 65536))
            .and_then(|p| fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        recent.truncate(4);
        Self {
            storage,
            recent,
            return_to: None,
            example_name: None,
            thumbnail: Camera::default(),
            note: None,
        }
    }
    fn toggle_language(&self) -> std::io::Result<()> {
        let selected = if i18n::english() {
            Language::Chinese
        } else {
            Language::English
        };
        i18n::set(selected);
        if let Some(path) = &self.storage {
            selected.save(&path.with_file_name("language.txt"))?;
        }
        Ok(())
    }
    pub fn clear_note(&mut self) {
        self.note = None;
    }
    pub fn note(&mut self, text: &str) {
        self.note = Some((text.into(), Instant::now()));
    }
    pub fn remember(&mut self, path: &Path) {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
        self.recent.retain(|p| p != &path);
        self.recent.insert(0, path);
        self.recent.truncate(4);
        self.store_recent();
    }
    fn store_recent(&self) {
        if let Some(path) = &self.storage {
            if let (Some(dir), Ok(bytes)) = (path.parent(), serde_json::to_vec(&self.recent)) {
                let _ = fs::create_dir_all(dir).and_then(|_| design::save(path, &bytes));
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Template {
    SstSwitches,
    Sst,
    Dab,
    Buck,
    Boost,
    Inverter,
    Llc,
    Rlc,
    Blank,
}
impl Template {
    pub const EXAMPLES: [Self; 6] = [
        Self::Dab,
        Self::Buck,
        Self::Boost,
        Self::Inverter,
        Self::Llc,
        Self::Rlc,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Self::SstSwitches => "50 kW 固态变压器 · 十二管",
            Self::Sst => "50 kW 固态变压器",
            Self::Dab => "DAB 双有源桥",
            Self::Buck => "Buck 降压",
            Self::Boost => "Boost 升压",
            Self::Inverter => "全桥逆变器",
            Self::Llc => "LLC 谐振",
            Self::Rlc => "RLC 串联",
            Self::Blank => "空白原理图",
        }
    }
    pub fn graph(self) -> Graph {
        match self {
            Self::Dab | Self::Sst | Self::SstSwitches => Graph::default(),
            Self::Buck => Graph::buck(),
            Self::Boost => Graph::boost(),
            Self::Inverter => Graph::inverter(),
            Self::Llc => Graph::llc(),
            Self::Rlc => Graph::rlc(),
            Self::Blank => {
                let mut g = Graph::empty();
                g.pwm.enabled = true;
                g
            }
        }
    }
}

fn hit(ui: &Ui, rect: Rect, id: impl std::hash::Hash) -> Response {
    ui.interact(rect, ui.id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
}
impl Studio {
    pub fn workspace(&self) -> Action {
        if self.tasks.open {
            Tasks
        } else if self.doc.overview {
            Overview
        } else if self.doc.sst_mode {
            Sst
        } else if self.doc.circuit_mode {
            Circuit
        } else if self.doc.ac_mode {
            AcLoss
        } else {
            Magnetics
        }
    }
    pub fn navigate(&mut self, action: Action, ctx: &Context) {
        let dest = match action {
            Overview | Circuit | AcLoss | Sst => action,
            Operating => Circuit,
            Tasks | Playback => Tasks,
            Magnetics
            | Model
            | Core
            | Winding
            | Section
            | Field
            | Material
            | Loss
            | Scan
            | Compare
            | Samples
            | Matrix
            | Dab
            | Log
            | Wave
            | Monitor
            | Action::Grid
            | Mesh
            | Explode
            | Fit
            | Pin
            | Restore
            | Left
            | Right
            | Bottom
            | Collapse => Magnetics,
            _ => return,
        };
        let old = self.workspace();
        if old == dest {
            return;
        }
        self.home.return_to = if dest == Magnetics
            && matches!(old, Circuit | AcLoss)
            && matches!(action, Winding | Model | Section)
        {
            Some(old)
        } else {
            None
        };
        self.doc.operating_view = false;
        self.doc.overview = dest == Overview;
        self.doc.circuit_mode = dest == Circuit;
        self.doc.sst_mode = dest == Sst;
        self.doc.ac_mode = dest == AcLoss;
        self.tasks.open = dest == Tasks;
        self.error.clear();
        self.home.note = None;
        if self.circuit.canvas.busy() {
            self.circuit.canvas.cancel();
        }
        self.record_edit(self.edit(), false);
        if self.worker.is_none()
            && dest == Magnetics
            && (self.current().is_none() || self.reference().is_none())
        {
            self.start_solve(ctx, false);
        }
    }
    fn project_name(&self) -> String {
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .map_or_else(
                || i18n::tr(self.home.example_name.unwrap_or("未命名工程")),
                str::to_owned,
            );
        format!("{name}{}", if self.dirty() { "  *" } else { "" })
    }
    pub fn navigation(&mut self, ui: &mut Ui) {
        let r = spot(ui, ui.available_width(), 39.);
        let p = ui.painter();
        let mint = rgb(0x62e5c8);
        let logo = r.left_center() + vec2(26., 0.);
        p.add(Shape::line(
            [(-11., -8.), (-5., 8.), (0., -8.), (6., 8.), (12., -8.)]
                .map(|(x, y)| logo + vec2(x, y))
                .to_vec(),
            (2.6, mint),
        ));
        line(p, logo - vec2(12., 0.), logo + vec2(12., 0.), mint);
        let narrow = r.width() < 1100.;
        let tiny = r.width() < 914.;
        let brand = if tiny { 50. } else { 159. };
        if !tiny {
            label(
                p,
                r.left_center() + vec2(47., 0.),
                Align2::LEFT_CENTER,
                "WattLattice",
                17.,
                WHITE,
            );
        }
        let mut action = None;
        if hit(ui, Rect::from_min_size(r.min, vec2(brand, 39.)), "brand")
            .on_hover_text(crate::i18n::tr("工程总览"))
            .clicked()
        {
            action = Some(Overview);
        }
        let mut x = r.left() + brand;
        let w = if narrow { 79. } else { 111. };
        for a in [Overview, Circuit, Magnetics, AcLoss, Sst, Tasks] {
            let w = if a == Sst {
                if narrow {
                    56.
                } else {
                    83.
                }
            } else {
                w
            };
            let t = Rect::from_min_size(pos2(x, r.top()), vec2(w, r.height()));
            let re = hit(ui, t, a);
            let re = if a == Sst {
                re.on_hover_text(i18n::tr("单模块固态变压器仿真    Ctrl / ⌘ + 4"))
            } else {
                re
            };
            let active = self.workspace() == a;
            if active || re.hovered() {
                p.rect_filled(t, 0, if active { rgb(0x235460) } else { rgb(0x204953) });
            }
            if active {
                p.rect_filled(
                    Rect::from_min_size(t.left_bottom() - vec2(0., 3.), vec2(w, 3.)),
                    0,
                    mint,
                );
            }
            let (icon, txt) = a.info();
            let color = if active { WHITE } else { rgb(0xd6e4ea) };
            if !narrow {
                self.icons.draw(
                    p,
                    t.left_center() + vec2(21., 0.),
                    icon,
                    16.,
                    if active { mint } else { color },
                );
            }
            label(
                p,
                t.center() + vec2(if narrow { 0. } else { 11. }, 0.),
                Align2::CENTER_CENTER,
                txt,
                14.,
                color,
            );
            if re.clicked() {
                action = Some(a);
            }
            x += w;
        }
        let mut right = r.right() - 7.;
        let lang = Rect::from_center_size(pos2(right - 23., r.center().y), vec2(44., 25.));
        let button = hit(ui, lang, "language").on_hover_text(if i18n::english() {
            "切换到简体中文"
        } else {
            "Switch to English"
        });
        p.rect_filled(
            lang,
            4,
            if button.hovered() {
                rgb(0x35606a)
            } else {
                rgb(0x254b59)
            },
        );
        p.text(
            lang.center(),
            Align2::CENTER_CENTER,
            if i18n::english() { "中文" } else { "EN" },
            FontId::proportional(13.),
            mint,
        );
        if button.clicked() {
            if self.home.toggle_language().is_err() {
                self.error = "语言偏好未能保存".to_owned();
            }
            ui.ctx().request_repaint();
        }
        right -= 51.;
        for a in [Help, Search, Redo, Undo, Save, Open, New] {
            if right - 31. < x {
                break;
            }
            let pos = pos2(right - 15.5, r.center().y);
            let rect = Rect::from_center_size(pos, vec2(30., 30.));
            let (icon, txt) = a.info();
            let re = hit(ui, rect, a).on_hover_text(crate::i18n::tr(txt));
            let enabled = match a {
                Undo => !self.undo.is_empty(),
                Redo => !self.redo.is_empty(),
                _ => true,
            };
            if enabled && re.hovered() {
                p.rect_filled(rect, 4, rgb(0x35606a));
            }
            self.icons.draw(
                p,
                pos,
                icon,
                16.,
                if enabled { WHITE } else { rgb(0x749098) },
            );
            if re.clicked() && enabled {
                action = Some(a);
            }
            right -= 31.;
        }
        if right - x > 132. {
            let clip = Rect::from_min_max(pos2(x + 15., r.top()), pos2(right - 14., r.bottom()));
            let name = self.project_name();
            plain_label(
                &p.with_clip_rect(clip),
                clip.right_center(),
                Align2::RIGHT_CENTER,
                &name,
                13.,
                rgb(0xc1d7de),
            );
            ui.interact(clip, ui.id().with("path"), Sense::hover())
                .on_hover_text(self.path.as_ref().map_or(name, |p| p.display().to_string()));
        }
        if let Some(a) = action {
            self.dispatch(a, ui.ctx());
        }
    }
    pub fn use_template(&mut self, t: Template, ctx: &Context) {
        let prev = self.edit();
        self.doc.circuit = t.graph();
        let changed = prev.graph != self.doc.circuit;
        self.record_edit(prev, false);
        self.circuit.reset_graph();
        self.perform(Circuit, ctx);
        if changed {
            self.circuit.notice(format!("已载入{} · 可撤销", t.title()));
        }
    }
}

impl Studio {
    pub fn overview(&mut self, ui: &mut Ui) {
        let area = ui.available_rect_before_wrap();
        ui.painter().rect_filled(area, 0, rgb(0xf2f6f9));
        let mut action = None;
        let mut template = None;
        let compact = area.height() < 720. || area.width() < 1000.;
        let gap = if compact { 14. } else { 22. };
        let top = if compact { 75. } else { 110. };
        let card_h = (area.height() * 0.425).clamp(194., 390.);
        let lower_h = if compact { 160. } else { 201. };
        let tools_h = if compact { 48. } else { 60. };
        let footer = if compact { 38. } else { 50. };
        let fixed = top + gap * 2. + lower_h + tools_h + footer;
        let card_h = card_h.min((area.height() - fixed - 1.).max(194.));
        let total = fixed + card_h;
        ScrollArea::vertical()
            .id_salt("project home")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let w = (ui.available_width() - gap * 2.).min(1190.);
                let all = spot(ui, ui.available_width(), total);
                let r = Rect::from_min_size(
                    pos2((all.center().x - w * 0.5).round(), all.top()),
                    vec2(w, total),
                );
                let p = ui.painter_at(r);
                action = self.overview_header(ui, r, top, compact);
                let cw = (r.width() - gap) * 0.5;
                for (i, a) in [Circuit, Magnetics].into_iter().enumerate() {
                    let card = Rect::from_min_size(
                        pos2(r.left() + i as f32 * (cw + gap), r.top() + top),
                        vec2(cw, card_h),
                    );
                    if self.workspace_preview(ui, card, a, compact) {
                        action = Some(a);
                    }
                }
                let strip = Rect::from_min_size(
                    pos2(r.left(), r.top() + top + card_h + gap),
                    vec2(w, tools_h),
                );
                action = self.analysis_links(ui, strip).or(action);
                let low =
                    Rect::from_min_size(pos2(r.left(), strip.bottom() + gap), vec2(w, lower_h));
                let examples = Rect::from_min_size(low.min, vec2((w - gap) * 0.60, lower_h));
                let recent = Rect::from_min_max(examples.right_top() + vec2(gap, 0.), low.max);
                let title_h = if compact { 39. } else { 47. };
                for (c, title, icon) in [
                    (examples, "示例与模板", "layers"),
                    (recent, "最近工程", "history"),
                ] {
                    p.rect_filled(c, 6, WHITE);
                    p.rect_stroke(c, 6, (1., BORDER), StrokeKind::Inside);
                    let at = c.min + vec2(24., title_h * 0.5);
                    self.icons.draw(&p, at, icon, 17., MUTED);
                    label(
                        &p,
                        at + vec2(17., 0.),
                        Align2::LEFT_CENTER,
                        title,
                        15.5,
                        INK,
                    );
                }
                let gap_example = Rect::from_min_size(
                    examples.right_top() - vec2(266., -6.),
                    vec2(140., title_h - 12.),
                );
                let example = hit(ui, gap_example, GapExample).on_hover_text(i18n::tr(
                    "打开独立示例，比较同一输出功率下有无气隙的逐匝铜损。",
                ));
                p.rect_filled(gap_example, 5, if example.hovered() { MINT } else { BG });
                label(
                    &p,
                    gap_example.center(),
                    Align2::CENTER_CENTER,
                    "带载气隙示例",
                    13.5,
                    TEAL,
                );
                if example.clicked() {
                    action = Some(GapExample);
                }
                template = self.circuit_examples(ui, examples, title_h);
                action = self.recent_projects(ui, recent, title_h).or(action);
                let at = low.left_bottom() + vec2(0., footer * 0.5);
                let (msg, color) = if !self.error.is_empty() {
                    (self.error.as_str(), WARN)
                } else if let Some((s, t)) = self
                    .home
                    .note
                    .as_ref()
                    .filter(|(_, t)| t.elapsed().as_secs() < 5)
                {
                    ui.ctx().request_repaint_after(
                        std::time::Duration::from_secs(5).saturating_sub(t.elapsed()),
                    );
                    (s.as_str(), TEAL)
                } else {
                    (
                        "快捷键    Ctrl / ⌘ + 1  工程总览       2  电力电子       3  磁件设计       4  SST",
                        MUTED,
                    )
                };
                label(&p, at, Align2::LEFT_CENTER, msg, 13., color);
            });
        if let Some(a) = action {
            self.dispatch(a, ui.ctx());
        }
        if let Some(t) = template {
            self.use_template(t, ui.ctx());
        }
    }

    fn overview_header(&self, ui: &Ui, r: Rect, top: f32, compact: bool) -> Option<Action> {
        let p = ui.painter_at(r);
        let mut action = None;
        let y = r.top() + top * 0.5;
        let buttons = [
            (Open, "打开工程", if i18n::english() { 134. } else { 110. }),
            (New, "新建工程", if i18n::english() { 130. } else { 108. }),
            (SaveAs, "另存为", 96.),
            (
                EditTargets,
                "编辑工况",
                if i18n::english() { 126. } else { 110. },
            ),
        ];
        let mut right = r.right();
        for (a, name, width) in buttons {
            if a == EditTargets && !self.doc.circuit.is_dab() {
                continue;
            }
            let rect = Rect::from_center_size(pos2(right - width * 0.5, y), vec2(width, 33.));
            let re = hit(ui, rect, a);
            let color = match a {
                New => WHITE,
                EditTargets => TEAL,
                _ => INK,
            };
            if a == EditTargets {
                re.clone().on_hover_text(i18n::tr(
                    "调整本工程的电压、功率和频率，预览电路与磁件工作点。",
                ));
            }
            p.rect_filled(
                rect,
                5,
                match (a == New, re.hovered()) {
                    (true, true) => rgb(0x006c60),
                    (true, false) => TEAL,
                    (false, true) => MINT,
                    _ => WHITE,
                },
            );
            if a != New {
                p.rect_stroke(rect, 5, (1., BORDER), StrokeKind::Inside);
            }
            self.icons.draw(
                &p,
                rect.left_center() + vec2(20., 0.),
                a.info().0,
                17.,
                color,
            );
            label(
                &p,
                rect.left_center() + vec2(36., 0.),
                Align2::LEFT_CENTER,
                name,
                14.,
                color,
            );
            if re.clicked() {
                action = Some(a);
            }
            right -= width + 8.;
        }
        let header = p.with_clip_rect(Rect::from_min_max(r.min, pos2(right, r.top() + top)));
        label(
            &header,
            pos2(r.left(), y - 12.),
            Align2::LEFT_CENTER,
            "工程总览",
            if compact { 22. } else { 26. },
            INK,
        );
        let mut detail = self.project_name();
        if let Some(o) = self
            .circuit
            .current(&self.doc)
            .filter(|o| o.status == "PEAK_LIMIT")
        {
            let t = format!(
                "原边峰值 {:.1} A，超过限值 {:.1} A",
                o.peak_a, self.doc.design.limit
            );
            let pos = pos2(r.left() + 140., y - 12.);
            if right - pos.x > 237. {
                self.icons.draw(&header, pos, "triangle-alert", 17., WARN);
                label(
                    &header,
                    pos + vec2(14., 0.),
                    Align2::LEFT_CENTER,
                    t,
                    14.,
                    WARN,
                );
            }
        }
        if self.path.is_none() && !self.dirty() {
            detail.push_str(&i18n::tr("    /    内置示例"));
        }
        if self.dirty() {
            detail.push_str(&i18n::tr("    /    有未保存的更改"));
        }
        plain_label(
            &header,
            pos2(r.left(), y + 15.),
            Align2::LEFT_CENTER,
            detail,
            14.,
            MUTED,
        );

        action
    }
    // Report whether a workspace's numerical result matches this document.
    // Freshness is independent of solver limits and the preview in Edit targets.
    fn result_status(&self, a: Action) -> Option<(&'static str, Color32)> {
        let (running, has_result, matches) = match a {
            Circuit => (
                self.circuit.running(),
                self.circuit.has_result(),
                self.circuit.matches(&self.doc),
            ),
            Magnetics => (
                self.worker.is_some(),
                self.result.is_some(),
                if self.worker.is_some() {
                    self.report.matches(self)
                } else {
                    self.current().is_some() && self.reference().is_some()
                },
            ),
            AcLoss => (
                self.ac.running(),
                self.ac.has_result(),
                self.ac.matches(&self.doc),
            ),
            _ => return None,
        };
        match (running, has_result, matches) {
            (true, _, true) => Some(("求解中", BLUE)),
            (true, _, false) => Some(("旧工况求解中", WARN)),
            (_, true, true) => Some(("结果已同步", TEAL)),
            (_, true, false) => Some(("需复算", WARN)),
            _ => None,
        }
    }

    fn workspace_preview(&mut self, ui: &Ui, card: Rect, a: Action, compact: bool) -> bool {
        let d = self.doc.design;
        let g = &self.doc.circuit;
        let p = ui.painter_at(card);
        let re = hit(ui, card, a);
        let accent = if a == Circuit { TEAL } else { COPPER };
        let title_h = if compact { 45. } else { 60. };
        let foot_h = if compact { 34. } else { 44. };
        p.rect_filled(card, 8, WHITE);
        let view = Rect::from_min_max(card.min + vec2(1., title_h), card.max - vec2(1., foot_h));
        p.rect_filled(
            view,
            0,
            if a == Circuit {
                rgb(0xf7fbfc)
            } else {
                rgb(0xf4f7fa)
            },
        );
        let at = card.min + vec2(18., title_h * 0.5);
        self.icons
            .draw(&p, at + vec2(10., 0.), a.info().0, 22., accent);
        label(
            &p,
            at + vec2(32., 0.),
            Align2::LEFT_CENTER,
            a.info().1,
            18.,
            INK,
        );
        let arrow = pos2(card.right() - 26., at.y);
        self.icons.draw(
            &p,
            arrow,
            "arrow-up-right",
            18.,
            if re.hovered() { accent } else { MUTED },
        );
        let info = if a == Circuit {
            g.title()
        } else {
            self.doc.magnetic_relation()
        };
        let status = self.result_status(a);
        let offset = if status.is_some() { 9. } else { 0. };
        let text = i18n::tr(info);
        let galley = p.layout_no_wrap(text, FontId::proportional(type_size(&p, 13.5)), MUTED);
        if galley.size().x < card.width() - 190. {
            p.galley(
                arrow - vec2(20. + galley.size().x, offset + galley.size().y * 0.5),
                galley,
                MUTED,
            );
        } else {
            re.clone().on_hover_text(i18n::tr(info));
        }
        if let Some((text, color)) = status {
            label(
                &p,
                arrow + vec2(-20., offset),
                Align2::RIGHT_CENTER,
                text,
                13.,
                color,
            );
        }
        let (left, right) = if a == Circuit {
            for x in (10..view.width() as usize).step_by(16) {
                for y in (8..view.height() as usize).step_by(16) {
                    p.circle_filled(view.min + vec2(x as f32, y as f32), 0.8, rgb(0xd7e3ea));
                }
            }
            if g.parts.is_empty() {
                label(
                    &p,
                    view.center(),
                    Align2::CENTER_CENTER,
                    "点击进入画布，放置元件或选择电路模板",
                    14.,
                    TEAL,
                );
            } else {
                crate::circuit::canvas::preview(&p, view.shrink(10.), g, &d);
            }
            (self.doc.circuit_inputs(), "打开原理图")
        } else {
            model::thumbnail(&p.with_clip_rect(view), view, d, &mut self.home.thumbnail);
            (
                format!(
                    "{} ∶ {} 匝   ·   层间距 {} mm   ·   {}",
                    d.np,
                    d.ns,
                    d.gap,
                    d.winding.sequence()
                ),
                "编辑磁件",
            )
        };
        for y in [view.top(), view.bottom()] {
            line(
                &p,
                pos2(view.left(), y),
                pos2(view.right(), y),
                rgb(0xe1e9ee),
            );
        }
        let y = card.bottom() - foot_h * 0.5;
        let bounds = Rect::from_min_max(
            pos2(card.left() + 12., view.bottom()),
            pos2(card.right() - 112., card.bottom()),
        );
        ui.interact(bounds, ui.id().with(("preview-data", a)), Sense::hover())
            .on_hover_text(crate::i18n::tr(&left));
        label(
            &p.with_clip_rect(bounds),
            pos2(card.left() + 16., y),
            Align2::LEFT_CENTER,
            left,
            13.5,
            MUTED,
        );
        label(
            &p,
            pos2(card.right() - 35., y),
            Align2::RIGHT_CENTER,
            right,
            14.,
            accent,
        );
        self.icons.draw(
            &p,
            pos2(card.right() - 20., y),
            "chevron-right",
            14.,
            accent,
        );
        p.rect_stroke(
            card,
            8,
            (1., if re.hovered() { accent } else { BORDER }),
            StrokeKind::Inside,
        );

        re.clicked()
    }
    fn analysis_links(&self, ui: &Ui, strip: Rect) -> Option<Action> {
        let p = ui.painter_at(strip);
        let mut action = None;
        p.rect_filled(strip, 6, WHITE);
        p.rect_stroke(strip, 6, (1., BORDER), StrokeKind::Inside);
        let mut tools = vec![
            (AcLoss, "交流铜损"),
            (Core, "磁芯有限元"),
            (Scan, "参数扫描"),
            (Compare, "方案对比"),
            (Tasks, "求解任务"),
        ];
        if self.doc.circuit.is_dab() {
            tools.insert(0, (Operating, "工况扫描"));
        }
        let tw = strip.width() / tools.len() as f32;
        for (i, (a, title)) in tools.into_iter().enumerate() {
            let x = strip.left() + tw * i as f32;
            let t = Rect::from_min_size(pos2(x, strip.top()), vec2(tw, strip.height()));
            if i > 0 {
                line(
                    &p,
                    t.left_center() - vec2(0., 12.),
                    t.left_center() + vec2(0., 12.),
                    BORDER,
                );
            }
            let re = hit(ui, t, a).on_hover_text(i18n::tr(match a {
                Operating => "查看 DAB 在不同功率和电压下的工作点。",
                AcLoss => "按匝计算交流铜损，检查气隙或温度的影响。",
                Core => "查看磁芯截面的磁密与励磁电流。",
                Scan => "改变绕组间距，比较漏感与电流。",
                Compare => "对比当前磁件方案与已保存的基准。",
                _ => "查看本次会话中的磁件求解记录。",
            }));
            if re.hovered() {
                p.rect_filled(t.shrink(4.), 4, MINT);
            }
            self.icons
                .draw(&p, t.center() - vec2(38., 0.), a.info().0, 18., TEAL);
            let status = self.result_status(a);
            let offset = if status.is_some() { 9. } else { 0. };
            label(
                &p,
                t.center() + vec2(11., -offset),
                Align2::CENTER_CENTER,
                title,
                14.5,
                INK,
            );
            if let Some((text, color)) = status {
                label(
                    &p,
                    t.center() + vec2(11., offset),
                    Align2::CENTER_CENTER,
                    text,
                    13.,
                    color,
                );
            }
            if re.clicked() {
                action = Some(a);
            }
        }

        action
    }
    fn circuit_examples(&self, ui: &Ui, examples: Rect, title_h: f32) -> Option<Template> {
        let p = ui.painter_at(examples);
        let mut template = None;
        let blank = Rect::from_min_size(examples.right_top() - vec2(120., 0.), vec2(111., title_h));
        let re = hit(ui, blank, "blank");
        label(
            &p,
            blank.center(),
            Align2::CENTER_CENTER,
            "＋ 空白原理图",
            13.5,
            TEAL,
        );
        if re.clicked() {
            template = Some(Template::Blank);
        }
        let size = vec2(
            (examples.width() - 48.) / 3.,
            (examples.height() - title_h - 40.) / 2.,
        );
        for (i, t) in Template::EXAMPLES.into_iter().enumerate() {
            let pos = examples.min
                + vec2(
                    16. + (i % 3) as f32 * (size.x + 8.),
                    title_h + (i / 3) as f32 * (size.y + 8.),
                );
            let item = Rect::from_min_size(pos, size);
            let re = hit(ui, item, ("template", i));
            p.rect_filled(item, 4, if re.hovered() { MINT } else { BG });
            p.rect_stroke(
                item,
                4,
                (1., if re.hovered() { TEAL } else { rgb(0xe0e8ef) }),
                StrokeKind::Inside,
            );
            let at = item.left_center() + vec2(12., 0.);
            if item.width() > 155. {
                self.icons.draw(
                    &p,
                    at + vec2(9., 0.),
                    [
                        "circuit-board",
                        "chevron-down",
                        "chevron-up",
                        "activity",
                        "workflow",
                        "sliders-horizontal",
                    ][i],
                    17.,
                    BLUE,
                );
            }
            label(
                &p,
                if item.width() > 155. {
                    at + vec2(27., 0.)
                } else {
                    at
                },
                Align2::LEFT_CENTER,
                t.title(),
                14.,
                INK,
            );
            self.icons.draw(
                &p,
                item.right_center() - vec2(14., 0.),
                "chevron-right",
                13.,
                MUTED,
            );
            if re.clicked() {
                template = Some(t);
            }
        }
        label(
            &p,
            examples.left_bottom() + vec2(16., -16.),
            Align2::LEFT_CENTER,
            "载入模板会替换当前原理图，可撤销。",
            12.5,
            MUTED,
        );

        template
    }
    fn recent_projects(&mut self, ui: &Ui, recent: Rect, title_h: f32) -> Option<Action> {
        let p = ui.painter_at(recent);
        let mut action = None;
        if self.home.recent.is_empty() {
            let open =
                Rect::from_min_max(recent.min + vec2(12., title_h), recent.max - vec2(12., 12.));
            let re = hit(ui, open, "open recent");
            p.rect_filled(open, 4, if re.hovered() { MINT } else { BG });
            self.icons
                .draw(&p, open.center() - vec2(0., 24.), "folder-open", 24., MUTED);
            label(
                &p,
                open.center() + vec2(0., 3.),
                Align2::CENTER_CENTER,
                "暂无最近工程",
                14.,
                MUTED,
            );
            label(
                &p,
                open.center() + vec2(0., 26.),
                Align2::CENTER_CENTER,
                "打开本地工程…",
                13.5,
                TEAL,
            );
            if re.clicked() {
                action = Some(Open);
            }
        } else {
            let clear = Rect::from_min_size(recent.right_top() - vec2(80., 0.), vec2(72., title_h));
            label(
                &p,
                clear.center(),
                Align2::CENTER_CENTER,
                "清空记录",
                13.,
                MUTED,
            );
            if hit(ui, clear, "clear")
                .on_hover_text(crate::i18n::tr("仅清除列表，保留工程文件"))
                .clicked()
            {
                self.home.recent.clear();
                self.home.store_recent();
            }
            let h = (recent.height() - title_h - 9.) / 4.;
            for (i, path) in self.home.recent.iter().enumerate() {
                let item = Rect::from_min_size(
                    recent.min + vec2(10., title_h + i as f32 * h),
                    vec2(recent.width() - 20., h),
                );
                let re = hit(ui, item, Recent(i)).on_hover_text(path.display().to_string());
                if re.hovered() {
                    p.rect_filled(item, 4, MINT);
                }
                self.icons
                    .draw(&p, item.left_center() + vec2(14., 0.), "folder", 16., BLUE);
                plain_label(
                    &p.with_clip_rect(item.shrink2(vec2(24., 0.))),
                    item.left_center() + vec2(30., 0.),
                    Align2::LEFT_CENTER,
                    path.file_name().unwrap_or_default().to_string_lossy(),
                    14.,
                    INK,
                );
                self.icons.draw(
                    &p,
                    item.right_center() - vec2(13., 0.),
                    "chevron-right",
                    14.,
                    MUTED,
                );
                if re.clicked() {
                    action = Some(Recent(i));
                }
            }
        }

        action
    }
}
