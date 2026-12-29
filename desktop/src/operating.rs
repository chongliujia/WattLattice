//! Project-specific DAB sweeps. The magnetic benchmark uses a separate fixed dataset.
mod archive;
mod foil;
mod plot;
#[cfg(test)]
mod tests;
mod ui;
mod zvs;

use crate::{
    design::Project,
    files::Action::{self, *},
    Studio,
};
use eframe::egui::Context;
use serde::{Deserialize, Serialize};
use std::{
    fmt::Write,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
use wl_studio::circuit::sweep::{Charge, Input, Output, Row};

type Axes = [String; 4];

/// Each mode keeps its own custom axes. With no override the list follows
/// the active electrical point, so just visiting the analysis is not an edit.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    foil: bool,
    power: Option<Axes>,
    phase: Option<Axes>,
    /// Per-switch Cq on each bridge in pF, then dead time in ns. Preserve
    /// incomplete edits like the other axes, but never submit partial values.
    #[serde(skip_serializing_if = "Option::is_none")]
    charge: Option<[String; 3]>,
}
impl Settings {
    pub fn empty(&self) -> bool {
        !self.foil && self.power.is_none() && self.phase.is_none() && self.charge.is_none()
    }
    fn charge(&self) -> Result<Option<Charge>, String> {
        let Some(values) = &self.charge else {
            return Ok(None);
        };
        let parse = |idx: usize, name: &str| {
            values[idx]
                .trim()
                .parse::<f64>()
                .map_err(|_| format!("请填写{name}，或切换为仅判极性"))
        };
        Ok(Some(Charge {
            primary_pf: parse(0, "原边 Cq (pF)")?,
            secondary_pf: parse(1, "副边 Cq (pF)")?,
            dead_ns: parse(2, "死区时间 (ns)")?,
        }))
    }
    fn active(&mut self, phase: bool) -> &mut Option<Axes> {
        if phase {
            &mut self.phase
        } else {
            &mut self.power
        }
    }
    fn axes(&self, doc: &Project) -> Axes {
        let phase = doc.circuit.manual_phase;
        let custom = if phase { &self.phase } else { &self.power };
        custom.clone().unwrap_or_else(|| {
            let [vin, vout, khz, demand] = nominal(doc);
            [
                scaled(vin, &[80, 90, 100, 110, 120], 1., 1e6),
                scaled(vout, &[90, 100, 110], 0.001, 1e6),
                scaled(khz, &[90, 100, 110], 0.001, 10000.),
                if phase {
                    let mut x = vec![-60., -30., 0., 30., 60., demand];
                    x.sort_by(f64::total_cmp);
                    x.dedup();
                    list(&x)
                } else {
                    scaled(demand, &[25, 50, 75, 100, 125, 150], 0.001, 1e6)
                },
            ]
        })
    }
}

fn nominal(doc: &Project) -> [f64; 4] {
    let d = doc.design;
    [
        d.vin,
        d.vout,
        d.khz,
        if doc.circuit.manual_phase {
            doc.circuit.phase_deg
        } else {
            d.kw
        },
    ]
}
fn list(values: &[f64]) -> String {
    values
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}
fn scaled(value: f64, percent: &[u32], min: f64, max: f64) -> String {
    let mut values: Vec<_> = percent
        .iter()
        .map(|&p| {
            if p == 100 {
                value
            } else {
                (value * p as f64 * 10_000.).round() / 1_000_000.
            }
        })
        .filter(|&v| v >= min && v <= max)
        .collect();
    values.dedup();
    list(&values)
}
fn names(phase: bool) -> [&'static str; 4] {
    [
        "输入电压",
        "输出电压",
        "开关频率",
        if phase { "移相角" } else { "目标功率" },
    ]
}
fn parse(text: &str, name: &str) -> Result<Vec<f64>, String> {
    let mut values = Vec::new();
    for token in text
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '，' | ';' | '；'))
        .filter(|x| !x.is_empty())
    {
        let n = token
            .parse::<f64>()
            .map_err(|_| format!("请检查{name}的数值格式"))?;
        if values.len() == 24 {
            return Err(format!("{name}最多输入 24 个值"));
        }
        values.push(n);
    }
    if values.is_empty() {
        return Err(format!("请输入{name}"));
    }
    values.sort_by(f64::total_cmp);
    Ok(values)
}

fn request(doc: &Project) -> Result<Input, String> {
    if !doc.circuit.is_dab() {
        return Err("请先打开 DAB 原理图".into());
    }
    doc.design.check()?;

    let phase = doc.circuit.manual_phase;
    let a = doc.sweep_settings.axes(doc);
    let n = names(phase);
    let foil = if doc.sweep_settings.foil && !phase {
        let w = doc.design.winding;
        use wl_studio::winding::Conductor;
        if w.primary != Conductor::Foil || w.secondary != Conductor::Foil {
            return Err("铜损扫描要求原副边均为铜箔".into());
        }
        Some(wl_studio::ac::Settings {
            dab: true,
            coupled: true,
            ..doc.ac
        })
    } else {
        None
    };
    let input = Input {
        foil,
        schema: "wl.dab-sweep.v1".into(),
        circuit: crate::circuit::request(doc),
        vin_v: parse(&a[0], n[0])?,
        vout_v: parse(&a[1], n[1])?,
        frequency_khz: parse(&a[2], n[2])?,
        demand: parse(&a[3], n[3])?,
        charge: doc.sweep_settings.charge()?,
    };
    input.validate()?;
    Ok(input)
}
fn count(input: &Input) -> usize {
    input.vin_v.len() * input.vout_v.len() * input.frequency_khz.len() * input.demand.len()
}

fn csv(output: &Output) -> Vec<u8> {
    let mut text = String::from(concat!(
        "schema,source,mode,vin_v,vout_v,frequency_khz,target_kw,requested_phase_deg,ratio,leakage_uh,series_uh,resistance_mohm,peak_limit_a,status,phase_deg,peak_a,margin_a,rms_a,pout_w,pin_w,p90_w,",
        "primary_pf,secondary_pf,dead_ns,zvs_primary_a,zvs_secondary_a,zvs_primary_min_a,zvs_secondary_min_a,zvs_primary_ok,zvs_secondary_ok,zvs_overlap"
    ));
    if output.foil.is_some() {
        text.push_str(",temperature_c,max_order,foil_status,foil_phase_deg,foil_peak_a,foil_rms_a,foil_copper_w,foil_pin_w,foil_pout_w,foil_external_w,foil_balance_w,peak_limit_sensitive");
    }
    text.push('\n');
    let optional = |v: Option<f64>| v.map(|x| x.to_string()).unwrap_or_default();
    let params = output.charge.map_or_else(
        || ",,".into(),
        |q| format!("{},{},{}", q.primary_pf, q.secondary_pf, q.dead_ns),
    );
    let schema = &output.schema;
    for r in &output.rows {
        let (mode, kw, phase) = if output.manual_phase {
            ("PHASE", None, Some(r.demand))
        } else {
            ("POWER", Some(r.demand), None)
        };
        write!(text,"{schema},simulation,{mode},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{params},",
            r.vin_v,r.vout_v,r.frequency_khz,optional(kw),optional(phase),output.ratio,output.leakage_uh,output.series_uh,output.resistance_mohm,
            output.peak_limit_a,r.status,optional(r.phase_deg),optional(r.peak_a),optional(r.peak_a.map(|a|output.peak_limit_a-a)),
            optional(r.rms_a),optional(r.pout_w),optional(r.pin_w),r.p90_w).unwrap();
        if let Some(z) = r.zvs {
            write!(
                text,
                "{},{},{},{},{},{},{}",
                z.primary_a,
                z.secondary_a,
                z.primary_min_a,
                z.secondary_min_a,
                z.primary_ok,
                z.secondary_ok,
                z.overlap
            )
            .unwrap();
        } else {
            text.push_str(",,,,,,");
        }
        if let Some(foil) = output.foil {
            write!(text, ",{},{},", foil.temperature_c, foil.max_order).unwrap();
            if let Some(p) = r.foil {
                let status = if p.peak_a > output.peak_limit_a {
                    "BAND_PEAK_LIMIT"
                } else {
                    "BAND_LIMITED"
                };
                write!(
                    text,
                    "{status},{},{},{},{},{},{},{},{},{}",
                    p.phase_deg,
                    p.peak_a,
                    p.rms_a,
                    p.copper_w,
                    p.pin_w,
                    p.pout_w,
                    p.external_w,
                    p.balance_w,
                    p.peak_limit_sensitive
                )
                .unwrap();
            } else {
                text.push_str("UNREACHABLE,,,,,,,,,");
            }
        }
        text.push('\n');
    }
    text.into_bytes()
}

struct Worker {
    cancel: Arc<AtomicBool>,
    done: Arc<AtomicUsize>,
    field: Arc<AtomicUsize>,
    receive: mpsc::Receiver<Result<Output, String>>,
    start: Instant,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub struct Panel {
    archive: archive::Dialog,
    input: Option<Input>,
    result: Option<Output>,
    worker: Option<Worker>,
    duration: Duration,
    error: String,
    view: View,
    from_ac: bool,
    note: Option<(String, Instant)>,
}
#[derive(Default)]
struct View {
    selected: usize,
    table: bool,
    filter: usize,
    margin: bool,
    zvs: bool,
    foil: bool,
    // Comparing against the polarity model should not force retyping Cq.
    last_charge: [String; 3],
    locate: bool,
}

impl View {
    fn select(&mut self, index: usize) {
        self.selected = index;
        self.locate = true;
        self.table = false;
    }
}

fn nearest(values: &[f64], target: f64) -> usize {
    values
        .iter()
        .enumerate()
        .min_by(|(_, x), (_, y)| (*x - target).abs().total_cmp(&(*y - target).abs()))
        .unwrap()
        .0
}
fn index(i: &Input, vin: usize, vout: usize, freq: usize, demand: usize) -> usize {
    ((vin * i.vout_v.len() + vout) * i.frequency_khz.len() + freq) * i.demand.len() + demand
}
fn position(i: &Input, k: usize) -> [usize; 4] {
    let n = i.demand.len();
    let f = i.frequency_khz.len();
    let v = i.vout_v.len();
    [k / n / f / v, k / n / f % v, k / n % f, k % n]
}
impl Panel {
    pub fn running(&self) -> bool {
        self.worker.is_some()
    }
    pub fn notice(&mut self, msg: String) {
        self.note = Some((msg, Instant::now()));
    }
    fn cancel(&mut self) {
        if let Some(worker) = self.worker.take() {
            drop(worker);
            self.error = "扫描已取消".into();
        }
    }
    fn current(&self, i: &Input) -> Option<&Output> {
        self.result
            .as_ref()
            .filter(|_| self.input.as_ref() == Some(i))
    }
    fn start(&mut self, doc: &Project, ctx: &Context) {
        self.cancel();
        self.note = None;
        self.result = None;
        self.error.clear();
        self.view.filter = 0;
        self.view.locate = true;
        let i = match request(doc) {
            Ok(i) => i,
            Err(e) => {
                self.input = None;
                self.error = e;
                return;
            }
        };
        let [v, w, f, d] = nominal(doc);
        self.view.selected = index(
            &i,
            nearest(&i.vin_v, v),
            nearest(&i.vout_v, w),
            nearest(&i.frequency_khz, f),
            nearest(&i.demand, d),
        );
        if i.foil.is_none() {
            self.view.foil = false;
        } else if self.input.as_ref().is_none_or(|prev| prev.foil.is_none()) {
            self.view.foil = true;
            self.view.zvs = false;
        }
        self.input = Some(i.clone());
        let (tx, receive) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicUsize::new(0));
        let field = Arc::new(AtomicUsize::new(0));
        self.worker = Some(Worker {
            field: field.clone(),
            cancel: cancel.clone(),
            done: done.clone(),
            receive,
            start: Instant::now(),
        });
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let outcome = i.solve_with_stage(|n, _, freq| {
                field.store(freq, Ordering::Relaxed);
                done.store(n, Ordering::Relaxed);
                !cancel.load(Ordering::Relaxed)
            });
            if tx.send(outcome).is_ok() {
                ctx.request_repaint();
            }
        });
    }
    pub fn poll(&mut self) {
        let Some(worker) = &self.worker else {
            return;
        };
        let result = match worker.receive.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("工况扫描线程中断".into()),
        };
        self.duration = worker.start.elapsed();
        self.worker = None;
        match result {
            Ok(out) => self.result = Some(out),
            Err(e) => self.error = e,
        }
    }
}

impl Studio {
    pub(super) fn open_foil_sweep(&mut self, ctx: &Context) {
        let old = self.edit();
        self.doc.sweep_settings.foil = true;
        self.record_edit(old, false);
        self.operating.view.foil = true;
        self.operating.view.zvs = false;
        self.perform(Operating, ctx);
        self.operating.from_ac = true;
    }
    pub fn open_operating(&mut self, ctx: &Context) {
        self.operating.from_ac = false;
        self.doc.operating_view = true;
        self.circuit.canvas.cancel();
        self.error.clear();
        if !self.operating.running()
            && request(&self.doc)
                .ok()
                .as_ref()
                .and_then(|i| self.operating.current(i))
                .is_none()
        {
            self.start_operating(ctx);
        }
    }
    pub fn start_operating(&mut self, ctx: &Context) {
        self.error.clear();
        self.operating.start(&self.doc, ctx);
    }
    pub fn operating_export(&self, action: Action) -> Result<Vec<u8>, String> {
        let i = request(&self.doc)?;
        match action {
            OperatingJson => serde_json::to_vec_pretty(&i).map_err(|e| e.to_string()),
            OperatingCsv => self
                .operating
                .current(&i)
                .map(csv)
                .ok_or("请先扫描当前工况".into()),
            _ => Err("未知扫描导出格式".into()),
        }
    }
    fn apply_operating(&mut self, ctx: &Context) -> Result<(), String> {
        if self.circuit.running() {
            return Err("请等待当前电路仿真完成".into());
        }
        let i = request(&self.doc)?;
        let r = self
            .operating
            .current(&i)
            .and_then(|o| o.rows.get(self.operating.view.selected))
            .ok_or("工况已更改，请重新扫描")?;
        let foil = self.operating.view.foil && i.foil.is_some();
        if foil && r.foil.is_none() {
            return Err("此功率在所选谐波下不可达".into());
        }
        if !foil && r.phase_deg.is_none() {
            return Err("未找到可用移相角，无法应用到电路".into());
        }
        let old = self.edit();
        let phase = self.doc.circuit.manual_phase;
        if nominal(&self.doc) != [r.vin_v, r.vout_v, r.frequency_khz, r.demand] {
            // Keep the sampled axes when the user changes the nominal point.
            let axes = self.doc.sweep_settings.axes(&self.doc);
            *self.doc.sweep_settings.active(phase) = Some(axes);
            let d = &mut self.doc.design;
            d.vin = r.vin_v;
            d.vout = r.vout_v;
            d.khz = r.frequency_khz;
            if phase {
                self.doc.circuit.phase_deg = r.demand;
            } else {
                d.kw = r.demand;
            }
        }
        if foil {
            self.doc.ac.dab = true;
            self.doc.ac.coupled = true;
            // The grid uses the fixed copper temperature from the AC settings.
            self.doc.thermal = None;
            if let Some(field) = &mut self.doc.heat {
                field.feedback = false;
                field.transient = None;
                field.assembly = None;
            }
        }
        self.record_edit(old, false);
        self.perform(if foil { AcLoss } else { Circuit }, ctx);
        if foil && !self.ac.running() && self.ac.current(&self.doc).is_none() {
            self.start_ac(ctx);
        }
        Ok(())
    }
}
