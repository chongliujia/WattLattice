//! High-frequency study. A new request always snapshots geometry
//! and excitation together. Calculations run off the UI thread.
mod assembly;
mod core_loss_plot;
mod coupled_plot;
mod feedback;
mod feedback_plot;
mod fringing;
mod fringing_plot;
pub(crate) use fringing::GapSettings;
mod heat;
mod heat_plot;
mod loaded;
mod material_plot;
mod pending;
mod temperature;
mod thermal_plot;
mod time_plot;
mod transient;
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
    ac::{
        Feedback, FeedbackStep, HeatRequest, Input, Output, Settings, TimeStep, TransientSettings,
    },
    thermal,
    winding::Conductor,
};

#[derive(serde::Serialize)]
#[serde(untagged)]
enum Request {
    Fixed(Input),
    Thermal(thermal::Input),
}

struct Solution {
    ac: Output,
    thermal: Option<thermal::Output>,
}

impl Request {
    fn solve(
        &self,
        progress: impl FnMut(usize, f64, u32, usize) -> bool,
        observe: impl FnMut(&FeedbackStep, &[bool]),
        frame: impl FnMut(&TimeStep),
    ) -> Result<Solution, String> {
        match self {
            Self::Fixed(input) => {
                let ac = input.solve_streamed(progress, observe, frame)?;
                Ok(Solution { ac, thermal: None })
            }
            Self::Thermal(input) => {
                let (report, ac) = input.solve(progress)?;
                Ok(Solution {
                    ac,
                    thermal: Some(report),
                })
            }
        }
    }
}

enum Update {
    Stage(Stage),
    Frame(Box<TimeStep>),
    Trial(FeedbackStep, Vec<bool>),
    Done(Result<Box<Solution>, String>, Duration),
}
struct Stage {
    step: usize,
    iteration: usize,
    temperature_c: f64,
    order: u32,
    resolution: usize,
    started: Duration,
}
struct Worker {
    receive: mpsc::Receiver<Update>,
    cancel: Arc<AtomicBool>,
    start: Instant,
    trials: Vec<FeedbackStep>,
    frames: Vec<TimeStep>,
    primary: Vec<bool>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Excitation {
    Sine,
    Reference,
    Circuit {
        external_uh: f64,
        resistance_mohm: f64,
    },
    Invalid,
}

pub(super) fn excitation(doc: &Project) -> Excitation {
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

#[derive(Clone, Copy, PartialEq)]
struct Snapshot {
    design: Design,
    ac: Settings,
    excitation: Excitation,
    thermal: Option<thermal::Settings>,
    heat: Option<HeatRequest>,
    fringing: Option<GapSettings>,
}
impl From<&Project> for Snapshot {
    fn from(d: &Project) -> Self {
        Self {
            design: d.design,
            ac: d.ac,
            excitation: excitation(d),
            thermal: d.thermal,
            heat: d.heat,
            fringing: d.fringing,
        }
    }
}

#[derive(Default, PartialEq, Clone, Copy, Hash)]
enum Display {
    #[default]
    Field,
    Point,
    Thermal,
    Temperature,
    Materials,
    CoreLoss,
    Fringing,
    Feedback,
    Transient,
}

#[derive(Default)]
pub struct Panel {
    submitted: Option<Snapshot>,
    worker: Option<Worker>,
    result: Option<Box<Solution>>,
    status: String,
    time: Duration,
    stages: Vec<Stage>,
    pub history: bool,
    display: Display,
    last_thermal: thermal::Settings,
    last_heat: HeatRequest,
    last_gap: GapSettings,
    last_assembly: wl_studio::heat::AssemblySettings,
    last_time: TransientSettings,
    replay: transient::Replay,
    pub export_note: Option<(String, Instant)>,
    pub selected: usize,
    pub mode: Mode,
    mesh: bool,
    controls: bool,
}
impl Panel {
    pub(super) fn has_result(&self) -> bool {
        self.result.is_some()
    }
    pub fn running(&self) -> bool {
        self.worker.is_some()
    }
    pub fn matches(&self, d: &Project) -> bool {
        self.submitted == Some(Snapshot::from(d))
    }
    pub(super) fn current(&self, d: &Project) -> Option<&Output> {
        self.result
            .as_ref()
            .filter(|_| self.matches(d))
            .map(|r| &r.ac)
    }
    #[cfg(feature = "walkthrough")]
    pub fn showing_point(&self) -> bool {
        self.display == Display::Point
    }
    #[cfg(feature = "walkthrough")]
    pub fn showing_heat(&self) -> bool {
        self.display == Display::Thermal
    }
    #[cfg(feature = "walkthrough")]
    pub fn showing_fringing(&self) -> bool {
        self.display == Display::Fringing
    }
    #[cfg(feature = "walkthrough")]
    pub fn showing_local_loss(&self) -> bool {
        self.display == Display::CoreLoss
    }
    #[cfg(feature = "walkthrough")]
    pub fn showing_materials(&self) -> bool {
        self.display == Display::Materials
    }
    #[cfg(feature = "walkthrough")]
    pub fn showing_temperature(&self) -> bool {
        self.display == Display::Temperature
    }
    #[cfg(feature = "walkthrough")]
    pub fn trial_count(&self) -> usize {
        self.worker.as_ref().map_or(0, |w| w.trials.len())
    }
    #[cfg(feature = "walkthrough")]
    pub fn showing_feedback(&self) -> bool {
        self.display == Display::Feedback
    }
    #[cfg(feature = "walkthrough")]
    pub fn time_view(&self) -> (bool, Option<usize>, usize) {
        (
            self.display == Display::Transient,
            self.replay.selected,
            self.worker.as_ref().map_or(0, |w| w.frames.len()),
        )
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
        let submitted = self.submitted.unwrap();
        let fine = submitted.ac.resolution;
        band(ui, "本次求解用时");
        let mut steps = vec![("准备激励".to_owned(), Duration::ZERO)];
        for stage in &self.stages {
            let mesh = if stage.resolution == fine {
                "细"
            } else {
                "粗"
            };
            if stage.step > 0 && steps.len() > stage.step {
                continue;
            }
            let title = if submitted.fringing.is_some_and(|s| s.loaded) {
                loaded::stage(stage, fine)
            } else if stage.step > 0 {
                let dt = self
                    .submitted
                    .and_then(|s| s.heat)
                    .and_then(|h| h.transient)
                    .unwrap()
                    .dt_s;
                format!("#{}   ·   {:.3} s", stage.step, stage.step as f64 * dt)
            } else if stage.order == 0 && submitted.fringing.is_some() {
                fringing::stage(stage.resolution, fine).into()
            } else if stage.order == 0 {
                "二维稳态导热".into()
            } else if stage.iteration > 0 {
                format!(
                    "#{}   {:.1} °C   H{}  ·  {}",
                    stage.iteration,
                    stage.temperature_c,
                    stage.order,
                    crate::i18n::tr(if stage.resolution == fine {
                        "细网格"
                    } else {
                        "粗网格"
                    })
                )
            } else {
                format!("{} 次    {mesh}网格", stage.order)
            };
            steps.push((title, stage.started));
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
            "条长表示该阶段占本次用时的比例。每次求解都用粗、细网格核对各阶铜损。",
            MUTED,
        );
    }
}
fn validate(d: &Project) -> Result<(), String> {
    d.design.check()?;
    d.ac.check()?;
    d.check_heat()?;
    let w = d.design.winding;
    if w.primary != Conductor::Foil || w.secondary != Conductor::Foil {
        return Err(
            "逐匝模型仅支持铜箔，请在绕组设计器中检查两侧导体。利兹线需要独立的股线模型。".into(),
        );
    }
    if excitation(d) == Excitation::Invalid {
        return Err("请先检查 DAB 电路连线，或切换到正弦电流".into());
    }
    if let Some(g) = d.fringing {
        g.spec(&d.design)?;
    }
    if let Some(settings) = d.thermal {
        settings.check()?;
        if !d.ac.coupled {
            return Err("电热迭代需要开启频变阻抗耦合".into());
        }
    }
    Ok(())
}

fn case(d: &Project) -> Result<Request, String> {
    validate(d)?;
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
        Excitation::Invalid | Excitation::Reference | Excitation::Sine => {}
    }
    let mut ac = Input {
        schema: "wl.ac-foil.v1".into(),
        window,
        settings: d.ac,
        heat: d.heat,
        fringing: d.fringing.map(|g| g.spec(&d.design)).transpose()?,
        core: d
            .heat
            .and_then(|h| h.assembly)
            .map(|a| wl_studio::ac::CoreSpec {
                geometry: a.local_loss.then_some(d.design.geometry),
                area_mm2: d.design.area,
                mass_kg: d.design.mass,
                material: format!("{:?}", d.design.grade),
            }),
    };
    if let Some(settings) = d.thermal {
        // The independent fixed-temperature study keeps its setpoint in the
        // project. In a thermal case the first AC field always starts at ambient.
        ac.settings.temperature_c = settings.ambient_c;
        Ok(Request::Thermal(thermal::Input {
            schema: "wl.electrothermal.v1".into(),
            ac,
            settings,
            material: format!("{:?}", d.design.grade),
            area_mm2: d.design.area,
            mass_kg: d.design.mass,
        }))
    } else {
        if let Some(heat) = d.heat.filter(|h| h.feedback) {
            ac.settings.temperature_c = heat.ambient_c;
        }
        Ok(Request::Fixed(ac))
    }
}

fn thermal_csv(report: &thermal::Output) -> Vec<u8> {
    let mut text = String::from(
        "schema,source,iteration,winding_c,core_c,winding_w,dc_w,core_w,residual_c,phase_deg,rms_a,peak_a\n",
    );
    for (n, row) in report.steps.iter().enumerate() {
        writeln!(
            text,
            "wl.thermal-iterations.v1,simulation,{},{},{},{},{},{},{},{},{},{}",
            n + 1,
            row.winding_c,
            row.core_c,
            row.winding_w,
            row.dc_w,
            report.core_w,
            row.residual_c,
            row.phase_deg,
            row.rms_a,
            row.peak_a
        )
        .unwrap();
    }
    text.into_bytes()
}

fn csv(o: &Output, report: Option<&thermal::Output>) -> String {
    let mut out = String::from("schema,source,order,frequency_hz,primary_rms_a,skin_mm,rac_mohm,rdc_mohm,leakage_uh,loss_w,dc_w,coarse_w,balance_error,current_error");
    if o.coupled.is_some() {
        out.push_str(",primary_re_a,primary_im_a,phase_deg,target_w,band_pin_w,band_pout_w,band_copper_w,band_external_w,band_rms_a,band_peak_a,peak_limit_a,band_balance_w,external_uh,resistance_mohm,excitation_status,peak_limit_sensitive");
    }
    if report.is_some() {
        out.push_str(",ambient_c,winding_c,core_c,core_w");
    }
    if o.feedback.is_some() {
        out.push_str(",max_skin_mm,iterations");
    }
    if o.transient.is_some() {
        out.push_str(",time_s");
    }
    out.push('\n');
    let schema = if o.transient.is_some() {
        if o.coupled.is_some() {
            "wl.ac-loss.v6"
        } else {
            "wl.ac-loss.v7"
        }
    } else if o.feedback.is_some() {
        if o.coupled.is_some() {
            "wl.ac-loss.v4"
        } else {
            "wl.ac-loss.v5"
        }
    } else if report.is_some() {
        "wl.ac-loss.v3"
    } else if o.coupled.is_some() {
        "wl.ac-loss.v2"
    } else {
        "wl.ac-loss.v1"
    };
    for (i, h) in o.harmonics.iter().enumerate() {
        write!(
            out,
            "{schema},simulation,{},{},{},{},{},{},{},{},{},{},{},{}",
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
        if let Some(p) = &o.coupled {
            let [re, im] = p.currents_a[i];
            write!(
                out,
                ",{re},{im},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                p.phase_deg,
                p.target_w,
                p.pin_w,
                p.pout_w,
                o.loss_w,
                p.external_w,
                p.rms_a,
                p.peak_a,
                p.peak_limit_a,
                p.balance_w,
                p.external_uh,
                p.resistance_mohm,
                o.excitation_status
            )
            .unwrap();
            write!(out, ",{}", p.peak_limit_sensitive()).unwrap();
        }
        if let Some(t) = report {
            write!(
                out,
                ",{},{},{},{}",
                t.settings.ambient_c, t.winding_c, t.core_c, t.core_w
            )
            .unwrap();
        }
        if let Some(fb) = &o.feedback {
            write!(out, ",{},{}", feedback::max_skin(h), fb.steps.len()).unwrap();
            if let Some(trace) = &o.transient {
                write!(out, ",{}", trace.steps.last().unwrap().time_s).unwrap();
            }
        }
        out.push('\n');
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
            .result
            .as_deref()
            .filter(|_| self.ac.matches(&self.doc))
            .ok_or("请先计算当前参数的交流铜损")?;
        match kind {
            AcResults => match &r.thermal {
                Some(t) => serde_json::to_vec(&wl_studio::ThermalReport {
                    thermal: t,
                    ac: &r.ac,
                }),
                None => serde_json::to_vec(&r.ac),
            }
            .map_err(|e| e.to_string()),
            LoadedTurnsCsv | LoadedHarmonicsCsv => {
                let data = r.ac.loaded_gap.as_deref().ok_or("请先求解带载气隙对照")?;
                Ok(if kind == LoadedTurnsCsv {
                    loaded::turns_csv(data)
                } else {
                    loaded::harmonics_csv(data)
                })
            }
            AcCsv if r.ac.loaded_gap.is_some() => Err("请使用带载谐波或逐匝 CSV".into()),
            AcCsv => Ok(csv(&r.ac, r.thermal.as_ref()).into_bytes()),
            FringingCsv => fringing::csv(&r.ac),
            LocalLossCsv => assembly::local_csv(&r.ac),
            MaterialsCsv => assembly::csv(&r.ac),
            TransientCsv | TimeTurnsCsv => {
                let time = r.ac.transient.as_ref().ok_or("请先完成瞬态热仿真")?;
                if kind == TransientCsv {
                    Ok(transient::csv(time))
                } else {
                    Ok(transient::turns(
                        time,
                        r.ac.heat.as_deref().ok_or("请先计算二维温度场")?,
                    ))
                }
            }
            FeedbackCsv | HeatCsv if r.ac.transient.is_some() => {
                Err("请使用瞬态 CSV 或逐匝时序 CSV".into())
            }
            HeatCsv => {
                r.ac.heat
                    .as_deref()
                    .map(|field| temperature::csv(field, r.ac.feedback.as_ref()))
                    .ok_or_else(|| "请先计算二维温度场".into())
            }
            FeedbackCsv => {
                r.ac.feedback
                    .as_ref()
                    .map(feedback::csv)
                    .ok_or_else(|| "请先完成逐匝电热反馈".into())
            }
            ThermalCsv => r
                .thermal
                .as_ref()
                .map(thermal_csv)
                .ok_or_else(|| "请先完成电热迭代".into()),
            _ => Err("未知的交流数据类型".into()),
        }
    }

    pub fn start_ac(&mut self, ctx: &Context) {
        if self.ac.running() {
            return;
        }
        let data = match case(&self.doc) {
            Ok(input) => input,
            Err(e) => {
                self.ac.controls = true;
                self.ac.export_note = None;
                self.log(e);
                return;
            }
        };
        self.ac.result = None;
        self.ac.stages.clear();
        self.ac.history = false;
        self.ac.controls = false;
        self.ac.export_note = None;
        self.ac.submitted = Some(Snapshot::from(&self.doc));
        self.ac.selected = 0;
        self.ac.replay = Default::default();
        self.ac.status = "准备逐匝网格".into();
        self.error.clear();
        let (tx, receive) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let start = Instant::now();
        self.ac.worker = Some(Worker {
            receive,
            cancel: cancel.clone(),
            start,
            trials: Vec::new(),
            frames: Vec::new(),
            primary: Vec::new(),
        });
        self.log(format!(
            "交流铜损    {}    {} kHz    {} °C",
            self.doc.design.winding.sequence(),
            self.doc.design.khz,
            match &data {
                Request::Thermal(t) => t.settings.ambient_c,
                Request::Fixed(ac) => ac.settings.temperature_c,
            }
        ));
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let outcome = data.solve(
                |iteration, temperature_c, order, res| {
                    if order != 0 || res != 0 {
                        let stage = Stage {
                            step: 0,
                            iteration,
                            temperature_c,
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
                },
                |step, primary| {
                    let _ = tx.send(Update::Trial(step.clone(), primary.to_vec()));
                    ctx.request_repaint();
                },
                |frame| {
                    let _ = tx.send(Update::Frame(Box::new(frame.clone())));
                    ctx.request_repaint();
                },
            );
            let _ = tx.send(Update::Done(outcome.map(Box::new), start.elapsed()));
            ctx.request_repaint();
        });
    }
    pub fn poll_ac(&mut self) {
        while let Some(worker) = &mut self.ac.worker {
            let update = match worker.receive.try_recv() {
                Ok(msg) => msg,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Update::Done(Err("交流求解线程已中断".into()), worker.start.elapsed())
                }
            };
            match update {
                Update::Trial(step, primary) => {
                    worker.trials.push(step);
                    worker.primary = primary;
                }
                Update::Frame(frame) => {
                    worker.frames.push(*frame);
                }
                Update::Stage(mut stage) => {
                    let (order, res) = (stage.order, stage.resolution);
                    let local = self
                        .ac
                        .submitted
                        .is_some_and(|snapshot| snapshot.heat.is_some_and(|h| h.feedback));
                    let text = if let Some(snap) = self
                        .ac
                        .submitted
                        .filter(|s| s.fringing.is_some_and(|g| g.loaded))
                    {
                        loaded::stage(&stage, snap.ac.resolution)
                    } else if let Some(t) = self
                        .ac
                        .submitted
                        .and_then(|s| s.heat)
                        .and_then(|h| h.transient)
                    {
                        stage.step = worker.frames.len() + 1;
                        format!(
                            "时间步 {} / {}    ·    {:.3} s    ·    迭代 {}",
                            stage.step,
                            t.steps,
                            stage.step as f64 * t.dt_s,
                            stage.iteration
                        )
                    } else if let Some(snapshot) = self
                        .ac
                        .submitted
                        .filter(|s| order == 0 && s.fringing.is_some())
                    {
                        fringing::stage(res, snapshot.ac.resolution).into()
                    } else if local && order == 0 {
                        format!("逐匝反馈 {}    ·    映射铜损并求解温度场", stage.iteration)
                    } else if local {
                        format!("逐匝反馈 {}    ·    最高匝温 {:.2} °C    ·    H{order}    ·    {res} / δ",stage.iteration,stage.temperature_c)
                    } else if order == 0 {
                        "映射各阶铜损并求解二维温度场".into()
                    } else if stage.iteration > 0 {
                        format!(
                            "热迭代 {}    ·    {:.2} °C    ·    H{order}    ·    {res} / δ",
                            stage.iteration, stage.temperature_c
                        )
                    } else {
                        format!(
                            "第 {order} 次    ·    {}网格    ·    每个趋肤深度 {res} 个单元",
                            if self.ac.submitted.is_some_and(|s| s.ac.resolution == res) {
                                "细"
                            } else {
                                "粗"
                            }
                        )
                    };
                    self.ac.stages.push(stage);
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
                                    output.ac.loss_w
                                );
                                self.ac.display = if output.ac.fringing.is_some()
                                    || output.ac.loaded_gap.is_some()
                                {
                                    Display::Fringing
                                } else if assembly::local(&output.ac).is_some() {
                                    Display::CoreLoss
                                } else if output.ac.transient.is_some() {
                                    Display::Transient
                                } else if output.ac.heat.is_some() {
                                    Display::Temperature
                                } else if output.thermal.is_some() {
                                    Display::Thermal
                                } else if output.ac.coupled.is_some() {
                                    Display::Point
                                } else {
                                    Display::Field
                                };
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
        let can_sweep = self.doc.fringing.is_none()
            && self.doc.thermal.is_none()
            && !self.doc.heat.is_some_and(|h| h.feedback)
            && self.doc.ac.coupled
            && matches!(source, Excitation::Circuit { .. });
        if can_sweep
            && left
                .add_enabled(!self.ac.running(), Button::new(crate::i18n::tr("功率扫描")))
                .clicked()
        {
            action = Some(Operating);
        }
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
        let before = Snapshot::from(&self.doc);
        let invalid = if self.ac.submitted == Some(before) {
            None
        } else {
            validate(&self.doc).err()
        };
        if self.ac.running() {
            ui.ctx().request_repaint_after(Duration::from_millis(35));
            if actions
                .button(RichText::new(crate::i18n::tr("取消求解")).color(WARN))
                .clicked()
            {
                self.ac.cancel();
            }
        } else if actions
            .add_enabled(
                invalid.is_none(),
                Button::new(RichText::new(crate::i18n::tr("运行求解    F5")).color(WHITE))
                    .fill(TEAL),
            )
            .on_disabled_hover_text(crate::i18n::tr(invalid.as_deref().unwrap_or_default()))
            .clicked()
        {
            action = Some(Run);
        }
        let ready = self.ac.current(&self.doc).is_some();
        let table = if self.doc.fringing.is_some_and(|g| g.loaded) {
            (LoadedTurnsCsv, "带载逐匝 CSV")
        } else if self.doc.fringing.is_some() && self.ac.display == Display::Fringing {
            (FringingCsv, "气隙逐匝 CSV")
        } else if self.doc.fringing.is_some() {
            (AcCsv, "DAB 损耗 CSV")
        } else if self.doc.heat.is_some_and(|h| h.transient.is_some()) {
            (AcCsv, "末步损耗 CSV")
        } else {
            (AcCsv, "损耗 CSV")
        };
        for (kind, label) in [table, (AcResults, "场数据"), (AcInput, "导出算例")] {
            if actions
                .add_enabled(
                    (kind == AcInput && invalid.is_none()) || ready,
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
        let now = Snapshot::from(&self.doc);
        let dirty = self.ac.submitted != Some(now);
        let valid = self.ac.result.as_deref().filter(|_| !dirty);
        let closed = fringing_plot::closed(ui);
        let issue = if before == now {
            invalid
        } else {
            validate(&self.doc).err()
        };
        if show_summary {
            let r = Rect::from_min_max(center.right_top(), body.max);
            let mut rail = ui.new_child(UiBuilder::new().max_rect(r));
            rail.spacing_mut().item_spacing = Vec2::ZERO;
            if let Some(solution) = valid {
                let output = &solution.ac;
                let mut selected = self.ac.selected;
                let mut history = self.ac.history;
                let mut tabs = line_controls(&mut rail);
                tabs.selectable_value(&mut history, false, crate::i18n::tr("计算结果"));
                tabs.selectable_value(&mut history, true, crate::i18n::tr("求解过程"));
                ScrollArea::vertical()
                    .id_salt(("ac-results", history, self.ac.display))
                    .show(&mut rail, |ui| {
                        if history {
                            self.ac.timeline(ui);
                            if let Some(data) = &output.loaded_gap {
                                loaded::history(ui, data);
                                return;
                            }
                            band(ui, "各阶铜损    ·    粗 / 细网格");
                            for h in &output.harmonics {
                                row(
                                    ui,
                                    &format!("{} 次", h.order),
                                    &format!("{:.2} / {:.2} W", h.coarse_w, h.loss_w),
                                );
                            }
                        } else if let Some(study) = &output.loaded_gap {
                            if loaded::summary(ui, study, closed) {
                                action = Some(LoadedHarmonicsCsv);
                            }
                        } else if self.ac.display == Display::Fringing {
                            fringing::summary(ui, output.fringing.as_deref().unwrap(), closed);
                        } else if self.ac.display == Display::CoreLoss {
                            if assembly::local_summary(ui, output, self.ac.replay.selected) {
                                action = Some(LocalLossCsv);
                            }
                        } else if self.ac.display == Display::Materials {
                            if assembly::summary(ui, output) {
                                action = Some(MaterialsCsv);
                            }
                        } else if let Some(trace) = output.transient.as_ref().filter(|_| {
                            matches!(self.ac.display, Display::Temperature | Display::Transient)
                        }) {
                            let (history, turns) = transient::summary(
                                ui,
                                trace,
                                self.ac.replay.selected,
                                output.heat.as_deref().unwrap(),
                            );
                            if history {
                                action = Some(TransientCsv);
                            }
                            if turns {
                                action = Some(TimeTurnsCsv);
                            }
                        } else if let Some(fb) = output
                            .feedback
                            .as_ref()
                            .filter(|_| self.ac.display == Display::Feedback)
                        {
                            if feedback::summary(
                                ui,
                                fb,
                                output.heat.as_ref().and_then(|h| h.assembly.as_ref()),
                            ) {
                                action = Some(FeedbackCsv);
                            }
                        } else if let Some(field) = output
                            .heat
                            .as_deref()
                            .filter(|_| self.ac.display == Display::Temperature)
                        {
                            let model_c = solution
                                .thermal
                                .as_ref()
                                .map_or(self.doc.ac.temperature_c, |t| t.winding_c);
                            if temperature::summary(
                                ui,
                                field,
                                model_c,
                                solution.thermal.is_some(),
                                output.feedback.as_ref(),
                            ) {
                                action = Some(HeatCsv);
                            }
                        } else if let Some(heat) = solution
                            .thermal
                            .as_ref()
                            .filter(|_| self.ac.display == Display::Thermal)
                        {
                            if heat::summary(ui, heat, output) {
                                action = Some(ThermalCsv);
                            }
                        } else {
                            if let Some(heat) = &solution.thermal {
                                row(ui, "迭代铜温", &format!("{:.2} °C", heat.winding_c));
                            }
                            summary(ui, output, &mut selected, self.ac.display == Display::Point);
                        }
                    });
                self.ac.selected = selected;
                self.ac.history = history;
            } else {
                if dirty {
                    band(&mut rail, "下次求解");
                    let d = &self.doc.design;
                    row(&mut rail, "基波频率", &format!("{} kHz", d.khz));
                    if self.doc.ac.dab {
                        row(&mut rail, now.target_label(), &format!("{} kW", d.kw));
                    }
                    if self.doc.fringing.is_some() {
                        row(&mut rail, "磁芯气隙", &format!("{} mm", d.geometry.gap_mm));
                    }
                    note(
                        &mut rail,
                        "复算完成后可导出新结果。撤销修改可恢复上次结果。",
                        MUTED,
                    );
                } else {
                    band(&mut rail, "求解进度");
                    note(
                        &mut rail,
                        &self.ac.status,
                        if self.ac.running() { BLUE } else { WARN },
                    );
                }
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
        if let Some(study) = valid.and_then(|s| s.ac.loaded_gap.as_deref()) {
            loaded::show(ui, center, study, &mut self.ac.selected);
            (color, footer) = loaded::status(study, self.ac.time);
        } else if let Some(solution) = valid {
            let output = &solution.ac;
            let h = &output.harmonics[self.ac.selected];
            let controls = Rect::from_min_size(center.min, vec2(center.width(), 46.));
            let mut strip = ui.new_child(
                UiBuilder::new()
                    .max_rect(controls.shrink2(vec2(12., 4.)))
                    .layout(Layout::left_to_right(Align::Center)),
            );
            strip.spacing_mut().item_spacing.x = 5.;
            if output.transient.is_some() {
                strip.selectable_value(
                    &mut self.ac.display,
                    Display::Transient,
                    crate::i18n::tr("热响应"),
                );
            }
            if output.heat.is_some() {
                strip.selectable_value(
                    &mut self.ac.display,
                    Display::Temperature,
                    crate::i18n::tr("温度场"),
                );
            }
            if output.heat.as_ref().is_some_and(|h| h.assembly.is_some()) {
                strip.selectable_value(
                    &mut self.ac.display,
                    Display::Materials,
                    crate::i18n::tr("材料分区"),
                );
            }
            if output.fringing.is_some() {
                strip.selectable_value(
                    &mut self.ac.display,
                    Display::Fringing,
                    crate::i18n::tr("气隙边缘场"),
                );
            }
            if assembly::local(output).is_some() {
                strip.selectable_value(
                    &mut self.ac.display,
                    Display::CoreLoss,
                    crate::i18n::tr("局部铁损"),
                );
            }
            if output.feedback.is_some() && output.transient.is_none() {
                strip.selectable_value(
                    &mut self.ac.display,
                    Display::Feedback,
                    crate::i18n::tr("逐匝收敛"),
                );
            }
            if solution.thermal.is_some() {
                strip.selectable_value(
                    &mut self.ac.display,
                    Display::Thermal,
                    crate::i18n::tr("热平衡"),
                );
            }
            if output.coupled.is_some() {
                strip.selectable_value(
                    &mut self.ac.display,
                    Display::Point,
                    crate::i18n::tr(if output.fringing.is_some() {
                        "窗口工作点"
                    } else {
                        "耦合工作点"
                    }),
                );
                strip.separator();
            }
            let modes = [
                (Mode::Current, "电流密度"),
                (Mode::Eddy, "涡流分量"),
                (Mode::Loss, "损耗密度"),
                (Mode::Flux, "磁通密度"),
            ];
            // Leave room for the mesh toggle even with both heat views.
            let field_width = type_size(&p, 564.);
            if strip.available_width() < field_width {
                let title = if self.ac.display != Display::Field {
                    "查看场图"
                } else {
                    modes
                        .iter()
                        .find(|(mode, _)| *mode == self.ac.mode)
                        .unwrap()
                        .1
                };
                ComboBox::from_id_salt("ac-view")
                    .width((strip.available_width() - 80.).clamp(86., 148.))
                    .selected_text(crate::i18n::tr(title))
                    .show_ui(&mut strip, |ui| {
                        for (mode, text) in modes {
                            if ui
                                .selectable_label(
                                    self.ac.display == Display::Field && self.ac.mode == mode,
                                    crate::i18n::tr(text),
                                )
                                .clicked()
                            {
                                self.ac.mode = mode;
                                self.ac.display = Display::Field;
                            }
                        }
                    });
            } else {
                for (mode, text) in modes {
                    if strip
                        .selectable_label(
                            self.ac.display == Display::Field && self.ac.mode == mode,
                            crate::i18n::tr(text),
                        )
                        .clicked()
                    {
                        self.ac.mode = mode;
                        self.ac.display = Display::Field;
                    }
                }
            }
            if matches!(self.ac.display, Display::Field | Display::Temperature) {
                strip.separator();
                strip.checkbox(&mut self.ac.mesh, crate::i18n::tr("网格"));
            }
            if matches!(self.ac.display, Display::Field | Display::Temperature)
                && strip.available_width() > 145.
            {
                let count = if self.ac.display == Display::Temperature {
                    output.heat.as_ref().map_or(0, |f| f.turn.len())
                } else {
                    h.cells.len()
                };
                let note = format!("Q1    {} 单元", count);
                label(
                    &p,
                    controls.right_center() - vec2(15., 0.),
                    Align2::RIGHT_CENTER,
                    note,
                    13.,
                    MUTED,
                );
            }
            if self.ac.display != Display::Temperature {
                self.ac.replay.playing = None;
            }
            let surface = Rect::from_min_max(controls.left_bottom(), center.max);
            p.rect_filled(surface, 0, rgb(0xf7fafc));
            line(&p, surface.left_top(), surface.right_top(), BORDER);
            if self.ac.display == Display::Fringing {
                fringing_plot::draw(ui, surface, output.fringing.as_deref().unwrap(), None);
            } else if self.ac.display == Display::CoreLoss {
                core_loss_plot::show(
                    ui,
                    surface,
                    output.heat.as_deref().unwrap(),
                    assembly::temperatures(output, self.ac.replay.selected),
                );
            } else if self.ac.display == Display::Materials {
                material_plot::show(ui, surface, output.heat.as_deref().unwrap());
            } else if let Some(trace) = output
                .transient
                .as_ref()
                .filter(|_| self.ac.display == Display::Transient)
            {
                time_plot::show(
                    ui,
                    surface,
                    &trace.steps,
                    output.heat.as_ref().unwrap().ambient_c,
                    &mut self.ac.replay.selected,
                );
            } else if let Some(field) = output
                .heat
                .as_deref()
                .filter(|_| self.ac.display == Display::Temperature)
            {
                if let Some(trace) = &output.transient {
                    self.ac.replay.show(ui, surface, trace, field, self.ac.mesh);
                } else {
                    heat_plot::show(ui, surface, field, self.ac.mesh);
                }
            } else if let Some(fb) = output
                .feedback
                .as_ref()
                .filter(|_| self.ac.display == Display::Feedback)
            {
                if let Some(heat) = &output.heat {
                    feedback_plot::show(ui, surface, &fb.steps, fb.tolerance_k, &heat.primary);
                }
            } else if let Some(heat) = solution
                .thermal
                .as_ref()
                .filter(|_| self.ac.display == Display::Thermal)
            {
                thermal_plot::show(ui, surface, heat);
            } else if self.ac.display == Display::Point {
                coupled_plot::show(ui, surface, output, &mut self.ac.selected);
            } else {
                ac_plot::plot(ui, surface, h, self.ac.mode, self.ac.mesh);
            }
            if self.ac.display == Display::Fringing {
                let gap = output.fringing.as_ref().unwrap();
                color = if fringing::sensitive(gap) { WARN } else { TEAL };
                footer = format!(
                    "气隙对照完成   {:.0} ms    ·    副边开路    ·    不计入带载 DAB 铜损",
                    self.ac.time.as_secs_f64() * 1000.
                );
            } else {
                let peak = matches!(output.excitation_status, "PEAK_LIMIT" | "BAND_PEAK_LIMIT")
                    || output.transient.as_ref().is_some_and(|t| {
                        t.steps
                            .iter()
                            .any(|s| s.peak_a.is_some_and(|a| a > self.doc.design.limit))
                    });
                let high = self.doc.ac.dab && output.loss_w > self.doc.design.kw * 100.;
                let sensitive = output
                    .coupled
                    .as_ref()
                    .is_some_and(|p| p.peak_limit_sensitive());
                let too_hot = output
                    .heat
                    .as_ref()
                    .is_some_and(|field| field.peak_c > 180.);
                color = if too_hot || peak || sensitive || high || output.mesh_change() > 0.03 {
                    WARN
                } else {
                    TEAL
                };
                let mut notes = vec![crate::i18n::tr(format!(
                    "求解完成   {:.0} ms    ·    最大网格变化 {:.2}%",
                    self.ac.time.as_secs_f64() * 1000.,
                    100. * output.mesh_change()
                ))];
                if let Some(t) = &solution.thermal {
                    notes.push(crate::i18n::tr(format!(
                        "热平衡    ·    {} 次迭代",
                        t.steps.len()
                    )));
                }
                if let Some(trace) = &output.transient {
                    notes.push(crate::i18n::tr(format!(
                        "瞬态 {} 步    ·    末步 {:.3} s",
                        trace.steps.len(),
                        trace.steps.last().unwrap().time_s
                    )));
                } else if let Some(fb) = &output.feedback {
                    notes.push(crate::i18n::tr(format!(
                        "逐匝收敛    ·    {} 次迭代",
                        fb.steps.len()
                    )));
                }
                if too_hot {
                    notes.push(crate::i18n::tr("热点超出铜电导率模型范围"));
                }
                if peak {
                    notes.push(crate::i18n::tr(if output.coupled.is_some() {
                        "带限峰值超限"
                    } else {
                        "DAB 峰值超限"
                    }));
                }
                if sensitive {
                    notes.push(crate::i18n::tr("峰值超限判断随阶次改变"));
                }
                if high {
                    notes.push(crate::i18n::tr("铜损超过目标功率的 10%"));
                }
                notes.push(crate::i18n::tr(if output.coupled.is_some() {
                    "带限峰值仅供初筛"
                } else if self.doc.ac.dab {
                    "仅计所选谐波，损耗未反馈至 DAB"
                } else {
                    "正弦电流激励，仅计窗口直段"
                }));
                footer = notes.join("    ·    ");
            }
        } else if let Some(worker) = self.ac.worker.as_ref().filter(|w| {
            !dirty
                && (!w.trials.is_empty() || !w.frames.is_empty())
                && center.width() >= 435.
                && center.height() >= 356.
        }) {
            // Render only completed iterations. Exports and steady-state
            // summaries stay locked until the numerical tests pass.
            color = BLUE;
            let head = center.with_max_y(center.top() + 46.);
            let icon = head.left_center() + vec2(23., 0.);
            Spinner::new()
                .color(TEAL)
                .paint_at(ui, Rect::from_center_size(icon, vec2(18., 18.)));
            label(
                &p,
                icon + vec2(21., 0.),
                Align2::LEFT_CENTER,
                if worker.frames.is_empty() {
                    "电热迭代中    ·    已完成轮次预览"
                } else {
                    "热响应    ·    已完成时间步预览"
                },
                14.,
                BLUE,
            );
            let plot = center.with_min_y(head.bottom());
            if !worker.frames.is_empty() {
                let ambient = self.ac.submitted.and_then(|s| s.heat).unwrap().ambient_c;
                time_plot::show(
                    ui,
                    plot,
                    &worker.frames,
                    ambient,
                    &mut self.ac.replay.selected,
                );
            } else {
                feedback_plot::show(
                    ui,
                    plot,
                    &worker.trials,
                    Feedback::TOLERANCE_K,
                    &worker.primary,
                );
            }
            footer = format!(
                "正在求解    {:.0} ms    ·    {}",
                worker.start.elapsed().as_secs_f64() * 1000.,
                self.ac.status
            );
        } else if dirty && !self.ac.running() && issue.is_none() {
            color = BLUE;
            footer = "参数已修改，请按 F5 复算".into();
            action =
                pending::show(ui, center, self.ac.submitted, now, !self.undo.is_empty()).or(action);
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
            let msg = if dirty && running {
                "正在求解修改前的参数"
            } else if let Some(error) = issue.as_deref() {
                error
            } else if dirty {
                "参数已修改，请按 F5 复算"
            } else {
                self.ac.status.as_str()
            };
            let mut hint = ui.new_child(
                UiBuilder::new()
                    .max_rect(Rect::from_center_size(
                        middle + vec2(0., 12.),
                        vec2(center.width().min(485.) - 24., 68.),
                    ))
                    .layout(Layout::top_down(Align::Center)),
            );
            hint.colored_label(color, crate::i18n::tr(msg));
            if !running
                && issue.is_some()
                && compact
                && !show_settings
                && hint.button(crate::i18n::tr("检查参数")).clicked()
            {
                self.ac.controls = true;
            }
            if let Some(w) = &self.ac.worker {
                ui.ctx().request_repaint_after(Duration::from_millis(35));
                footer = format!(
                    "正在求解    {:.0} ms    ·    {}",
                    w.start.elapsed().as_secs_f64() * 1000.,
                    msg
                );
                if let Some(s) = self
                    .ac
                    .submitted
                    .filter(|s| s.fringing.is_some_and(|g| g.loaded))
                {
                    let total = 4 * s.ac.max_order.div_ceil(2) as usize;
                    let completed = self.ac.stages.len().saturating_sub(1);
                    hint.add_space(7.);
                    hint.add(
                        ProgressBar::new(completed as f32 / total as f32)
                            .desired_width(240.)
                            .fill(TEAL)
                            .text(format!(
                                "{}   {} / {}",
                                crate::i18n::tr("已完成阶段"),
                                completed,
                                total
                            )),
                    );
                }
                Spinner::new().color(TEAL).paint_at(
                    ui,
                    Rect::from_center_size(middle + vec2(0., 67.), vec2(20., 20.)),
                );
            } else {
                footer = msg.into();
            }
        }
        if dirty {
            self.ac.export_note = None;
        }
        if let Some((msg, at)) = &self.ac.export_note {
            if let Some(remaining) = Duration::from_secs(3).checked_sub(at.elapsed()) {
                // Localize separately: the save message treats everything after
                // its prefix as a literal file name.
                footer = format!(
                    "{}    ·    {}",
                    crate::i18n::tr(msg),
                    crate::i18n::tr(footer)
                );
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
        let mut text = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_min_max(
                    status.min + vec2(33., 0.),
                    status.max - vec2(8., 0.),
                ))
                .layout(Layout::left_to_right(Align::Center)),
        );
        text.add(
            Label::new(
                RichText::new(crate::i18n::tr(footer))
                    .color(color)
                    .size(type_size(&p, 13.)),
            )
            .truncate(),
        );
        if action == Some(Operating) {
            self.open_foil_sweep(ui.ctx());
        } else if let Some(a) = action {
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
        ScrollArea::vertical()
            .id_salt("ac-controls")
            .show(&mut child, |ui| {
                self.ac_parameters(ui, circuit_dab);
            });
        self.record_edit(prev, ui.input(|i| i.pointer.primary_down()));
    }

    fn ac_parameters(&mut self, ui: &mut Ui, circuit_dab: bool) {
        let d = &mut self.doc.design;
        let s = &mut self.doc.ac;
        band(ui, "电流激励");
        {
            let mut modes = line_controls(ui);
            modes.selectable_value(
                &mut s.dab,
                true,
                crate::i18n::tr(if circuit_dab {
                    "DAB 电路谐波"
                } else {
                    "DAB 参考谐波"
                }),
            );
            if modes
                .selectable_value(&mut s.dab, false, crate::i18n::tr("正弦电流"))
                .clicked()
            {
                s.coupled = false;
                self.doc.thermal = None;
                self.doc.fringing = None;
            }
        }
        input(ui, "基波频率", &mut d.khz, "kHz", 0.001..=10000., 1.);
        if s.dab {
            let local = self.doc.heat.is_some_and(|field| field.feedback);
            let loaded = self.doc.fringing.is_some_and(|g| g.loaded);
            if local || loaded {
                s.coupled = true;
            }
            line_controls(ui)
                .add_enabled(
                    !local && !loaded,
                    Checkbox::new(&mut s.coupled, crate::i18n::tr("频变阻抗耦合")),
                )
                .on_disabled_hover_text(crate::i18n::tr(if loaded {
                    wl_studio::ac::loaded::NEED_COUPLED
                } else {
                    "逐匝反馈需要开启 DAB 频变阻抗耦合"
                }))
                .on_hover_text(crate::i18n::tr(
                    "用各阶铜箔交流电阻与漏感重新求解目标功率下的移相角和电流。仅影响交流铜损页。",
                ));
            if !s.coupled {
                self.doc.thermal = None;
            }
            let mut enabled = self.doc.thermal.is_some();
            if line_controls(ui)
                .add_enabled(
                    self.doc.fringing.is_none(),
                    Checkbox::new(&mut enabled, crate::i18n::tr("电热迭代")),
                )
                .on_disabled_hover_text(crate::i18n::tr("请先取消对比磁芯气隙，再启用热仿真。"))
                .on_hover_text(crate::i18n::tr(
                    "根据绕组温度反复求解交流场和 DAB 电流。启用时同时开启频变阻抗耦合。",
                ))
                .changed()
            {
                if enabled {
                    s.coupled = true;
                    let mut network = self.ac.last_thermal;
                    if let Some(field) = &mut self.doc.heat {
                        field.feedback = false;
                        field.transient = None;
                        field.assembly = None;
                        network.ambient_c = field.ambient_c;
                    }
                    self.doc.thermal = Some(network);
                } else {
                    self.doc.thermal = None;
                }
            }
            if loaded {
                input(ui, "目标功率", &mut d.kw, "kW", 0.001..=1e6, 0.5);
            } else {
                row(
                    ui,
                    if self.doc.fringing.is_some() {
                        "窗口目标"
                    } else {
                        "目标功率"
                    },
                    &format!("{} kW", d.kw),
                );
            }
            row(ui, "两侧电压", &format!("{} / {} V", d.vin, d.vout));
            let mut modes = line_controls(ui);
            modes.colored_label(
                MUTED,
                crate::i18n::tr(if !loaded && self.doc.fringing.is_some() {
                    "窗口阶次"
                } else {
                    "最高阶"
                }),
            );
            for n in [1, 3, 5, 7] {
                modes.selectable_value(&mut s.max_order, n, crate::i18n::tr(n.to_string()));
            }
        } else {
            input(ui, "原边有效值", &mut s.sine_rms_a, "A", 0.001..=1e6, 1.);
        }
        let mut enabled = self.doc.heat.is_some();
        if line_controls(ui)
            .add_enabled(
                self.doc.fringing.is_none(),
                Checkbox::new(&mut enabled, crate::i18n::tr("二维温度场")),
            )
            .on_disabled_hover_text(crate::i18n::tr("请先取消对比磁芯气隙，再启用热仿真。"))
            .on_hover_text(crate::i18n::tr(
                "将各阶窗口铜损映射到同一网格。开启逐匝电热反馈后可选瞬态热仿真。",
            ))
            .changed()
        {
            self.doc.heat = enabled.then_some(HeatRequest {
                feedback: self.doc.thermal.is_none() && self.ac.last_heat.feedback,
                ..self.ac.last_heat
            });
        }
        if let Some(field) = &mut self.doc.heat {
            line_controls(ui)
                .checkbox(&mut field.feedback, crate::i18n::tr("逐匝电热反馈"))
                .on_hover_text(crate::i18n::tr(
                    "从环境温度起算，按每匝平均温度更新电导率，再求交流场和温度场。启用后关闭双节点热网络。",
                ));
            if field.feedback {
                self.doc.thermal = None;
                s.coupled = s.dab;
                let mut enabled = field.transient.is_some();
                if line_controls(ui)
                    .checkbox(&mut enabled, crate::i18n::tr("瞬态热仿真"))
                    .on_hover_text(crate::i18n::tr(
                        "按秒推进温度场。初段按设定比例加载，随后使用目标功率或正弦电流。",
                    ))
                    .changed()
                {
                    field.transient = enabled.then_some(self.ac.last_time);
                }
                if s.dab {
                    let mut include = field.assembly.is_some();
                    if line_controls(ui)
                        .checkbox(&mut include, crate::i18n::tr("磁芯与绝缘"))
                        .on_hover_text(crate::i18n::tr("在窗口外添加等体积磁芯框。采用 N87 参考铁损，分开设置匝间、层间绝缘与填充材料。"))
                        .changed()
                    {
                        field.assembly = include.then_some(self.ac.last_assembly);
                    }
                    if let Some(a) = &mut field.assembly {
                        line_controls(ui).checkbox(&mut a.local_loss, crate::i18n::tr("按局部磁密发热"))
                            .on_hover_text(crate::i18n::tr("按磁芯 FEM 每个三角形的峰值磁密计算铁损，并映射到热框。仅支持无气隙圆角矩形，局部磁密须在 15 至 60 mT 之间。"));
                    }
                } else {
                    field.assembly = None;
                }
                if let Some(t) = &mut field.transient {
                    transient::controls(ui, t, s.dab, field.assembly.as_mut());
                    self.ac.last_time = *t;
                }
            } else {
                field.transient = None;
                field.assembly = None;
            }
        }
        if let Some(heat) = &mut self.doc.thermal {
            heat::controls(ui, heat);
            self.ac.last_thermal = *heat;
        }
        if let Some(field) = &mut self.doc.heat {
            temperature::controls(ui, field, self.doc.thermal.map(|t| t.ambient_c));
            if let Some(a) = &mut field.assembly {
                assembly::controls(ui, a, d, field.transient.is_some());
                self.ac.last_assembly = *a;
            }
            self.ac.last_heat = *field;
        }
        if s.dab {
            fringing::controls(
                ui,
                d,
                &mut self.doc.fringing,
                &mut self.ac.last_gap,
                self.doc.thermal.is_none() && self.doc.heat.is_none(),
                &mut s.coupled,
            );
        }
        band(ui, "铜箔参数");
        let fixed = self.doc.thermal.is_none() && !self.doc.heat.is_some_and(|h| h.feedback);
        if fixed {
            input(ui, "铜温", &mut s.temperature_c, "°C", 0.0..=180., 1.);
        }
        let mut pct = s.fill * 100.;
        input(ui, "铜厚占比", &mut pct, "%", 10.0..=100., 1.);
        if pct != s.fill * 100. {
            s.fill = pct * 0.01;
        }
        if fixed {
            row(
                ui,
                "电导率",
                &format!("{:.2} MS/m", s.conductivity() * 1e-6),
            );
        }
        row(ui, "排列", &d.winding.sequence());
        winding_row(ui, &format!("{} / {} 匝", d.np, d.ns), |ui| {
            row(ui, "原边匝数", &d.np.to_string());
            row(ui, "副边匝数", &d.ns.to_string());
        });
        row(
            ui,
            "原边单匝铜厚",
            &format!("{:.3} mm", s.fill * d.tp / d.np as f64),
        );
        row(
            ui,
            "副边单匝铜厚",
            &format!("{:.3} mm", s.fill * d.ts / d.ns as f64),
        );
        if !self.doc.fringing.is_some_and(|g| g.loaded) {
            row(ui, "等效直段", &format!("{} mm", d.length));
        }
        band(ui, "网格与模型");
        {
            let mut modes = line_controls(ui);
            for (res, name) in [(2, "标准    2 / δ"), (4, "精细    4 / δ")] {
                modes
                    .selectable_value(&mut s.resolution, res, crate::i18n::tr(name))
                    .on_hover_text(crate::i18n::tr(
                        "每个趋肤深度的厚度方向单元数，另用半数划分复算",
                    ));
            }
        }
        note(
            ui,
            "每匝铜箔在厚度方向占一个匝距，余量分到两面作为绝缘。各匝电流独立约束。",
            MUTED,
        );
        if self.doc.thermal.is_none() && self.doc.heat.is_none() && self.doc.fringing.is_none() {
            note(ui,"窗口壁按理想高磁导边界处理。忽略端部、磁芯损耗及温升。涡流分量为扣除每匝均匀电流后的部分。",MUTED);
        }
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

fn summary(ui: &mut Ui, o: &Output, selected: &mut usize, show_point: bool) {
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
    if let Some(p) = &o.coupled {
        band(ui, "带限功率平衡");
        row(ui, "输入功率", &format!("{:.3} kW", p.pin_w * 0.001));
        row(ui, "输出功率", &format!("{:.3} kW", p.pout_w * 0.001));
        row(ui, "外接电阻损耗", &format!("{:.2} W", p.external_w));
        let residual = if p.balance_w == 0. {
            "0 W".into()
        } else {
            format!("{:.2e} W", p.balance_w)
        };
        row(ui, "功率残差", &residual);
        if !show_point {
            row(ui, "移相角", &format!("{:.3}°", p.phase_deg));
            row(ui, "原边有效值", &format!("{:.2} A", p.rms_a));
            row(ui, "带限峰值", &format!("{:.2} A", p.peak_a));
        }
    } else if let Some(coverage) = o.included_i2_fraction.filter(|_| dab) {
        row(ui, "电流均方覆盖", &format!("{:.3} %", 100. * coverage));
    }
    let comparison = o.coupled.as_ref().filter(|_| show_point);
    band(
        ui,
        if comparison.is_some() {
            "同功率下的阶次对比"
        } else {
            "分次结果"
        },
    );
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
    if let Some(p) = comparison {
        cols(
            ui,
            head,
            "最高阶".into(),
            "峰值 A".into(),
            "铜损 W".into(),
            MUTED,
        );
        for h in &o.harmonics {
            let area = spot(ui, ui.available_width(), 32.);
            let lower = p.lower_bands.iter().find(|b| b.max_order == h.order);
            let (peak, loss) = match lower {
                Some(b) => match &b.point {
                    Some(point) => (point.peak_a, point.copper_w),
                    None => {
                        cols(
                            ui,
                            area,
                            h.order.to_string(),
                            "—".into(),
                            "功率不可达".into(),
                            MUTED,
                        );
                        continue;
                    }
                },
                None => {
                    ui.painter().rect_filled(area, 0., MINT);
                    (p.peak_a, o.loss_w)
                }
            };
            let color = if peak > p.peak_limit_a { WARN } else { INK };
            cols(
                ui,
                area,
                h.order.to_string(),
                format!("{peak:.2}"),
                format!("{loss:.2}"),
                color,
            );
        }
        if p.peak_limit_sensitive() {
            note(ui, "不同阶次的峰值跨过限值，请复核波形。", WARN);
        }
    } else {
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
    if h.turn_skin_mm.is_empty() {
        row(ui, "趋肤深度 δ", &format!("{:.4} mm", h.skin_mm));
    } else {
        row(
            ui,
            "逐匝 δ",
            &format!("{:.3} – {:.3} mm", h.skin_mm, feedback::max_skin(h)),
        );
    }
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
        if o.coupled.is_some() {
            "仅含所选奇次谐波。改变最高阶次复核电流、损耗与移相角。"
        } else {
            "电阻、漏感折算到原边。均方覆盖率只衡量电流，未计谐波仍可能贡献铜损。"
        },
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
