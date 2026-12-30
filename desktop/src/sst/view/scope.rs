use super::*;

struct Trace(&'static str, &'static str, Color32, fn(&Sample) -> f64);
fn channels(tab: usize) -> [Vec<Trace>; 2] {
    match tab {
        1 => [
            vec![Trace("电网电压", "V", BLUE, |s| s.grid_v)],
            vec![Trace("电网电流", "A", TEAL, |s| s.grid_a)],
        ],
        2 => [
            vec![Trace("电网功率", "kW", BLUE, |s| s.grid_kw)],
            vec![
                Trace("负载功率", "kW", COPPER, |s| s.load_kw),
                Trace("DAB", "kW", TEAL, |s| s.dab_kw),
            ],
        ],
        3 => [
            vec![
                Trace("原边峰值", "A", COPPER, |s| s.dab_peak_a),
                Trace("原边有效值", "A", BLUE, |s| s.dab_rms_a),
            ],
            vec![Trace("移相角", "°", TEAL, |s| s.phase_deg)],
        ],
        _ => [
            vec![Trace("中压母线", "V", BLUE, |s| s.link_v)],
            vec![Trace("低压输出", "V", TEAL, |s| s.output_v)],
        ],
    }
}

// Keep the extrema of each pixel bucket in time order, including brief spikes.
fn envelope(samples: &[Sample], width: usize, value: fn(&Sample) -> f64) -> Vec<&Sample> {
    let n = samples.len().div_ceil(width.max(1));
    if n <= 2 {
        return samples.iter().collect();
    }
    let mut points = vec![&samples[0]];
    for group in samples.chunks(n) {
        let mut lo = &group[0];
        let mut hi = lo;
        for s in &group[1..] {
            if value(s) < value(lo) {
                lo = s;
            }
            if value(s) > value(hi) {
                hi = s;
            }
        }
        if lo.time_ms > hi.time_ms {
            std::mem::swap(&mut lo, &mut hi);
        }
        points.extend([lo, hi]);
    }
    points.push(samples.last().unwrap());
    points
}

fn chart(
    p: &Painter,
    r: Rect,
    samples: &[Sample],
    traces: &[Trace],
    cursor: &Sample,
    step: f64,
    ticks: usize,
) {
    let t0 = samples[0].time_ms;
    let t1 = samples.last().unwrap().time_ms;
    let x = |t| r.left() + r.width() * ((t - t0) / (t1 - t0)) as f32;
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for Trace(_, _, _, value) in traces {
        for s in samples {
            lo = lo.min(value(s));
            hi = hi.max(value(s));
        }
    }
    let span = (hi - lo).max(0.1);
    let mid = (hi + lo) * 0.5;
    let y = |v| r.center().y - r.height() * ((v - mid) / (span * 1.13)) as f32;
    let decimals = if span >= 30. {
        0
    } else if span >= 3. {
        1
    } else {
        2
    };
    for i in 0..=ticks {
        let h = r.left() + i as f32 * r.width() / ticks as f32;
        line(p, pos2(h, r.top()), pos2(h, r.bottom()), BAR);
    }
    let steps = if r.height() > 155. {
        4
    } else if r.height() > 74. {
        2
    } else {
        1
    };
    for i in 0..=steps {
        let a = mid + span * (i as f64 / steps as f64 - 0.5);
        line(p, pos2(r.left(), y(a)), pos2(r.right(), y(a)), BAR);
        plain_label(
            p,
            pos2(r.left() - 8., y(a)),
            Align2::RIGHT_CENTER,
            format!("{a:.decimals$}"),
            12.,
            MUTED,
        );
    }
    inside(p, r, BORDER);
    if (t0..=t1).contains(&step) {
        p.add(Shape::dashed_line(
            &[pos2(x(step), r.top()), pos2(x(step), r.bottom())],
            (1.3, COPPER),
            4.,
            3.,
        ));
    }
    let mut key = r.left();
    for Trace(name, unit, color, value) in traces {
        let text = format!("{}   {:.2} {}", tr(name), value(cursor), unit);
        let label = p.text(
            pos2(key, r.top() - 16.),
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(type_size(p, 13.5)),
            *color,
        );
        key = label.right() + 22.;
        let points = envelope(samples, r.width() as usize, *value)
            .iter()
            .map(|s| pos2(x(s.time_ms), y(value(s))))
            .collect();
        p.add(Shape::line(points, Stroke::new(1.45, *color)));
    }
    let u = x(cursor.time_ms);
    line(p, pos2(u, r.top()), pos2(u, r.bottom()), MUTED);
    for Trace(_, _, color, value) in traces {
        p.circle(pos2(u, y(value(cursor))), 3.7, *color, (1., WHITE));
    }
}

pub(super) fn index(samples: &[Sample], t: f64) -> usize {
    let i = samples
        .partition_point(|s| s.time_ms < t)
        .min(samples.len() - 1);
    if i > 0 && t - samples[i - 1].time_ms < samples[i].time_ms - t {
        i - 1
    } else {
        i
    }
}

pub(super) fn show(ui: &mut Ui, area: Rect, x: &Input, out: &Output, state: &mut State) {
    let mut tab = ui.new_child(
        UiBuilder::new()
            .max_rect(area.with_max_y(area.top() + 37.).shrink2(vec2(11., 0.)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    if area.width() < 770. {
        tab.spacing_mut().button_padding.x = 4.;
        tab.spacing_mut().item_spacing.x = 3.;
    }
    for (i, name) in ["母线响应", "交流侧", "功率传输", "DAB 电流", "开关周期"]
        .iter()
        .enumerate()
    {
        tab.selectable_value(&mut state.tab, i, tr(name));
    }
    let p = ui.painter_at(area);
    let samples = &out.samples;
    if samples.len() < 2 {
        return;
    }
    let end = samples.last().unwrap().time_ms;
    let mut time = state.cursor_ms.unwrap_or(x.step_ms).clamp(0., end);
    let zoom = state.zoom && state.tab != 4;
    let (start, stop) = if zoom {
        let radius = (500. / x.grid_hz).min(end * 0.125);
        (
            index(samples, x.step_ms - radius),
            index(samples, x.step_ms + radius),
        )
    } else {
        (0, samples.len() - 1)
    };
    let (lo, hi) = (samples[start].time_ms, samples[stop].time_ms);
    tab.separator();
    if tab
        .button(tr(if state.playing {
            "暂停回放"
        } else {
            "回放波形"
        }))
        .clicked()
    {
        state.playing = !state.playing;
        if state.playing && (state.cursor_ms.is_none() || time >= hi) {
            time = lo;
        }
    }
    if tab.available_width() > 375. {
        let peak = samples
            .iter()
            .max_by(|a, b| a.dab_peak_a.total_cmp(&b.dab_peak_a))
            .unwrap();
        let caption = format!("{}  {:.2} A", tr("全程 T1 峰值"), peak.dab_peak_a);
        tab.with_layout(Layout::right_to_left(Align::Center), |bar| {
            if let Some(limit) = state.project_limit_a {
                let color = if peak.dab_peak_a > limit { WARN } else { MUTED };
                bar.colored_label(color, format!("{}  {:.2} A", tr("工程上限"), limit))
                    .on_hover_text(tr("DAB 工程的原边峰值上限，仅供对照，不触发保护。"));
            }
            if bar
                .button(caption)
                .on_hover_text(tr("定位整个记录中原边电流峰值最大的 DAB 周期。"))
                .clicked()
            {
                state.playing = false;
                state.zoom = false;
                state.tab = 3;
                time = peak.time_ms;
                state.cursor_ms = Some(time);
                ui.ctx().request_repaint();
            }
        });
    }
    if state.playing {
        // Keep fractional time between frames even when a small window
        // contains fewer samples than there are display frames.
        let dt = ui.input(|i| i.stable_dt.min(0.1)) as f64;
        time = (time.max(lo) + dt * (hi - lo) / 6.).min(hi);
        state.cursor_ms = Some(time);
        state.playing = time < hi;
        ui.ctx().request_repaint();
    }
    let strip = area
        .with_min_y(area.top() + 37.)
        .with_max_y(area.top() + 67.)
        .shrink2(vec2(14., 0.));
    let mut tools = ui.new_child(
        UiBuilder::new()
            .max_rect(strip)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let plots = area.with_min_y(strip.bottom());
    if state.tab == 4 {
        let mut i = index(samples, time).max(1);
        tools.spacing_mut().slider_width = (strip.width() - 275.).max(100.);
        tools.label("t (ms)");
        let old = i;
        tools.add(Slider::new(&mut i, 1..=samples.len() - 1).show_value(false));
        if tools.button("‹").clicked() {
            i = i.saturating_sub(1).max(1);
        }
        if tools.button("›").clicked() {
            i = (i + 1).min(samples.len() - 1);
        }
        tools.label(format!("{:.3} ms", samples[i].time_ms));
        if old != i {
            state.playing = false;
            state.cursor_ms = Some(samples[i].time_ms);
        }
        bridge::show(ui, plots, x, out, i);
        return;
    }
    let hint = tools.colored_label(
        COPPER,
        format!(
            "{}   {} → {} kW    ·    {} ms",
            tr("阶跃"),
            x.load_kw,
            x.step_kw,
            x.step_ms
        ),
    );
    hint.on_hover_text(tr("点击曲线固定游标。切到开关周期查看该处的 DAB 波形。"));
    tools.separator();
    let zoom = state.zoom;
    tools.selectable_value(&mut state.zoom, false, tr("全部时段"));
    tools.selectable_value(&mut state.zoom, true, tr("阶跃附近"));
    if zoom != state.zoom {
        state.playing = false;
        ui.ctx().request_repaint();
    }
    if state.tab == 0 && tools.available_width() > 300. {
        let low = samples
            .iter()
            .min_by(|a, b| a.output_v.total_cmp(&b.output_v))
            .unwrap();
        if tools
            .button(format!("{}  {:.1} V", tr("输出最低点"), low.output_v))
            .clicked()
        {
            state.playing = false;
            state.zoom &= (lo..=hi).contains(&low.time_ms);
            time = low.time_ms;
            state.cursor_ms = Some(time);
        }
    }
    let samples = &samples[start..=stop];
    if samples.len() < 2 {
        return;
    }
    let first = samples[0].time_ms;
    let last = samples.last().unwrap().time_ms;
    let bounds = plots
        .with_min_x(area.left() + 69.)
        .with_max_x(area.right() - 34.)
        .with_max_y(area.bottom() - 25.);
    let response = ui
        .interact(bounds, ui.id().with("sst-time"), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::Crosshair);
    let mut selected = time.clamp(first, last);
    if let Some(at) = response
        .interact_pointer_pos()
        .or_else(|| response.hover_pos().filter(|_| !state.playing))
    {
        selected = first
            + (last - first) * (((at.x - bounds.left()) / bounds.width()).clamp(0., 1.) as f64);
        if response.clicked() || response.dragged() {
            state.playing = false;
            state.cursor_ms = Some(selected);
        }
    }
    let cursor = &samples[index(samples, selected)];
    plain_label(
        &p,
        strip.right_center(),
        Align2::RIGHT_CENTER,
        format!("t    {:.3} ms", cursor.time_ms),
        13.5,
        INK,
    );
    let ticks = if bounds.width() > 780. { 8 } else { 4 };
    for (i, traces) in channels(state.tab).iter().enumerate() {
        let h = bounds.height() * 0.5;
        let top = bounds.top() + i as f32 * h;
        let r = bounds.with_min_y(top + 29.).with_max_y(top + h - 3.);
        chart(&p, r, samples, traces, cursor, x.step_ms, ticks);
    }
    for i in 0..=ticks {
        let t = i as f64 / ticks as f64;
        let x = bounds.left() + t as f32 * bounds.width();
        plain_label(
            &p,
            pos2(x, area.bottom() - 14.),
            Align2::CENTER_CENTER,
            format!("{:.2}", first + (last - first) * t),
            12.,
            MUTED,
        );
    }
    plain_label(
        &p,
        pos2(bounds.left() - 28., area.bottom() - 14.),
        Align2::RIGHT_CENTER,
        "ms",
        12.,
        MUTED,
    );
}
