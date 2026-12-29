//! A draft has at most one live FEM preview. A changed key immediately
//! discards the previous result, including while waiting for typing to stop.
use eframe::egui::Context;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
        Arc,
    },
    time::{Duration, Instant},
};

struct Worker<T> {
    cancel: Arc<AtomicBool>,
    result: Receiver<Result<T, String>>,
}
impl<T> Drop for Worker<T> {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

enum Stage<T> {
    Waiting(Instant),
    Running(Worker<T>),
    Done(Result<T, String>),
}

pub(crate) struct Check<K, T>(Option<(K, Stage<T>)>);

impl<K, T> Default for Check<K, T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<K: Copy + PartialEq, T: Send + 'static> Check<K, T> {
    pub fn busy(&self) -> bool {
        matches!(self.0, Some((_, Stage::Waiting(_) | Stage::Running(_))))
    }

    pub fn clear(&mut self) {
        self.0 = None;
    }

    pub fn result(&self, key: K) -> Option<&Result<T, String>> {
        match &self.0 {
            Some((k, Stage::Done(value))) if *k == key => Some(value),
            _ => None,
        }
    }

    // Only clone the project when actually starting the worker.
    pub fn update<F>(&mut self, ctx: &Context, key: K, editing: bool, prepare: impl FnOnce() -> F)
    where
        F: FnOnce(&dyn Fn() -> bool) -> Result<T, String> + Send + 'static,
    {
        if self.0.as_ref().is_none_or(|(old, _)| *old != key) {
            let delay = if editing {
                Duration::from_millis(160)
            } else {
                Duration::ZERO
            };
            self.0 = Some((key, Stage::Waiting(Instant::now() + delay)));
        }
        let (_, state) = self.0.as_mut().unwrap();
        match state {
            Stage::Waiting(t) => {
                if let Some(delay) = t.checked_duration_since(Instant::now()) {
                    ctx.request_repaint_after(delay);
                    return;
                }
                let compute = prepare();
                let (tx, result) = mpsc::channel();
                let ctx = ctx.clone();
                let cancel = Arc::new(AtomicBool::new(false));
                let flag = cancel.clone();
                std::thread::spawn(move || {
                    let output = compute(&|| !flag.load(Ordering::Relaxed));
                    if tx.send(output).is_ok() {
                        ctx.request_repaint();
                    }
                });
                *state = Stage::Running(Worker { cancel, result });
            }
            Stage::Running(worker) => match worker.result.try_recv() {
                Ok(result) => *state = Stage::Done(result),
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(50))
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    *state = Stage::Done(Err("工作点预览意外中断".into()))
                }
            },
            Stage::Done(_) => {}
        }
    }
}
