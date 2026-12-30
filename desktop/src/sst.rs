//! Standalone, editable system inputs. Copying a transformer's parameters
//! is explicit so changing a separate circuit never changes a saved study.
mod field;
#[cfg(test)]
mod tests;
mod transfer;
mod view;
pub(crate) use view::LayoutSettings;

use crate::{
    files::Action::{self, *},
    i18n::tr,
    Studio,
};
use eframe::egui::*;
use std::{
    fmt::Write,
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
use wl_studio::sst::{Input, Output};

struct Job {
    progress: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<Output, String>>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(super) struct Panel {
    state: view::State,
    submitted: Option<Input>,
    output: Option<Output>,
    job: Option<Job>,
    transfer: Option<transfer::Preview>,
    error: String,
    notice: Option<(String, Instant)>,
}

impl Panel {
    pub fn running(&self) -> bool {
        self.job.is_some()
    }
    pub fn importing(&self) -> bool {
        self.transfer.is_some()
    }
    #[cfg(feature = "walkthrough")]
    pub fn preview_busy(&self) -> bool {
        self.transfer.as_ref().is_some_and(|t| t.busy()) || self.state.field_busy()
    }
    pub fn written(&mut self, path: &Path) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        self.notice = Some((format!("已写入 {name}"), Instant::now()));
    }
    pub fn sync_input(&mut self, input: Option<&Input>) {
        if self
            .submitted
            .as_ref()
            .is_some_and(|old| old != &input.cloned().unwrap_or_default())
        {
            self.job = None;
            self.error.clear();
            self.notice = None;
        }
    }
    pub(super) fn current(&self, input: &Input) -> Option<&Output> {
        self.output
            .as_ref()
            .filter(|_| self.submitted.as_ref() == Some(input))
    }
    fn start(&mut self, ctx: &Context, input: Input) {
        self.error.clear();
        self.notice = None;
        self.output = None;
        self.submitted = Some(input.clone());
        if let Err(err) = input.validate() {
            self.error = err;
            return;
        }
        let (tx, rx) = mpsc::channel();
        let progress = Arc::new(AtomicUsize::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        self.job = Some(Job {
            progress: progress.clone(),
            cancel: cancel.clone(),
            rx,
        });
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = input.solve(|n, total| {
                progress.store(1000 * n / total.max(1), Ordering::Relaxed);
                !cancel.load(Ordering::Relaxed)
            });
            if tx.send(result).is_ok() {
                ctx.request_repaint();
            }
        });
    }
    pub fn poll(&mut self) {
        let Some(job) = &self.job else { return };
        let result = match job.rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("SST 求解线程意外中断".into()),
        };
        self.job = None;
        match result {
            Ok(output) => self.output = Some(output),
            Err(e) => self.error = e,
        }
    }
}

fn csv(out: &Output) -> Vec<u8> {
    let mut lines = String::from(concat!(
        "time_ms,grid_v,grid_a,link_v,output_v,phase_deg,dab_peak_a,dab_rms_a,",
        "dab_kw,load_kw,afe_modulation,afe_limited,dab_limited,grid_kw,dab_input_kw,loss_kw"
    ));
    if out.switching.is_some() {
        lines.push_str(",primary_end_a");
    }
    lines.push('\n');
    for (index, s) in out.samples.iter().enumerate() {
        write!(
            lines,
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            s.time_ms,
            s.grid_v,
            s.grid_a,
            s.link_v,
            s.output_v,
            s.phase_deg,
            s.dab_peak_a,
            s.dab_rms_a,
            s.dab_kw,
            s.load_kw,
            s.afe_modulation,
            s.afe_limited,
            s.dab_limited,
            s.grid_kw,
            s.dab_input_kw,
            s.loss_kw
        )
        .unwrap();
        if let Some(report) = &out.switching {
            write!(lines, ",{}", report.primary_a[index]).unwrap();
        }
        lines.push('\n');
    }
    lines.into_bytes()
}

impl Studio {
    pub(super) fn open_sst(&mut self, ctx: &Context) {
        let input = self.doc.sst.clone().unwrap_or_default();
        if self.sst.submitted.is_none() && input.switching.is_some() {
            self.sst.state.open_editor();
        }
        if !self.sst.running() && self.sst.current(&input).is_none() {
            self.sst.start(ctx, input);
        }
    }
    pub(super) fn run_sst(&mut self, ctx: &Context) {
        if self.sst.running() {
            self.sst.job = None;
            self.sst.error = "SST 仿真已取消".into();
        } else {
            self.sst
                .start(ctx, self.doc.sst.clone().unwrap_or_default());
        }
    }
    pub(super) fn sst_export(&self, action: Action) -> Result<Vec<u8>, String> {
        let input = self.doc.sst.clone().unwrap_or_default();
        input.validate()?;
        match action {
            SstJson => serde_json::to_vec_pretty(&input).map_err(|e| e.to_string()),
            SstField => {
                let out = self
                    .sst
                    .current(&input)
                    .ok_or("请先按 F5 求解当前 SST 工况。")?;
                self.sst.state.field_csv(&self.doc, &input, out)
            }
            SstEdges | SstDevices => self.sst.state.detail_csv(
                action,
                &input,
                self.sst
                    .current(&input)
                    .ok_or("请先按 F5 求解当前 SST 工况。")?,
            ),
            SstCsv => self
                .sst
                .current(&input)
                .map(csv)
                .ok_or_else(|| "请先按 F5 求解当前 SST 工况。".into()),
            _ => Err("Invalid SST export".into()),
        }
    }
    pub(super) fn show_sst(&mut self, ui: &mut Ui) {
        let prev = self.edit();
        let mut input = self.doc.sst.clone().unwrap_or_default();
        let busy = self
            .sst
            .job
            .as_ref()
            .map(|j| j.progress.load(Ordering::Relaxed) as f32 / 1000.);
        if busy.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(25));
        }
        let current = self
            .sst
            .output
            .as_ref()
            .filter(|_| self.sst.submitted.as_ref() == Some(&input));
        let old = input.clone();
        let error = if self.error.is_empty() {
            &self.sst.error
        } else {
            &self.error
        };
        if ui.input(|i| i.pointer.any_click()) {
            self.sst.notice = None;
        }
        self.sst.state.notice = self.sst.notice.as_ref().and_then(|(msg, at)| {
            let time = Duration::from_secs(3).checked_sub(at.elapsed())?;
            ui.ctx().request_repaint_after(time);
            Some(tr(msg))
        });
        self.sst.state.set_layout(self.doc.sst_layout.as_ref());
        let command = view::show(
            ui,
            (&self.icons, &self.doc),
            &mut input,
            current,
            busy,
            error,
            &mut self.sst.state,
        );
        self.doc.sst_layout = self.sst.state.layout();
        if old != input {
            self.sst.sync_input(Some(&input));
            if old.switching.is_some() != input.switching.is_some() {
                self.doc.sst_inactive = old.switching;
            }
            self.doc.sst = Some(input);
            self.sst.error.clear();
            ui.ctx().request_repaint();
        }
        self.record_edit(prev, ui.input(|i| i.pointer.primary_down()));
        if self.sst.importing() {
            self.sst_transfer_dialog(ui.ctx());
        } else if let Some(action) = command {
            self.perform(action, ui.ctx());
        } else if !ui.ctx().wants_keyboard_input()
            && self.browser.is_none()
            && self.pending.is_none()
            && !self.help
            && self.search.is_none()
            && !Popup::is_any_open(ui.ctx())
            && ui.input(|i| i.key_pressed(Key::Escape))
        {
            self.perform(Overview, ui.ctx());
        }
    }
}
