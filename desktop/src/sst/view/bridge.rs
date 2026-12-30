//! Event samples from adjacent DAB periods, or a repeated local SPS solution.
use super::*;

pub(super) fn show(ui: &mut Ui, area: Rect, input: &Input, output: &Output, index: usize) {
    let p = ui.painter_at(area);
    let Ok(data) = output.switching_cycle(input, index) else {
        label(
            &p,
            area.center(),
            Align2::CENTER_CENTER,
            "请先按 F5 求解当前 SST 工况。",
            14.,
            WARN,
        );
        return;
    };
    let sample = output.samples[index];
    let compact = area.width() < 760.;
    let last = data.last().unwrap()[0];
    let plot = Rect::from_min_max(area.min + vec2(61., 29.), area.max - vec2(54., 28.));
    if plot.height() < 25. || plot.width() < 100. {
        return;
    }
    let volts = data
        .iter()
        .map(|v| v[2].abs().max(v[3].abs()))
        .fold(1., f64::max);
    let amps = data.iter().map(|v| v[1].abs()).fold(0.01, f64::max);
    let map = |t: f64, v: f64, m: f64| {
        pos2(
            plot.left() + plot.width() * (t / last) as f32,
            plot.center().y - plot.height() * 0.44 * (v / m) as f32,
        )
    };
    let pointer = ui
        .interact(plot, ui.id().with("local-cycle"), Sense::hover())
        .on_hover_cursor(CursorIcon::Crosshair)
        .hover_pos();
    let nearest = pointer.map(|pt| {
        let t = last * ((pt.x - plot.left()) / plot.width()) as f64;
        let i = data.partition_point(|r| r[0] <= t).saturating_sub(1);
        let mut row = data[i];
        if let Some(b) = data.get(i + 1) {
            if b[0] > row[0] {
                row[1] += (b[1] - row[1]) * (t - row[0]) / (b[0] - row[0]);
            }
        }
        row[0] = t;
        row
    });
    let mut x = area.left() + 14.;
    for (name, col, color, unit) in [
        ("原边桥压", 2, BLUE, "V"),
        ("副边桥压", 3, COPPER, "V"),
        ("T1 原边电流", 1, TEAL, "A"),
    ] {
        let y = area.top() + 14.;
        p.line_segment([pos2(x, y), pos2(x + 17., y)], (2.5, color));
        let caption = if let Some(row) = nearest {
            format!("{}  {:.1} {unit}", tr(name), row[col])
        } else {
            format!("{} ({unit})", tr(name))
        };
        plain_label(
            &p,
            pos2(x + 22., y),
            Align2::LEFT_CENTER,
            caption,
            13.,
            color,
        );
        x += if nearest.is_some() { 161. } else { 132. };
    }
    let head = if let Some(row) = nearest {
        format!("{:.3} µs", row[0])
    } else if compact {
        format!("φ {:.2}°", sample.phase_deg)
    } else {
        format!(
            "{}    ·    φ {:.2}°    ·    {:.2} A RMS",
            tr(if input.switching.is_some() {
                "相邻开关周期"
            } else {
                "局部 SPS 周期"
            }),
            sample.phase_deg,
            sample.dab_rms_a
        )
    };
    plain_label(
        &p,
        area.right_top() + vec2(-11., 14.),
        Align2::RIGHT_CENTER,
        head,
        13.,
        INK,
    );
    for i in 0..=8 {
        let time = last * i as f64 / 8.;
        let x = map(time, 0., 1.).x;
        line(
            &p,
            pos2(x, plot.top()),
            pos2(x, plot.bottom()),
            if i % 4 == 0 { BORDER } else { BAR },
        );
        if !compact || i % 2 == 0 {
            plain_label(
                &p,
                pos2(x, plot.bottom() + 13.),
                Align2::CENTER_CENTER,
                format!("{time:.2}"),
                12.5,
                MUTED,
            );
        }
    }
    plain_label(
        &p,
        area.right_bottom() - vec2(10., 15.),
        Align2::RIGHT_CENTER,
        "µs",
        13.,
        MUTED,
    );
    for i in [-1., 0., 1.] {
        let y = map(0., i, 1.).y;
        line(
            &p,
            pos2(plot.left(), y),
            pos2(plot.right(), y),
            if i == 0. { BORDER } else { BAR },
        );
        plain_label(
            &p,
            pos2(plot.left() - 7., y),
            Align2::RIGHT_CENTER,
            format!("{:.0}", volts * i),
            12.5,
            BLUE,
        );
        plain_label(
            &p,
            pos2(plot.right() + 7., y),
            Align2::LEFT_CENTER,
            format!("{:.1}", amps * i),
            12.5,
            TEAL,
        );
    }
    for (j, color, max) in [(2, BLUE, volts), (3, COPPER, volts), (1, TEAL, amps)] {
        let points = data.iter().map(|r| map(r[0], r[j], max)).collect();
        p.add(Shape::line(
            points,
            (if j == 1 { 2.1 } else { 1.45 }, color),
        ));
    }
    if let Some(row) = nearest {
        let pos = map(row[0], row[1], amps);
        line(
            &p,
            pos2(pos.x, plot.top()),
            pos2(pos.x, plot.bottom()),
            MUTED,
        );
        p.circle(pos, 4., TEAL, (1.5, WHITE));
    }
}
