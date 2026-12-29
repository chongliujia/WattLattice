//! Gap detail at true aspect ratio. As in the AC and thermal plots, physical
//! x points down, y right. Case toggles preserve the crop and colour limits.
use super::heat_plot::number;
use crate::{
    i18n::tr,
    plots::{caption_width, flux_color},
    theme::*,
};
use eframe::egui::*;
use wl_studio::ac::{
    fringing::{Case, Report},
    loaded::Study,
    Cell,
};

pub(super) fn turn_name(data: &Report, i: usize) -> String {
    let primary = data.turns[i].primary;
    let n = data.turns[..=i]
        .iter()
        .filter(|t| t.primary == primary)
        .count();
    format!("{}{n}", if primary { "P" } else { "S" })
}

fn signed(w: f64) -> String {
    format!("{}{} W", if w > 0. { "+" } else { "" }, number(w, 4))
}

pub(super) fn closed(ui: &Ui) -> bool {
    ui.data(|d| {
        d.get_temp::<bool>(ui.id().with("有气隙"))
            .unwrap_or_default()
    })
}

fn metrics(ui: &Ui, p: &Painter, area: Rect, data: &Report, loaded: Option<&Study>) {
    let hint = ui.interact(area, ui.id().with("fringing-metrics"), Sense::hover());
    let pair = |a, b, unit| format!("{} → {} {unit}", number(a, 3), number(b, 3));
    let mut items = if let Some(study) = loaded {
        hint.on_hover_text(tr("保持相同输出功率，分别求解两种磁芯的移相角。箭头由无气隙指向有气隙，总铜损与下图包含全部所选谐波。"));
        let (a, b) = (&study.closed, &study.gapped);
        vec![
            ("总铜损", pair(a.loss_w, b.loss_w, "W")),
            ("铜损变化", signed(study.delta_loss_w)),
            ("原边有效值", pair(a.primary_rms_a, b.primary_rms_a, "A")),
            ("移相角", pair(a.phase_deg, b.phase_deg, "°")),
        ]
    } else {
        hint.on_hover_text(tr("空载对照，副边开路。两组保持相同的磁密有效值，箭头由无气隙指向有气隙。网格差取粗细网格涡流增量之差的绝对值。"));
        let (a, b) = (&data.closed, &data.gapped);
        vec![
            (
                "空载基波",
                format!("B = {} mT RMS", number(data.target_b_rms_mt.unwrap(), 2)),
            ),
            ("空载电流", pair(a.primary_rms_a, b.primary_rms_a, "A")),
            ("涡流损耗", pair(a.eddy_w, b.eddy_w, "W")),
            ("涡流损耗增量", signed(data.delta_eddy_w)),
            (
                "网格差",
                format!(
                    "{} W",
                    number((data.coarse_delta_eddy_w - data.delta_eddy_w).abs(), 4)
                ),
            ),
        ]
    };
    let mut widths: Vec<_> = items
        .iter()
        .map(|(k, v)| caption_width(p, v, 14.).max(caption_width(p, k, 12.5)) + 16.)
        .collect();
    while widths.iter().sum::<f32>() > area.width() && items.len() > 2 {
        widths.pop();
        items.pop();
    }
    let extra = (area.width() - widths.iter().sum::<f32>()) / items.len() as f32;
    let mut x = area.left();
    for ((k, v), w) in items.into_iter().zip(widths) {
        if x > area.left() {
            line(
                p,
                pos2(x, area.top() + 8.),
                pos2(x, area.bottom() - 8.),
                BORDER,
            );
        }
        let at = pos2(x + (w + extra) * 0.5, area.center().y);
        label(p, at - vec2(0., 9.), Align2::CENTER_CENTER, k, 12.5, MUTED);
        label(p, at + vec2(0., 9.), Align2::CENTER_CENTER, v, 14., INK);
        x += w + extra;
    }
}

fn switch(ui: &Ui, p: &Painter, at: &mut Pos2, keys: [&str; 2]) -> bool {
    let id = ui.id().with(keys[0]);
    let mut second = ui.data(|d| d.get_temp::<bool>(id).unwrap_or_default());
    let buttons = keys.map(|key| {
        let w = caption_width(p, key, 12.5) + 15.;
        let r = Rect::from_center_size(*at + vec2(w / 2., 0.), vec2(w, 23.));
        let hit = ui
            .interact(r, id.with(key), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if hit.clicked() {
            second = key == keys[1];
            ui.data_mut(|d| d.insert_temp(id, second));
        }
        at.x += w + 2.;
        (key, r, hit.hovered())
    });
    for (key, r, hovered) in buttons {
        let active = (key == keys[1]) == second;
        p.rect_filled(
            r,
            3,
            if active {
                NAVY
            } else if hovered {
                MINT
            } else {
                BAR
            },
        );
        label(
            p,
            r.center(),
            Align2::CENTER_CENTER,
            key,
            12.5,
            if active { WHITE } else { INK },
        );
    }
    at.x += 10.;
    second
}

struct Zoom {
    rect: Rect,
    origin: Pos2,
    scale: f32,
}

impl Zoom {
    fn new(r: Rect, d: &Report, all_turns: bool) -> Self {
        let nearest = d
            .turns
            .iter()
            .map(|t| t.clearance_mm)
            .reduce(f64::min)
            .unwrap();
        // Keep the nearest copper in frame even when the gap is very small.
        // While inspecting the bars, show every turn on one stable scale.
        let depth = if all_turns {
            d.width_mm
        } else {
            (nearest + 4. * d.spec.gap_mm)
                .max(0.32 * d.width_mm)
                .min(d.width_mm)
        };
        let core = (depth * 0.55).min(d.spec.wall_mm);
        let mut span = depth + core;
        let aspect = f64::from(r.aspect_ratio());
        span = span.max(1.35 * d.spec.gap_mm / aspect);
        let length = (span * aspect).min(d.height_mm);
        let scale = (r.height() as f64 / span).min(r.width() as f64 / length) as f32;
        let span = span.min(d.width_mm + d.spec.wall_mm);
        let rect = Rect::from_center_size(r.center(), vec2(length as f32, span as f32) * scale);
        let x0 = (d.width_mm + core - span).max(0.);
        let y0 = (d.height_mm - length) / 2.;
        let origin = rect.min - vec2(y0 as f32, x0 as f32) * scale;
        Self {
            rect,
            origin,
            scale,
        }
    }
    fn pos(&self, x: f64, y: f64) -> Pos2 {
        self.origin + vec2(y as f32, x as f32) * self.scale
    }
    fn xy(&self, pt: Pos2) -> [f64; 2] {
        let u = (pt - self.origin) / self.scale;
        [u.y as f64, u.x as f64]
    }
    fn axes(&self, p: &Painter) {
        let r = self.rect;
        let [x0, y0] = self.xy(r.min);
        let [x1, y1] = self.xy(r.max);
        for (a, b, n, dir, key) in [
            (
                x0,
                x1,
                if r.height() >= 115. { 4 } else { 2 },
                -Vec2::X,
                "x (mm)",
            ),
            (
                y0,
                y1,
                if r.width() >= 425. { 6 } else { 3 },
                Vec2::Y,
                "y (mm)",
            ),
        ] {
            let x = dir.x != 0.;
            if !x && r.width() < 135. {
                continue;
            }
            let (at, alignment) = if x {
                (r.left_top() - vec2(6., 16.), Align2::RIGHT_CENTER)
            } else {
                (r.left_bottom() + vec2(-26., 13.), Align2::RIGHT_CENTER)
            };
            label(p, at, alignment, key, 12., INK);
            let digits = if b - a < 2. { 2 } else { 1 };
            for i in 0..=n {
                let u = i as f32 / n as f32;
                let at = r.lerp_inside(if x { vec2(0., u) } else { vec2(u, 1.) });
                let v = lerp(a..=b, f64::from(u)).max(0.);
                line(p, at, at + 4. * dir, MUTED);
                let (space, align) = if x {
                    (7., Align2::RIGHT_CENTER)
                } else {
                    (13., Align2::CENTER_CENTER)
                };
                label(
                    p,
                    at + space * dir,
                    align,
                    format!("{v:.digits$}"),
                    12.,
                    MUTED,
                );
            }
        }
    }
}

// Contours of Re(A_z) at the current peak. Subdivide each Q1 cell about
// its interpolated centre so that a saddle never joins unrelated edges.
fn contours(p: &Painter, r: Rect, d: &Report, case: &Case, i: usize, step: f64) {
    let nx = d.x_mm.len();
    let n = i + i / (nx - 1);
    let v = [n, n + 1, n + nx + 1, n + nx].map(|k| case.az_wb_m[k][0]);
    let min = v.into_iter().reduce(f64::min).unwrap();
    let max = v.into_iter().reduce(f64::max).unwrap();
    let corners = [
        r.left_top(),
        r.left_bottom(),
        r.right_bottom(),
        r.right_top(),
    ];
    let mid = v.iter().sum::<f64>() * 0.25;
    for k in (min / step).ceil() as i32..=(max / step).floor() as i32 {
        let t = k as f64 * step;
        for a in 0..4 {
            let b = (a + 1) % 4;
            let vertices = [(corners[a], v[a]), (corners[b], v[b]), (r.center(), mid)];
            let mut start = None;
            for j in 0..3 {
                let (x, lo) = vertices[j];
                let (y, hi) = vertices[(j + 1) % 3];
                if (lo < t) != (hi < t) {
                    let pt = x + (y - x) * ((t - lo) / (hi - lo)) as f32;
                    if let Some(first) = start {
                        line(p, first, pt, Color32::from_white_alpha(155));
                    }
                    start = Some(pt);
                }
            }
        }
    }
}

fn legend(p: &Painter, r: Rect, max: f64, unit: &str) {
    label(
        p,
        r.center_top() + vec2(11., -17.),
        Align2::CENTER_CENTER,
        unit,
        12.5,
        INK,
    );
    let mut ramp = Mesh::default();
    for i in 0..=7 {
        let f = i as f32 / 7.;
        for x in [0., 1.] {
            ramp.colored_vertex(r.lerp_inside(vec2(x, 1. - f)), flux_color(f));
        }
        if i > 0 {
            let n = i * 2;
            ramp.add_triangle(n - 2, n - 1, n);
            ramp.add_triangle(n - 1, n, n + 1);
        }
    }
    p.add(Shape::mesh(ramp));
    let n = if r.height() > 140. { 6 } else { 2 };
    for j in 0..=n {
        let f = j as f64 / n as f64;
        let at = r.lerp_inside(vec2(1., 1. - f as f32));
        line(p, at, at + vec2(4., 0.), MUTED);
        label(
            p,
            at + vec2(8., 0.),
            Align2::LEFT_CENTER,
            number(f * f * max, 2),
            12.,
            MUTED,
        );
    }
}

fn field(
    ui: &Ui,
    p: &Painter,
    area: Rect,
    d: &Report,
    bar_probe: Option<usize>,
    all_turns: bool,
) -> Option<usize> {
    let head = area.with_max_y(area.top() + 35.);
    p.rect_filled(head, 0, BG);
    line(p, head.left_top(), head.right_top(), BORDER);
    line(p, head.left_bottom(), head.right_bottom(), BORDER);
    let mut at = head.left_center() + vec2(11., 0.);
    let closed = switch(ui, p, &mut at, ["有气隙", "无气隙"]);
    let eddy = switch(ui, p, &mut at, ["磁密", "涡流分量"]);
    let case = if closed { &d.closed } else { &d.gapped };
    let unit = if eddy { "A/mm²" } else { "mT" };
    let value = |c: &Cell| if eddy { c.eddy_a_mm2 } else { c.b_mt };
    let z = Zoom::new(
        Rect::from_min_max(
            head.left_bottom() + vec2(64., 25.),
            area.max - vec2(111., 26.),
        ),
        d,
        all_turns,
    );
    z.axes(p);
    let hover = ui
        .interact(z.rect, ui.id().with("gap-probe"), Sense::hover())
        .on_hover_cursor(CursorIcon::Crosshair);
    let nx = d.x_mm.len() - 1;
    let probe = hover.hover_pos().map(|pt| {
        let [x, y] = z.xy(pt);
        let index =
            |axis: &[f64], v| axis.partition_point(|&a| a <= v).clamp(1, axis.len() - 1) - 1;
        index(&d.y_mm, y) * nx + index(&d.x_mm, x)
    });
    let active = probe.and_then(|i| case.cells[i].turn).or(bar_probe);
    let rect = |i: usize| {
        let (x, y) = (i % nx, i / nx);
        Rect::from_min_max(
            z.pos(d.x_mm[x], d.y_mm[y]),
            z.pos(d.x_mm[x + 1], d.y_mm[y + 1]),
        )
    };
    let cells = (0..case.cells.len()).filter(|&i| rect(i).intersects(z.rect));
    let max = cells
        .clone()
        .map(|i| value(&d.gapped.cells[i]).max(value(&d.closed.cells[i])))
        .fold(0., f64::max);
    let mut mesh = Mesh::default();
    let mut foils = vec![Rect::NOTHING; d.turns.len()];
    for i in cells.clone() {
        let c = &case.cells[i];
        let r = rect(i);
        if let Some(t) = c.turn {
            foils[t] = foils[t].union(r);
        }
        if !eddy || c.turn.is_some() {
            let color = flux_color((value(c) / max.max(f64::MIN_POSITIVE)).sqrt() as f32);
            mesh.add_colored_rect(r, color);
        }
    }
    let q = p.with_clip_rect(z.rect);
    q.rect_filled(z.rect, 0, BG);
    q.add(Shape::mesh(mesh));
    if !eddy {
        let (min, max) = case
            .az_wb_m
            .iter()
            .map(|a| a[0])
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(v), hi.max(v))
            });
        if max > min {
            for i in cells {
                contours(&q, rect(i), d, case, i, (max - min) / 54.);
            }
        }
    }
    let gap = if closed { 0. } else { d.spec.gap_mm };
    for (lo, hi) in [
        (0., (d.height_mm - gap) / 2.),
        ((d.height_mm + gap) / 2., d.height_mm),
    ] {
        let core = Rect::from_min_max(
            z.pos(d.width_mm, lo),
            z.pos(d.width_mm + d.spec.wall_mm, hi),
        );
        if eddy {
            q.rect_filled(core, 0, rgb(0x7893a6));
        }
        if gap > 0. {
            q.rect_stroke(core, 0, (1.6, NAVY), StrokeKind::Inside);
        } else {
            line(&q, core.left_top(), core.right_top(), NAVY);
        }
    }
    for (i, r) in foils.iter().enumerate().filter(|(_, r)| r.is_positive()) {
        if Some(i) == active {
            q.rect_stroke(*r, 0, (3., NAVY), StrokeKind::Middle);
            q.rect_stroke(*r, 0, (1.5, WHITE), StrokeKind::Middle);
        } else if !eddy && r.height() > 3. {
            q.rect_stroke(
                *r,
                0,
                (0.8, Color32::from_white_alpha(100)),
                StrokeKind::Middle,
            );
        }
    }
    inside(p, z.rect, BORDER);
    let ramp = Rect::from_min_max(
        z.rect.right_top() + vec2(23., 0.),
        z.rect.right_bottom() + vec2(35., 0.),
    );
    legend(p, ramp, max, unit);
    ui.interact(ramp.expand(5.), ui.id().with("gap-legend"), Sense::hover())
        .on_hover_text(tr(if d.spec.loaded { "同阶两种工况共用色标。白线为该阶原边桥电压分量达到正峰值时的磁通线。" } else { "两种工况共用同一色标，颜色按单元有效值的平方根分布。白线表示原边电流达到峰值时的磁通线。" }));
    let details = if let Some((pt, i)) = hover.hover_pos().zip(probe) {
        let c = &case.cells[i];
        let [x, y] = z.xy(pt);
        let pos = format!("x {x:.2}   y {y:.2} mm");
        let name = c
            .turn
            .map_or_else(|| format!("ID {i}"), |t| turn_name(d, t));
        hover.on_hover_text(format!(
            "{name}     {pos}\nB   {} mT\n{}   {} A/mm²",
            number(c.b_mt, 3),
            tr("涡流分量"),
            number(c.eddy_a_mm2, 3)
        ));
        q.rect_stroke(rect(i), 0, (2.5, NAVY), StrokeKind::Middle);
        q.rect_stroke(rect(i), 0, (1., WHITE), StrokeKind::Middle);
        let field = format!("{} {unit}", number(value(c), 3));
        [
            format!("{pos}      {name}    {field}"),
            format!("{name}    {field}"),
            field,
        ]
    } else {
        let width = format!("g = {} mm", number(gap, 2));
        let frequency = format!("{} kHz", number(d.frequency_hz * 1e-3, 1));
        [
            format!("{frequency}      µr = {:.0}      {width}", d.spec.mu_r),
            format!("{frequency}      {width}"),
            width,
        ]
    };
    if let Some(s) = details
        .into_iter()
        .find(|s| caption_width(p, s, 12.5) + 12. < head.right() - at.x)
    {
        label(
            p,
            head.right_center() - vec2(12., 0.),
            Align2::RIGHT_CENTER,
            s,
            12.5,
            if probe.is_some() { TEAL } else { MUTED },
        );
    }
    active
}

pub(super) fn largest_rise(data: &Study) -> Option<usize> {
    data.turns
        .iter()
        .enumerate()
        .filter(|(_, t)| t.delta_w > 0.)
        .max_by(|(_, a), (_, b)| a.delta_w.total_cmp(&b.delta_w))
        .map(|(i, _)| i)
}

fn bars(ui: &Ui, p: &Painter, area: Rect, top: Rect, d: &Report, loaded: Option<&Study>) {
    let watts_at = |i: usize| {
        if let Some(study) = loaded {
            let t = &study.turns[i];
            (t.closed_w, t.gapped_w, t.delta_w)
        } else {
            let t = &d.turns[i];
            (t.closed_eddy_w, t.gapped_eddy_w, t.delta_eddy_w)
        }
    };
    let head = area.with_max_y(area.top() + 34.);
    p.rect_filled(head, 0, BG);
    line(p, head.left_top(), head.right_top(), BORDER);
    line(p, head.left_bottom(), head.right_bottom(), BORDER);
    let step = (area.width() - 88.) / d.turns.len() as f32;
    let values = step >= 39. && area.height() >= 192.;
    let room = if values { 13. } else { 0. };
    let r = Rect::from_min_max(
        head.left_bottom() + vec2(66., 15. + room),
        area.max - vec2(22., 26. + room),
    );
    let hit = ui
        .interact(
            r.with_max_y(area.bottom()),
            ui.id().with("gap-bars"),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::Crosshair);
    let probe = hit
        .hover_pos()
        .map(|pt| (((pt.x - r.left()) / step) as usize).min(d.turns.len() - 1));
    // A falling total can hide a local rise. Highlight the same turn on
    // both plots, and keep a clicked bar selected while changing field views.
    let pinned_id = ui.id().with(("gap-turn", d.turns.len(), loaded.is_some()));
    let mut pinned = ui.data(|data| data.get_temp::<usize>(pinned_id));
    if hit.clicked() {
        pinned = probe.filter(|&i| Some(i) != pinned);
        ui.data_mut(|data| match pinned {
            Some(i) => data.insert_temp(pinned_id, i),
            None => data.remove::<usize>(pinned_id),
        });
    }
    let focus = probe
        .or(pinned)
        .or_else(|| loaded.and_then(largest_rise))
        .unwrap_or_else(|| {
            (0..d.turns.len())
                .max_by(|&a, &b| watts_at(a).2.abs().total_cmp(&watts_at(b).2.abs()))
                .unwrap()
        });
    let active = field(ui, p, top, d, Some(focus), probe.or(pinned).is_some()).unwrap_or(focus);
    let t = &d.turns[active];
    let (reference, gapped, change) = watts_at(active);
    let prefix = if pinned == Some(active) {
        format!("{}  ", tr("已固定"))
    } else {
        String::new()
    };
    let turn = format!("{prefix}{}  ·  #{}", turn_name(d, active), active + 1);
    let clearance = format!("{}  {} mm", tr("至气隙"), number(t.clearance_mm, 2));
    let watts = format!("{} → {} W", number(reference, 4), number(gapped, 4));
    let delta = signed(change);
    hit.on_hover_text(format!(
        "{turn}     {clearance}\n{} → {}    {watts}\nΔP   {delta}\n{}",
        tr("无气隙"),
        tr("有气隙"),
        tr("点击固定此匝，再次点击取消。")
    ));
    let title = if loaded.is_some() {
        "逐匝铜损变化 · 全部阶次"
    } else {
        "逐匝涡流损耗变化"
    };
    label(
        p,
        head.left_center() + vec2(12., 0.),
        Align2::LEFT_CENTER,
        title,
        13.,
        INK,
    );
    let end = head.right_center() - vec2(12., 0.);
    let available = head.width() - caption_width(p, title, 13.) - 39.;
    for s in [
        format!("{turn}      {clearance}      {watts}      ΔP  {delta}"),
        format!("{turn}      {clearance}      ΔP  {delta}"),
        format!("{turn}      ΔP  {delta}"),
    ] {
        if caption_width(p, &s, 12.5) < available {
            label(p, end, Align2::RIGHT_CENTER, s, 12.5, INK);
            break;
        }
    }

    let (lo, hi) = (0..d.turns.len())
        .map(|i| watts_at(i).2)
        .fold((0f64, 0f64), |(lo, hi), v| (lo.min(v), hi.max(v)));
    let hi = if hi == lo { 1. } else { hi };
    let (scale, unit) = if hi.max(-lo) < 0.5 {
        (1000., "mW")
    } else {
        (1., "W")
    };
    let y = |v| r.bottom() - r.height() * ((v - lo) / (hi - lo)) as f32;
    let count = if r.height() >= 120. { 4 } else { 2 };
    for j in 0..=count {
        let value = lerp(lo..=hi, j as f64 / count as f64);
        let at = pos2(r.left(), y(value));
        if (at.y - y(0.)).abs() < 16. {
            continue;
        }
        line(p, at, at + vec2(r.width(), 0.), BAR);
        label(
            p,
            at - vec2(8., 0.),
            Align2::RIGHT_CENTER,
            number(value * scale, 2),
            12.,
            MUTED,
        );
    }
    label(
        p,
        pos2(r.left() - 8., y(0.)),
        Align2::RIGHT_CENTER,
        format!("0 {unit}"),
        12.,
        INK,
    );
    line(p, pos2(r.left(), y(0.)), pos2(r.right(), y(0.)), MUTED);
    let stride = (33. / step).ceil() as usize;
    for (i, t) in d.turns.iter().enumerate() {
        let change = watts_at(i).2;
        let x = r.left() + (i as f32 + 0.5) * step;
        let ink = if t.primary { COPPER } else { BLUE };
        if i == active {
            p.rect_filled(
                Rect::from_center_size(pos2(x, r.center().y), vec2(step.min(46.), r.height())),
                0,
                Color32::from_rgba_unmultiplied(0, 127, 112, 28),
            );
        }
        let w = (0.34 * step).min(21.);
        let bar = Rect::from_two_pos(pos2(x - w, y(0.)), pos2(x + w, y(change)));
        if bar.height() > 0. {
            p.rect_filled(bar, 0, ink);
        }
        if i == active {
            p.circle(pos2(x, y(change)), 3.5, WHITE, (1.8, ink));
        }
        if values {
            let text = format!(
                "{}{}",
                if change > 0. { "+" } else { "" },
                number(change * scale, 3)
            );
            let offset = if change >= 0. { -13. } else { 13. };
            if caption_width(p, &text, 11.5) + 3. < step {
                label(
                    p,
                    pos2(x, y(change) + offset),
                    Align2::CENTER_CENTER,
                    text,
                    11.5,
                    ink,
                );
            }
        }
        if i == active || (i % stride == 0 && i.abs_diff(active) >= stride) {
            label(
                p,
                pos2(x, area.bottom() - 12.),
                Align2::CENTER_CENTER,
                turn_name(d, i),
                12.,
                ink,
            );
        }
    }
}

pub(super) fn draw(ui: &mut Ui, area: Rect, data: &Report, loaded: Option<&Study>) {
    let p = ui.painter_at(area);
    if area.width() < 426. || area.height() < 338. {
        crate::plots::empty(&p, area, "请加大视图区");
        return;
    }
    p.rect_filled(area, 0, WHITE);
    let strip = area.with_max_y(area.top() + 50.);
    metrics(ui, &p, strip, data, loaded);
    let plots = area.with_min_y(strip.bottom());
    let split = plots.top() + plots.height() * 0.60;
    bars(
        ui,
        &p,
        plots.with_min_y(split),
        plots.with_max_y(split),
        data,
        loaded,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{self, Language};
    use wl_studio::ac::Input;

    #[test]
    fn gap_plot_keeps_labels_and_inspection_in_both_languages() {
        let mut input: Input =
            serde_json::from_str(include_str!("../../../fixtures/ac/fringing.json")).unwrap();
        input.settings.resolution = 2;
        let mut data = input.solve(|_, _| true).unwrap().fringing.unwrap();
        // A signed axis must also accommodate a turn with lower loss.
        data.turns[0].delta_eddy_w = -0.321;
        let old = i18n::current();
        for lang in [Language::English, Language::Chinese] {
            i18n::set(lang);
            for size in [vec2(426., 338.), vec2(620., 495.), vec2(868., 743.)] {
                let area = Rect::from_min_size(Pos2::ZERO, size);
                let ctx = Context::default();
                setup(&ctx);
                typography(&ctx, 14);
                let mut controls = [Pos2::ZERO; 2];
                for step in 0..4 {
                    let events = match step {
                        0 => vec![Event::PointerGone],
                        1 | 2 => {
                            let pos = controls[step - 1];
                            assert_ne!(pos, Pos2::ZERO);
                            let click = |pressed| Event::PointerButton {
                                pos,
                                button: PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            };
                            vec![Event::PointerMoved(pos), click(true), click(false)]
                        }
                        _ => vec![Event::PointerMoved(pos2(68., area.bottom() - 34.))],
                    };
                    let frame = ctx.run(
                        RawInput {
                            screen_rect: Some(area),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                                draw(ui, area, &data, None);
                                assert_eq!(
                                    ui.data(|d| d
                                        .get_temp::<bool>(ui.id().with("有气隙"))
                                        .unwrap_or(false)),
                                    step >= 1
                                );
                                assert_eq!(
                                    ui.data(|d| d
                                        .get_temp::<bool>(ui.id().with("磁密"))
                                        .unwrap_or(false)),
                                    step >= 2
                                );
                            });
                        },
                    );
                    let mut labels = vec![];
                    for shape in frame.shapes {
                        let Shape::Text(t) = shape.shape else {
                            continue;
                        };
                        let text = t.galley.text();
                        let r = t.visual_bounding_rect();
                        if lang == Language::English {
                            assert!(
                                !text.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)),
                                "{text}"
                            );
                        }
                        for (i, key) in ["无气隙", "涡流分量"].iter().enumerate() {
                            if text == tr(key) {
                                controls[i] = r.center()
                            }
                        }
                        assert!(area.contains_rect(r), "{text} outside {size:?} ({r:?})");
                        for (name, prev) in &labels {
                            assert!(
                                !r.intersects(*prev),
                                "{text} {r:?} overlaps {name} {prev:?} on {size:?}"
                            );
                        }
                        labels.push((text.to_owned(), r));
                    }
                    if step == 3 {
                        assert!(
                            labels
                                .iter()
                                .any(|(s, _)| s.contains("P1  ·  #1") && s.contains("-0.3210 W")),
                            "{labels:?}"
                        );
                    }
                }
            }
        }
        i18n::set(old);
    }
}
