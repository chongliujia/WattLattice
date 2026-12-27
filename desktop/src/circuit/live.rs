//! Rolling acquisition. The producer blocks on a bounded queue. The UI clock
//! can slow down an acquisition, but can never extrapolate beyond solved data.
use super::{
    noise::Signal,
    trigger::{Trigger, PRETRIGGER},
    *,
};
use crate::theme::*;
use wl_studio::{
    circuit::{measurement::Settings, Frame as Block},
    spectrum::Source,
};

pub(super) struct Live {
    rx: mpsc::Receiver<Result<Block, String>>,
    cancel: Arc<AtomicBool>,
    buffer: Block,
    pub settings: Option<Settings>,
    pub paused: bool,
    span: f64,
    time: f64,
    zoom: usize,
    trigger: Trigger,
    source: Option<Source>,
    // Running extrema per source for stable, independent V/A scales.
    ranges: [[[f64; 4]; 2]; 3],
    last: Option<f64>,
    speed: usize,
    fault: Option<String>,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

const SPEEDS: [f64; 4] = [1., 2., 0.25, 0.5];

impl Live {
    pub fn start(doc: &Project, ctx: &Context) -> Self {
        let settings = doc.measurement;
        let input = request(doc);
        let cancel = Arc::new(AtomicBool::new(false));
        let stopped = cancel.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let running = || !stopped.load(Ordering::Relaxed);
            let mut run = match input.continuous(settings, |_| running()) {
                Ok(run) => run,
                Err(e) => {
                    let _ = tx.send(Err(e));
                    ctx.request_repaint();
                    return;
                }
            };
            while running() {
                let block = run.advance(|_| running());
                let failed = block.is_err();
                if tx.send(block).is_err() {
                    break;
                }
                ctx.request_repaint();
                if failed {
                    break;
                }
            }
        });
        Self {
            rx,
            cancel,
            settings,
            paused: false,
            span: doc.circuit.duration_us,
            time: 0.,
            zoom: 1,
            trigger: Default::default(),
            source: None,
            ranges: Default::default(),
            buffer: Block {
                trace: vec![],
                measured: vec![],
                residual: vec![],
            },
            last: None,
            speed: 0,
            fault: None,
        }
    }

    fn extend(&mut self, next: Block) {
        // Keep the preceding screen and one look-ahead block. The two raw
        // records share the same right-limit sample at the join.
        let cutoff = (next.trace[0][0] - self.span).max(0.);
        let append = |dst: &mut Vec<[f64; 4]>, src: Vec<[f64; 4]>, raw: bool| {
            let keep = dst.partition_point(|p| p[0] < cutoff).saturating_sub(1);
            dst.drain(..keep);
            if raw && !dst.is_empty() {
                dst.pop();
            }
            dst.extend(src);
        };
        for (bounds, rows) in
            self.ranges
                .iter_mut()
                .zip([&next.trace, &next.measured, &next.residual])
        {
            for row in rows {
                for (i, &v) in row.iter().enumerate().skip(1) {
                    bounds[0][i] = bounds[0][i].min(v);
                    bounds[1][i] = bounds[1][i].max(v);
                }
            }
        }
        append(&mut self.buffer.trace, next.trace, true);
        append(&mut self.buffer.measured, next.measured, false);
        append(&mut self.buffer.residual, next.residual, false);
    }

    fn width(&self) -> f64 {
        self.span / self.zoom as f64
    }

    fn advance(&mut self, now: f64) {
        if self.paused || self.fault.is_some() {
            self.last = None;
            return;
        }
        let dt = (now - self.last.replace(now).unwrap_or(now)).clamp(0., 0.1);
        let target = self.time + dt * self.width() * SPEEDS[self.speed] / 5.;
        if self.buffer.trace.last().is_none_or(|p| p[0] < target) {
            match self.rx.try_recv() {
                Ok(Ok(frame)) => self.extend(frame),
                Ok(Err(e)) => self.fault = Some(e),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.fault = Some("连续仿真线程中断".into())
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(end) = self.buffer.trace.last() {
            self.time = target.min(end[0]);
        }
    }

    fn rows(buffer: &Block, source: Source) -> &[[f64; 4]] {
        match source {
            Source::Simulation => &buffer.trace,
            Source::Synthetic => &buffer.measured,
            Source::Residual => &buffer.residual,
        }
    }

    pub fn visible(&self, source: Source) -> &[[f64; 4]] {
        let rows = Self::rows(&self.buffer, source);
        let begin = rows.partition_point(|r| r[0] < self.time - self.width());
        let end = rows.partition_point(|r| r[0] <= self.time);
        &rows[begin..end]
    }

    fn capture(&self, source: Source) -> Option<(f64, &[[f64; 4]])> {
        self.trigger
            .window()
            .filter(|_| self.source == Some(source))
    }

    pub fn can_export(&self, source: Source) -> bool {
        self.fault.is_none()
            && if self.trigger.enabled {
                self.capture(source).is_some()
            } else {
                !self.visible(source).is_empty()
            }
    }

    pub fn csv(&self, signal: Signal<'_>) -> Result<Vec<u8>, String> {
        let samples = if self.trigger.enabled {
            self.capture(signal.source).ok_or("等待完整触发窗口")?.1
        } else {
            self.visible(signal.source)
        };
        if samples.is_empty() {
            return Err("尚未采集到数据".into());
        }
        let mut text=String::from("schema,source,time_us,current_a,voltage1_v,voltage2_v,current_channel,voltage1_channel,voltage2_channel,seed\n");
        let [a, b, c] = signal.channels;
        let seed = self
            .settings
            .filter(|_| signal.source != Source::Simulation)
            .map(|s| s.seed.to_string())
            .unwrap_or_default();
        for [t, i, v, w] in samples {
            writeln!(
                text,
                "wl.scope-stream.v1,{},{t},{i},{v},{w},{a},{b},{c},{seed}",
                signal.source.as_str()
            )
            .unwrap();
        }
        Ok(text.into_bytes())
    }

    pub fn controls(&mut self, ui: &mut Ui, rect: Rect, keys: bool, signal: Signal<'_>) {
        if self.fault.is_none() {
            self.advance(ui.input(|i| i.time));
        }
        let mut bar = ui.new_child(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        bar.set_clip_rect(rect);
        bar.spacing_mut().item_spacing.x = 4.;
        bar.spacing_mut().button_padding.x = 5.;
        let label = if self.paused { "继续" } else { "暂停" };
        if bar
            .add(
                Button::new(RichText::new(crate::i18n::tr(label)).color(WHITE))
                    .fill(TEAL)
                    .min_size(vec2(45., 24.)),
            )
            .clicked()
            || (keys && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space)))
        {
            self.paused = !self.paused;
            self.last = None;
        }
        let width = bar.available_width();
        let compact = width < 135.;
        let source = signal.source;
        self.trigger.menu(&mut bar, signal, compact);
        if bar.available_width() > 56.
            && bar
                .button(crate::i18n::tr(format!("{}×", SPEEDS[self.speed])))
                .on_hover_text(crate::i18n::tr("切换连续采集的显示速度"))
                .clicked()
        {
            self.speed = (self.speed + 1) % SPEEDS.len();
        }
        if bar.available_width() > 116. {
            let title = |w: f64| {
                if w < 1. {
                    format!("{:.2} ns", w * 1000.)
                } else {
                    format!("{w:.2} µs")
                }
            };
            ComboBox::from_id_salt("rolling-span")
                .width(105.)
                .selected_text(crate::i18n::tr(title(self.width())))
                .show_ui(&mut bar, |ui| {
                    for divisor in [1, 2, 5, 10, 20, 50, 100] {
                        if divisor != 1
                            && self
                                .settings
                                .is_some_and(|s| s.sample_mhz * self.span / (divisor as f64) < 2.)
                        {
                            break;
                        }
                        ui.selectable_value(
                            &mut self.zoom,
                            divisor,
                            crate::i18n::tr(title(self.span / divisor as f64)),
                        );
                    }
                })
                .response
                .on_hover_text(crate::i18n::tr(
                    "选择一屏的时间跨度。1× 下每屏约 5 秒，仿真步长和测量采样率保持不变。",
                ));
        }
        self.source = Some(source);
        let span = self.width();
        self.trigger
            .update(Self::rows(&self.buffer, source), self.time, span, source);
        if bar.available_width() > 90. {
            let (status, color) = if self.paused {
                ("采集已暂停", MUTED)
            } else if !self.trigger.enabled {
                ("持续积分", TEAL)
            } else if self.trigger.window().is_none() {
                ("等待触发", WARN)
            } else {
                ("已触发", TEAL)
            };
            bar.colored_label(color, crate::i18n::tr(status));
        }
        if !self.paused && self.fault.is_none() {
            ui.ctx().request_repaint_after(Duration::from_millis(15));
        }
    }
    pub fn view(
        &self,
        ui: &mut Ui,
        rect: Rect,
        out: &Output,
        signal: Signal<'_>,
        scope: &mut scope::Scope,
    ) -> Option<[f64; 4]> {
        if let Some(msg) = &self.fault {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                crate::i18n::tr(msg),
                FontId::proportional(13.),
                WARN,
            );
            return None;
        }
        let capture = self.capture(signal.source);
        let rows = capture.map_or_else(|| self.visible(signal.source), |(_, r)| r);
        if rows.is_empty() {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                crate::i18n::tr("等待首批样本"),
                FontId::proportional(13.),
                MUTED,
            );
            return None;
        }
        let span = self.width();
        let start = capture.map_or_else(
            || (self.time - span).max(0.),
            |(time, _)| time - span * PRETRIGGER,
        );
        let reference = &self.ranges[match signal.source {
            Source::Simulation => 0,
            Source::Synthetic => 1,
            Source::Residual => 2,
        }];
        let t = scope.rolling(
            ui,
            rect,
            out,
            scope::Screen {
                rows,
                reference,
                start,
                span,
                paused: self.paused,
                trigger: &self.trigger,
            },
        );
        // A long-held trigger can predate the circular buffer. Its time
        // still drives the gate model, even after the original block expires.
        Some(scope::read(
            if capture.is_some() {
                rows
            } else {
                &self.buffer.trace
            },
            t,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_samples_do_not_scroll_and_zoom_exports_only_visible_rows() {
        let ctx = Context::default();
        let mut doc = Project::default();
        doc.circuit = Graph::inverter();
        doc.measurement = Some(Settings::default());
        let mut live = Live::start(&doc, &ctx);
        let mut noise = noise::Noise::default();
        let out = request(&doc).solve(|_| true).unwrap();
        noise.sync(&out, doc.measurement);
        let fetch = |live: &mut Live| {
            let frame = live
                .rx
                .recv_timeout(Duration::from_secs(10))
                .unwrap()
                .unwrap();
            live.extend(frame);
        };
        fetch(&mut live);
        live.advance(0.);
        live.advance(0.1);
        assert_eq!(live.time, 6.);
        let source = Source::Synthetic;
        assert_eq!(live.visible(source).len(), 121);
        assert_eq!(live.visible(source).last().unwrap()[0], 6.);
        let csv = || live.csv(noise.signal(&out)).unwrap();
        let saved = csv();
        assert_eq!(saved.iter().filter(|&&b| b == b'\n').count(), 122);
        live.paused = true;
        live.advance(120.);
        assert_eq!(saved, live.csv(noise.signal(&out)).unwrap());
        live.paused = false;
        live.advance(240.);
        assert_eq!(live.time, 6.);
        for k in 1..=5 {
            fetch(&mut live);
            live.time = k as f64 * live.span + 1.;
            let shown = live.visible(source);
            assert_eq!(shown.len(), 6001);
            assert_eq!(shown[0][0], live.time - live.span);
            assert_eq!(shown.last().unwrap()[0], live.time);
            assert!(live.buffer.measured.len() <= 12002);
            let raw = live.visible(Source::Simulation);
            assert!(raw.windows(2).all(|p| p[0][0] <= p[1][0]));
            assert!(raw.windows(3).all(|p| p[0][0] < p[2][0]));
        }
        live.zoom = 10;
        assert_eq!(live.visible(source).len(), 601);
        let csv = live.csv(noise.signal(&out)).unwrap();
        assert_eq!(csv.iter().filter(|&&b| b == b'\n').count(), 602);
        let cancelled = live.cancel.clone();
        drop(live);
        assert!(cancelled.load(Ordering::Relaxed));
    }
}
