//! In-session task history. Inspecting a snapshot never edits the current project.
use super::*;
use crate::files::Action;
use serde::Serialize;
use std::collections::VecDeque;

const MAX_HISTORY: usize = 11;
const HISTORY_BYTES: usize = 48 * 1024 * 1024;

#[derive(Default)]
pub struct TaskDesk {
    pub open: bool,
    pub compact_curve: bool,
    pub(super) play_after: bool,
    pub export_note: Option<(String, Color32, Instant)>,
    history: VecDeque<Report>,
    selected: Option<u64>,
    player: replay::Player,
}

impl TaskDesk {
    pub fn show_delta(&mut self) {
        self.player.change = true;
    }
    pub(super) fn completed(&mut self, r: &Report) {
        if std::mem::take(&mut self.play_after)
            && self.open
            && self.selected.is_none()
            && r.state == State::Complete
        {
            self.player.watch(&r.recording, true);
        }
    }
    pub fn inspect_frame(&mut self, latest: &Report, id: u64, index: usize) {
        self.pick(latest, id);
        self.player.select(index);
    }
    pub(super) fn archive(&mut self, old: Report) {
        self.selected = None;
        self.player = Default::default();
        if old.id == 0 {
            return;
        }
        self.history.push_front(old);
        while self.history.len() > MAX_HISTORY
            || self
                .history
                .iter()
                .map(|s| s.recording.bytes())
                .sum::<usize>()
                > HISTORY_BYTES
        {
            self.history.pop_back();
        }
    }
    fn choice(&self, latest: &Report) -> Option<usize> {
        self.selected
            .filter(|id| *id != latest.id)
            .and_then(|id| self.history.iter().position(|s| s.id == id))
    }
    fn pick(&mut self, latest: &Report, id: u64) {
        self.selected = Some(id);
        let r = self.choice(latest).map_or(latest, |i| &self.history[i]);
        self.player.watch(&r.recording, false);
    }
    fn chooser(&mut self, ui: &mut Ui, area: Rect, icons: &Icons, latest: &Report) {
        let p = ui.painter_at(area);
        p.rect_filled(area, 0, BG);
        line(&p, area.right_top(), area.right_bottom(), BORDER);
        let top = area.left_top() + vec2(15., 23.);
        icons.draw(&p, top + vec2(8., 0.), "history", 16., BLUE);
        label(
            &p,
            top + vec2(24., 0.),
            Align2::LEFT_CENTER,
            format!("本次工程    {}", self.history.len() + 1),
            14.,
            INK,
        );
        let body = Rect::from_min_max(area.left_top() + vec2(0., 46.), area.max - vec2(1., 36.));
        line(&p, body.left_top(), body.right_top(), BORDER);
        let mut child = ui.new_child(UiBuilder::new().max_rect(body));
        let mut chosen = None;
        ScrollArea::vertical()
            .id_salt("jobs")
            .show(&mut child, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                for r in std::iter::once(latest).chain(&self.history) {
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 90.), Sense::click());
                    let selected = self.selected.unwrap_or(latest.id) == r.id;
                    let p = ui.painter_at(rect);
                    if response.hovered() || selected {
                        p.rect_filled(rect, 0, if selected { rgb(0xe1f3ef) } else { WHITE });
                    }
                    if selected {
                        p.rect_filled(
                            Rect::from_min_size(rect.min, vec2(3., rect.height())),
                            0,
                            TEAL,
                        );
                    }
                    let pt = rect.left_top() + vec2(16., 20.);
                    label(
                        &p,
                        pt,
                        Align2::LEFT_CENTER,
                        format!("#{:03}", r.id),
                        15.,
                        if selected { TEAL } else { INK },
                    );
                    let title = compact_label(
                        &p,
                        Rect::from_min_max(
                            pt + vec2(51., -10.),
                            pos2(rect.right() - 12., pt.y + 10.),
                        ),
                        r.title(),
                        13.,
                        r.color(),
                    );
                    if title.right() + 82. <= rect.right() && r.end.is_some() {
                        label(
                            &p,
                            rect.right_top() + vec2(-13., 20.),
                            Align2::RIGHT_CENTER,
                            r.elapsed(),
                            12.,
                            MUTED,
                        );
                    }
                    let d = r.inputs.1;
                    label(
                        &p,
                        pt + vec2(0., 25.),
                        Align2::LEFT_CENTER,
                        format!("{}    ·    {:.2} mm", d.winding.sequence(), d.gap),
                        13.,
                        INK,
                    );
                    let meta = if let Some(m) = &r.recording.metrics {
                        format!(
                            "{:.3} µH    ·    {}",
                            m.leakage_uh,
                            m.peak_a
                                .map_or_else(|| "未夹根".into(), |a| format!("{a:.1} A"))
                        )
                    } else {
                        r.elapsed()
                    };
                    label(
                        &p,
                        pt + vec2(0., 48.),
                        Align2::LEFT_CENTER,
                        meta,
                        12.5,
                        MUTED,
                    );
                    line(&p, rect.left_bottom(), rect.right_bottom(), BORDER);
                    if response
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(crate::i18n::tr(format!(
                            "#{:03}    {}    {}\n{}",
                            r.id,
                            r.title(),
                            r.elapsed(),
                            r.summary
                        )))
                        .clicked()
                    {
                        chosen = Some(r.id);
                    }
                }
            });
        if let Some(id) = chosen {
            self.pick(latest, id);
        }
        let footer = Rect::from_min_max(body.left_bottom(), area.max);
        line(&p, footer.left_top(), footer.right_top(), BORDER);
        label(
            &p,
            footer.center(),
            Align2::CENTER_CENTER,
            "仅本次会话    ·    最多 12 次",
            12.,
            MUTED,
        );
    }
}

#[derive(Serialize)]
struct Archive<'a> {
    schema: &'static str,
    source: &'static str,
    engine_version: &'static str,
    id: u64,
    state: State,
    summary: &'a str,
    design: &'a Design,
    baseline: &'a Design,
    elapsed_ms: f64,
    stages: Vec<Stage<'a>>,
    recording: &'a replay::Recording,
}
#[derive(Serialize)]
struct Stage<'a> {
    name: &'static str,
    elapsed_ms: Option<f64>,
    detail: &'a str,
}

impl Studio {
    pub fn recording_json(&self) -> Result<Vec<u8>, String> {
        let r = self
            .tasks
            .choice(&self.report)
            .map_or(&self.report, |i| &self.tasks.history[i]);
        let end = r.end.ok_or("请等待所选任务结束")?;
        let archive = Archive {
            schema: "wl.replay.v1",
            source: "simulation",
            engine_version: env!("CARGO_PKG_VERSION"),
            id: r.id,
            state: r.state,
            summary: &r.summary,
            design: &r.inputs.1,
            baseline: &r.inputs.0,
            elapsed_ms: end.as_secs_f64() * 1000.,
            stages: r
                .steps
                .iter()
                .zip(STEPS)
                .map(|(s, name)| Stage {
                    name,
                    elapsed_ms: s.time.map(|t| t.as_secs_f64() * 1000.),
                    detail: &s.detail,
                })
                .collect(),
            recording: &r.recording,
        };
        serde_json::to_vec(&archive).map_err(|e| e.to_string())
    }
    pub fn cancel_job(&mut self) {
        if self.worker.is_some() && !self.report.cancel.swap(true, Ordering::Relaxed) {
            self.log(format!(
                "请求取消求解 #{:03}，等待当前计算步骤结束",
                self.report.id
            ));
        }
    }
    pub fn open_tasks(&mut self, play: bool) {
        self.doc.overview = false;
        self.doc.circuit_mode = false;
        self.doc.ac_mode = false;
        self.tasks.open = true;
        self.tasks.selected = None;
        self.tasks.play_after = play && self.worker.is_some();
        self.tasks
            .player
            .watch(&self.report.recording, play && self.worker.is_none());
    }
    pub fn inspect_step(&mut self, step: usize) {
        self.open_tasks(false);
        self.tasks.player.select_field(&self.report.recording, step);
    }
    pub fn show_tasks(&mut self, ui: &mut Ui) {
        let keys =
            self.browser.is_none() && self.search.is_none() && !self.help && self.pending.is_none();
        let screen = ui.available_rect_before_wrap();
        if keys && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.perform(crate::files::Action::Overview, ui.ctx());
            return;
        }
        let p = ui.painter_at(screen);
        let header = Rect::from_min_size(screen.min, vec2(screen.width(), 51.));
        p.rect_filled(header, 0, WHITE);
        line(&p, header.left_bottom(), header.right_bottom(), BORDER);
        let mut actions = ui.new_child(
            UiBuilder::new()
                .max_rect(header.shrink2(vec2(14., 5.)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        actions.spacing_mut().item_spacing.x = 9.;
        if actions
            .button(crate::i18n::tr("‹   工程总览"))
            .on_hover_text("Esc")
            .clicked()
        {
            self.perform(crate::files::Action::Overview, ui.ctx());
        }
        actions.separator();
        actions.label(
            RichText::new(crate::i18n::tr("磁件求解任务"))
                .size(type_size(&p, 16.))
                .color(INK),
        );
        let rail = screen.width() >= 1050.;
        if self.report.id == 0 {
            let mid = screen.center();
            self.icons
                .draw(&p, mid - vec2(0., 68.), "list-checks", 36., TEAL);
            label(
                &p,
                mid - vec2(0., 22.),
                Align2::CENTER_CENTER,
                "暂无磁件求解记录",
                19.,
                INK,
            );
            label(
                &p,
                mid + vec2(0., 9.),
                Align2::CENTER_CENTER,
                "在这里查看磁场迭代和网格回放。电路仿真记录可在「电力电子 → 仿真过程」中查看。",
                14.,
                MUTED,
            );
            if ui
                .put(
                    Rect::from_center_size(mid + vec2(0., 58.), vec2(176., 34.)),
                    Button::new(RichText::new(crate::i18n::tr("运行磁件求解    F5")).color(WHITE))
                        .fill(TEAL),
                )
                .clicked()
            {
                self.perform(Action::Run, ui.ctx());
            }
            return;
        }
        if !rail {
            let active = self.tasks.selected.unwrap_or(self.report.id);
            let mut chosen = None;
            ComboBox::from_id_salt("choose-job")
                .selected_text(format!("#{active:03}"))
                .width(102.)
                .show_ui(&mut actions, |ui| {
                    for job in std::iter::once(&self.report).chain(&self.tasks.history) {
                        if ui
                            .selectable_label(
                                job.id == active,
                                crate::i18n::tr(format!(
                                    "#{:03}    {}    {}    {:.2} mm",
                                    job.id,
                                    job.title(),
                                    job.inputs.1.winding.sequence(),
                                    job.inputs.1.gap
                                )),
                            )
                            .clicked()
                        {
                            chosen = Some(job.id);
                        }
                    }
                });
            if let Some(id) = chosen {
                self.tasks.pick(&self.report, id);
            }
        }
        let mut right = ui.new_child(
            UiBuilder::new()
                .max_rect(header.shrink2(vec2(15., 5.)))
                .layout(Layout::right_to_left(Align::Center)),
        );
        right.spacing_mut().item_spacing.x = 8.;
        let mut command = None;
        if self.worker.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(40));
            let can_cancel = !self.report.cancel.load(Ordering::Relaxed);
            if right
                .add_enabled(
                    can_cancel,
                    Button::new(
                        RichText::new(crate::i18n::tr(format!("取消任务  #{:03}", self.report.id)))
                            .color(WARN),
                    ),
                )
                .on_hover_text(crate::i18n::tr("在下一个网格、求解阶段或迭代检查点停止"))
                .clicked()
            {
                self.cancel_job();
            }
        } else if right
            .add(
                Button::new(RichText::new(crate::i18n::tr("求解磁件并回放    F5")).color(WHITE))
                    .fill(TEAL),
            )
            .on_hover_text(crate::i18n::tr(
                "按工程当前参数求解，完成后自动播放本次记录",
            ))
            .clicked()
        {
            command = Some(Action::Run);
        }
        let work = Rect::from_min_max(header.left_bottom(), screen.max);
        let left = if rail {
            (screen.width() * 0.175).clamp(194., 265.)
        } else {
            0.
        };
        let right_w = (screen.width() * 0.25).clamp(282., 389.);
        if rail {
            self.tasks.chooser(
                ui,
                Rect::from_min_size(work.min, vec2(left, work.height())),
                &self.icons,
                &self.report,
            );
        }
        let r = self
            .tasks
            .choice(&self.report)
            .map_or(&self.report, |i| &self.tasks.history[i]);
        if right
            .add_enabled(
                r.end.is_some(),
                Button::new(crate::i18n::tr("导出回放 JSON")),
            )
            .on_hover_text(crate::i18n::tr("导出所选任务的参数、网格、磁场和迭代记录"))
            .clicked()
        {
            command = Some(Action::RecordingJson);
        }
        let middle = Rect::from_min_max(work.min + vec2(left, 0.), work.max - vec2(right_w, 0.));
        let d = r.inputs.1;
        let status = Rect::from_min_size(middle.min, vec2(middle.width(), 48.));
        let stale = !r.matches(self);
        let color = r.color();
        let mut info = format!(
            "#{:03}    {}    {}    ·    {}    ·    {:.2} mm",
            r.id,
            r.title(),
            r.elapsed(),
            d.winding.sequence(),
            d.gap
        );
        if stale {
            info.push_str("    ·    历史参数");
        } else if middle.width() > 610. {
            info.push_str(&format!("    ·    {} kHz    ·    {} kW", d.khz, d.kw));
        }
        p.rect_filled(
            status,
            0,
            if color == WARN {
                rgb(0xfff3e8)
            } else if color == TEAL {
                rgb(0xe9f7f3)
            } else {
                BAR
            },
        );
        let cp = &p.with_clip_rect(status.shrink2(vec2(8., 0.)));
        self.icons.draw(
            cp,
            status.left_center() + vec2(22., 0.),
            if r.end.is_none() {
                "cpu"
            } else {
                r.receipt().0
            },
            17.,
            color,
        );
        label(
            cp,
            status.left_center() + vec2(39., 0.),
            Align2::LEFT_CENTER,
            &info,
            14.,
            color,
        );
        ui.interact(status, ui.id().with("task-inputs"), Sense::hover())
            .on_hover_text(crate::i18n::tr(format!(
                "{info}\n{} / {} 匝    {} V / {} V    {} kHz    {} kW    {:?}\n{}",
                d.np, d.ns, d.vin, d.vout, d.khz, d.kw, d.grade, r.summary
            )));
        let player = &mut self.tasks.player;
        player.advance(ui.ctx(), &r.recording, keys);
        let side = Rect::from_min_max(middle.right_top(), work.max);
        p.rect_filled(side, 0, WHITE);
        line(&p, side.left_top(), side.left_bottom(), BORDER);
        let mut child = ui.new_child(UiBuilder::new().max_rect(side));
        ScrollArea::vertical()
            .id_salt("task-summary")
            .show(&mut child, |ui| {
                let rect = spot(ui, ui.available_width(), side.height().max(535.));
                r.details(ui, rect, &self.icons, player);
            });
        player.draw(
            ui,
            Rect::from_min_max(status.left_bottom(), middle.max),
            r,
            &self.icons,
        );
        if let Some(action) = command {
            self.perform(action, ui.ctx());
        }
        if let Some((message, color, start)) = &self.tasks.export_note {
            if let Some(remaining) = Duration::from_secs(4).checked_sub(start.elapsed()) {
                let r = Rect::from_center_size(
                    pos2(middle.center().x, status.bottom() + 72.),
                    vec2(158., 29.),
                );
                p.rect_filled(r, 4, WHITE);
                inside(&p, r, BORDER);
                label(
                    &p.with_clip_rect(r),
                    r.center(),
                    Align2::CENTER_CENTER,
                    message,
                    13.,
                    *color,
                );
                ui.ctx().request_repaint_after(remaining);
            }
        }
    }
}

impl Report {
    fn details(&self, ui: &mut Ui, area: Rect, icons: &Icons, player: &mut replay::Player) {
        let p = ui.painter_at(area);
        let heading = |y: f32, icon: &str, name: &str| {
            let r = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), 39.));
            p.rect_filled(r, 0, rgb(0xf2f6f9));
            line(&p, r.left_bottom(), r.right_bottom(), BORDER);
            icons.draw(&p, r.left_center() + vec2(22., 0.), icon, 16., BLUE);
            label(
                &p,
                r.left_center() + vec2(39., 0.),
                Align2::LEFT_CENTER,
                name,
                14.,
                INK,
            );
        };
        let row = |y: f32, name: &str, val: String, color: Color32| {
            label(
                &p,
                pos2(area.left() + 16., y),
                Align2::LEFT_CENTER,
                name,
                13.,
                MUTED,
            );
            label(
                &p,
                pos2(area.right() - 15., y),
                Align2::RIGHT_CENTER,
                val,
                13.5,
                color,
            );
        };
        heading(area.top(), "sliders-horizontal", "工作点");
        let top = area.top() + 39.;
        let h = (area.height() * 0.209).clamp(102., 138.);
        if let Some(v) = &self.recording.metrics {
            let peak = v.peak_a.map_or_else(
                || "未夹根".to_string(),
                |a| format!("{a:.2} / {} A", self.inputs.1.limit),
            );
            let c = if self.limit_warning { WARN } else { TEAL };
            row(
                top + h * 0.17,
                "原边漏感",
                format!("{:.4} µH", v.leakage_uh),
                INK,
            );
            row(top + h * 0.5, "峰值 / 上限", peak, c);
            let s = if self.state == State::Partial {
                "磁芯场未计算"
            } else if self.limit_warning {
                if v.peak_a.is_none() {
                    "目标功率未夹根"
                } else {
                    "峰值超限"
                }
            } else {
                "峰值通过"
            };
            row(top + h * 0.83, "求解判定", s.into(), self.color());
        } else {
            let mut body = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(
                pos2(area.left() + 15., top + 14.),
                vec2(area.width() - 30., h - 28.),
            )));
            body.colored_label(
                self.color(),
                crate::i18n::tr(if self.summary.is_empty() {
                    self.title()
                } else {
                    &self.summary
                }),
            );
        }
        let y = top + h;
        heading(y, "chart-line", "收敛监控");
        let steps_h = (area.height() * 0.33).clamp(179., 246.);
        let timing_top = area.bottom() - steps_h;
        let chart = Rect::from_min_max(
            pos2(area.left() + 16., y + 48.),
            pos2(area.right() - 16., timing_top - 45.),
        );
        if let Some(step) = self.convergence(ui, &p, chart, player.field_index(&self.recording)) {
            player.select_field(&self.recording, step);
        }
        if let Some(tol) = self.recording.tolerance() {
            row(timing_top - 21., "残差阈值", format!("{tol:.3e} A"), COPPER);
        } else if self.state == State::Partial {
            let r = Rect::from_min_max(
                pos2(area.left() + 12., timing_top - 41.),
                pos2(area.right() - 12., timing_top),
            );
            let mut note = ui.new_child(UiBuilder::new().max_rect(r));
            note.add(Label::new(RichText::new(crate::i18n::tr(&self.summary)).color(WARN)).wrap())
                .on_hover_text(crate::i18n::tr(&self.summary));
        }
        heading(timing_top, "cpu", "阶段耗时");
        label(
            &p,
            pos2(area.right() - 16., timing_top + 19.),
            Align2::RIGHT_CENTER,
            self.elapsed(),
            13.5,
            INK,
        );
        let rect = Rect::from_min_max(
            pos2(area.left() + 12., timing_top + 45.),
            area.max - vec2(13., 7.),
        );
        self.timings(ui, &p, rect, icons);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wait(s: &mut Studio) {
        let end = Instant::now() + Duration::from_secs(20);
        while s.worker.is_some() {
            assert!(Instant::now() < end);
            s.poll();
            std::thread::yield_now();
        }
    }
    #[test]
    fn task_solve_plays_only_after_completion_and_accepts_curve_navigation() {
        let ctx = Context::default();
        let mut s = Studio::new(&ctx, None, None);
        s.perform(crate::files::Action::Magnetics, &ctx);
        wait(&mut s);
        s.open_tasks(false);
        assert_eq!(s.tasks.player.index, 6);
        s.solve(&ctx);
        assert!(s.recording_json().is_err());
        wait(&mut s);
        assert_eq!(s.tasks.player.index, 0);
        assert!(s.current().is_some());
        s.inspect_step(2);
        assert_eq!(s.tasks.player.index, 5);
        s.solve(&ctx);
        s.tasks.inspect_frame(&s.report, 1, 3);
        wait(&mut s);
        assert_eq!(s.tasks.player.index, 3);
        assert_eq!(s.tasks.selected, Some(1));
        assert_eq!(s.report.id, 3);
    }
    #[test]
    fn archive_selection_and_cancellation_do_not_replace_engineering_results() {
        let ctx = Context::default();
        let mut s = Studio::new(&ctx, None, None);
        s.perform(crate::files::Action::Magnetics, &ctx);
        wait(&mut s);
        let saved = s.recording_json().unwrap();
        assert_eq!(s.report.recording.len(), 7);
        s.doc.design.gap = 2.5;
        s.solve(&ctx);
        s.cancel_job();
        wait(&mut s);
        assert!(s.report.state == State::Cancelled);
        assert!(s.current().is_none());
        assert!(s.result.as_ref().unwrap().study.design.gap == 1.5);
        s.solve(&ctx);
        wait(&mut s);
        assert_eq!(s.current().unwrap().design.gap, 2.5);
        s.open_tasks(false);
        s.tasks.inspect_frame(&s.report, 1, 3);
        assert_eq!(s.recording_json().unwrap(), saved);
        assert_eq!(s.doc.design.gap, 2.5);
        assert_eq!(s.current().unwrap().design.gap, 2.5);
        s.install(crate::Project::default(), &ctx);
        s.perform(crate::files::Action::Magnetics, &ctx);
        wait(&mut s);
        assert!(s.tasks.history.is_empty() && !s.tasks.open);
        assert_eq!(s.report.id, 1);
        for _ in 0..14 {
            s.doc.design.gap = 100.;
            s.solve(&ctx);
        }
        assert_eq!(s.tasks.history.len(), MAX_HISTORY);
        assert_eq!(s.tasks.history.back().unwrap().id, 4);
    }
}
