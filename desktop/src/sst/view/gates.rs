//! Synchronized gate, diode and analog probes. Paint the solver's exact
//! discontinuities rather than resampling them at the screen refresh rate.
use super::*;
use std::fmt::Write;
use wl_studio::sst_detail::Event;

#[derive(Clone, Copy)]
pub(super) struct Window {
    count: usize,
    cursor: f32,
}
impl Default for Window {
    fn default() -> Self {
        Self {
            count: 2,
            cursor: 0.25,
        }
    }
}

impl Window {
    fn events(self, x: &Input, out: &Output, cycle: usize) -> Result<Vec<Event>, String> {
        let count = self.count.min(out.samples.len() - 1);
        let first = cycle.min(out.samples.len() - count);
        out.events(x, first, count)
    }
}

pub(super) fn csv(
    x: &Input,
    out: &Output,
    cycle: usize,
    window: Window,
) -> Result<Vec<u8>, String> {
    let mut text=String::from("cycle,record_us,cycle_us,grid_a,link_v,output_v,primary_a,afe_v,primary_v,secondary_v,gates,diodes");
    for prefix in ["gate", "diode"] {
        for i in 1..=12 {
            write!(text, ",q{i}_{prefix}").unwrap();
        }
    }
    text.push('\n');
    for row in window.events(x, out, cycle)? {
        let e = row.edge;
        write!(
            text,
            "{},{},{},{},{},{},{},{},{},{},{},{}",
            row.cycle,
            row.record_us,
            e.time_us,
            e.grid_a,
            e.link_v,
            e.output_v,
            e.primary_a,
            e.afe_v,
            e.primary_v,
            e.secondary_v,
            e.gates,
            e.diodes
        )
        .unwrap();
        for bits in [e.gates, e.diodes] {
            for i in 0..12 {
                write!(text, ",{}", bits >> i & 1).unwrap();
            }
        }
        text.push('\n');
    }
    Ok(text.into_bytes())
}

pub(super) fn show(
    ui: &mut Ui,
    area: Rect,
    state: &mut State,
    x: &Input,
    out: &Output,
) -> Option<Action> {
    let first = state.select_cycle(ui, area.with_max_y(area.top() + 36.), x, out);
    let header = area
        .with_min_y(area.top() + 36.)
        .with_max_y(area.top() + 72.);
    let p = ui.painter_at(area);
    p.rect_filled(header, 0, BG);
    let mut controls = ui.new_child(
        UiBuilder::new()
            .max_rect(header.shrink2(vec2(12., 0.)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    controls.label(tr("DAB 周期数"));
    for n in [1, 2, 10, 20] {
        controls.selectable_value(&mut state.window.count, n, n.to_string());
    }
    controls.separator();
    controls.colored_label(TEAL, tr("门极导通"));
    controls.colored_label(COPPER, tr("二极管续流"));
    let export = controls
        .with_layout(Layout::right_to_left(Align::Center), |u| {
            let res = u.button(tr("开关事件 CSV"));
            if area.width() > 1020. {
                u.colored_label(
                    MUTED,
                    format!(
                        "{}  {:.1} ns",
                        tr("死区时间"),
                        x.switching.as_ref()?.dead_ns
                    ),
                );
            }
            res.clicked().then_some(Action::SstEdges)
        })
        .inner;
    let events = match state.window.events(x, out, first) {
        Ok(v) if v.len() >= 2 => v,
        _ => {
            label(
                &p,
                area.center(),
                Align2::CENTER_CENTER,
                "请先按 F5 求解当前 SST 工况。",
                14.,
                WARN,
            );
            return None;
        }
    };
    let r = Rect::from_min_max(
        header.left_bottom() + vec2(132., 34.),
        area.right_bottom() - vec2(40., 31.),
    );
    if r.height() < 185. {
        return None;
    }
    let origin = events[0].record_us;
    let span = events.last()?.record_us - origin;
    let sx = |us: f64| r.left() + r.width() * ((us - origin) / span) as f32;
    let hit = ui
        .interact(r, ui.id().with("gate-time"), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::Crosshair);
    if let Some(pos) = hit.interact_pointer_pos() {
        state.window.cursor = ((pos.x - r.left()) / r.width()).clamp(0., 1.);
    }
    let fraction = hit
        .hover_pos()
        .map_or(state.window.cursor, |pos| (pos.x - r.left()) / r.width());
    let time = origin + span * fraction as f64;
    let idx = events
        .partition_point(|e| e.record_us <= time)
        .saturating_sub(1);
    let row = &events[idx];
    let e = &row.edge;
    let interpolate = |value: fn(&wl_studio::sst::Edge) -> f64| {
        let Some(next) = events.get(idx + 1) else {
            return value(e);
        };
        if next.record_us <= row.record_us {
            return value(e);
        }
        let f = (time - row.record_us) / (next.record_us - row.record_us);
        value(e) + (value(&next.edge) - value(e)) * f
    };
    let grid_step = if r.width() > 790. { 10 } else { 5 };
    for i in 0..=grid_step {
        let t = span * i as f64 / grid_step as f64;
        let v = sx(origin + t);
        line(&p, pos2(v, r.top()), pos2(v, r.bottom()), BAR);
        plain_label(
            &p,
            pos2(v, r.bottom() + 15.),
            Align2::CENTER_CENTER,
            format!("{t:.2}"),
            12.,
            MUTED,
        );
    }
    let y = header.bottom() + 17.;
    plain_label(
        &p,
        pos2(area.left() + 13., y),
        Align2::LEFT_CENTER,
        format!("t₀  {:.3} ms", origin / 1000.),
        13.,
        MUTED,
    );
    plain_label(
        &p,
        pos2(r.left(), y),
        Align2::LEFT_CENTER,
        format!(
            "+ {:.3} µs      ·      #{}      ·      {}  {:.2} A",
            time - origin,
            row.cycle,
            tr("电网电流"),
            interpolate(|a| a.grid_a)
        ),
        13.,
        INK,
    );
    plain_label(
        &p,
        pos2(r.right(), y),
        Align2::RIGHT_CENTER,
        format!(
            "{}  {:.2} V      ·      {}  {:.2} V",
            tr("中压母线"),
            interpolate(|a| a.link_v),
            tr("低压输出"),
            interpolate(|a| a.output_v)
        ),
        13.,
        INK,
    );
    plain_label(
        &p,
        pos2(r.left() - 16., r.bottom() + 15.),
        Align2::RIGHT_CENTER,
        "µs",
        12.,
        MUTED,
    );

    let h = r.height() / 20.;
    let dim = if h < 18. { 11.5 } else { 13. };
    for n in 0..12 {
        let bit = 1u16 << n;
        let top = r.top() + n as f32 * h;
        let title = match n / 4 {
            0 => "AFE",
            1 => "MV",
            _ => "LV",
        };
        let color = if e.diodes & bit != 0 {
            COPPER
        } else if e.gates & bit != 0 {
            TEAL
        } else {
            MUTED
        };
        if n % 4 == 0 {
            line(&p, pos2(area.left(), top), pos2(r.right(), top), BORDER);
            plain_label(
                &p,
                pos2(area.left() + 14., top + h * 2.),
                Align2::LEFT_CENTER,
                title,
                13.,
                INK,
            );
        }
        plain_label(
            &p,
            pos2(r.left() - 65., top + h * 0.5),
            Align2::LEFT_CENTER,
            format!("Q{}", n + 1),
            dim,
            color,
        );
        plain_label(
            &p,
            pos2(r.left() - 12., top + h * 0.5),
            Align2::RIGHT_CENTER,
            if e.diodes & bit != 0 {
                "D"
            } else if e.gates & bit != 0 {
                "1"
            } else {
                "0"
            },
            dim,
            color,
        );
        let baseline = top + h * 0.82;
        line(&p, pos2(r.left(), baseline), pos2(r.right(), baseline), BAR);
        for pair in events.windows(2) {
            let a = &pair[0];
            let b = &pair[1];
            let left = sx(a.record_us);
            let right = sx(b.record_us);
            let gated = a.edge.gates & bit != 0;
            if (gated || a.edge.diodes & bit != 0) && right > left {
                let rr = Rect::from_min_max(
                    pos2(left, top + 0.16 * h),
                    pos2((left + 0.8).max(right).min(r.right()), baseline),
                );
                p.rect_filled(rr, 0, if gated { MINT } else { rgb(0xf5c698) });
                line(
                    &p,
                    rr.left_top(),
                    rr.right_top(),
                    if gated { TEAL } else { COPPER },
                );
            }
            if (a.edge.gates ^ b.edge.gates) & bit != 0 {
                line(&p, pos2(right, baseline), pos2(right, top + 0.16 * h), TEAL);
            }
        }
    }
    type Probe = (
        &'static str,
        fn(&wl_studio::sst::Edge) -> f64,
        &'static str,
        Color32,
    );
    let channels: [Probe; 3] = [
        ("AFE", |v| v.afe_v, "V", BLUE),
        ("MV / LV", |v| v.primary_v, "V", BLUE),
        ("T1", |v| v.primary_a, "A", TEAL),
    ];
    let plot_h = h * 8. / 3.;
    for (n, (name, read, unit, color)) in channels.into_iter().enumerate() {
        let top = r.top() + h * 12. + n as f32 * plot_h;
        let mid = top + plot_h * 0.5;
        line(&p, pos2(area.left(), top), pos2(r.right(), top), BORDER);
        line(&p, pos2(r.left(), mid), pos2(r.right(), mid), BAR);
        let mut max = events
            .iter()
            .map(|e| read(&e.edge).abs())
            .fold(0.01, f64::max);
        if n == 1 {
            max = events
                .iter()
                .map(|e| e.edge.secondary_v.abs())
                .fold(max, f64::max);
        }
        let map = |v: f64| mid - (v / max) as f32 * plot_h * 0.4;
        let trace = |value: fn(&wl_studio::sst::Edge) -> f64, tint: Color32| {
            let path = events
                .iter()
                .map(|item| pos2(sx(item.record_us), map(value(&item.edge))))
                .collect();
            p.add(Shape::line(path, (1.45, tint)));
        };
        trace(read, color);
        if n == 1 {
            trace(|v| v.secondary_v, COPPER);
            plain_label(
                &p,
                pos2(area.left() + 12., mid - 7.),
                Align2::LEFT_CENTER,
                format!("MV   {:.1} V", interpolate(read)),
                dim,
                BLUE,
            );
            plain_label(
                &p,
                pos2(area.left() + 12., mid + 7.),
                Align2::LEFT_CENTER,
                format!("LV    {:.1} V", interpolate(|v| v.secondary_v)),
                dim,
                COPPER,
            );
        } else {
            plain_label(
                &p,
                pos2(area.left() + 12., mid),
                Align2::LEFT_CENTER,
                format!("{name}   {:.2} {unit}", interpolate(read)),
                dim,
                color,
            );
        }
    }
    inside(&p, r, BORDER);
    line(&p, pos2(sx(time), r.top()), pos2(sx(time), r.bottom()), INK);
    export
}
