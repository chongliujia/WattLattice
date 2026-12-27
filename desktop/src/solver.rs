//! Desktop solve lifecycle. The worker timestamps real solver milestones so a
//! complete sub-frame solve still leaves a readable, accurately timed report.
use crate::{theme::*, Design, Evaluation, SolveResult, Studio};
use eframe::egui::*;
mod replay;
mod tasks;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
pub use tasks::TaskDesk;
use wl_studio::{core_fem::Frame as FieldFrame, WindowMesh, WindowStage};

const STEPS: [&str; 6] = [
    "输入与材料",
    "窗口粗网格",
    "窗口细网格",
    "DAB 工作点",
    "基准方案 A",
    "非线性磁芯",
];
pub const MONITOR: usize = 3;
pub struct Event {
    at: Duration,
    data: Update,
}
enum Update {
    Next(String),
    Mesh(WindowMesh),
    Newton(FieldFrame),
    Done(Box<SolveResult>),
}
#[derive(PartialEq, Copy, Clone, serde::Serialize)]
enum State {
    Running,
    Complete,
    Partial,
    Failed,
    Cancelled,
}
#[derive(Default)]
struct Step {
    detail: String,
    time: Option<Duration>,
}
pub struct Report {
    pub id: u64,
    start: Instant,
    end: Option<Duration>,
    finished_at: Option<Instant>,
    inputs: (Design, Design),
    same: bool,
    state: State,
    step: usize,
    last: Duration,
    steps: [Step; 6],
    residuals: Vec<(usize, f64)>,
    pub(crate) summary: String,
    limit_warning: bool,
    manual: bool,
    cancel: Arc<AtomicBool>,
    recording: replay::Recording,
}
impl Report {
    pub fn initial() -> Self {
        Self::new(0, (Design::default(), Design::default()), false, false)
    }
    fn new(id: u64, inputs: (Design, Design), same: bool, manual: bool) -> Self {
        Self {
            id,
            start: Instant::now(),
            end: None,
            finished_at: None,
            inputs,
            same,
            state: State::Running,
            step: 0,
            last: Duration::ZERO,
            steps: Default::default(),
            residuals: vec![],
            summary: String::new(),
            limit_warning: false,
            manual,
            cancel: Default::default(),
            recording: Default::default(),
        }
    }
    fn close_step(&mut self, at: Duration, detail: String) {
        let time = at.saturating_sub(self.last);
        self.steps[self.step] = Step {
            time: Some(time),
            detail,
        };
        self.last = at;
    }
    pub fn elapsed(&self) -> String {
        ms(self.end.unwrap_or_else(|| self.start.elapsed()))
    }
    pub fn matches(&self, s: &Studio) -> bool {
        self.inputs == (s.doc.reference, s.doc.design)
    }
    pub fn receipt(&self) -> (&'static str, &'static str) {
        (
            if self.state == State::Complete && !self.limit_warning {
                "circle-check"
            } else {
                "circle-alert"
            },
            self.title(),
        )
    }
    pub fn color(&self) -> Color32 {
        match self.state {
            State::Running => BLUE,
            State::Complete if self.limit_warning => WARN,
            State::Complete => TEAL,
            State::Partial | State::Failed | State::Cancelled => WARN,
        }
    }
    pub fn title(&self) -> &'static str {
        match self.state {
            State::Running if self.cancel.load(Ordering::Relaxed) => "正在取消",
            State::Running => STEPS[self.step],
            State::Cancelled => "已取消",
            State::Complete if self.limit_warning => "完成（警告）",
            State::Complete => "求解完成",
            State::Partial => "部分完成",
            State::Failed => "求解失败",
        }
    }
    pub fn flash(&self) -> bool {
        self.manual
            && self
                .finished_at
                .is_some_and(|at| at.elapsed() < Duration::from_secs(3))
    }
    // Briefly highlight a newly received result, including repeated F5 runs.
    // This fades only the receipt. It never delays computation or result access.
    fn highlight(&self, ctx: &Context, base: Color32) -> Color32 {
        if let Some(t) = self.finished_at.filter(|_| self.manual) {
            let remaining = 1. - t.elapsed().as_secs_f32() / 0.75;
            if remaining > 0. {
                ctx.request_repaint();
                return crate::model::blend(base, self.color(), 0.17 * remaining * remaining);
            }
        }
        base
    }
}
fn ms(t: Duration) -> String {
    let n = t.as_secs_f64() * 1000.;
    if n >= 1000. {
        format!("{:.2} s", n / 1000.)
    } else if n < 0.01 {
        "<0.01 ms".into()
    } else if n < 10. {
        format!("{n:.2} ms")
    } else {
        format!("{n:.1} ms")
    }
}

// Secondary text always has a full hover readout. Ellipsize the visible
// line at its column boundary instead of cutting a number or a glyph in half.
fn compact_label(p: &Painter, rect: Rect, text: &str, size: f32, color: Color32) -> Rect {
    if rect.width() < 16. {
        return Rect::from_min_size(rect.min, Vec2::ZERO);
    }
    let mut job = text::LayoutJob::simple_singleline(
        crate::i18n::tr(text),
        FontId::proportional(type_size(p, size)),
        color,
    );
    job.wrap = text::TextWrapping::truncate_at_width(rect.width());
    let galley = p.layout_job(job);
    let pos = rect.left_center() - vec2(0., galley.size().y / 2.);
    let bounds = Rect::from_min_size(pos, galley.size());
    p.galley(pos, galley, color);
    bounds
}

fn receipt_label(
    p: &Painter,
    rect: Rect,
    report: &Report,
    title: &str,
    size: f32,
    color: Color32,
) -> Rect {
    let short = format!("#{:03}   {}", report.id, crate::i18n::tr(title));
    let full = format!("{short}    {}", report.elapsed());
    let width = p
        .layout_no_wrap(
            full.clone(),
            FontId::proportional(type_size(p, size)),
            color,
        )
        .size()
        .x;
    compact_label(
        p,
        rect,
        if width <= rect.width() { &full } else { &short },
        size,
        color,
    )
}

impl Studio {
    pub fn show_monitor(&mut self) {
        self.tasks.open = false;
        self.bottom = true;
        self.console = MONITOR;
    }
    pub fn solve(&mut self, ctx: &Context) {
        self.start_solve(ctx, true);
    }
    pub fn start_solve(&mut self, ctx: &Context, manual: bool) {
        if self.worker.is_some() {
            if !self.tasks.open {
                self.show_monitor();
            }
            self.log(format!("求解 #{} 仍在运行，本次未重复提交", self.report.id));
            return;
        }
        if manual && self.auto_monitor && !self.tasks.open {
            self.show_monitor();
        }
        let (a, b) = (self.doc.reference, self.doc.design);
        let repeated = self.current().is_some() && self.reference().is_some();
        let next = Report::new(self.report.id + 1, (a, b), repeated, manual);
        self.tasks
            .archive(std::mem::replace(&mut self.report, next));
        self.tasks.play_after = manual && self.tasks.open;
        self.error.clear();
        self.log(format!(
            "求解 #{:03}    绕组间距 {} mm    网格 {} mm    {} kHz{}",
            self.report.id,
            b.gap,
            b.mesh,
            b.khz,
            if repeated {
                "    输入未变，重新计算"
            } else {
                ""
            }
        ));
        ctx.request_repaint();
        if let Err(reason) = b.check() {
            self.finish_solve(self.report.start.elapsed(), Err(reason));
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.worker = Some(rx);
        let cancel = Arc::clone(&self.report.cancel);
        let start = self.report.start;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let active = || !cancel.load(Ordering::Relaxed);
            let emit = |data| {
                if tx
                    .send(Event {
                        at: start.elapsed(),
                        data,
                    })
                    .is_ok()
                {
                    ctx.request_repaint();
                    active()
                } else {
                    false
                }
            };
            let work = || -> SolveResult {
                let study = b.solve_traced(
                    |stage| {
                        emit(Update::Next(match stage {
                            WindowStage::Coarse => {
                                format!("{:?}   ·   {} / {} 匝", b.grade, b.np, b.ns)
                            }
                            WindowStage::Fine { coarse_elements } => {
                                format!("{coarse_elements} 个单元")
                            }
                            WindowStage::Circuit {
                                fine_elements,
                                leakage_uh,
                            } => format!("{fine_elements} 单元  ·  {leakage_uh:.3} µH"),
                        }))
                    },
                    |mesh| emit(Update::Mesh(mesh)),
                )?;
                let dab = match (study.fem.phase_deg, study.fem.peak_a) {
                    (Some(angle), Some(peak)) => format!("{angle:.2}°  ·  峰值 {peak:.2} A"),
                    _ => "目标功率未夹根".into(),
                };
                if !emit(Update::Next(dab)) {
                    return Err("已取消".into());
                }
                let baseline = a.solve_traced(|_| active(), |_| active())?;
                if !emit(Update::Next(format!(
                    "漏感 {:.3} µH",
                    baseline.fem.leakage_uh
                ))) {
                    return Err("已取消".into());
                }
                let core = b
                    .core_input()
                    .solve_traced(|frame| emit(Update::Newton(frame)));
                Ok(Evaluation {
                    study,
                    baseline,
                    core,
                })
            };
            let outcome = work();
            emit(Update::Done(Box::new(outcome)));
        });
    }

    pub fn poll(&mut self) {
        // Drain in order, including when the entire run fits in one UI frame.
        while let Some(rx) = &self.worker {
            let Event { at, data } = match rx.try_recv() {
                Ok(event) => event,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.finish_solve(self.report.start.elapsed(), Err("求解线程中断".into()));
                    break;
                }
            };
            match data {
                Update::Next(detail) => {
                    self.report.close_step(at, detail);
                    self.log_step();
                    self.report.step += 1;
                }
                Update::Mesh(mesh) => self.report.recording.add_mesh(mesh, at),
                Update::Newton(frame) => {
                    let (n, i, r) = (frame.magnitude_mt.len(), frame.step, frame.residual_a);
                    let rep = &mut self.report;
                    rep.recording.add_field(frame, at);
                    rep.residuals.push((i, r));
                    rep.steps[rep.step].detail = format!("{n} 单元  ·  Newton {i}");
                    self.log(format!("    Newton  {i:02}     残差 {r:.4e} A"));
                }
                Update::Done(outcome) => self.finish_solve(at, *outcome),
            }
        }
    }

    fn log_step(&mut self) {
        let r = &self.report;
        let step = &r.steps[r.step];
        self.log(format!(
            "  {}/{}   {}    {}    {}",
            r.step + 1,
            STEPS.len(),
            STEPS[r.step],
            ms(step.time.unwrap()),
            step.detail
        ));
    }

    fn finish_solve(&mut self, at: Duration, outcome: SolveResult) {
        self.worker = None;
        let r = &mut self.report;
        r.finished_at = Some(Instant::now());
        r.end = Some(at);
        if r.cancel.load(Ordering::Relaxed) {
            r.state = State::Cancelled;
            r.close_step(at, "已取消".into());
            r.summary = "本次未更新工程结果".into();
            self.log_step();
            self.log(format!("#{:03}  已取消    {}", self.report.id, ms(at)));
            return;
        }
        match outcome {
            Ok(evaluation) => {
                let b = &evaluation.study;
                r.recording.set_metrics(&b.fem);
                r.limit_warning = b.fem.status != "PASS";
                let status = match b.fem.status {
                    "PASS" => "峰值通过",
                    "PEAK_LIMIT" => "峰值超限",
                    _ => "目标功率未夹根",
                };
                let message = match &evaluation.core {
                    Ok(f) => {
                        r.state = State::Complete;
                        r.close_step(
                            at,
                            format!("{} 单元  ·  Newton {} 次", f.cells.len(), f.iterations),
                        );
                        format!(
                            "漏感 {:.3} µH    ·    {status}    ·    磁芯峰值 {:.2} mT",
                            b.fem.leakage_uh, f.max_core_mt
                        )
                    }
                    Err(reason) => {
                        r.state = State::Partial;
                        r.close_step(at, "磁芯场未计算".into());
                        format!("{status}    ·    {reason}")
                    }
                };
                r.summary = message;
                self.log_step();
                self.log(format!(
                    "#{:03}  {}    {}    漏感 {:.6} µH    {}    能量误差 {:.2e}",
                    self.report.id,
                    self.report.title(),
                    self.report.elapsed(),
                    b.fem.leakage_uh,
                    b.fem.status,
                    b.fem.energy_error
                ));
                if let Err(reason) = &evaluation.core {
                    self.log(format!("磁芯场未计算    {reason}"));
                }
                self.result = Some(evaluation);
            }
            Err(reason) => {
                r.state = State::Failed;
                r.close_step(at, "未完成".into());
                r.summary = reason.clone();
                self.log_step();
                self.fail(format!(
                    "#{:03}   {}失败    {}",
                    self.report.id, STEPS[self.report.step], reason
                ));
            }
        }
        if !self.report.matches(self) {
            self.log("求解期间参数已修改。请按 F5 计算当前参数。");
        }
        self.tasks.completed(&self.report);
    }
}
impl Studio {
    /// Compact persistent receipt in the menu bar, also works with the lower pane closed.
    pub fn solve_badge(&mut self, ui: &mut Ui, right: Pos2) {
        let r = &self.report;
        let width = (right.x - 626.).clamp(158., 263.);
        let rect = Rect::from_min_size(right - vec2(width, 13.), vec2(width, 26.));
        let stale = !r.matches(self);
        let running = self.worker.is_some();
        let color = if stale { WARN } else { r.color() };
        let flash = r.flash() && !stale;
        let re = ui
            .interact(rect, ui.id().with("run-history"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(crate::i18n::tr("打开求解过程，查看各阶段用时和残差"));
        let p = ui.painter_at(rect);
        let bg = if color == WARN {
            rgb(0xfff1e6)
        } else if running {
            rgb(0xe6f2fc)
        } else {
            MINT
        };
        p.rect_filled(
            rect,
            5,
            if flash || re.hovered() || running {
                r.highlight(ui.ctx(), bg)
            } else {
                BG
            },
        );
        let left = rect.left_center();
        if running {
            let spinner = Rect::from_center_size(left + vec2(14., 0.), vec2(15., 15.));
            Spinner::new().color(color).paint_at(ui, spinner);
            ui.ctx().request_repaint_after(Duration::from_millis(40));
        } else {
            self.icons.draw(
                &p,
                left + vec2(15., 0.),
                if color == WARN {
                    "circle-alert"
                } else {
                    "circle-check"
                },
                15.,
                color,
            );
        }
        if flash {
            ui.ctx().request_repaint_after(
                Duration::from_secs(3).saturating_sub(r.finished_at.unwrap().elapsed()),
            );
        }
        let title = if stale && !running {
            "参数已修改"
        } else {
            r.title()
        };
        receipt_label(
            &p,
            rect.with_min_x(left.x + 30.).with_max_x(right.x - 22.),
            r,
            title,
            13.5,
            color,
        );
        self.icons
            .draw(&p, right - vec2(12., 0.), "chevron-right", 14., color);
        if re.clicked() {
            self.show_monitor();
        }
    }
    pub fn monitor(&mut self, ui: &mut Ui, area: Rect) {
        let mut inspect = None;
        let r = &self.report;
        let current = r.matches(self);
        let mut body = ui.new_child(UiBuilder::new().max_rect(area));
        let wide = area.width() >= 620.;
        let h: f32 = 143.;
        ScrollArea::vertical()
            .id_salt("process-body")
            .show(&mut body, |ui| {
                let area = spot(ui, ui.available_width(), h.max(area.height()));
                let p = ui.painter_at(area);
                let top = Rect::from_min_size(area.min, vec2(area.width(), 35.));
                let banner = if r.state == State::Running {
                    rgb(0xeaf4fb)
                } else if r.color() == WARN {
                    rgb(0xfff3e8)
                } else {
                    rgb(0xedfaf6)
                };
                p.rect_filled(top, 0, r.highlight(ui.ctx(), banner));
                let l = top.left_center() + vec2(14., 0.);
                let color = r.color();
                self.icons.draw(
                    &p,
                    l + vec2(7., 0.),
                    if r.state == State::Running {
                        "cpu"
                    } else if color == WARN {
                        "circle-alert"
                    } else {
                        "circle-check"
                    },
                    16.,
                    color,
                );
                let title = if r.state == State::Running {
                    "正在求解"
                } else {
                    r.title()
                };
                let mut prefs = ui.new_child(
                    UiBuilder::new()
                        .max_rect(top.shrink2(vec2(12., 3.)))
                        .layout(Layout::right_to_left(Align::Center)),
                );
                let expand = prefs
                    .checkbox(
                        &mut self.auto_monitor,
                        crate::i18n::tr(if area.width() < 520. {
                            "展开"
                        } else {
                            "求解时展开"
                        }),
                    )
                    .on_hover_text(crate::i18n::tr("求解时展开"));
                if !wide {
                    let curve = self.tasks.compact_curve;
                    if prefs
                        .button(crate::i18n::tr(if curve { "阶段" } else { "收敛" }))
                        .clicked()
                    {
                        self.tasks.compact_curve = !curve;
                    }
                }
                let receipt = receipt_label(
                    &p,
                    top.with_min_x(l.x + 23.)
                        .with_max_x(prefs.min_rect().left() - 10.),
                    r,
                    title,
                    14.,
                    color,
                );
                let message = if !current {
                    "输入已修改，请按 F5 重新计算".to_string()
                } else if r.state == State::Running {
                    format!(
                        "阶段 {} / {}    ·    {}",
                        r.step + 1,
                        STEPS.len(),
                        r.title()
                    )
                } else if r.same && r.state == State::Complete {
                    format!("输入未变，已复算    ·    {}", r.summary)
                } else {
                    r.summary.clone()
                };
                let status_rect = if wide {
                    Rect::from_min_max(
                        pos2(receipt.right() + 18., top.top()),
                        pos2(expand.rect.left() - 12., top.bottom()),
                    )
                } else {
                    Rect::from_min_max(top.min, receipt.right_bottom())
                };
                if wide {
                    compact_label(
                        &p,
                        status_rect,
                        &message,
                        13.,
                        if current { INK } else { WARN },
                    );
                }
                ui.interact(status_rect, ui.id().with("run-detail"), Sense::hover())
                    .on_hover_text(format!(
                        "#{:03}   {}    {}\n{}",
                        r.id,
                        crate::i18n::tr(title),
                        r.elapsed(),
                        crate::i18n::tr(message)
                    ));
                let content = Rect::from_min_max(top.left_bottom(), area.max);
                let (timing, chart) = if wide {
                    let split =
                        content.left() + (content.width() * 0.59).min(content.width() - 274.);
                    line(
                        &p,
                        pos2(split, content.top() + 10.),
                        pos2(split, content.bottom() - 10.),
                        BORDER,
                    );
                    (
                        Rect::from_min_max(content.min, pos2(split, content.bottom())),
                        Rect::from_min_max(pos2(split, content.top()), content.max),
                    )
                } else {
                    (content, content)
                };
                if wide || !self.tasks.compact_curve {
                    r.timings(ui, &p, timing.shrink2(vec2(12., 3.)), &self.icons);
                }
                if wide || self.tasks.compact_curve {
                    inspect = r.convergence(ui, &p, chart.shrink2(vec2(14., 5.)), None);
                }
            });
        if let Some(step) = inspect {
            self.inspect_step(step);
        }
    }
}

impl Report {
    fn timings(&self, ui: &Ui, p: &Painter, rect: Rect, icons: &Icons) {
        let height = rect.height() / STEPS.len() as f32;
        // The task inspector and the workbench share this view. Size the
        // first column from the localized labels before fitting the bars.
        let names = STEPS.map(crate::i18n::tr);
        let name_width = names
            .iter()
            .map(|name| {
                p.layout_no_wrap(name.clone(), FontId::proportional(type_size(p, 13.)), INK)
                    .size()
                    .x
            })
            .fold(0., f32::max);
        let detail_left = rect.left() + 22. + name_width + 10.;
        let bar_right = rect.right() - 70.;
        let available = bar_right - detail_left;
        let show_details = available >= 130.;
        let bar_w = if show_details {
            (available - 185.).clamp(30., 182.)
        } else {
            available.max(0.)
        };
        let live = self.start.elapsed().saturating_sub(self.last);
        let span = self
            .steps
            .iter()
            .filter_map(|s| s.time)
            .max()
            .unwrap_or_default()
            .max(if self.state == State::Running {
                live
            } else {
                Duration::ZERO
            })
            .as_secs_f32()
            .max(1e-9);
        for (i, (name, s)) in names.iter().zip(&self.steps).enumerate() {
            let pt = rect.min + vec2(0., height * (i as f32 + 0.5));
            let current = i == self.step;
            let busy = current && self.state == State::Running;
            let stopped = (current
                && matches!(
                    self.state,
                    State::Partial | State::Failed | State::Cancelled
                ))
                || (i == 3 && self.limit_warning);
            let color = if busy {
                BLUE
            } else if stopped {
                WARN
            } else if s.time.is_some() {
                TEAL
            } else {
                MUTED
            };
            let dot = pt + vec2(8., 0.);
            if s.time.is_some() {
                icons.draw(
                    p,
                    dot,
                    if stopped {
                        "circle-alert"
                    } else {
                        "circle-check"
                    },
                    15.,
                    color,
                );
            } else {
                p.circle_stroke(dot, 5., (1.2, if busy { BLUE } else { BORDER }));
                if busy {
                    p.circle_filled(dot, 2.8, BLUE);
                }
            }
            label(
                p,
                pt + vec2(22., 0.),
                Align2::LEFT_CENTER,
                name,
                13.,
                if i > self.step { MUTED } else { INK },
            );
            let time = s.time.or(busy.then_some(live));
            let right = pos2(rect.right(), pt.y);
            let bar = Rect::from_center_size(pos2(bar_right - bar_w * 0.5, pt.y), vec2(bar_w, 5.));
            if bar_w > 20. {
                p.rect_filled(bar, 2, BAR);
                if let Some(dur) = time {
                    let length = (dur.as_secs_f32() / span * bar_w).max(1.);
                    p.rect_filled(Rect::from_min_size(bar.min, vec2(length, 5.)), 2, color);
                }
            }
            if !s.detail.is_empty() {
                let row =
                    Rect::from_min_size(pt - vec2(0., height / 2.), vec2(rect.width(), height));
                if show_details {
                    let detail = row.with_min_x(detail_left).with_max_x(bar.left() - 7.);
                    compact_label(p, detail, &s.detail, 12.5, MUTED);
                }
                ui.interact(row, ui.id().with(("stage", i)), Sense::hover())
                    .on_hover_text(crate::i18n::tr(&s.detail));
            }
            label(
                p,
                right,
                Align2::RIGHT_CENTER,
                time.map(ms).unwrap_or_else(|| "—".into()),
                12.8,
                color,
            );
        }
    }
    fn convergence(
        &self,
        ui: &mut Ui,
        p: &Painter,
        rect: Rect,
        selected: Option<usize>,
    ) -> Option<usize> {
        let origin = rect.left_top() + vec2(0., 10.);
        let Some(&(last, residual)) = self.residuals.last() else {
            label(p, origin, Align2::LEFT_CENTER, "Newton 收敛", 13.5, INK);
            let message = if self.state == State::Running {
                "等待磁芯场求解"
            } else {
                "本次没有磁芯迭代数据"
            };
            label(p, rect.center(), Align2::CENTER_CENTER, message, 13., MUTED);
            return None;
        };
        let readout = selected.and_then(|i| self.residuals.get(i)).map_or_else(
            || format!("{last} 次   ·   {residual:.2e} A"),
            |(i, r)| format!("第 {i} 步   ·   {r:.2e} A"),
        );
        let value = p.text(
            rect.right_top() + vec2(0., 10.),
            Align2::RIGHT_CENTER,
            crate::i18n::tr(readout),
            FontId::proportional(type_size(p, 12.5)),
            TEAL,
        );
        let title = p.layout_no_wrap(
            crate::i18n::tr("Newton 收敛"),
            FontId::proportional(type_size(p, 13.5)),
            INK,
        );
        if origin.x + title.size().x + 8. <= value.left() {
            p.galley(origin - vec2(0., title.size().y / 2.), title, INK);
        } else {
            label(p, origin, Align2::LEFT_CENTER, "Newton", 13.5, INK);
        }
        let plot = Rect::from_min_max(rect.min + vec2(48., 32.), rect.max - vec2(13., 24.));
        let log = |value: f64| value.max(1e-30).log10();
        let high = self
            .residuals
            .iter()
            .map(|&(_, v)| log(v))
            .fold(-30., f64::max)
            .ceil();
        let low = self
            .residuals
            .iter()
            .map(|&(_, v)| log(v))
            .fold(high - 2., f64::min)
            .floor();
        let low = self
            .recording
            .tolerance()
            .map_or(low, |t| low.min(log(t).floor()));
        let high = self
            .recording
            .tolerance()
            .map_or(high, |t| high.max(log(t).ceil()));
        let low = high - 2. * ((high - low) * 0.5).ceil();
        for i in 0..=2 {
            let t = i as f32 * 0.5;
            let at = plot.lerp_inside(vec2(0., t));
            line(p, at, pos2(plot.right(), at.y), BORDER);
            let exp = high - (high - low) * t as f64;
            label(
                p,
                at - vec2(7., 0.),
                Align2::RIGHT_CENTER,
                format!("1e{exp:.0}"),
                11.5,
                MUTED,
            );
        }
        if let Some(tol) = self.recording.tolerance() {
            let y = plot
                .lerp_inside(vec2(0., ((high - log(tol)) / (high - low)) as f32))
                .y;
            p.extend(Shape::dashed_line(
                &[pos2(plot.left(), y), pos2(plot.right(), y)],
                Stroke::new(1., COPPER),
                5.,
                4.,
            ));
            ui.interact(
                Rect::from_min_max(pos2(plot.left(), y - 4.), pos2(plot.right(), y + 4.)),
                ui.id().with("threshold"),
                Sense::hover(),
            )
            .on_hover_text(crate::i18n::tr(format!("残差阈值  {tol:.3e} A")));
        }
        let mut clicked = None;
        let mut prev = None;
        for &(i, value) in &self.residuals {
            let point = plot.lerp_inside(vec2(
                i as f32 / last.max(1) as f32,
                ((high - log(value)) / (high - low)) as f32,
            ));
            if let Some(before) = prev {
                p.line_segment([before, point], (2., TEAL));
            }
            prev = Some(point);
            if selected == Some(i) {
                p.line_segment([point, pos2(point.x, plot.bottom())], (1., TEAL));
                p.circle_stroke(point, 6., (1.5, TEAL));
            }
            p.circle_filled(point, 3.5, TEAL);
            p.circle_filled(point, 1.5, WHITE);
            if i % ((last / 7) + 1) == 0 || i == last {
                label(
                    p,
                    pos2(point.x, plot.bottom() + 12.),
                    Align2::CENTER_CENTER,
                    i,
                    11.5,
                    MUTED,
                );
            }
            let step_width = (plot.width() / last.max(1) as f32).clamp(4., 20.);
            if ui
                .interact(
                    Rect::from_center_size(point, vec2(step_width, 20.)),
                    ui.id().with(("newton-step", i)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(crate::i18n::tr(format!(
                    "第 {i} 步   {value:.4e} A    ·    点击查看磁场"
                )))
                .clicked()
            {
                clicked = Some(i);
            }
        }
        clicked
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::Grade;

    fn wait_for_worker(app: &mut Studio) {
        let timeout = Instant::now() + Duration::from_secs(30);
        while app.worker.is_some() {
            assert!(Instant::now() < timeout);
            app.poll();
            std::thread::yield_now();
        }
    }

    #[test]
    fn localized_solve_stages_clear_values_and_duration_bars() {
        use crate::i18n::{self, Language};
        let ctx = Context::default();
        let mut app = Studio::new(&ctx, None, None);
        app.perform(crate::files::Action::Magnetics, &ctx);
        wait_for_worker(&mut app);
        app.report.limit_warning = true;
        typography(&ctx, 14);
        for lang in [Language::English, Language::Chinese] {
            i18n::set(lang);
            // The narrowest task panel, then compact and wide workbenches.
            for width in [257., 405., 550., 620., 668., 900.] {
                let rect = Rect::from_min_size(Pos2::ZERO, vec2(width, 190.));
                let out = ctx.run(
                    RawInput {
                        screen_rect: Some(rect),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                            if width < 300. {
                                app.report.timings(ui, ui.painter(), rect, &app.icons);
                            } else {
                                app.monitor(ui, rect);
                            }
                        });
                    },
                );
                let mut labels = vec![];
                let mut bars = vec![];
                for item in out.shapes {
                    match item.shape {
                        Shape::Text(t) => {
                            let name = t.galley.text().to_owned();
                            if lang == Language::English {
                                assert!(
                                    !name.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)),
                                    "untranslated {name}"
                                );
                            }
                            let r = t.visual_bounding_rect();
                            assert!(
                                item.clip_rect.expand(2.).contains_rect(r),
                                "clipped {name} at {width}"
                            );
                            for (other, bounds) in &labels {
                                assert!(
                                    !r.intersects(*bounds),
                                    "{name} overlaps {other} at {width}"
                                );
                            }
                            labels.push((name, r));
                        }
                        Shape::Rect(r) if r.fill == BAR && (r.rect.height() - 5.).abs() < 0.01 => {
                            bars.push(r.rect)
                        }
                        _ => {}
                    }
                }
                assert_eq!(bars.len(), STEPS.len(), "{lang:?} at {width}");
                for name in STEPS.map(i18n::tr) {
                    assert!(
                        labels.iter().any(|(text, _)| text == &name),
                        "missing {name}"
                    );
                }
                for (name, r) in labels {
                    assert!(
                        bars.iter().all(|bar| !r.intersects(*bar)),
                        "{name} overlaps a bar at {width}"
                    );
                }
            }
        }
    }
    #[test]
    fn repeat_timing_errors_and_stale_results() {
        let ctx = Context::default();
        let mut app = Studio::new(&ctx, None, None);
        app.perform(crate::files::Action::Magnetics, &ctx);
        wait_for_worker(&mut app);
        assert_eq!(app.console, 0);
        assert_eq!(app.report.id, 1);
        assert!(app.report.state == State::Complete);
        app.bottom = false;
        app.solve(&ctx);
        assert!(app.bottom && app.console == MONITOR);
        assert_eq!(app.report.id, 2);
        assert!(app.report.same);
        app.solve(&ctx);
        assert_eq!(app.report.id, 2);
        wait_for_worker(&mut app);
        let r = &app.report;
        assert!(r.state == State::Complete && r.flash());
        assert_eq!(
            r.steps.iter().map(|s| s.time.unwrap()).sum::<Duration>(),
            r.end.unwrap()
        );
        let f = app.magnetic_field().unwrap().as_ref().unwrap();
        assert_eq!(r.residuals.len(), f.iterations + 1);
        assert_eq!(r.residuals.last(), Some(&(f.iterations, f.residual_a)));
        assert!(r.steps[1].detail.contains("4600") && r.steps[2].detail.contains("17600"));
        println!(
            "manual repeat total {}: {:?}",
            r.elapsed(),
            r.steps.each_ref().map(|s| ms(s.time.unwrap()))
        );
        app.doc.design.grade = Grade::N97;
        app.auto_monitor = false;
        app.console = 0;
        app.solve(&ctx);
        wait_for_worker(&mut app);
        assert!(app.report.state == State::Partial && app.current().is_some());
        assert!(app.report.residuals.is_empty() && app.console == 0);
        app.doc.design.gap = 99.;
        app.solve(&ctx);
        assert!(app.report.state == State::Failed && app.worker.is_none());
        assert!(app.current().is_none());
        assert!(app.report.steps.iter().skip(1).all(|s| s.time.is_none()));
        app.doc.design = Design::default();
        app.solve(&ctx);
        app.doc.design.gap = 3.;
        wait_for_worker(&mut app);
        assert!(!app.report.matches(&app));
        assert!(app.current().is_none() && app.magnetic_field().is_none());
        assert!(app.logs.last().unwrap().contains("求解期间参数已修改"));
    }
}
