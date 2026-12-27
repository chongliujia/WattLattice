//! Spectrum of the entire captured record, independent of the playback clock.
//! The marker and display range affect only the plot, never the exported bins.
use super::noise::Signal;
use crate::{files::Action, theme::*};
use eframe::egui::*;
use wl_studio::spectrum::{
    analyze, Bin, Source, Spectrum as Analysis, EMI_HIGH_HZ as EMI_HIGH, EMI_LOW_HZ as EMI_LOW,
};
const COLORS: [Color32; 3] = [TEAL, rgb(0x326bc3), rgb(0xc06019)];

#[derive(Default)]
pub(super) struct Spectrum {
    channel: usize,
    cache: Option<Cache>,
    view: View,
}

struct Cache {
    key: (usize, usize, Source, usize),
    probe: String,
    data: Result<Analysis, String>,
    peaks: [Vec<Bin>; 2],
}

/// Rank visible local maxima once per capture, ignoring flat and zero bins.
/// This is a peak list, not harmonic classification or a band-power estimate.
fn ranked(bins: &[Bin]) -> [Vec<Bin>; 2] {
    let mut peaks = [Vec::<Bin>::new(), Vec::<Bin>::new()];
    for (i, &b) in bins.iter().enumerate() {
        if b.rms == 0.
            || i > 0 && bins[i - 1].rms >= b.rms
            || bins.get(i + 1).is_some_and(|right| right.rms > b.rms)
        {
            continue;
        }
        for list in peaks.iter_mut().take(if b.in_emi_band() { 2 } else { 1 }) {
            let rank = list.partition_point(|x| x.rms >= b.rms);
            if rank < 6 {
                list.insert(rank, b);
                list.truncate(6);
            }
        }
    }
    peaks
}

#[derive(Default)]
struct View {
    emi: bool,
    linear: bool,
    pin: Option<Bin>,
    zoom: Option<(f64, f64)>,
}

impl View {
    fn focus(&mut self, emi: bool) {
        self.emi = emi;
        self.pin = None;
        self.zoom = None;
    }
}

fn source(source: Source) -> &'static str {
    match source {
        Source::Simulation => "原始仿真",
        Source::Synthetic => "合成含噪",
        Source::Residual => "噪声分量",
    }
}

fn hz(x: f64) -> String {
    let (v, u) = if x >= 1e6 {
        (x / 1e6, "MHz")
    } else if x >= 1e3 {
        (x / 1e3, "kHz")
    } else {
        (x, "Hz")
    };
    if !(0.001..1e5).contains(&v) {
        return format!("{x:.2e} Hz");
    }
    let n = format!("{v:.3}");
    format!("{} {u}", n.trim_end_matches('0').trim_end_matches('.'))
}

fn db(b: Bin, channel: usize) -> String {
    let unit = if channel == 1 { "dBµA" } else { "dBµV" };
    if b.db.is_finite() {
        format!("{:.2} {unit}", b.db)
    } else {
        format!("−∞ {unit}")
    }
}

fn rms(b: Bin, channel: usize) -> String {
    let unit = if channel == 1 { "A" } else { "V" };
    let (scale, prefix) = if b.rms == 0. || b.rms >= 1. {
        (1., "")
    } else if b.rms >= 1e-3 {
        (1e3, "m")
    } else if b.rms >= 1e-6 {
        (1e6, "µ")
    } else {
        (1e9, "n")
    };
    format!("{:.3} {prefix}{unit} RMS", b.rms * scale)
}

impl Spectrum {
    // A new solve may reuse an allocation even for a different waveform.
    // Its owner invalidates this cache at every replacement.
    pub fn invalidate(&mut self) {
        self.cache = None;
        self.view.focus(false);
    }

    pub fn csv(&self) -> Result<Vec<u8>, String> {
        let cache = self.cache.as_ref().ok_or("请先查看当前记录的频谱")?;
        let data = cache.data.as_ref().map_err(Clone::clone)?;
        Ok(data.csv(&cache.probe))
    }

    fn sync(&mut self, signal: &Signal<'_>) {
        let key = (
            signal.trace.as_ptr() as usize,
            signal.trace.len(),
            signal.source,
            self.channel,
        );
        let name = signal.channels[self.channel];
        if self
            .cache
            .as_ref()
            .is_some_and(|c| c.key == key && c.probe == name)
        {
            return;
        }
        let data = analyze(signal.trace, self.channel + 1, signal.source);
        let keep_emi = self.view.emi && data.as_ref().is_ok_and(|s| s.emi_peak.is_some());
        self.view.focus(keep_emi);
        self.cache = Some(Cache {
            key,
            probe: name.into(),
            peaks: data.as_ref().map(|s| ranked(&s.bins)).unwrap_or_default(),
            data,
        });
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        signal: Signal<'_>,
        action: &mut Option<Action>,
    ) {
        let mut child = ui.new_child(UiBuilder::new().id_salt("spectrum").max_rect(area));
        child.set_clip_rect(area);
        let ui = &mut child;
        let width = area.width();
        let top = area.with_max_y(area.top() + 34.);
        let mut strip = ui.new_child(
            UiBuilder::new()
                .layout(Layout::left_to_right(Align::Center))
                .max_rect(top.shrink2(vec2(10., 3.))),
        );
        strip.spacing_mut().item_spacing.x = if width < 660. { 3. } else { 6. };
        strip.spacing_mut().button_padding.x = if width < 660. { 5. } else { 8. };
        for (idx, name) in ["电流", "电压 1", "电压 2"].into_iter().enumerate() {
            strip
                .selectable_value(
                    &mut self.channel,
                    idx,
                    RichText::new(crate::i18n::tr(name)).color(COLORS[idx]),
                )
                .on_hover_text(crate::i18n::tr(signal.channels[idx]));
        }
        self.sync(&signal);
        let cache = self.cache.as_ref().unwrap();
        let p = ui.painter_at(area);
        let source_name = crate::i18n::tr(source(signal.source));
        let origin = format!("{}    ·    {}", source_name, crate::i18n::tr(&cache.probe));
        let data = match &cache.data {
            Ok(d) if !d.bins.is_empty() => d,
            result => {
                let msg = result
                    .as_ref()
                    .err()
                    .map_or("当前记录没有可用频点", String::as_str);
                strip.add(Label::new(RichText::new(origin).color(MUTED)).truncate());
                let message = p.layout(
                    crate::i18n::tr(msg),
                    FontId::proportional(type_size(&p, 13.)),
                    WARN,
                    (width - 24.).max(1.),
                );
                let center = area.with_min_y(top.bottom()).center();
                p.galley(center - message.size() * 0.5, message, WARN);
                return;
            }
        };
        let v = &mut self.view;
        strip.separator();
        if strip
            .selectable_label(
                !v.emi && v.zoom.is_none() && v.pin.is_none(),
                crate::i18n::tr("主峰"),
            )
            .on_hover_text(crate::i18n::tr("恢复全频范围，定位幅值最大的交流频点"))
            .clicked()
        {
            v.focus(false);
        }
        let help = if data.nyquist_hz < EMI_LOW {
            "奈奎斯特频率低于 150 kHz，无法覆盖初筛频段"
        } else if data.emi_peak.is_none() {
            "150 kHz 至 30 MHz 范围内无可用交流谱峰"
        } else {
            "定位 150 kHz 至 30 MHz 内的最高谱线，受采样带宽限制。仅用于仿真筛查，不能判定合规。"
        };
        if strip
            .add_enabled(
                data.emi_peak.is_some(),
                Button::selectable(v.emi, crate::i18n::tr("EMI 初筛")),
            )
            .on_hover_text(crate::i18n::tr(help))
            .on_disabled_hover_text(crate::i18n::tr(help))
            .clicked()
        {
            v.focus(true);
        }
        if width >= 660.
            && strip
                .selectable_label(!v.linear, crate::i18n::tr("对数频轴"))
                .on_hover_text(crate::i18n::tr("切换线性与对数频率刻度"))
                .clicked()
        {
            v.linear = !v.linear;
        }
        let mut right = ui.new_child(
            UiBuilder::new()
                .layout(Layout::right_to_left(Align::Center))
                .max_rect(top.shrink2(vec2(10., 3.))),
        );
        if right
            .button(crate::i18n::tr("频谱 CSV"))
            .on_hover_text(crate::i18n::tr(
                "导出当前通道完整的单边频谱，包含数据来源和测点",
            ))
            .clicked()
        {
            *action = Some(Action::SpectrumCsv);
        }
        let available = Rect::from_min_max(
            pos2(strip.min_rect().right() + 6., top.top()),
            pos2(right.min_rect().left() - 7., top.bottom()),
        );
        // Probe names can be substantially longer in English. Prefer the
        // complete name, then the source alone, then the compact readout.
        let caption = [origin, source_name.clone()]
            .into_iter()
            .map(|s| p.layout_no_wrap(s, FontId::proportional(type_size(&p, 13.)), MUTED))
            .find(|g| g.size().x + 2. <= available.width());
        let show_source_below = caption.is_none();
        if let Some(galley) = caption {
            let at = available.left_center() - vec2(0., galley.size().y * 0.5);
            p.galley(at, galley, MUTED);
        }
        let side = width >= 780. && area.height() >= 210.;
        let side_width = if side {
            let min = if crate::i18n::english() { 244. } else { 200. };
            (width * 0.22).clamp(min, 250.)
        } else {
            0.
        };
        let info = area
            .with_min_x(area.right() - side_width)
            .with_min_y(top.bottom());
        let graph = Rect::from_min_max(
            top.left_bottom() + vec2(48., 8.),
            pos2(
                info.left() - 29.,
                area.bottom() - if side { 28. } else { 47. },
            ),
        );
        if graph.width() < 50. || graph.height() < 20. {
            return;
        }
        let readout = v.draw(ui, graph, data);
        if side {
            details(&p, info, data, readout, v.pin.is_some());
            if info.height() > 461. {
                v.peak_list(
                    ui,
                    info.with_min_y(info.top() + 355.),
                    &cache.peaks[usize::from(v.emi)],
                    data.channel,
                );
            }
        } else {
            let bottom = area.with_min_y(area.bottom() - 24.);
            p.rect_filled(bottom, 0, BG);
            let txt = if let Some(b) = readout {
                format!(
                    "{}    {}    {}",
                    hz(b.hz),
                    db(b, data.channel),
                    rms(b, data.channel)
                )
            } else {
                "无交流谱峰".into()
            };
            let msg = if show_source_below {
                format!("{source_name}    ·    {txt}")
            } else if v.pin.is_some() {
                format!("已锁定   {txt}")
            } else {
                txt
            };
            label(
                &p,
                bottom.left_center() + vec2(10., 0.),
                Align2::LEFT_CENTER,
                msg,
                13.,
                INK,
            );
            label(
                &p,
                bottom.right_center() - vec2(11., 0.),
                Align2::RIGHT_CENTER,
                if width >= 650. {
                    format!(
                        "Hann    ·    Δf {}    ·    非合规测试",
                        hz(data.resolution_hz)
                    )
                } else {
                    "非合规测试".into()
                },
                12.,
                MUTED,
            );
        }
    }
}

struct Axis {
    area: Rect,
    start: f64,
    span: f64,
    log: bool,
}

impl Axis {
    fn new(area: Rect, low: f64, high: f64, linear: bool) -> Self {
        let log = !linear;
        let start = if log { low.ln() } else { low };
        let span = if log { high.ln() } else { high } - start;
        Self {
            area,
            start,
            span,
            log,
        }
    }
    fn hz(&self, x: f32) -> f64 {
        let u = ((x - self.area.left()) / self.area.width()).clamp(0., 1.);
        let t = self.start + f64::from(u) * self.span;
        if self.log {
            t.exp()
        } else {
            t
        }
    }
    fn x(&self, h: f64) -> f32 {
        let t = if self.log { h.ln() } else { h };
        self.area.left() + self.area.width() * ((t - self.start) / self.span) as f32
    }

    fn ticks(&self, p: &Painter) {
        let a = self.area;
        let low = self.hz(a.left());
        let high = self.hz(a.right());
        let mut labels = vec![low];
        if self.log && high / low > 2. {
            let first = low.log10().floor() as i32;
            let last = high.log10().floor() as i32;
            for k in first..=last {
                for factor in [1., 2., 5.] {
                    let f = factor * 10f64.powi(k);
                    if self.x(f) - self.x(*labels.last().unwrap()) > 80.
                        && self.x(f) < a.right() - 80.
                    {
                        labels.push(f);
                    }
                }
            }
        } else {
            let n = (a.width() / 100.).floor().max(1.) as usize;
            labels.extend((1..n).map(|i| low + (high - low) * i as f64 / n as f64));
        }
        labels.push(high);
        for f in labels {
            let x = self.x(f);
            line(p, pos2(x, a.top()), pos2(x, a.bottom()), rgb(0xe0e9f0));
            label(
                p,
                pos2(x, a.bottom() + 13.),
                Align2::CENTER_CENTER,
                hz(f),
                12.,
                MUTED,
            );
        }
    }
}

fn nearest(bins: &[Bin], f: f64) -> Bin {
    let i = bins.partition_point(|b| b.hz < f);
    if i > 0 && (i == bins.len() || f - bins[i - 1].hz < bins[i].hz - f) {
        bins[i - 1]
    } else {
        bins[i]
    }
}

impl View {
    fn draw(&mut self, ui: &mut Ui, a: Rect, data: &Analysis) -> Option<Bin> {
        let p = ui.painter_at(a.expand2(vec2(48., 24.)));
        let all = &data.bins;
        let mut low = all.first()?.hz;
        let mut high = all.last()?.hz;
        if self.emi {
            low = low.max(EMI_LOW);
            high = high.min(EMI_HIGH);
        }
        if high <= low {
            low = (low - data.resolution_hz * 0.5).max(low * 0.5);
            high += data.resolution_hz * 0.5;
        }
        let (lo, hi) = self.zoom.unwrap_or((low, high));
        let axis = Axis::new(a, lo, hi, self.linear);
        let i = all.partition_point(|b| b.hz < lo);
        let j = all.partition_point(|b| b.hz <= hi);
        let bins = &all[i..j];
        let peak = bins
            .iter()
            .filter(|b| b.rms > 0.)
            .max_by(|x, y| x.rms.total_cmp(&y.rms))
            .copied();
        let hit = ui
            .interact(a, ui.id().with("plot"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::Crosshair);
        let hover = hit
            .hover_pos()
            .or_else(|| hit.interact_pointer_pos())
            .filter(|_| !bins.is_empty())
            .map(|at| {
                let f = axis.hz(at.x);
                let wheel = ui.input(|i| i.smooth_scroll_delta.y);
                if wheel.abs() > 0.1 {
                    let span = ((hi - lo) * f64::from((-wheel * 0.008).exp()))
                        .clamp((data.resolution_hz * 8.).min(high - low), high - low);
                    let start =
                        (f - (f - lo) / (hi - lo) * span).clamp(low, (high - span).max(low));
                    self.zoom = Some((start, start + span));
                    self.pin = None;
                    ui.ctx().request_repaint();
                }
                nearest(bins, f)
            });
        if hit.double_clicked() {
            self.focus(self.emi);
        } else if hit.secondary_clicked() {
            self.pin = None;
        } else if hit.clicked() || hit.dragged() {
            self.pin = hover;
        }
        let cursor = self.pin.or(hover).or(peak);
        let top = ((peak.map_or(0., |b| b.db) + 4.) / 10.).ceil() * 10.;
        let divisions = if a.height() < 96. {
            2
        } else if a.height() < 225. {
            4
        } else {
            6
        };
        let span = 120.;
        let y = |b: Bin| a.top() + a.height() * ((top - b.db) / span).clamp(0., 1.) as f32;
        p.rect_filled(a, 0, rgb(0xfcfdfe));
        if !self.emi && hi > EMI_LOW && lo < EMI_HIGH {
            p.rect_filled(
                a.with_min_x(axis.x(lo.max(EMI_LOW)))
                    .with_max_x(axis.x(hi.min(EMI_HIGH))),
                0,
                rgb(0xf0f6fa),
            );
        }
        axis.ticks(&p);
        for k in 0..=divisions {
            let u = k as f32 / divisions as f32;
            let at = pos2(a.left(), a.top() + a.height() * u);
            line(&p, at, pos2(a.right(), at.y), rgb(0xdfe9f0));
            label(
                &p,
                at - vec2(7., 0.),
                Align2::RIGHT_CENTER,
                format!("{:.0}", top - span * f64::from(u)),
                12.,
                MUTED,
            );
        }
        inside(&p, a, BORDER);
        let color = COLORS[data.channel - 1];
        let plot = p.with_clip_rect(a.expand(1.));
        // Preserve both extrema in every screen column. A thin switching
        // harmonic must not disappear when the capture outgrows the viewport.
        let mut line_points = Vec::with_capacity(bins.len().min(a.width() as usize * 3));
        let mut start = 0;
        while start < bins.len() {
            let x = axis.x(bins[start].hz);
            let mut end = start + 1;
            let (mut min, mut max) = (start, start);
            while end < bins.len() && axis.x(bins[end].hz) - x < 0.85 {
                if bins[end].rms > bins[max].rms {
                    max = end;
                }
                if bins[end].rms < bins[min].rms {
                    min = end;
                }
                end += 1;
            }
            let point = |idx: usize| pos2(axis.x(bins[idx].hz), y(bins[idx]));
            line_points.push(point(min.min(max)));
            if min != max {
                line_points.push(point(min.max(max)));
            }
            start = end;
        }
        if peak.is_some() {
            plot.add(Shape::line(line_points, (1.3, color)));
        } else {
            label(
                &plot,
                a.center(),
                Align2::CENTER_CENTER,
                "无交流谱峰",
                13.,
                MUTED,
            );
        }
        if let Some(b) = cursor {
            let pt = pos2(axis.x(b.hz), y(b));
            plot.line_segment([pos2(pt.x, a.top()), pos2(pt.x, a.bottom())], (1., COPPER));
            plot.circle(pt, 3.6, WHITE, (1.8, COPPER));
        }
        cursor
    }
    fn peak_list(&mut self, ui: &mut Ui, area: Rect, peaks: &[Bin], channel: usize) {
        let p = ui.painter_at(area);
        line(&p, area.left_top(), area.right_top(), BORDER);
        let title = if self.emi {
            "EMI 频段谱峰"
        } else {
            "全频段谱峰"
        };
        label(
            &p,
            area.min + vec2(13., 17.),
            Align2::LEFT_CENTER,
            title,
            13.,
            INK,
        );
        label(
            &p,
            area.right_top() + vec2(-14., 17.),
            Align2::RIGHT_CENTER,
            "点击定位",
            12.,
            MUTED,
        );
        for (k, &b) in peaks.iter().enumerate() {
            let y = area.top() + 34. + k as f32 * 30.;
            if y + 30. > area.bottom() {
                break;
            }
            let r = Rect::from_min_size(pos2(area.left() + 6., y), vec2(area.width() - 12., 28.));
            let hit = ui
                .interact(r, ui.id().with(("peak", k)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if hit.clicked() {
                self.pin = Some(b);
                self.zoom = None;
            }
            if hit.hovered() || self.pin == Some(b) {
                p.rect_filled(r, 4, MINT);
            }
            label(
                &p,
                r.left_center() + vec2(7., 0.),
                Align2::LEFT_CENTER,
                hz(b.hz),
                13.,
                INK,
            );
            label(
                &p,
                r.right_center() - vec2(7., 0.),
                Align2::RIGHT_CENTER,
                db(b, channel),
                13.,
                TEAL,
            );
        }
    }
}

fn details(p: &Painter, area: Rect, data: &Analysis, cursor: Option<Bin>, pinned: bool) {
    let p = &p.with_clip_rect(area);
    p.rect_filled(area, 0, BG);
    line(p, area.left_top(), area.left_bottom(), BORDER);
    let text = |dy: f32, s: &str, size: f32, c: Color32| {
        label(p, area.min + vec2(13., dy), Align2::LEFT_CENTER, s, size, c)
    };
    let unit = if data.channel == 1 { "dBµA" } else { "dBµV" };
    let title = if pinned {
        "锁定游标"
    } else {
        "游标读数"
    };
    text(16., &format!("{title}    ·    {unit}"), 13., MUTED);
    if let Some(b) = cursor {
        text(42., &hz(b.hz), 20., INK);
        text(66., &db(b, data.channel), 15., COLORS[data.channel - 1]);
        text(87., &rms(b, data.channel), 13., INK);
    } else {
        text(50., "无交流谱峰", 14., MUTED);
    }
    let separator = |dy: f32| {
        line(
            p,
            area.left_top() + vec2(12., dy),
            area.right_top() + vec2(-12., dy),
            BORDER,
        )
    };
    separator(102.);
    if data.nyquist_hz < EMI_LOW {
        text(119., "EMI    ·    未覆盖 150 kHz", 12.5, WARN);
    } else {
        text(
            119.,
            &format!("EMI    150 kHz 至 {}", hz(data.nyquist_hz.min(EMI_HIGH))),
            12.5,
            INK,
        );
    }
    if let Some(b) = data.emi_peak {
        text(
            140.,
            &format!("{}   {:.1} {unit}", hz(b.hz), b.db),
            13.,
            COPPER,
        );
    } else {
        text(140., "无可用谱峰", 13., MUTED);
    }
    text(161., "仅作频段初筛，非合规测试", 12., MUTED);
    if area.height() >= 235. {
        separator(176.);
        text(
            192.,
            &format!("Hann    ·    Δf {}", hz(data.resolution_hz)),
            13.,
            INK,
        );
        let mode = if data.resampled {
            "重采样"
        } else {
            "采样率"
        };
        text(
            213.,
            &format!("{mode}    {}", hz(data.sample_hz)),
            13.,
            MUTED,
        );
    }
    if area.height() >= 352. {
        text(
            234.,
            &format!("样本数    {}    ·    已去直流", data.samples),
            13.,
            MUTED,
        );
        separator(250.);
        text(270., "单击锁定，右键取消", 13., INK);
        text(291., "滚轮缩放，双击复位", 13., INK);
        text(317., "谱线幅值为单边 RMS。", 12.5, MUTED);
        text(337., "可能存在混叠和频谱泄漏。", 12.5, MUTED);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{self, Language};
    use std::f64::consts::TAU;

    fn record() -> Vec<[f64; 4]> {
        (0..1000)
            .map(|i| {
                let t = i as f64;
                [t, (TAU * 0.02 * t).sin(), 12. * (TAU * 0.24 * t).cos(), 2.]
            })
            .collect()
    }
    fn signal(trace: &[[f64; 4]], source: Source) -> Signal<'_> {
        Signal {
            trace,
            source,
            peak: 1.,
            rms: 0.5,
            name: "",
            channels: ["L1", "L1", "R1"],
        }
    }

    #[test]
    fn cache_tracks_source_and_probe_and_view_changes_do_not_affect_csv() {
        let trace = record();
        let mut panel = Spectrum::default();
        panel.sync(&signal(&trace, Source::Simulation));
        let csv = String::from_utf8(panel.csv().unwrap()).unwrap();
        assert!(csv.contains("simulation,1,\"L1\",A,dBµA"));
        panel.view.pin = panel.cache.as_ref().unwrap().data.as_ref().unwrap().peak;
        panel.sync(&signal(&trace, Source::Simulation));
        assert!(panel.view.pin.is_some());
        panel.channel = 1;
        panel.sync(&signal(&trace, Source::Residual));
        assert!(panel.view.pin.is_none());
        let full = panel.csv().unwrap();
        assert!(String::from_utf8_lossy(&full).contains("synthetic_residual,2,\"L1\",V,dBµV"));
        panel.view.focus(true);
        panel.view.zoom = Some((160_000., 220_000.));
        panel.sync(&signal(&trace, Source::Residual));
        assert_eq!(panel.csv().unwrap(), full);
        panel.sync(&signal(&trace, Source::Synthetic));
        assert_ne!(panel.csv().unwrap(), full);
        panel.invalidate();
        assert!(panel.csv().is_err());
        panel.sync(&signal(&trace[..12], Source::Synthetic));
        assert!(panel.csv().is_err());
    }

    #[test]
    fn spectrum_marker_and_controls_fit_short_and_expanded_views() {
        let ctx = Context::default();
        crate::theme::setup(&ctx);
        let trace = record();
        let mut panel = Spectrum {
            channel: 1,
            ..Default::default()
        };
        let original = i18n::current();
        for language in [Language::English, Language::Chinese] {
            i18n::set(language);
            let expected = match language {
                Language::English => [
                    "Current",
                    "Voltage 1",
                    "Voltage 2",
                    "Peak",
                    "EMI scan",
                    "FFT CSV",
                ],
                Language::Chinese => ["电流", "电压 1", "电压 2", "主峰", "EMI 初筛", "频谱 CSV"],
            };
            let (source, notice) = match language {
                Language::English => ("Synthetic", "Screening only"),
                Language::Chinese => ("合成含噪", "非合规测试"),
            };
            for font_px in [13, 14] {
                crate::theme::typography(&ctx, font_px);
                for size in [
                    vec2(470., 129.),
                    vec2(520., 144.),
                    vec2(600., 144.),
                    vec2(660., 170.),
                    vec2(780., 610.),
                    vec2(960., 245.),
                    vec2(1400., 680.),
                ] {
                    let area = Rect::from_min_size(Pos2::ZERO, size);
                    panel.view.focus(true);
                    let out = ctx.run(
                        RawInput {
                            screen_rect: Some(area),
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                                let mut input = signal(&trace, Source::Synthetic);
                                input.channels = if size.x == 600. {
                                    ["原边电流", "副边桥电压折算至原边", "原边桥电压"]
                                } else {
                                    ["L1 电流", "L1 电压", "R1 电压"]
                                };
                                panel.show(ui, area, input, &mut None);
                            });
                        },
                    );
                    let mut controls = vec![];
                    let mut labels = vec![];
                    let mut found_peak = false;
                    for item in out.shapes {
                        let Shape::Text(t) = item.shape else { continue };
                        let name = t.galley.text();
                        found_peak |= name.contains("240 kHz");
                        if language == Language::English {
                            assert!(
                                !name.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)),
                                "Untranslated caption {name}"
                            );
                        }
                        let rect = t.visual_bounding_rect();
                        assert!(
                            item.clip_rect.expand(1.).contains_rect(rect),
                            "{language:?} {size:?} {name} {rect:?} {:?}",
                            item.clip_rect
                        );
                        for (prev, r) in &labels {
                            assert!(
                                !rect.shrink(1.).intersects(*r),
                                "{language:?} {size:?} {name} {rect:?} overlaps {prev} {r:?}"
                            );
                        }
                        labels.push((name.to_owned(), rect));
                        if expected.contains(&name) {
                            assert!(area.contains_rect(rect), "{language:?} {size:?} {name}");
                            controls.push(name.to_owned());
                        }
                    }
                    assert_eq!(controls, expected, "{language:?} {size:?}");
                    assert!(found_peak);
                    for caption in [source, notice] {
                        assert!(
                            labels.iter().any(|(s, _)| s.contains(caption)),
                            "Missing {caption} in {size:?}"
                        );
                    }
                }
            }
        }
        i18n::set(original);
    }

    #[test]
    fn log_and_linear_scales_invert_and_choose_closest_bin() {
        let area = Rect::from_min_size(pos2(120., 90.), vec2(730., 260.));
        let data = analyze(&record(), 1, Source::Simulation).unwrap();
        for linear in [false, true] {
            let axis = Axis::new(area, 1e3, 500e3, linear);
            for b in &data.bins {
                assert_eq!(nearest(&data.bins, axis.hz(axis.x(b.hz))), *b);
            }
        }
    }
}
