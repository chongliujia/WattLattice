//! High-frequency study. A new request always snapshots geometry
//! and excitation together. Calculations run off the UI thread.
use crate::{
    ac_plot::{self, Mode},
    design::{Design, Project},
    files::Action::{self, *},
    theme::*,
    workbench::{band, input, row},
    Studio,
};
use eframe::egui::*;
use std::{
    fmt::Write,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
use wl_studio::{
    ac::{Input, Output, Settings},
    winding::Conductor,
};

enum Update {
    Stage(Stage),
    Done(Result<Box<Output>, String>, Duration),
}
struct Stage {
    order: u32,
    resolution: usize,
    started: Duration,
}
struct Worker {
    receive: mpsc::Receiver<Update>,
    cancel: Arc<AtomicBool>,
    start: Instant,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Excitation {
    Sine,
    Reference,
    Circuit {
        external_uh: f64,
        resistance_mohm: f64,
    },
    Invalid,
}

fn excitation(doc: &Project) -> Excitation {
    if !doc.ac.dab {
        return Excitation::Sine;
    }
    if !doc.circuit.is_dab() || doc.circuit.manual_phase {
        return Excitation::Reference;
    }
    let ratio = doc.design.np as f64 / doc.design.ns as f64;
    match doc.circuit.dab_series(ratio) {
        Ok((external_uh, resistance_mohm)) => Excitation::Circuit {
            external_uh,
            resistance_mohm,
        },
        Err(_) => Excitation::Invalid,
    }
}

#[derive(Default)]
pub struct Panel {
    submitted: Option<(Design, Settings, Excitation)>,
    worker: Option<Worker>,
    result: Option<Box<Output>>,
    status: String,
    time: Duration,
    stages: Vec<Stage>,
    pub history: bool,
    pub export_note: Option<(String, Instant)>,
    pub selected: usize,
    pub mode: Mode,
    mesh: bool,
    controls: bool,
}
impl Panel {
    pub fn running(&self) -> bool {
        self.worker.is_some()
    }
    pub fn matches(&self, d: &Project) -> bool {
        self.submitted == Some((d.design, d.ac, excitation(d)))
    }
    fn current(&self, d: &Project) -> Option<&Output> {
        self.result.as_deref().filter(|_| self.matches(d))
    }
    pub fn cancel(&self) {
        if let Some(w) = &self.worker {
            w.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn timeline(&self, ui: &mut Ui) {
        let running = self.running();
        let elapsed = self
            .worker
            .as_ref()
            .map_or(self.time, |w| w.start.elapsed());
        let fine = self.submitted.unwrap().1.resolution;
        band(ui, "本次求解用时");
        let mut steps = vec![("准备激励".to_owned(), Duration::ZERO)];
        for stage in &self.stages {
            let mesh = if stage.resolution == fine {
                "细"
            } else {
                "粗"
            };
            steps.push((format!("{} 次    {mesh}网格", stage.order), stage.started));
        }
        for (i, (title, start)) in steps.iter().enumerate() {
            let end = steps.get(i + 1).map_or(elapsed, |(_, d)| *d);
            let millis = (end - *start).as_secs_f64() * 1000.;
            let active = running && i + 1 == steps.len();
            row(ui, title, &format!("{millis:.1} ms"));
            let track = spot(ui, ui.available_width(), 10.).shrink2(vec2(14., 3.));
            let mut bar = track;
            let fraction = millis / (elapsed.as_secs_f64() * 1000.).max(0.001);
            bar.set_width((track.width() * fraction as f32).max(1.));
            ui.painter().rect_filled(track, 1, BAR);
            ui.painter()
                .rect_filled(bar, 1, if active { BLUE } else { TEAL });
        }
        row(
            ui,
            "合计",
            &format!("{:.1} ms", elapsed.as_secs_f64() * 1000.),
        );
        note(
            ui,
            "条长表示该阶段占本次用时的比例。粗网格和细网格各计算一次，用于核对铜损变化。",
            MUTED,
        );
    }
}
fn case(d: &Project) -> Result<Input, String> {
    d.design.check()?;
    d.ac.check()?;
    let w = d.design.winding;
    if w.primary != Conductor::Foil || w.secondary != Conductor::Foil {
        return Err(
            "逐匝模型仅支持铜箔，请在绕组设计器中检查两侧导体。利兹线需要独立的股线模型。".into(),
        );
    }
    let mut window = d.design.window();
    match excitation(d) {
        Excitation::Circuit {
            external_uh,
            resistance_mohm,
        } => {
            if external_uh != 0. {
                window["dab"]["external_uh"] = external_uh.into();
            }
            if resistance_mohm != 0. {
                window["dab"]["resistance_mohm"] = resistance_mohm.into();
            }
        }
        Excitation::Invalid => return Err("请先检查 DAB 电路连线，或切换到正弦电流".into()),
        Excitation::Reference | Excitation::Sine => {}
    }
    Ok(Input {
        schema: "wl.ac-foil.v1".to_string(),
        window,
        settings: d.ac,
    })
}
fn csv(o: &Output) -> String {
    let mut out=String::from("schema,source,order,frequency_hz,primary_rms_a,skin_mm,rac_mohm,rdc_mohm,leakage_uh,loss_w,dc_w,coarse_w,balance_error,current_error\n");
    for h in &o.harmonics {
        writeln!(
            out,
            "wl.ac-loss.v1,simulation,{},{},{},{},{},{},{},{},{},{},{},{}",
            h.order,
            h.frequency_hz,
            h.rms_a,
            h.skin_mm,
            h.rac_mohm,
            h.rdc_mohm,
            h.leakage_uh,
            h.loss_w,
            h.dc_w,
            h.coarse_w,
            h.balance_error,
            h.current_error
        )
        .unwrap();
    }
    out
}

impl Studio {
    pub fn ac_export(&self, kind: Action) -> Result<Vec<u8>, String> {
        if kind == AcInput {
            return serde_json::to_vec_pretty(&case(&self.doc)?).map_err(|e| e.to_string());
        }
        let r = self
            .ac
            .current(&self.doc)
            .ok_or("请先计算当前参数的交流铜损")?;
        match kind {
            AcResults => serde_json::to_vec(r).map_err(|e| e.to_string()),
            AcCsv => Ok(csv(r).into_bytes()),
            _ => Err("未知的交流数据类型".into()),
        }
    }

    pub fn start_ac(&mut self, ctx: &Context) {
        if self.ac.running() {
            return;
        }
        self.ac.result = None;
        self.ac.stages.clear();
        self.ac.history = false;
        self.ac.controls = false;
        self.ac.export_note = None;
        self.ac.submitted = Some((self.doc.design, self.doc.ac, excitation(&self.doc)));
        self.ac.selected = 0;
        self.ac.status = "准备逐匝网格".into();
        self.error.clear();
        let data = match case(&self.doc) {
            Ok(input) => input,
            Err(e) => {
                self.ac.status = e.clone();
                self.log(e);
                return;
            }
        };
        let (tx, receive) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let start = Instant::now();
        self.ac.worker = Some(Worker {
            receive,
            cancel: cancel.clone(),
            start,
        });
        self.log(format!(
            "交流铜损    {}    {} kHz    {} °C",
            self.doc.design.winding.sequence(),
            self.doc.design.khz,
            self.doc.ac.temperature_c
        ));
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let outcome = data.solve(|order, res| {
                if order != 0 {
                    let stage = Stage {
                        order,
                        resolution: res,
                        started: start.elapsed(),
                    };
                    if tx.send(Update::Stage(stage)).is_err() {
                        return false;
                    }
                    ctx.request_repaint();
                }
                !cancel.load(Ordering::Relaxed)
            });
            let _ = tx.send(Update::Done(outcome.map(Box::new), start.elapsed()));
            ctx.request_repaint();
        });
    }
    pub fn poll_ac(&mut self) {
        while let Some(worker) = &self.ac.worker {
            let update = match worker.receive.try_recv() {
                Ok(msg) => msg,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Update::Done(Err("交流求解线程已中断".into()), worker.start.elapsed())
                }
            };
            match update {
                Update::Stage(stage) => {
                    let (order, res) = (stage.order, stage.resolution);
                    self.ac.stages.push(stage);
                    let text = format!(
                        "第 {order} 次    ·    {}网格    ·    每个趋肤深度 {res} 个单元",
                        if self
                            .ac
                            .submitted
                            .is_some_and(|(_, s, _)| s.resolution == res)
                        {
                            "细"
                        } else {
                            "粗"
                        }
                    );
                    self.ac.status = text.clone();
                    self.log(text);
                }
                Update::Done(result, time) => {
                    let cancelled = worker.cancel.load(Ordering::Relaxed);
                    self.ac.worker = None;
                    self.ac.time = time;
                    self.ac.status = if cancelled {
                        "本次交流求解已取消".into()
                    } else {
                        match result {
                            Ok(output) => {
                                let text = format!(
                                    "交流求解完成    {:.1} ms    ·    已计谐波铜损 {:.3} W",
                                    time.as_secs_f64() * 1000.,
                                    output.loss_w
                                );
                                self.ac.result = Some(output);
                                text
                            }
                            Err(reason) => reason,
                        }
                    };
                    self.log(self.ac.status.clone());
                }
            }
        }
    }

    pub fn show_ac(&mut self, ui: &mut Ui) {
        let area = ui.available_rect_before_wrap();
        let keyboard =
            self.browser.is_none() && self.search.is_none() && self.pending.is_none() && !self.help;
        let compact = area.width() < 1060.;
        let p = ui.painter_at(area);
        p.rect_filled(area, 0, WHITE);
        let top = Rect::from_min_size(area.min, vec2(area.width(), 50.));
        line(&p, top.left_bottom(), top.right_bottom(), BORDER);
        let mut left = ui.new_child(
            UiBuilder::new()
                .max_rect(top.shrink2(vec2(13., 4.)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        left.spacing_mut().item_spacing.x = 9.;
        let mut action = None;
        if left.button(crate::i18n::tr("‹   工程总览")).clicked()
            || (keyboard
                && !ui.ctx().wants_keyboard_input()
                && !Popup::is_any_open(ui.ctx())
                && ui.input(|i| i.key_pressed(Key::Escape)))
        {
            action = Some(Overview);
        }
        left.separator();
        left.label(
            RichText::new(crate::i18n::tr("交流铜损"))
                .size(type_size(&p, 16.))
                .color(INK),
        );
        if compact {
            if left
                .selectable_label(self.ac.controls, crate::i18n::tr("参数"))
                .clicked()
            {
                self.ac.controls = !self.ac.controls;
            }
        } else {
            left.label(RichText::new(crate::i18n::tr("二维频域 FEM")).color(MUTED));
        }
        if left.button(crate::i18n::tr("绕组设计器")).clicked() {
            action = Some(Winding);
        }
        let source = excitation(&self.doc);
        if source == Excitation::Reference {
            let msg = if compact {
                "DAB 参考工况"
            } else {
                "独立 DAB 参考工况    ·    未使用电路波形"
            };
            left.colored_label(BLUE, crate::i18n::tr(msg))
                .on_hover_text(crate::i18n::tr(
                    "按磁件页目标功率计算谐波，不包含手动移相和外接阻抗。",
                ));
        } else if let Excitation::Circuit {
            external_uh,
            resistance_mohm,
        } = source
        {
            let text = if !compact && (external_uh != 0. || resistance_mohm != 0.) {
                format!("DAB 电路工况   ·   外接 {external_uh:.3} µH / {resistance_mohm:.3} mΩ")
            } else {
                "DAB 电路工况".to_string()
            };
            left.colored_label(TEAL, crate::i18n::tr(text))
                .on_hover_text(crate::i18n::tr(
                    "按电路的目标功率与折算至原边的外接阻抗计算。仅统计变压器直段铜损。",
                ));
        } else if source == Excitation::Invalid {
            left.colored_label(WARN, crate::i18n::tr("请检查 DAB 连线"));
        }
        let mut actions = ui.new_child(
            UiBuilder::new()
                .max_rect(top.shrink2(vec2(14., 5.)))
                .layout(Layout::right_to_left(Align::Center)),
        );
        actions.spacing_mut().item_spacing.x = 8.;
        if self.ac.running() {
            ui.ctx().request_repaint_after(Duration::from_millis(35));
            if actions
                .button(RichText::new(crate::i18n::tr("取消求解")).color(WARN))
                .clicked()
            {
                self.ac.cancel();
            }
        } else if actions
            .add(
                Button::new(RichText::new(crate::i18n::tr("运行求解    F5")).color(WHITE))
                    .fill(TEAL),
            )
            .clicked()
        {
            action = Some(Run);
        }
        let ready = self.ac.current(&self.doc).is_some();
        for (kind, label) in [
            (AcCsv, "损耗 CSV"),
            (AcResults, "场数据"),
            (AcInput, "导出算例"),
        ] {
            if actions
                .add_enabled(
                    kind == AcInput || ready,
                    Button::new(crate::i18n::tr(label)),
                )
                .on_hover_text(crate::i18n::tr(kind.info().1))
                .clicked()
            {
                action = Some(kind);
            }
        }
        let body = Rect::from_min_max(top.left_bottom(), area.max - vec2(0., 32.));
        let show_settings = !compact || self.ac.controls;
        let show_summary = !compact || !self.ac.controls;
        let margin = if show_settings {
            (area.width() * 0.182).clamp(238., 293.)
        } else {
            0.
        };
        let sidebar = if show_summary {
            (area.width() * 0.215).clamp(270., 345.)
        } else {
            0.
        };
        let center = Rect::from_min_max(body.min + vec2(margin, 0.), body.max - vec2(sidebar, 0.));
        if show_settings {
            let r = Rect::from_min_max(body.min, center.left_bottom());
            self.ac_controls(ui, r);
            line(&p, r.right_top(), r.right_bottom(), BORDER);
        }
        let dirty = !self.ac.matches(&self.doc);
        let valid = self.ac.current(&self.doc);
        if show_summary {
            let r = Rect::from_min_max(center.right_top(), body.max);
            let mut rail = ui.new_child(UiBuilder::new().max_rect(r));
            rail.spacing_mut().item_spacing = Vec2::ZERO;
            if let Some(output) = valid {
                let mut selected = self.ac.selected;
                let mut history = self.ac.history;
                let mut tabs = line_controls(&mut rail);
                tabs.selectable_value(&mut history, false, crate::i18n::tr("计算结果"));
                tabs.selectable_value(&mut history, true, crate::i18n::tr("求解过程"));
                ScrollArea::vertical()
                    .id_salt(("ac-results", history))
                    .show(&mut rail, |ui| {
                        if history {
                            self.ac.timeline(ui);
                            band(ui, "各阶铜损    ·    粗 / 细网格");
                            for h in &output.harmonics {
                                row(
                                    ui,
                                    &format!("{} 次", h.order),
                                    &format!("{:.2} / {:.2} W", h.coarse_w, h.loss_w),
                                );
                            }
                        } else {
                            summary(ui, output, &mut selected);
                        }
                    });
                self.ac.selected = selected;
                self.ac.history = history;
            } else {
                band(&mut rail, "求解进度");
                let msg = if dirty {
                    "参数已修改，请按 F5 复算"
                } else {
                    &self.ac.status
                };
                note(&mut rail, msg, if self.ac.running() { BLUE } else { WARN });
                if !dirty && (self.ac.running() || !self.ac.stages.is_empty()) {
                    ScrollArea::vertical()
                        .id_salt("ac-progress")
                        .show(&mut rail, |ui| self.ac.timeline(ui));
                }
            }
            line(&p, r.left_top(), r.left_bottom(), BORDER);
        }
        let status = Rect::from_min_max(body.left_bottom(), area.max);
        let color;
        let mut footer;
        if let Some(output) = self.ac.result.as_deref().filter(|_| !dirty) {
            let h = &output.harmonics[self.ac.selected];
            let controls = Rect::from_min_size(center.min, vec2(center.width(), 46.));
            let mut strip = ui.new_child(
                UiBuilder::new()
                    .max_rect(controls.shrink2(vec2(12., 4.)))
                    .layout(Layout::left_to_right(Align::Center)),
            );
            strip.spacing_mut().item_spacing.x = 5.;
            for (mode, text) in [
                (Mode::Current, "电流密度"),
                (Mode::Eddy, "涡流分量"),
                (Mode::Loss, "损耗密度"),
                (Mode::Flux, "磁通密度"),
            ] {
                strip.selectable_value(&mut self.ac.mode, mode, crate::i18n::tr(text));
            }
            strip.separator();
            strip.checkbox(&mut self.ac.mesh, crate::i18n::tr("网格"));
            if center.width() > 620. {
                let note = format!("Q1    {} 单元", h.cells.len());
                label(
                    &p,
                    controls.right_center() - vec2(15., 0.),
                    Align2::RIGHT_CENTER,
                    note,
                    13.,
                    MUTED,
                );
            }
            let surface = Rect::from_min_max(controls.left_bottom(), center.max);
            p.rect_filled(surface, 0, rgb(0xf7fafc));
            line(&p, surface.left_top(), surface.right_top(), BORDER);
            ac_plot::plot(ui, surface, h, self.ac.mode, self.ac.mesh);
            let peak = output.excitation_status == "PEAK_LIMIT";
            let high = self.doc.ac.dab && output.loss_w > self.doc.design.kw * 100.;
            color = if peak || high || output.mesh_change() > 0.03 {
                WARN
            } else {
                TEAL
            };
            footer = format!(
                "求解完成   {:.0} ms    ·    最大网格变化 {:.2}%    ·    {}{}{}",
                self.ac.time.as_secs_f64() * 1000.,
                100. * output.mesh_change(),
                if peak {
                    "DAB 峰值超限    ·    "
                } else {
                    ""
                },
                if high {
                    "铜损超过目标功率的 10%    ·    "
                } else {
                    ""
                },
                if self.doc.ac.dab {
                    "仅计所选谐波，损耗未反馈至 DAB"
                } else {
                    "正弦电流激励，仅计窗口直段"
                }
            );
        } else {
            p.rect_filled(center, 0, rgb(0xf7fafc));
            let running = self.ac.running();
            color = if running { BLUE } else { WARN };
            let middle = center.center();
            self.icons.draw(
                &p,
                middle - vec2(0., 46.),
                if running { "cpu" } else { "circle-alert" },
                26.,
                color,
            );
            let msg = if dirty {
                "参数已修改，请按 F5 复算"
            } else {
                self.ac.status.as_str()
            };
            let mut hint = ui.new_child(
                UiBuilder::new()
                    .max_rect(Rect::from_center_size(
                        middle + vec2(0., 12.),
                        vec2(center.width().min(485.) - 24., 50.),
                    ))
                    .layout(Layout::top_down(Align::Center)),
            );
            hint.colored_label(color, crate::i18n::tr(msg));
            if let Some(w) = &self.ac.worker {
                ui.ctx().request_repaint_after(Duration::from_millis(35));
                footer = format!(
                    "正在求解    {:.0} ms    ·    {}",
                    w.start.elapsed().as_secs_f64() * 1000.,
                    msg
                );
                Spinner::new().color(TEAL).paint_at(
                    ui,
                    Rect::from_center_size(middle + vec2(0., 67.), vec2(20., 20.)),
                );
            } else {
                footer = msg.into();
            }
        }
        if let Some((msg, at)) = &self.ac.export_note {
            if let Some(remaining) = Duration::from_secs(3).checked_sub(at.elapsed()) {
                footer = format!("{msg}    ·    {footer}");
                ui.ctx().request_repaint_after(remaining);
            }
        }
        if !self.error.is_empty() {
            footer = self.error.clone();
        }
        let color = if self.error.is_empty() { color } else { WARN };
        p.rect_filled(status, 0, if color == WARN { rgb(0xfff2e7) } else { BAR });
        self.icons.draw(
            &p,
            status.left_center() + vec2(16., 0.),
            if color == WARN { "circle-alert" } else { "cpu" },
            16.,
            color,
        );
        label(
            &p.with_clip_rect(status),
            status.left_center() + vec2(33., 0.),
            Align2::LEFT_CENTER,
            footer,
            13.,
            color,
        );
        if let Some(a) = action {
            self.dispatch(a, ui.ctx());
        }
    }
}

fn line_controls(ui: &mut Ui) -> Ui {
    let area = spot(ui, ui.available_width(), 40.);
    let mut u = ui.new_child(
        UiBuilder::new()
            .max_rect(area.shrink2(vec2(10., 4.)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    u.spacing_mut().item_spacing.x = 5.;
    u
}
fn note(ui: &mut Ui, text: &str, color: Color32) {
    Frame::NONE
        .inner_margin(Margin::symmetric(13, 9))
        .show(ui, |ui| {
            ui.add(
                Label::new(
                    RichText::new(crate::i18n::tr(text))
                        .color(color)
                        .size(type_size(ui.painter(), 13.)),
                )
                .wrap(),
            );
        });
}
impl Studio {
    fn ac_controls(&mut self, ui: &mut Ui, area: Rect) {
        let mut child = ui.new_child(UiBuilder::new().max_rect(area));
        child.spacing_mut().item_spacing = Vec2::ZERO;
        let prev = self.edit();
        let circuit_dab = self.doc.circuit.is_dab() && !self.doc.circuit.manual_phase;
        ScrollArea::vertical().id_salt("ac-controls").show(&mut child,|ui|{
            let d=&mut self.doc.design;
            let s=&mut self.doc.ac;
            band(ui,"电流激励");
            {
                let mut modes=line_controls(ui);
                modes.selectable_value(&mut s.dab,true,crate::i18n::tr(if circuit_dab {"DAB 电路谐波"} else {"DAB 参考谐波"}));
                modes.selectable_value(&mut s.dab,false,crate::i18n::tr("正弦电流"));
            }
            input(ui,"基波频率",&mut d.khz,"kHz",0.001..=10000.,1.);
            if s.dab {
                row(ui,"目标功率",&format!("{} kW",d.kw));
                row(ui,"两侧电压",&format!("{} / {} V",d.vin,d.vout));
                let mut modes=line_controls(ui);
                modes.colored_label(MUTED,crate::i18n::tr("最高阶"));
                for n in [1,3,5,7] {
                    modes.selectable_value(&mut s.max_order,n,crate::i18n::tr(n.to_string()));
                }
            } else {
                input(ui,"原边有效值",&mut s.sine_rms_a,"A",0.001..=1e6,1.);
            }
            band(ui,"铜箔参数");
            input(ui,"铜温",&mut s.temperature_c,"°C",0.0..=180.,1.);
            let mut pct=s.fill*100.;
            input(ui,"铜厚占比",&mut pct,"%",10.0..=100.,1.);
            if pct!=s.fill*100. {s.fill=pct*0.01;}
            row(ui,"电导率",&format!("{:.2} MS/m",s.conductivity()*1e-6));
            row(ui,"排列",&d.winding.sequence());
            winding_row(ui, &format!("{} / {} 匝", d.np, d.ns), |ui| {
                row(ui, "原边匝数", &d.np.to_string());
                row(ui, "副边匝数", &d.ns.to_string());
            });
            row(ui,"原边单匝铜厚",&format!("{:.3} mm",s.fill*d.tp/d.np as f64));
            row(ui,"副边单匝铜厚",&format!("{:.3} mm",s.fill*d.ts/d.ns as f64));
            row(ui,"等效直段",&format!("{} mm",d.length));
            band(ui,"网格与模型");
            {
                let mut modes=line_controls(ui);
                for (res,name) in [(2,"标准    2 / δ"),(4,"精细    4 / δ")] {
                    modes.selectable_value(&mut s.resolution,res,crate::i18n::tr(name)).on_hover_text(crate::i18n::tr("每个趋肤深度的厚度方向单元数，另用半数划分复算"));
                }
            }
            note(ui,"每匝铜箔在厚度方向占一个匝距，余量分到两面作为绝缘。各匝电流独立约束。",MUTED);
            note(ui,"窗口壁按理想高磁导边界处理。忽略端部、磁芯损耗及温升。涡流分量为扣除每匝均匀电流后的部分。",MUTED);
        });
        self.record_edit(prev, ui.input(|i| i.pointer.primary_down()));
    }
}

// Keep both quantities and their precision visible when a translated label
// and the two monospace values no longer fit side by side.
fn winding_row(ui: &mut Ui, pair: &str, separate: impl FnOnce(&mut Ui)) {
    let key = "原边 / 副边";
    let caption = crate::plots::caption_width(ui.painter(), key, 13.5);
    let values = ui.painter().layout_no_wrap(
        crate::i18n::tr(pair),
        TextStyle::Monospace.resolve(ui.style()),
        INK,
    );
    // workbench::row uses 13 and 15 points of left and right padding.
    if 13. + caption + 10. + values.size().x + 15. <= ui.available_width() {
        row(ui, key, pair);
    } else {
        separate(ui);
    }
}

fn winding_losses(ui: &mut Ui, primary: f64, secondary: f64) {
    winding_row(ui, &format!("{primary:.1} / {secondary:.1} W"), |ui| {
        row(ui, "原边", &format!("{primary:.1} W"));
        row(ui, "副边", &format!("{secondary:.1} W"));
    });
}

fn summary(ui: &mut Ui, o: &Output, selected: &mut usize) {
    let dab = o.excitation_status != "SINE";
    band(
        ui,
        if dab {
            "已计谐波合计"
        } else {
            "正弦稳态结果"
        },
    );
    let bar = spot(ui, ui.available_width(), 51.);
    label(
        ui.painter(),
        bar.left_center() + vec2(13., 0.),
        Align2::LEFT_CENTER,
        "铜损",
        14.,
        INK,
    );
    label(
        ui.painter(),
        bar.right_center() - vec2(14., 0.),
        Align2::RIGHT_CENTER,
        format!("{:.2} W", o.loss_w),
        21.,
        COPPER,
    );
    row(ui, "均匀电流损耗", &format!("{:.2} W", o.dc_w));
    row(ui, "附加铜损", &format!("{:.2} W", o.loss_w - o.dc_w));
    winding_losses(ui, o.primary_w, o.secondary_w);
    if dab {
        row(
            ui,
            "电流均方覆盖",
            &format!("{:.3} %", 100. * o.included_i2_fraction),
        );
    }
    band(ui, "分次结果");
    let head = spot(ui, ui.available_width(), 30.);
    let cols = |ui: &Ui, r: Rect, a: String, b: String, c: String, color: Color32| {
        label(
            ui.painter(),
            r.left_center() + vec2(14., 0.),
            Align2::LEFT_CENTER,
            a,
            13.,
            color,
        );
        label(
            ui.painter(),
            pos2(r.left() + r.width() * 0.54, r.center().y),
            Align2::RIGHT_CENTER,
            b,
            13.,
            color,
        );
        label(
            ui.painter(),
            r.right_center() - vec2(14., 0.),
            Align2::RIGHT_CENTER,
            c,
            13.,
            color,
        );
    };
    cols(
        ui,
        head,
        "阶次".into(),
        "电流 A".into(),
        "铜损 W".into(),
        MUTED,
    );
    for (i, h) in o.harmonics.iter().enumerate() {
        let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
        if hit.hovered() || *selected == i {
            ui.painter()
                .rect_filled(r, 0, if *selected == i { MINT } else { BG });
        }
        if hit
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(crate::i18n::tr("点击查看本阶磁场与损耗"))
            .clicked()
        {
            *selected = i;
        }
        cols(
            ui,
            r,
            format!("{} 次", h.order),
            format!("{:.3}", h.rms_a),
            format!("{:.2}", h.loss_w),
            if *selected == i { TEAL } else { INK },
        );
    }
    let h = &o.harmonics[*selected];
    band(
        ui,
        &format!(
            "第 {} 次    ·    {:.2} kHz",
            h.order,
            h.frequency_hz * 0.001
        ),
    );
    row(ui, "趋肤深度 δ", &format!("{:.4} mm", h.skin_mm));
    row(ui, "交流电阻", &format!("{:.3} mΩ", h.rac_mohm));
    row(ui, "直流电阻", &format!("{:.3} mΩ", h.rdc_mohm));
    row(
        ui,
        "交流 / 直流",
        &format!("{:.3}", h.rac_mohm / h.rdc_mohm),
    );
    row(ui, "等效漏感", &format!("{:.4} µH", h.leakage_uh));
    band(ui, "数值检查");
    row(
        ui,
        "粗细网格损耗差",
        &format!("{:.2} %", 100. * h.mesh_change()),
    );
    row(ui, "逐匝电流误差", &format!("{:.2e}", h.current_error));
    row(ui, "功率平衡误差", &format!("{:.2e}", h.balance_error));
    note(
        ui,
        "电阻、漏感折算到原边。均方覆盖率只衡量电流，未计谐波仍可能贡献铜损。",
        MUTED,
    );
}

#[test]
fn winding_losses_fit_the_results_rail_in_both_languages() {
    use crate::i18n::{self, Language};
    let ctx = Context::default();
    setup(&ctx);
    let original = i18n::current();
    for lang in [Language::English, Language::Chinese] {
        i18n::set(lang);
        for width in [270., 345.] {
            let area = Rect::from_min_size(Pos2::ZERO, vec2(width, 80.));
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(area),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        winding_losses(ui, 5539.5, 11118.2);
                    });
                },
            );
            let mut labels = vec![];
            let mut rects = vec![];
            for item in output.shapes {
                let Shape::Text(t) = item.shape else { continue };
                let r = t.visual_bounding_rect();
                assert!(area.contains_rect(r));
                assert!(rects.iter().all(|prev| !r.expand(3.).intersects(*prev)));
                labels.push(t.galley.text().to_owned());
                rects.push(r);
            }
            if lang == Language::English && width == 270. {
                assert_eq!(labels, ["Primary", "5539.5 W", "Secondary", "11118.2 W"]);
            } else {
                assert_eq!(
                    labels,
                    [i18n::tr("原边 / 副边"), "5539.5 / 11118.2 W".into()]
                );
            }
        }
    }
    i18n::set(original);
}
