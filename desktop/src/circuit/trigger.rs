//! Edge-triggered acquisitions. All times are absolute simulation µs.
//! The UI may pass a block which has already been solved but not yet swept.
use std::collections::VecDeque;
use wl_studio::spectrum::Source;

type Sample = [f64; 4];

pub(super) const PRETRIGGER: f64 = 0.20;
const MAX_TRAILS: usize = 6;
// At most 12.8 MB of old samples, independent of the number of acquisitions.
const TRAIL_SAMPLES: usize = 400_000;

pub(super) struct Trigger {
    pub enabled: bool,
    pub channel: usize,
    pub level: f64,
    pub rising: bool,
    pub persistence: bool,
    key: Option<Key>,
    detector: Detector,
    locked: Option<Capture>,
    trails: VecDeque<Capture>,
}

impl Default for Trigger {
    fn default() -> Self {
        Self {
            enabled: false,
            channel: 1,
            level: 0.,
            rising: true,
            persistence: false,
            key: None,
            detector: Detector::default(),
            locked: None,
            trails: VecDeque::new(),
        }
    }
}

struct Capture {
    edge: f64,
    rows: Box<[Sample]>,
}

impl Capture {
    fn view(&self) -> (f64, &[Sample]) {
        (self.edge, &self.rows)
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Key {
    channel: usize,
    level: f64,
    rising: bool,
    span: f64,
    source: Source,
}

#[derive(Default)]
struct Detector {
    last: Option<Sample>,
    low: f64,
    high: f64,
    armed: bool,
    hold_until: f64,
    pending: VecDeque<f64>,
}

impl Detector {
    fn scan(&mut self, rows: &[Sample], key: Key) {
        let k = key.channel;
        // The buffer slides between solver blocks. Find the first unseen
        // sample by absolute time. A raw PWM step can have two equal times.
        let start = self.last.map_or(0, |last| {
            let i = rows.partition_point(|s| s[0] <= last[0]);
            if i > 0 && rows[i - 1][0] == last[0] && rows[i - 1] != last {
                i - 1
            } else {
                i
            }
        });
        let sign = if key.rising { 1. } else { -1. };
        for &sample in &rows[start..] {
            let value = sample[k];
            let delta = (value - key.level) * sign;
            let Some(previous) = self.last.replace(sample) else {
                self.low = value;
                self.high = value;
                self.armed = delta < 0.;
                continue;
            };
            self.low = self.low.min(value);
            self.high = self.high.max(value);
            // One-sided hysteresis only re-arms the detector. The actual
            // measurement is always made at the user's selected level.
            if delta < 0. {
                if -delta >= (self.high - self.low) * 0.005 {
                    self.armed = true;
                }
                continue;
            }
            if !self.armed {
                continue;
            }
            self.armed = false;
            let before = (key.level - previous[k]) * sign;
            let edge = previous[0] + (sample[0] - previous[0]) * (before / (before + delta));
            if edge >= self.hold_until && edge - PRETRIGGER * key.span >= rows[0][0] {
                self.pending.push_back(edge);
                // Bound re-triggers on chatter even in the noise-only view.
                self.hold_until = edge + key.span / 16.;
            }
        }
    }
}

impl Trigger {
    /// A complete acquisition, including only the original samples within
    /// the time limits. Interpolating the edge never inserts an extra CSV row.
    pub fn window(&self) -> Option<(f64, &[Sample])> {
        self.locked.as_ref().map(Capture::view)
    }

    /// Older captures in descending acquisition order. The locked trace
    /// is separate so it can be drawn last at normal intensity.
    pub fn history(&self) -> impl DoubleEndedIterator<Item = (f64, &[Sample])> + ExactSizeIterator {
        self.trails.iter().map(Capture::view)
    }

    pub fn update(&mut self, rows: &[Sample], now: f64, span: f64, source: Source) {
        let rows = &rows[..rows.partition_point(|s| s[0] <= now)];
        let key = (self.enabled
            && (1..=3).contains(&self.channel)
            && self.level.is_finite()
            && span > 0.
            && span.is_finite()
            && !rows.is_empty())
        .then_some(Key {
            channel: self.channel,
            level: self.level,
            rising: self.rising,
            span,
            source,
        });
        let reset = self.key != key || self.detector.last.is_some_and(|s| s[0] > now);
        if reset {
            self.detector = Detector::default();
            self.locked = None;
            self.trails.clear();
            self.key = key;
        }
        let Some(key) = key else { return };
        if !self.persistence {
            self.trails.clear();
        }
        self.detector.scan(rows, key);
        let acquired = rows.last().unwrap()[0];
        let mut latest = None;
        while let Some(&edge) = self.detector.pending.front() {
            let left = edge - PRETRIGGER * span;
            let right = left + span;
            if right > acquired {
                break;
            }
            self.detector.pending.pop_front();
            // A discontinuous jump in the UI clock can evict part of a
            // pending window. Never replace a good lock with a partial one.
            if rows[0][0] > left {
                continue;
            }
            let from = rows.partition_point(|s| s[0] < left);
            let until = rows.partition_point(|s| s[0] <= right);
            let visible = &rows[from..until];
            if visible.len() < 2 || visible[0][0] > edge || visible.last().unwrap()[0] < edge {
                continue;
            }
            // Always select the latest complete capture. A delayed frame or
            // a newly enabled detector must not replay stale sweeps as trails.
            latest = Some((edge, visible));
        }
        let Some((edge, visible)) = latest else {
            return;
        };
        if self.persistence && !reset {
            if let Some(old) = self.locked.take() {
                self.trails.push_front(old);
                let mut count = 0;
                let keep = self
                    .trails
                    .iter()
                    .take(MAX_TRAILS)
                    .take_while(|capture| {
                        count += capture.rows.len();
                        count <= TRAIL_SAMPLES
                    })
                    .count();
                self.trails.truncate(keep);
            }
        }
        self.locked = Some(Capture {
            edge,
            rows: visible.into(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active() -> Trigger {
        Trigger {
            enabled: true,
            persistence: true,
            ..Trigger::default()
        }
    }

    fn data(count: usize) -> Vec<Sample> {
        (0..count)
            .map(|i| {
                let value = if i % 8 < 4 { -1. } else { 3. };
                [i as f64, value, -value, 7.]
            })
            .collect()
    }

    #[test]
    fn only_complete_swept_windows_lock_and_no_synthetic_points_are_added() {
        let rows = data(64);
        let mut trigger = active();
        // Rising current crosses zero one quarter of the way from 3 to 4.
        // Need time 11.25 for the post-trigger samples. At 11 a later edge
        // could still fall inside the acquisition, so do not commit it early.
        trigger.update(&rows, 11., 10., Source::Simulation);
        assert!(trigger.window().is_none());
        trigger.update(&rows, 12., 10., Source::Simulation);
        let (at, locked) = trigger.window().unwrap();
        assert_eq!(at, 3.25);
        assert_eq!(locked, &rows[2..=11]);
        // Advancing to an incomplete second acquisition keeps the last one.
        trigger.update(&rows, 19., 10., Source::Simulation);
        assert_eq!(trigger.window().unwrap().0, at);
        trigger.update(&rows, 20., 10., Source::Simulation);
        assert_eq!(trigger.window().unwrap().0, 11.25);
        assert_eq!(trigger.history().next(), Some((at, &rows[2..=11])));
        for _ in 0..10 {
            trigger.update(&rows, 20., 10., Source::Simulation);
        }
        assert_eq!(trigger.history().len(), 1);
    }

    #[test]
    fn raw_step_at_a_block_join_preserves_both_limits() {
        let mut rows = data(32);
        rows.insert(4, [4., -1., 1., 7.]);
        let mut trigger = active();
        trigger.channel = 2;
        trigger.rising = false;
        trigger.level = -2.;
        trigger.update(&rows[..5], 4., 10., Source::Simulation);
        trigger.update(&rows[1..], 4., 10., Source::Simulation);
        trigger.update(&rows[1..], 12., 10., Source::Simulation);
        assert_eq!(trigger.window().unwrap(), (4., &rows[2..=13]));
        // The second crossing on this probe is 3/4 of a sample after 11.
        trigger.update(&rows[8..], 20., 10., Source::Simulation);
        assert_eq!(trigger.window().unwrap().0, 11.75);
        assert_eq!(trigger.history().next(), Some((4., &rows[2..=13])));
    }

    #[test]
    fn history_is_bounded_and_reconfiguration_discards_old_acquisitions() {
        let rows = data(256);
        let mut trigger = active();
        for k in 0..=16 {
            trigger.update(
                &rows[(k * 8_usize).saturating_sub(20)..],
                (k * 8) as f64,
                10.,
                Source::Synthetic,
            );
        }
        assert_eq!(trigger.history().len(), MAX_TRAILS);
        let latest = trigger.window().unwrap().0;
        for (i, (edge, _)) in trigger.history().enumerate() {
            assert_eq!(latest - edge, 8. * (i + 1) as f64);
        }
        trigger.persistence = false;
        trigger.update(&rows, 128., 10., Source::Synthetic);
        assert_eq!(trigger.window().unwrap().0, latest);
        assert_eq!(trigger.history().len(), 0);
        trigger.persistence = true;
        trigger.update(&rows, 136., 10., Source::Synthetic);
        assert_eq!(trigger.history().len(), 1);
        trigger.update(&rows, 136., 10., Source::Residual);
        assert_eq!(trigger.history().len(), 0);
        trigger.rising = false;
        trigger.update(&rows, 136., 10., Source::Residual);
        assert_eq!(trigger.window().unwrap().0, 127.75);
        trigger.level = 2.;
        trigger.update(&rows, 136., 10., Source::Residual);
        assert_eq!(trigger.window().unwrap().0, 127.25);
        trigger.channel = 3;
        trigger.update(&rows, 136., 10., Source::Residual);
        assert!(trigger.window().is_none());
        trigger.channel = 1;
        trigger.update(&rows, 136., 10., Source::Residual);
        trigger.update(&rows, 1., 10., Source::Residual);
        assert!(trigger.window().is_none());
        trigger.update(&rows, 136., 10., Source::Residual);
        trigger.enabled = false;
        trigger.update(&rows, 136., 10., Source::Residual);
        assert!(trigger.window().is_none() && trigger.history().len() == 0);
    }

    #[test]
    fn threshold_chatter_and_incomplete_pretrigger_do_not_rearm() {
        let mut rows = data(80);
        for row in &mut rows[8..] {
            row[1] = if row[0] as i32 % 2 == 0 {
                -0.001
            } else {
                0.001
            };
        }
        let mut trigger = active();
        trigger.update(&rows, 70., 10., Source::Synthetic);
        assert_eq!(trigger.window().unwrap().0, 3.25);
        trigger.update(&rows, 70., 30., Source::Synthetic);
        assert!(trigger.window().is_none());
        trigger.update(&rows, 70., 0.05, Source::Synthetic);
        assert!(trigger.window().is_none());
        trigger.update(&rows, 70., 0., Source::Synthetic);
        assert!(trigger.window().is_none());
    }

    #[test]
    fn jittered_inverter_locks_to_actual_voltage_steps_and_measured_crossings() {
        use wl_studio::circuit::{Graph, Input};
        let mut graph = Graph::inverter();
        graph.pwm.jitter_ns = 1000.;
        let request = Input {
            schema: "wl.circuit.v1".into(),
            graph,
            window: Default::default(),
        };
        let mut run = request
            .continuous(Some(Default::default()), |_| true)
            .unwrap();
        let block = run.advance(|_| true).unwrap();
        for (source, rows) in [
            (Source::Simulation, &block.trace),
            (Source::Synthetic, &block.measured),
        ] {
            let mut trigger = active();
            trigger.channel = 2;
            for us in 0..=300 {
                trigger.update(rows, us as f64, 100., source);
            }
            assert!(trigger.history().len() >= 2);
            let mut latest = f64::INFINITY;
            for (edge, capture) in trigger.window().into_iter().chain(trigger.history()) {
                if latest.is_finite() {
                    assert!((48.9..51.1).contains(&(latest - edge)));
                }
                latest = edge;
                let n = capture.partition_point(|row| row[0] < edge);
                if source == Source::Simulation {
                    assert_eq!(capture[n][0], edge);
                    assert_eq!(capture[n + 1][0], edge);
                    assert!(capture[n][2] < 0. && capture[n + 1][2] >= 0.);
                } else {
                    let [before, after] = [capture[n - 1], capture[n]];
                    let f = (edge - before[0]) / (after[0] - before[0]);
                    assert!(((1. - f) * before[2] + f * after[2]).abs() < 1e-6);
                }
            }
        }
    }
}
