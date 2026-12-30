//! Probe the selected leg at a local switching instant. Edges include both
//! limits of a gate transition, so a cursor on an edge uses its right limit.
use super::*;

pub(super) fn show(
    ui: &mut Ui,
    r: Rect,
    state: &mut Editor,
    x: &Input,
    out: &Output,
) -> Option<(u16, u16)> {
    let cycle = scope::index(&out.samples, state.time_ms.unwrap_or(x.step_ms)).max(1);
    let events = out.edges(x, cycle).ok()?;
    let end = events.last()?.time_us;
    if end <= 0. {
        return None;
    }
    let plot = r
        .shrink2(vec2(22., 0.))
        .with_min_y(r.top() + 37.)
        .with_max_y(r.bottom() - 25.)
        .with_min_x(r.left() + 64.);
    let interaction = ui
        .interact(
            plot,
            ui.id().with("sst-gate-probe"),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(CursorIcon::Crosshair);
    if let Some(pt) = interaction.interact_pointer_pos() {
        state.cursor = ((pt.x - plot.left()) / plot.width()).clamp(0., 1.);
    }
    let t = state.cursor as f64 * end;
    let index = events.partition_point(|e| e.time_us <= t).saturating_sub(1);
    let event = events[index];
    let p = ui.painter_at(r);
    line(&p, r.left_top(), r.right_top(), BORDER);
    let top = r.left_top() + vec2(14., 17.);
    label(&p, top, Align2::LEFT_CENTER, "桥臂驱动", 14., INK);
    let start = out.samples[cycle - 1].time_ms;
    plain_label(
        &p,
        r.right_top() + vec2(-16., 17.),
        Align2::RIGHT_CENTER,
        format!("{start:.3} ms    +    {t:.3} µs"),
        14.,
        INK,
    );
    if r.width() > 640. {
        for (dx, title, col) in [(134., "门极开启", TEAL), (241., "二极管续流", COPPER)] {
            let a = top + vec2(dx, 0.);
            p.circle_filled(a, 4., col);
            label(
                &p,
                a + vec2(10., 0.),
                Align2::LEFT_CENTER,
                title,
                13.,
                MUTED,
            );
        }
    }
    let hi = match state.selected {
        Part::Q(n) => n & !1,
        Part::Grid | Part::L1 | Part::R1 | Part::C1 => 0,
        Part::C2 | Part::Load => 8,
        _ => 4,
    };
    let tx = |time: f64| plot.left() + (time / end) as f32 * plot.width();
    for i in 0..=4 {
        let u = i as f64 * end / 4.;
        let at = tx(u);
        line(&p, pos2(at, plot.top()), pos2(at, plot.bottom()), BORDER);
        plain_label(
            &p,
            pos2(at, r.bottom() - 13.),
            Align2::CENTER_CENTER,
            format!("{u:.2}"),
            12.,
            MUTED,
        );
    }
    plain_label(
        &p,
        pos2(r.left() + 22., r.bottom() - 13.),
        Align2::LEFT_CENTER,
        "µs",
        12.,
        MUTED,
    );
    for (n, q) in [hi, hi + 1].into_iter().enumerate() {
        let y = plot.top() + plot.height() * (0.25 + 0.5 * n as f32);
        plain_label(
            &p,
            pos2(r.left() + 16., y),
            Align2::LEFT_CENTER,
            format!("G{}", q + 1),
            13.5,
            INK,
        );
        let mask = 1 << q;
        for pair in events.windows(2) {
            let left = tx(pair[0].time_us);
            let right = tx(pair[1].time_us);
            if right <= left {
                continue;
            }
            let color = if pair[0].gates & mask != 0 {
                TEAL
            } else if pair[0].diodes & mask != 0 {
                COPPER
            } else {
                BAR
            };
            p.rect_filled(
                Rect::from_min_max(pos2(left, y - 8.), pos2(right, y + 8.)),
                0,
                color,
            );
        }
    }
    line(&p, pos2(tx(t), plot.top()), pos2(tx(t), plot.bottom()), INK);
    p.circle_filled(pos2(tx(t), plot.top()), 3., INK);
    Some((event.gates, event.diodes))
}
