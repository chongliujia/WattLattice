//! Time-domain instrument. The trace is ordered but a switching edge has two
//! samples at the same time. Draw both, and read the post-switch value there.
use super::{
    playback::Playback,
    trigger::{Trigger, PRETRIGGER},
};
use crate::theme::*;
use eframe::egui::*;
use wl_studio::circuit::Output;

const COLORS: [Color32; 3] = [TEAL, rgb(0x326bc3), rgb(0xd16b19)];
const UNITS: [&str; 3] = ["A", "V", "V"];
type Sample = [f64; 4];

#[derive(Default)]
pub struct Scope {
    domain: Option<(bool, f64, f64)>,
    view: Time,
    pin: Option<f64>,
    hidden: [bool; 3],
}

#[derive(Clone, Copy, Default)]
struct Time {
    start: f64,
    span: f64,
}

impl Time {
    fn at(self, u: f64) -> f64 {
        self.start + u * self.span
    }

    fn adjust(&mut self, full: Self, anchor: f64, factor: f64, pan: f64) {
        let span = (self.span / factor).clamp(full.span / 128., full.span);
        let start = self.at(anchor) - (anchor + pan) * span;
        self.start = start.clamp(full.start, full.start + (full.span - span));
        self.span = span;
    }
}

pub(super) fn read(trace: &[Sample], t: f64) -> Sample {
    let k = trace.partition_point(|row| row[0] <= t);
    if k == 0 {
        return trace[0];
    }
    let a = trace[k - 1];
    if k == trace.len() || a[0] == t {
        return a;
    }
    let b = trace[k];
    let f = (t - a[0]) / (b[0] - a[0]);
    std::array::from_fn(|i| (1. - f) * a[i] + f * b[i])
}

fn nice(value: f64, choices: &[f64]) -> f64 {
    if value <= 0. || !value.is_finite() {
        return 1.;
    }
    let base = 10f64.powf(value.log10().floor());
    choices
        .iter()
        .map(|v| v * base)
        .find(|v| *v >= value)
        .unwrap_or(value)
}

fn number(x: f64, scale: f64) -> String {
    if x.abs() < scale * 1e-8 || x == 0. {
        return "0".into();
    }
    if x.abs() >= 1e6 || x.abs() < 1e-4 {
        return format!("{x:.2e}");
    }
    let decimals = (2. - scale.log10().floor()).clamp(1., 7.) as usize;
    format!("{x:.decimals$}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}

pub(super) struct Screen<'a> {
    pub rows: &'a [Sample],
    pub reference: &'a [Sample],
    pub start: f64,
    pub span: f64,
    pub paused: bool,
    pub trigger: &'a Trigger,
}

enum Axis {
    Record,
    Rolling,
    Triggered(f64),
}

/// Amperes and volts have independent divisions but share a zero line.
#[derive(Clone, Copy)]
struct Grid {
    area: Rect,
    view: Time,
    below: usize,
    divisions: usize,
    steps: [f64; 2],
}

impl Grid {
    fn new(area: Rect, view: Time, data: &[Sample], hidden: [bool; 3]) -> Self {
        let divisions = if area.height() >= 330. {
            8
        } else if area.height() >= 188. {
            6
        } else {
            4
        };
        let mut high = [0.0_f64; 2];
        let mut low = high;
        for point in data {
            for k in 0..3 {
                if !hidden[k] {
                    let axis = usize::from(k != 0);
                    high[axis] = high[axis].max(point[k + 1]);
                    low[axis] = low[axis].max(-point[k + 1]);
                }
            }
        }
        let negative = (0..2)
            .map(|i| low[i] / (low[i] + high[i]).max(1e-30))
            .fold(0., f64::max);
        let below = if negative == 0. {
            0
        } else {
            ((negative * divisions as f64).round() as usize).clamp(1, divisions - 1)
        };
        let steps = std::array::from_fn(|axis| {
            let step =
                (high[axis] / (divisions - below) as f64).max(low[axis] / below.max(1) as f64);
            nice(
                step * 1.035,
                &[1., 1.2, 1.5, 2., 2.5, 3., 4., 5., 6., 7.5, 8., 10.],
            )
        });
        Self {
            area,
            view,
            below,
            divisions,
            steps,
        }
    }

    fn x(&self, t: f64) -> f32 {
        self.area.left()
            + (((t - self.view.start) / self.view.span).clamp(0., 1.) as f32) * self.area.width()
    }

    fn point(&self, k: usize, s: Sample) -> Pos2 {
        let div = self.below as f64 + s[k + 1] / self.steps[usize::from(k != 0)];
        pos2(
            self.x(s[0]),
            self.area.bottom() - (div / self.divisions as f64) as f32 * self.area.height(),
        )
    }

    fn axes(&self, p: &Painter, hidden: [bool; 3], axis: Axis) {
        let r = self.area;
        p.rect_filled(r, 0, rgb(0xfcfdfe));
        let dt = nice(
            self.view.span / (r.width() as f64 / 78.).max(1.),
            &[1., 2., 2.5, 5., 10.],
        );
        // Keep the graticule stationary while the absolute time advances.
        let origin = if let Axis::Triggered(t) = axis { t } else { 0. };
        let first = if matches!(axis, Axis::Rolling) {
            self.view.start
        } else {
            origin + ((self.view.start - origin) / dt - 1e-10).ceil() * dt
        };
        let max_ticks = (r.width() / 68.).ceil() as usize + 2;
        for i in 0..max_ticks {
            let time = first + i as f64 * dt;
            if time > self.view.at(1.) + 1e-10 * dt {
                break;
            }
            let x = self.x(time);
            line(p, pos2(x, r.top()), pos2(x, r.bottom()), rgb(0xe0e9f0));
            line(p, pos2(x, r.bottom()), pos2(x, r.bottom() + 4.), BORDER);
            label(
                p,
                pos2(x, r.bottom() + 15.),
                Align2::CENTER_CENTER,
                number(time - origin, dt),
                12.,
                MUTED,
            );
        }
        label(
            p,
            pos2(r.right() + 48., r.bottom() + 15.),
            Align2::RIGHT_CENTER,
            "µs",
            12.5,
            MUTED,
        );
        for j in 0..=self.divisions {
            let y = r.bottom() - j as f32 * r.height() / self.divisions as f32;
            let div = j as f64 - self.below as f64;
            line(
                p,
                pos2(r.left(), y),
                pos2(r.right(), y),
                if j == self.below {
                    rgb(0x9cb1c2)
                } else {
                    rgb(0xe0e9f0)
                },
            );
            for (axis, unit) in UNITS.iter().take(2).enumerate() {
                if (axis == 0 && hidden[0]) || (axis == 1 && hidden[1] && hidden[2]) {
                    continue;
                }
                let mut text = number(div * self.steps[axis], self.steps[axis]);
                if j == self.divisions {
                    text.push(' ');
                    text.push_str(unit);
                }
                let (x, align, color) = if axis == 0 {
                    (r.left() - 8., Align2::RIGHT_CENTER, TEAL)
                } else {
                    (
                        r.right() + 8.,
                        Align2::LEFT_CENTER,
                        if hidden[1] { COLORS[2] } else { BLUE },
                    )
                };
                label(p, pos2(x, y), align, text, 12., color);
            }
        }
        inside(p, r, BORDER);
    }

    fn channels(&self, p: &Painter, trace: &[Sample], hidden: [bool; 3], acquired_until: f64) {
        let t0 = self.view.start.max(trace[0][0]);
        let t1 = self
            .view
            .at(1.)
            .min(acquired_until)
            .min(trace.last().unwrap()[0]);
        if t1 < t0 {
            return;
        }
        let from = trace.partition_point(|s| s[0] < t0);
        let until = trace.partition_point(|s| s[0] <= t1);
        let shown = &trace[from..until];
        let p = p.with_clip_rect(self.area.expand(2.));
        for k in [1, 2, 0] {
            if hidden[k] {
                continue;
            }
            let mut points =
                Vec::with_capacity(shown.len().min(self.area.width() as usize * 4) + 2);
            if shown.first().is_none_or(|s| s[0] > t0) {
                points.push(self.point(k, read(trace, t0)));
            }
            if shown.len() < self.area.width() as usize * 4 {
                points.extend(shown.iter().map(|&s| self.point(k, s)));
            } else {
                // Bound the tessellation cost while retaining both sides of
                // narrow spikes and vertical switching edges in time order.
                let mut rows = shown;
                while let Some(first) = rows.first() {
                    let col = self.x(first[0]).floor();
                    let (mut lo, mut hi, mut end) = (0, 0, 1);
                    while end < rows.len() && self.x(rows[end][0]).floor() == col {
                        if rows[end][k + 1] < rows[lo][k + 1] {
                            lo = end;
                        }
                        if rows[end][k + 1] > rows[hi][k + 1] {
                            hi = end;
                        }
                        end += 1;
                    }
                    for i in [0, lo.min(hi), lo.max(hi), end - 1] {
                        points.push(self.point(k, rows[i]));
                    }
                    rows = &rows[end..];
                }
            }
            if shown.last().is_none_or(|s| s[0] < t1) {
                points.push(self.point(k, read(trace, t1)));
            }
            points.dedup();
            let width = if k == 0 { 2.25 } else { 1.65 };
            if points.len() > 1 {
                p.add(Shape::line(points, (width, COLORS[k])));
            }
        }
    }

    fn sweep_head(&self, p: &Painter, row: Sample, hidden: [bool; 3], running: bool) {
        let x = self.x(row[0]);
        if !running {
            self.cursor(p, row, hidden, true);
            return;
        }
        // Nothing is painted beyond the acquisition time. The tiny indicator
        // is on the axis, leaving the actual channel endpoints unobstructed.
        let a = pos2(x, self.area.top());
        p.add(Shape::convex_polygon(
            vec![a - vec2(4., 4.), a + vec2(4., -4.), a + vec2(0., 2.)],
            TEAL,
            Stroke::NONE,
        ));
        for k in [1, 2, 0] {
            if !hidden[k] {
                p.circle_filled(self.point(k, row), 2.5, COLORS[k]);
            }
        }
    }

    fn cursor(&self, p: &Painter, sample: Sample, hidden: [bool; 3], fixed: bool) {
        let x = self.x(sample[0]);
        let a = pos2(x, self.area.top());
        let b = pos2(x, self.area.bottom());
        if fixed {
            line(p, a, b, INK);
            p.add(Shape::convex_polygon(
                vec![a - vec2(5., 0.), a + vec2(5., 0.), a + vec2(0., 6.)],
                INK,
                Stroke::NONE,
            ));
        } else {
            p.extend(Shape::dashed_line(&[a, b], (1., MUTED), 4., 3.));
        }
        for k in 0..3 {
            if !hidden[k] {
                let pt = self.point(k, sample);
                p.circle_filled(pt, 4.5, WHITE);
                p.circle_filled(pt, 3.1, COLORS[k]);
            }
        }
    }
}

impl Scope {
    pub fn reset_view(&mut self) {
        if let Some((_, start, span)) = self.domain {
            self.view = Time { start, span };
        }
        self.pin = None;
    }

    /// Use a stable vertical range across acquisitions and move the
    /// time base only after the first screen has filled.
    pub(super) fn rolling(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        out: &Output,
        Screen {
            rows,
            reference,
            start,
            span,
            paused,
            trigger,
        }: Screen<'_>,
    ) -> f64 {
        let head = *rows.last().unwrap();
        if !rect.is_finite() || rect.width() < 290. || rect.height() < 108. {
            return head[0];
        }
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0, WHITE);
        let top = Rect::from_min_size(rect.min, vec2(rect.width(), 32.));
        let inner = Rect::from_min_max(rect.min + vec2(63., 39.), rect.max - vec2(63., 27.));
        let mut left = self.legend(ui, &p, top, out, true);
        let view = Time { start, span };
        let grid = Grid::new(inner, view, reference, self.hidden);
        let edge = trigger.window().map(|(t, _)| t);
        grid.axes(&p, self.hidden, edge.map_or(Axis::Rolling, Axis::Triggered));
        if trigger.enabled {
            let ch = trigger.channel - 1;
            let color = COLORS[ch];
            let mut level = [trigger.level; 4];
            level[0] = start;
            let y = grid.point(ch, level).y;
            let history = trigger.history();
            let state = if edge.is_some() {
                if trigger.rising {
                    "上升沿"
                } else {
                    "下降沿"
                }
            } else {
                "等待触发"
            };
            let mut name = format!(
                "{}    {}   {} {}",
                crate::i18n::tr(state),
                ["I", "V1", "V2"][ch],
                number(trigger.level, 1.),
                UNITS[ch]
            );
            if trigger.persistence {
                name.push_str(&format!("    +{}", history.len()));
            }
            let font = FontId::proportional(type_size(&p, 12.5));
            let caption = p.layout_no_wrap(
                crate::i18n::tr(name),
                font,
                if edge.is_some() { color } else { WARN },
            );
            if top.right() - left > caption.size().x + 20. {
                let marker = Rect::from_min_size(
                    pos2(left + 6., top.top() + 5.),
                    vec2(caption.size().x + 14., 22.),
                );
                p.rect_filled(
                    marker,
                    4,
                    if edge.is_some() {
                        color.gamma_multiply(0.09)
                    } else {
                        rgb(0xfff2e7)
                    },
                );
                p.galley(marker.center() - caption.size() * 0.5, caption, color);
                left = marker.right() + 5.;
            }
            if !self.hidden[ch] && (inner.top()..=inner.bottom()).contains(&y) {
                p.extend(Shape::dashed_line(
                    &[pos2(inner.left(), y), pos2(inner.right(), y)],
                    (1., color.gamma_multiply(0.50)),
                    5.,
                    5.,
                ));
                let pt = pos2(inner.left() + 6., y);
                p.add(Shape::convex_polygon(
                    vec![pt, pt - vec2(8., 4.), pt + vec2(-8., 4.)],
                    color,
                    Stroke::NONE,
                ));
            }
            if let Some(edge) = edge {
                let x = grid.x(edge);
                p.extend(Shape::dashed_line(
                    &[pos2(x, inner.top()), pos2(x, inner.bottom())],
                    (1., color),
                    4.,
                    4.,
                ));
                let tip = pos2(x, inner.top() + 4.);
                p.add(Shape::convex_polygon(
                    vec![tip, tip - vec2(5., 8.), tip + vec2(5., -8.)],
                    color,
                    Stroke::NONE,
                ));
                for (age, (at, trail)) in history.enumerate().rev() {
                    let prev = Grid {
                        view: Time {
                            start: at - PRETRIGGER * span,
                            span,
                        },
                        ..grid
                    };
                    let mut fade = p.clone();
                    fade.multiply_opacity(0.39 * 0.74_f32.powi(age as i32));
                    prev.channels(&fade, trail, self.hidden, prev.view.at(1.));
                }
            }
        }
        grid.channels(&p, rows, self.hidden, head[0]);
        let held = if paused {
            ui.interact(inner, ui.id().with("held-waveforms"), Sense::hover())
                .on_hover_cursor(CursorIcon::Crosshair)
                .hover_pos()
                .map(|pt| view.at(f64::from((pt.x - inner.left()) / inner.width())))
                .filter(|&t| t >= rows[0][0] && t <= head[0])
        } else {
            None
        };
        let sample = held.or(edge).map_or(head, |t| read(rows, t));
        if held.is_some() || edge.is_none() {
            grid.sweep_head(&p, sample, self.hidden, !paused);
        }
        self.readout(&p, top.with_min_x(left), &grid, sample, held.and(edge));
        sample[0]
    }

    /// Preserve a measurement across redraws and resizing, but never apply it
    /// to another experiment with a different time base.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        out: &Output,
        signal: super::noise::Signal,
        playback: &mut Playback,
    ) -> Option<Sample> {
        if !rect.is_finite() || rect.width() < 290. || rect.height() < 108. {
            return None;
        }
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0, WHITE);
        let trace = signal.trace;
        if trace.len() < 2
            || trace.iter().flatten().any(|v| !v.is_finite())
            || trace.windows(2).any(|s| s[1][0] < s[0][0])
        {
            return None;
        }
        let start = trace[0][0];
        let span = trace[trace.len() - 1][0] - start;
        if !(span > 0. && span.is_finite()) {
            return None;
        }
        let full = Time { start, span };
        let dab = out.mode == "DAB";
        if self.domain != Some((dab, start, span)) {
            self.domain = Some((dab, start, span));
            self.pin = None;
            self.view = full;
            self.hidden = [false; 3];
        }
        let top = Rect::from_min_size(rect.min, vec2(rect.width(), 32.));
        let inner = Rect::from_min_max(rect.min + vec2(63., 39.), rect.max - vec2(63., 27.));
        let pointer = ui
            .interact(
                inner,
                ui.id().with("scope-waveforms"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::Crosshair);
        let pos = pointer
            .hover_pos()
            .or_else(|| pointer.interact_pointer_pos());
        let fraction = |x: f32| f64::from(((x - inner.left()) / inner.width()).clamp(0., 1.));
        let prior_view = self.view;
        if pointer.hovered() {
            let (wheel, pinch) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
            let zoom = f64::from((wheel.y * 0.005).exp() * pinch).clamp(0.5, 2.);
            if zoom != 1. || wheel.x != 0. {
                let anchor = pos.map_or(0.5, |pt| fraction(pt.x));
                self.view
                    .adjust(full, anchor, zoom, f64::from(wheel.x / inner.width()));
            }
        }
        if pointer.double_clicked() {
            playback.restart(false);
            self.view = full;
            self.pin = None;
        } else if pointer.secondary_clicked() {
            playback.restart(false);
            self.pin = None;
        } else if pointer.dragged_by(PointerButton::Primary) && self.view.span < span {
            self.view.adjust(
                full,
                0.,
                1.,
                f64::from(pointer.drag_delta().x / inner.width()),
            );
        } else if pointer.clicked() || pointer.dragged_by(PointerButton::Primary) {
            let t = pos.map(|pt| self.view.at(fraction(pt.x)));
            if playback.fraction().is_some() {
                if let Some(t) = t {
                    playback.seek((t - full.start) / full.span);
                }
            } else {
                self.pin = t;
            }
        }
        let left = self.legend(ui, &p, top, out, playback.fraction().is_some());
        let mut right = self.navigation(ui, &p, top, full);
        if out.mode == "MNA" && top.width() >= 785. {
            let button = Rect::from_min_size(pos2(right - 75., top.top() + 4.), vec2(71., 24.));
            let next = out
                .trace
                .windows(2)
                .filter(|pair| pair[0][0] == pair[1][0] && pair[0][0] > start)
                .map(|pair| pair[0][0]);
            let after = self.pin.unwrap_or(start);
            let edge = next
                .clone()
                .find(|&t| t > after)
                .or_else(|| next.into_iter().next());
            if let Some(edge) = edge {
                let response = ui
                    .interact(button, ui.id().with("next-edge"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(crate::i18n::tr(
                        "定位下一处 PWM 命令跳变，放大时间轴并固定游标",
                    ));
                if response.hovered() {
                    p.rect_filled(button, 4, MINT);
                }
                label(
                    &p,
                    button.center(),
                    Align2::CENTER_CENTER,
                    "下一沿",
                    12.5,
                    BLUE,
                );
                right = button.left();
                if response.clicked() {
                    playback.restart(false);
                    self.view.span = span / 50.;
                    self.view.start = (edge - 0.15 * self.view.span)
                        .clamp(start, start + (span - self.view.span));
                    self.pin = Some(edge);
                }
            }
        }
        if let Some(f) = playback.fraction() {
            self.pin = None;
            // Manual navigation takes priority over automatic cursor tracking.
            if self.view.span != prior_view.span || self.view.start != prior_view.start {
                let t = full.at(f).clamp(self.view.start, self.view.at(1.));
                playback.seek((t - full.start) / span);
            }
        }
        let live = playback.fraction().map(|f| full.at(f));
        if let Some(t) = live {
            if t < self.view.start || t > self.view.at(1.) {
                self.view.start = (t - 0.15 * self.view.span)
                    .clamp(full.start, full.start + (full.span - self.view.span));
            }
        }
        let grid = Grid::new(inner, self.view, trace, self.hidden);
        grid.axes(&p, self.hidden, Axis::Record);
        grid.channels(&p, trace, self.hidden, live.unwrap_or(full.at(1.)));
        let bar = Rect::from_min_max(pos2(left, top.top()), pos2(right, top.bottom()));
        if let Some(t) = live {
            let row = read(trace, t);
            grid.sweep_head(&p, row, self.hidden, playback.running());
            self.readout(&p, bar, &grid, row, None);
            return Some(read(&out.trace, t));
        }
        let pin = self
            .pin
            .filter(|t| self.view.start <= *t && *t <= self.view.at(1.));
        let hover = pos
            .map(|pt| self.view.at(fraction(pt.x)))
            .filter(|t| pin.is_none_or(|fixed| (grid.x(*t) - grid.x(fixed)).abs() > 1.));
        if let Some(t) = pin {
            grid.cursor(&p, read(trace, t), self.hidden, true);
        }
        if let Some(t) = hover {
            grid.cursor(&p, read(trace, t), self.hidden, false);
        }
        if let Some(t) = hover.or(pin) {
            self.readout(&p, bar, &grid, read(trace, t), hover.and(pin));
        } else {
            let text = format!(
                "{}峰值  {} A      有效值  {} A",
                signal.name,
                number(signal.peak, 1.),
                number(signal.rms, 1.)
            );
            let font = FontId::proportional(type_size(&p, 12.5));
            let width = p
                .layout_no_wrap(crate::i18n::tr(text.clone()), font, MUTED)
                .size()
                .x;
            if bar.width() > width + 10. {
                label(
                    &p,
                    bar.right_center() - vec2(5., 0.),
                    Align2::RIGHT_CENTER,
                    text,
                    12.5,
                    MUTED,
                );
            }
            if bar.width() > width + 280. {
                label(
                    &p,
                    bar.left_center() + vec2(18., 0.),
                    Align2::LEFT_CENTER,
                    "单击固定游标    ·    右键清除    ·    滚轮缩放",
                    12.,
                    MUTED,
                );
            }
        }
        hover.or(pin).map(|t| read(&out.trace, t))
    }

    fn legend(&mut self, ui: &mut Ui, p: &Painter, top: Rect, out: &Output, live: bool) -> f32 {
        let names = if let Some([a, b, c]) = &out.channels {
            [a.as_str(), b.as_str(), c.as_str()]
        } else if out.mode == "DAB" {
            ["原边电流", "原边桥", "副边折算"]
        } else {
            ["串联电流", "阶跃源", "电容电压"]
        };
        let compact = top.width() < 565. || live && top.width() < 820.;
        let mut x = top.left() + 8.;
        for (k, name) in names.into_iter().enumerate() {
            let text = if compact {
                ["I", "V1", "V2"][k].into()
            } else {
                format!("{}  ({})", name, UNITS[k])
            };
            let font = FontId::proportional(type_size(p, 13.));
            let w = p
                .layout_no_wrap(crate::i18n::tr(text.clone()), font, INK)
                .size()
                .x
                + 41.;
            let rect = Rect::from_min_size(pos2(x, top.top() + 3.), vec2(w, 26.));
            let r = ui
                .interact(rect, ui.id().with(("scope-channel", k)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(crate::i18n::tr(format!(
                    "{name}    单击显示或隐藏，保留至少一个通道"
                )));
            if r.clicked() && (self.hidden[k] || self.hidden.iter().filter(|v| !**v).count() > 1) {
                self.hidden[k] = !self.hidden[k];
            }
            if r.hovered() {
                p.rect_filled(rect, 4, BG);
            }
            let color = if self.hidden[k] {
                rgb(0x98aabd)
            } else {
                COLORS[k]
            };
            let a = rect.left_center() + vec2(8., 0.);
            let b = a + vec2(19., 0.);
            p.line_segment([a, b], (2.3, color));
            if self.hidden[k] {
                p.line_segment([a - vec2(0., 4.), b + vec2(0., 4.)], (1.3, color));
            } else {
                p.circle_filled(a.lerp(b, 0.5), 3., color);
            }
            label(
                p,
                b + vec2(7., 0.),
                Align2::LEFT_CENTER,
                text,
                13.,
                if self.hidden[k] { MUTED } else { INK },
            );
            x += w;
        }
        x
    }

    fn navigation(&mut self, ui: &mut Ui, p: &Painter, top: Rect, full: Time) -> f32 {
        let compact = top.width() < 565.;
        let left = top.right() - if compact { 108. } else { 154. };
        let zoom = full.span / self.view.span;
        let u = self
            .pin
            .filter(|&t| self.view.start <= t && t <= self.view.at(1.))
            .map_or(0.5, |t| (t - self.view.start) / self.view.span);
        let gap = if compact { 0. } else { 46. };
        for (i, (name, x, w, hint)) in [
            ("−", 0., 26., "缩小时间轴"),
            ("+", 26. + gap, 26., "放大时间轴"),
            ("复位", 56. + gap, 45., "双击波形复位时间轴和游标"),
        ]
        .into_iter()
        .enumerate()
        {
            let r = Rect::from_min_size(pos2(left + x, top.top() + 4.), vec2(w, 24.));
            let button = ui
                .interact(r, ui.id().with(("scope-nav", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(crate::i18n::tr(hint));
            let hot = button.hovered();
            if hot {
                p.rect_filled(r, 4, MINT);
            }
            label(
                p,
                r.center(),
                Align2::CENTER_CENTER,
                name,
                if i == 2 { 12.5 } else { 16. },
                if hot { TEAL } else { BLUE },
            );
            if button.clicked() {
                if i == 2 {
                    self.view = full;
                    self.pin = None;
                } else {
                    self.view.adjust(full, u, if i == 0 { 0.5 } else { 2. }, 0.);
                }
            }
        }
        if !compact {
            label(
                p,
                pos2(left + 49., top.center().y),
                Align2::CENTER_CENTER,
                format!("{}×", number(zoom, 10.)),
                12.,
                MUTED,
            );
        }
        left - 5.
    }

    fn readout(&self, p: &Painter, bar: Rect, grid: &Grid, row: Sample, pin: Option<f64>) {
        let precision = grid.view.span / 100.;
        let mut values = vec![(format!("t  {} µs", number(row[0], precision)), INK)];
        if let Some(t) = pin {
            values.push((format!("Δt  {} µs", number(row[0] - t, precision)), BLUE));
        }
        for k in 0..3 {
            if !self.hidden[k] {
                values.push((
                    format!("{} {}", number(row[k + 1], 1.), UNITS[k]),
                    COLORS[k],
                ));
            }
        }
        let font = FontId::proportional(type_size(p, 13.));
        let items: Vec<_> = values
            .into_iter()
            .map(|(s, c)| p.layout_no_wrap(crate::i18n::tr(s), font.clone(), c))
            .collect();
        let total = items.iter().map(|g| g.size().x + 15.).sum::<f32>();
        if total <= bar.width() {
            let mut x = bar.right() - total;
            for g in items {
                let size = g.size();
                p.galley(pos2(x, bar.center().y - size.y * 0.5), g, INK);
                x += size.x + 15.;
            }
        } else {
            let r = grid.area.shrink(4.);
            let at = if grid.x(row[0]) < r.center().x {
                r.right() - 124.
            } else {
                r.left()
            };
            let h = (r.height() / items.len() as f32).min(19.);
            let box_rect =
                Rect::from_min_size(pos2(at, r.top()), vec2(124., items.len() as f32 * h));
            p.rect_filled(box_rect, 3, WHITE);
            inside(p, box_rect, BORDER);
            for (i, g) in items.into_iter().enumerate() {
                p.galley(
                    pos2(at + 6., r.top() + (i as f32 + 0.5) * h - g.size().y * 0.5),
                    g,
                    INK,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_trace_is_drawn_after_acquisition_time() {
        let ctx = Context::default();
        let area = Rect::from_min_size(pos2(0., 0.), vec2(500., 200.));
        let rows = [
            [0., 0., 0., 0.],
            [1., 1., 1., 1.],
            [2., 1., 1., 1.],
            [2., 100., 400., -400.],
            [4., 0., 0., 0.],
        ];
        let grid = Grid::new(
            area,
            Time {
                start: 0.,
                span: 4.,
            },
            &rows,
            [false; 3],
        );
        let output = ctx.run(Default::default(), |ctx| {
            grid.channels(
                &ctx.layer_painter(LayerId::background()),
                &rows,
                [false; 3],
                1.25,
            );
        });
        let mut paths = 0;
        for shape in output.shapes {
            if let Shape::Path(path) = shape.shape {
                paths += 1;
                assert!(path.points.iter().all(|pt| pt.x <= grid.x(1.25)));
                assert_eq!(path.points.last().unwrap().x, grid.x(1.25));
            }
        }
        assert_eq!(paths, 3);
    }

    #[test]
    fn cursor_interpolates_current_and_picks_right_limit_of_switches() {
        let trace = [
            [0., -3., 800., -640.],
            [2., 5., 800., -640.],
            [2., 5., 800., 640.],
            [4., 6., 800., 640.],
        ];
        assert_eq!(read(&trace, 1.), [1., 1., 800., -640.]);
        assert_eq!(read(&trace, 2.), [2., 5., 800., 640.]);
        assert_eq!(read(&trace, 3.), [3., 5.5, 800., 640.]);
        assert_eq!(read(&trace, 4.), trace[3]);
    }

    #[test]
    fn zoom_keeps_anchor_and_pan_stays_inside_the_recording() {
        let full = Time {
            start: 0.,
            span: 40.,
        };
        let mut view = full;
        view.adjust(full, 0.25, 4., 0.);
        assert_eq!(view.at(0.25), 10.);
        view.adjust(full, 0.5, 1., -10.);
        assert_eq!(view.at(1.), 40.);
        view.adjust(full, 0.5, 1., 10.);
        assert_eq!(view.start, 0.);
        view.adjust(full, 0.5, 0.0001, 0.);
        assert_eq!(view.span, full.span);
    }
}
