//! Power electronics workspace. Schematic data lives in the project.
//! The camera, selection, scope cursors and the current run are session state.
pub(crate) mod canvas;
mod live;
mod noise;
mod period;
mod playback;
mod scope;
mod spectrum;
mod trigger;
mod trigger_ui;
mod ui;

use crate::{
    design::{Design, Project},
    files::Action::{self, *},
    Studio,
};
use eframe::egui::*;
use std::{
    fmt::Write as _,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
use wl_studio::circuit::{Graph, Input, Kind, Output};

#[derive(Default)]
pub struct Panel {
    pub canvas: canvas::Canvas,
    scope: scope::Scope,
    playback: playback::Playback,
    noise: noise::Noise,
    run: Simulation,
    notice: Option<(String, Instant)>,
    hide_library: Option<bool>,
    hide_properties: bool,
    pub expanded: bool,
    pub timeline: bool,
    fft: bool,
    spectrum: spectrum::Spectrum,
    stream: Option<live::Live>,
    hide_scope: bool,
    split: Option<f32>,
}

#[derive(Default)]
struct Simulation {
    number: u64,
    submitted: Option<(Design, Graph)>,
    worker: Option<Worker>,
    result: Option<Output>,
    message: String,
    time: Duration,
    stages: Vec<(String, Duration)>,
    finished: Option<Instant>,
}
enum Event {
    Stage(String, Duration),
    Finish(Result<Box<Output>, String>, Duration),
}
struct Worker {
    rx: mpsc::Receiver<Event>,
    cancel: Arc<AtomicBool>,
    start: Instant,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Panel {
    pub fn reset_graph(&mut self) {
        let number = self.run.number;
        *self = Self::default();
        self.run.number = number;
    }
    pub fn current<'a>(&'a self, project: &Project) -> Option<&'a Output> {
        self.run.current(project)
    }
    pub(super) fn has_result(&self) -> bool {
        self.run.result.is_some()
    }
    pub(super) fn matches(&self, doc: &Project) -> bool {
        self.run.matches(doc)
    }
    pub fn running(&self) -> bool {
        self.run.worker.is_some()
    }
    pub fn cancel(&self) {
        if let Some(w) = &self.run.worker {
            w.cancel.store(true, Ordering::Relaxed);
        }
    }
    pub fn notice(&mut self, text: String) {
        self.notice = Some((text, Instant::now()));
    }
    fn select_device(&mut self, graph: &Graph) {
        self.canvas.selected = graph
            .parts
            .iter()
            .find(|p| {
                if graph.is_mna() {
                    p.kind.is_switch()
                } else if graph.is_dab() {
                    p.kind == Kind::Transformer
                } else {
                    p.kind == Kind::Capacitor
                }
            })
            .or_else(|| graph.parts.first())
            .map(|p| p.id);
    }
}

impl Simulation {
    // Layout changes invalidate the saved document but not the electrical results.
    fn matches(&self, doc: &Project) -> bool {
        let Some((design, old)) = &self.submitted else {
            return false;
        };
        let graph = &doc.circuit;
        let dab = graph.is_dab();
        graph.wires == old.wires
            && graph.pwm == old.pwm
            && graph.parts.len() == old.parts.len()
            && graph.parts.iter().zip(&old.parts).all(|(a, b)| {
                a.id == b.id
                    && a.kind == b.kind
                    && a.value == b.value
                    && a.gate == b.gate
                    && a.phase_deg == b.phase_deg
            })
            && if dab {
                graph.manual_phase == old.manual_phase
                    && (!graph.manual_phase || graph.phase_deg == old.phase_deg)
                    && *design == doc.design
            } else {
                graph.duration_us == old.duration_us
                    && (!graph.parts.iter().any(|p| p.kind == Kind::Transformer)
                        || *design == doc.design)
            }
    }
    fn current(&self, doc: &Project) -> Option<&Output> {
        self.result.as_ref().filter(|_| self.matches(doc))
    }
    fn elapsed(&self) -> Duration {
        self.worker
            .as_ref()
            .map_or(self.time, |w| w.start.elapsed())
    }
}

pub(crate) fn request(doc: &Project) -> Input {
    Input {
        schema: "wl.circuit.v1".into(),
        graph: doc.circuit.clone(),
        window: doc.design.window(),
    }
}

impl Studio {
    pub fn circuit_export(&self, action: Action) -> Result<Vec<u8>, String> {
        self.doc.circuit.validate()?;
        if action == CircuitInput {
            self.doc.circuit.check()?;
            return serde_json::to_vec_pretty(&request(&self.doc)).map_err(|e| e.to_string());
        }
        let o = self
            .circuit
            .run
            .current(&self.doc)
            .ok_or("请先仿真当前电路")?;
        match action {
            CircuitOutput => serde_json::to_vec_pretty(o).map_err(|e| e.to_string()),
            MeasurementCsv => self.circuit.noise.csv(self.doc.measurement),
            SpectrumCsv => self.circuit.spectrum.csv(),
            LiveCsv => self
                .circuit
                .stream
                .as_ref()
                .ok_or("请先开始连续采集")?
                .csv(self.circuit.noise.signal(o)),
            CircuitCsv => {
                let mut csv = String::from(if o.mode == "DAB" {
                    "schema,source,mode,status,time_us,primary_a,bridge_primary_v,bridge_secondary_referred_v\n"
                } else if o.mode == "MNA" {
                    "schema,source,mode,status,time_us,current_a,voltage1_v,voltage2_v\n"
                } else {
                    "schema,source,mode,status,time_us,series_a,source_v,capacitor_v\n"
                });
                for [t, i, v1, v2] in &o.trace {
                    writeln!(
                        csv,
                        "wl.circuit-waveforms.v1,simulation,{},{},{t},{i},{v1},{v2}",
                        o.mode, o.status
                    )
                    .unwrap();
                }
                Ok(csv.into_bytes())
            }
            _ => Err("未知电路导出格式".into()),
        }
    }

    pub fn open_circuit(&mut self, ctx: &Context) {
        self.doc.operating_view = false;
        self.doc.overview = false;
        self.doc.circuit_mode = true;
        self.doc.ac_mode = false;
        self.tasks.open = false;
        if self.doc.circuit.parts.is_empty() {
            self.circuit.hide_library = Some(false);
            self.circuit.expanded = false;
            return;
        }
        if self.circuit.run.submitted.is_none() && self.circuit.canvas.selected.is_none() {
            self.circuit.select_device(&self.doc.circuit);
        }
        // An unfinished drawing is a valid project. Reopening one should
        // never produce a failed simulation that the user didn't request.
        if !self.circuit.run.matches(&self.doc)
            && !self.circuit.running()
            && self.doc.circuit.check().is_ok()
        {
            self.start_circuit(ctx);
        }
    }
    pub fn start_circuit(&mut self, ctx: &Context) {
        if self.circuit.running() {
            return;
        }
        if self.doc.circuit.parts.is_empty() {
            self.circuit.hide_library = Some(false);
            self.circuit.expanded = false;
            self.circuit.notice("请先添加元件，或选择电路模板".into());
            return;
        }
        self.error.clear();
        self.circuit.notice = None;
        self.circuit.hide_scope = false;
        self.circuit.timeline = false;
        self.circuit.fft = false;
        self.circuit.stream = None;
        self.circuit.spectrum.invalidate();
        self.circuit.scope = Default::default();
        self.circuit.noise.invalidate();
        self.circuit.playback.restart(self.smoke.is_none());
        let graph = &self.doc.circuit;
        let number = self.circuit.run.number + 1;
        let mut run = Simulation {
            submitted: Some((self.doc.design, graph.clone())),
            number,
            message: "检查电路".into(),
            ..Default::default()
        };
        if let Err(e) = graph.validate().and_then(|_| graph.check()).and_then(|_| {
            if graph.parts.iter().any(|p| p.kind == Kind::Transformer) {
                self.doc.design.check()
            } else {
                Ok(())
            }
        }) {
            self.log(format!("电路 #{number:03}    {e}"));
            run.message = e;
            self.circuit.run = run;
            return;
        }
        let input = request(&self.doc);
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let start = Instant::now();
        run.worker = Some(Worker {
            rx,
            cancel: cancel.clone(),
            start,
        });
        self.circuit.run = run;
        self.log(format!(
            "电路 #{number:03}    {} 个元件    {} 条导线",
            graph.parts.len(),
            graph.wires.len()
        ));
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = input.solve(|stage| {
                if cancel.load(Ordering::Relaxed) {
                    return false;
                }
                if !stage.is_empty() {
                    if tx
                        .send(Event::Stage(stage.to_string(), start.elapsed()))
                        .is_err()
                    {
                        return false;
                    }
                    ctx.request_repaint();
                }
                true
            });
            let _ = tx.send(Event::Finish(result.map(Box::new), start.elapsed()));
            ctx.request_repaint();
        });
    }
    pub fn poll_circuit(&mut self) {
        if !self.doc.circuit_mode || self.doc.overview || self.doc.operating_view || self.tasks.open
        {
            self.circuit.stream = None;
        }
        let run = &mut self.circuit.run;
        while let Some(worker) = &run.worker {
            let msg = match worker.rx.try_recv() {
                Ok(event) => event,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Event::Finish(Err("仿真线程中断".into()), worker.start.elapsed())
                }
            };
            match msg {
                Event::Stage(name, t) => {
                    run.message = name.clone();
                    run.stages.push((name, t));
                }
                Event::Finish(result, t) => {
                    let cancelled = worker.cancel.load(Ordering::Relaxed);
                    run.worker = None;
                    run.time = t;
                    run.finished = Some(Instant::now());
                    run.message = if cancelled {
                        "仿真已取消".into()
                    } else {
                        match result {
                            Ok(data) => {
                                let status = if data.status == "PEAK_LIMIT" {
                                    "仿真完成，峰值超限"
                                } else {
                                    "仿真完成"
                                };
                                run.result = Some(*data);
                                status.into()
                            }
                            Err(reason) => reason,
                        }
                    };
                    let note = format!(
                        "电路 #{:03}    {}    {:.2} ms",
                        run.number,
                        run.message,
                        t.as_secs_f64() * 1000.
                    );
                    self.log(note);
                    break;
                }
            }
        }
    }
}
