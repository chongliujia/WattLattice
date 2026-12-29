//! Winding and optional core cross section. Physical y points right and x down.
//! Sample the Q1 solution directly on its graded axes, before color mapping.
use crate::{i18n::tr, plots::caption_width, theme::*};
use eframe::egui::*;
use std::sync::Arc;
use wl_studio::heat::Output;

pub(super) fn number(v: f64, digits: usize) -> String {
    if v.abs() >= 1e5 || (v != 0. && v.abs() < 10f64.powi(-(digits as i32))) {
        format!("{v:.2e}")
    } else {
        format!("{v:.digits$}")
    }
}

pub(super) fn turn_name(o: &Output, t: usize) -> String {
    let primary = o.primary[t];
    let n = o.primary[..=t].iter().filter(|&&p| p == primary).count();
    format!("{}{n}", if primary { "P" } else { "S" })
}

#[derive(Clone, Copy)]
struct Span {
    i: usize,
    fraction: f64,
}

fn span(axis: &[f64], v: f64) -> Span {
    let i = axis.partition_point(|&a| a <= v).clamp(1, axis.len() - 1) - 1;
    Span {
        i,
        fraction: ((v - axis[i]) / (axis[i + 1] - axis[i])).clamp(0., 1.),
    }
}

pub(super) fn temperature_at(values: &[f64], xs: &[f64], ys: &[f64], x: f64, y: f64) -> f64 {
    interpolate(values, xs.len(), span(xs, x), span(ys, y))
}

fn temperature(o: &Output, x: Span, y: Span) -> f64 {
    interpolate(&o.temperature_c, o.x_mm.len(), x, y)
}

fn interpolate(values: &[f64], nx: usize, x: Span, y: Span) -> f64 {
    let row = |j: usize| {
        let n = j * nx + x.i;
        values[n] * (1. - x.fraction) + values[n + 1] * x.fraction
    };
    row(y.i) * (1. - y.fraction) + row(y.i + 1) * y.fraction
}

const RAMP: [Color32; 9] = [
    rgb(0x192e61),
    rgb(0x235d9b),
    rgb(0x138aa9),
    rgb(0x32b5ac),
    rgb(0x98d9ae),
    rgb(0xf9e784),
    rgb(0xffad48),
    rgb(0xef572e),
    rgb(0xa01d39),
];

fn color(t: f64) -> Color32 {
    let u = t.clamp(0., 1.) * (RAMP.len() - 1) as f64;
    let i = (u as usize).min(RAMP.len() - 2);
    let a = RAMP[i];
    let b = RAMP[i + 1];
    let blend =
        |k: usize| (a[k] as f64 + (b[k] as f64 - a[k] as f64) * (u - i as f64)).round() as u8;
    Color32::from_rgb(blend(0), blend(1), blend(2))
}

// Keep one bounded texture per plot. Resizing or tracking the mouse doesn't
// re-sample the FEM. Compare the field itself so a new solve with the same
// limits or even the same allocation can never reuse an outdated picture.
struct Map {
    image: TextureHandle,
    x: Vec<f64>,
    y: Vec<f64>,
    values: Vec<f64>,
    limits: Option<[f64; 2]>,
    min: f64,
    max: f64,
}

impl Map {
    fn get(ui: &Ui, o: &Output, limits: Option<[f64; 2]>) -> Arc<Self> {
        let id = ui.id().with("temperature-raster");
        if let Some(old) = ui.data_mut(|d| d.get_temp::<Arc<Self>>(id)) {
            if old.x == o.x_mm
                && old.y == o.y_mm
                && old.values == o.temperature_c
                && limits == old.limits
            {
                return old;
            }
        }
        let [min, max] = limits.unwrap_or_else(|| {
            o.temperature_c
                .iter()
                .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], &v| {
                    [lo.min(v), hi.max(v)]
                })
        });
        let range = (max - min).max(f64::MIN_POSITIVE);
        let colors: Vec<_> = (0..=1024).map(|i| color(i as f64 / 1024.)).collect();
        let axis = |breaks: &[f64], n: usize| {
            let end = *breaks.last().unwrap();
            (0..n)
                .map(|i| span(breaks, end * i as f64 / (n - 1) as f64))
                .collect::<Vec<_>>()
        };
        let aspect = o.x_mm.last().unwrap() / o.y_mm.last().unwrap();
        let nx = (1536. * aspect).clamp(256., 768.) as usize;
        let ny = (768. / aspect).clamp(256., 1536.) as usize;
        let rows = axis(&o.x_mm, nx);
        let cols = axis(&o.y_mm, ny);
        let mut pixels = Vec::with_capacity(nx * ny);
        for x in rows {
            for &y in &cols {
                let t = (temperature(o, x, y) - min) / range;
                pixels.push(colors[(t * 1024.).round().clamp(0., 1024.) as usize]);
            }
        }
        let image = ui.ctx().load_texture(
            "winding-temperature",
            ColorImage::new([ny, nx], pixels),
            TextureOptions::LINEAR,
        );
        let map = Arc::new(Self {
            image,
            x: o.x_mm.clone(),
            y: o.y_mm.clone(),
            values: o.temperature_c.clone(),
            limits,
            min,
            max,
        });
        ui.data_mut(|d| d.insert_temp(id, map.clone()));
        map
    }

    fn draw(&self, p: &Painter, r: Rect, wire: bool) {
        let half = Vec2::splat(0.5) / self.image.size_vec2();
        let uv = Rect::from_min_max(half.to_pos2(), pos2(1., 1.) - half);
        p.image(self.image.id(), r, uv, WHITE);
        if wire {
            let grid = Stroke::new(0.65, Color32::from_black_alpha(70));
            for &x in &self.x {
                let y = r.top() + r.height() * (x / self.x.last().unwrap()) as f32;
                p.line_segment([pos2(r.left(), y), pos2(r.right(), y)], grid);
            }
            for &y in &self.y {
                let x = r.left() + r.width() * (y / self.y.last().unwrap()) as f32;
                p.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], grid);
            }
        }
        inside(p, r, NAVY);
    }

    fn legend(&self, p: &Painter, area: Rect) {
        let width = (area.width() - 190.).clamp(185., 485.);
        let band = Rect::from_center_size(area.center() - vec2(0., 8.), vec2(width, 9.));
        let mut m = Mesh::default();
        for (i, &c) in RAMP.iter().enumerate() {
            let u = i as f32 / (RAMP.len() - 1) as f32;
            for v in [0., 1.] {
                m.colored_vertex(band.lerp_inside(vec2(u, v)), c);
            }
            if i > 0 {
                let n = i as u32 * 2;
                m.add_triangle(n - 2, n - 1, n);
                m.add_triangle(n, n - 1, n + 1);
            }
        }
        p.add(Shape::mesh(m));
        label(
            p,
            band.left_center() - vec2(16., 0.),
            Align2::RIGHT_CENTER,
            "线性色标",
            12.,
            MUTED,
        );
        label(
            p,
            band.right_center() + vec2(16., 0.),
            Align2::LEFT_CENTER,
            "°C",
            13.,
            INK,
        );
        for i in 0..=4 {
            let f = i as f64 / 4.;
            let at = band.lerp_inside(vec2(f as f32, 1.)) + vec2(0., 10.);
            label(
                p,
                at,
                Align2::CENTER_CENTER,
                number(self.min + (self.max - self.min) * f, 1),
                12.,
                MUTED,
            );
        }
    }
}

struct Probe {
    x: f64,
    y: f64,
    temperature: f64,
    source: f64,
    turn: Option<usize>,
    region: Option<u8>,
}

impl Probe {
    fn at(o: &Output, r: Rect, pt: Pos2) -> Self {
        let x = f64::from((pt.y - r.top()) / r.height()) * o.x_mm.last().unwrap();
        let y = f64::from((pt.x - r.left()) / r.width()) * o.y_mm.last().unwrap();
        let (xs, ys) = (span(&o.x_mm, x), span(&o.y_mm, y));
        let i = ys.i * (o.x_mm.len() - 1) + xs.i;
        Self {
            x,
            y,
            temperature: temperature(o, xs, ys),
            source: o.source_w_cm3[i],
            turn: o.turn[i],
            region: o.assembly.as_ref().map(|a| a.region[i]),
        }
    }
}

pub(super) fn core_marker(p: &Painter, center: Pos2, radius: f32) {
    let points = [
        center - Vec2::Y * radius,
        center + Vec2::X * radius,
        center + Vec2::Y * radius,
        center - Vec2::X * radius,
    ];
    p.add(Shape::convex_polygon(points.to_vec(), NAVY, (3., NAVY)));
    p.add(Shape::closed_line(points.to_vec(), (1.6, WHITE)));
}

fn header(p: &Painter, r: Rect, o: &Output, probe: Option<&Probe>) {
    let (name, x, y, t) = if let Some(point) = probe {
        let turn = point.turn.map_or_else(
            || tr(point.region.map_or("绝缘区", super::material_plot::name)),
            |i| turn_name(o, i),
        );
        let name = if r.width() < 555. {
            turn
        } else {
            format!("{}   {turn}", tr("场探针"))
        };
        (name, point.x, point.y, point.temperature)
    } else {
        (
            format!(
                "{}   {}",
                tr(if o.assembly.is_some() {
                    "铜箔热点"
                } else {
                    "铜箔热点位置"
                }),
                turn_name(o, o.peak_turn)
            ),
            o.peak_x_mm,
            o.peak_y_mm,
            o.peak_c,
        )
    };
    p.rect_filled(r, 0, BG);
    let dot = r.left_center() + vec2(16., 0.);
    let ink = if probe.is_none() { WARN } else { TEAL };
    p.circle(dot, 4., WHITE, (1.8, ink));
    p.circle_filled(dot, 1.5, ink);
    let at = dot + vec2(11., 0.);
    label(p, at, Align2::LEFT_CENTER, &name, 13., INK);
    let at = at + vec2(caption_width(p, &name, 13.) + 14., 0.);
    let temp = format!("{} °C", number(t, 2));
    label(p, at, Align2::LEFT_CENTER, &temp, 14., ink);
    let left = at.x + caption_width(p, &temp, 14.) + 12.;
    let mut end = r.right_center() - vec2(14., 0.);
    if let Some(point) = probe {
        let text = format!("{} W/cm³", number(point.source, 2));
        label(p, end, Align2::RIGHT_CENTER, &text, 12.5, INK);
        end.x -= caption_width(p, &text, 12.5) + 17.;
    } else if let Some(a) = &o.assembly {
        let temp = format!("{} °C", number(a.core.peak_c, 2));
        label(p, end, Align2::RIGHT_CENTER, &temp, 14., WARN);
        end.x -= caption_width(p, &temp, 14.) + 14.;
        label(p, end, Align2::RIGHT_CENTER, "磁芯热点", 13., INK);
        end.x -= caption_width(p, "磁芯热点", 13.) + 12.;
        core_marker(p, end, 4.5);
        end.x -= 19.;
    }
    for digits in [3, 2, 1] {
        let coords = format!("x {}   y {} mm", number(x, digits), number(y, digits));
        if caption_width(p, &coords, 12.5) <= end.x - left {
            let start = if probe.is_none() && o.assembly.is_some() {
                left
            } else {
                end.x - caption_width(p, &coords, 12.5)
            };
            label(
                p,
                pos2(start, end.y),
                Align2::LEFT_CENTER,
                coords,
                12.5,
                MUTED,
            );
            break;
        }
    }
}

pub(super) fn axes(p: &Painter, field: Rect, w: f64, h: f64) {
    let xdiv = if field.height() >= 135. {
        4
    } else if field.height() > 48. {
        2
    } else {
        1
    };
    if field.height() > 23. {
        label(
            p,
            field.left_top() - vec2(7., 16.),
            Align2::RIGHT_CENTER,
            "x (mm)",
            12.,
            INK,
        );
        for i in 0..=xdiv {
            let v = i as f32 / xdiv as f32;
            let at = field.lerp_inside(vec2(0., v));
            line(p, at - vec2(4., 0.), at, MUTED);
            label(
                p,
                at - vec2(7., 0.),
                Align2::RIGHT_CENTER,
                number(w * f64::from(v), 1),
                12.,
                MUTED,
            );
        }
    }
    let ydiv = if field.width() > 590. {
        8
    } else if field.width() > 240. {
        4
    } else {
        1
    };
    if field.width() > 80. {
        for i in 0..=ydiv {
            let u = i as f32 / ydiv as f32;
            let at = field.lerp_inside(vec2(u, 1.));
            line(p, at, at + vec2(0., 4.), MUTED);
            label(
                p,
                at + vec2(0., 12.),
                Align2::CENTER_CENTER,
                number(h * f64::from(u), 1),
                12.,
                MUTED,
            );
        }
        label(
            p,
            field.left_bottom() + vec2(-28., 13.),
            Align2::CENTER_CENTER,
            "y (mm)",
            12.,
            INK,
        );
    }
}

fn foils(p: &Painter, r: Rect, o: &Output, highlight: Option<usize>) {
    let (w, h) = (*o.x_mm.last().unwrap(), *o.y_mm.last().unwrap());
    let at = |x: f64, y: f64| r.lerp_inside(vec2((y / h) as f32, (x / w) as f32));
    if let Some(a) = &o.assembly {
        let t = a.thickness_mm;
        let window = Rect::from_min_max(at(t, t), at(w - t, h - t));
        p.rect_stroke(
            window,
            0,
            (2., Color32::from_black_alpha(135)),
            StrokeKind::Middle,
        );
        p.rect_stroke(window, 0, (0.9, WHITE), StrokeKind::Middle);
    }
    // Every turn in this geometry is a rectangle on the graded mesh.
    let nx = o.x_mm.len() - 1;
    let mut ranges = vec![(usize::MAX, 0); o.primary.len()];
    for (i, turn) in o.turn.iter().enumerate() {
        if let Some(t) = *turn {
            ranges[t].0 = ranges[t].0.min(i);
            ranges[t].1 = i;
        }
    }
    for (t, (start, end)) in ranges.into_iter().enumerate() {
        if start > end {
            continue;
        }
        let a = at(o.x_mm[start % nx], o.y_mm[start / nx]);
        let b = at(o.x_mm[end % nx + 1], o.y_mm[end / nx + 1]);
        let rect = Rect::from_min_max(a, b);
        let side = if o.primary[t] { COPPER } else { TEAL };
        p.rect_filled(
            Rect::from_min_max(pos2(r.right() + 4., a.y), pos2(r.right() + 9., b.y)),
            0,
            side,
        );
        p.rect_stroke(
            rect,
            0,
            (0.6, Color32::from_black_alpha(63)),
            StrokeKind::Inside,
        );
        if highlight == Some(t) {
            p.rect_stroke(rect.expand(1.), 0, (1.2, NAVY), StrokeKind::Outside);
            p.rect_stroke(rect, 0, (1.2, WHITE), StrokeKind::Outside);
        }
    }
    let peak = at(o.peak_x_mm, o.peak_y_mm);
    p.circle_stroke(peak, 6., (3.5, NAVY));
    p.circle_stroke(peak, 6., (1.8, WHITE));
    p.circle_filled(peak, 1.8, WHITE);
    if let Some(a) = &o.assembly {
        core_marker(p, at(a.core.peak_x_mm, a.core.peak_y_mm), 6.);
    }
}

fn turns(p: &Painter, area: Rect, o: &Output, selected: usize) {
    let wide = area.width() >= 600.;
    let head = area.with_max_y(area.top() + if area.height() < 160. { 26. } else { 32. });
    p.rect_filled(head, 0, BG);
    let name = turn_name(o, selected);
    let title = if wide {
        format!("{}     {name}", tr("逐匝温度"))
    } else {
        name
    };
    label(
        p,
        head.left_center() + vec2(14., 0.),
        Align2::LEFT_CENTER,
        title,
        13.,
        INK,
    );
    let mut at = head.right_center() - vec2(14., 0.);
    for (title, value, unit, ink) in [
        ("单匝损耗", o.turn_loss_w[selected], "W", INK),
        ("峰值", o.turn_peak_c[selected], "°C", COPPER),
        ("匝均温", o.turn_mean_c[selected], "°C", BLUE),
    ] {
        let text = format!("{}   {} {unit}", tr(title), number(value, 2));
        label(p, at, Align2::RIGHT_CENTER, &text, 12.5, ink);
        at.x -= caption_width(p, &text, 12.5) + if wide { 30. } else { 15. };
    }

    let graph = Rect::from_min_max(
        head.left_bottom() + vec2(54., 15.),
        area.max - vec2(24., 24.),
    );
    let mut top = graph;
    let mut bottom = graph;
    let losses = graph.height() >= 146.;
    if losses {
        top.max.y = graph.top() + graph.height() * 0.51;
        bottom.min.y = top.bottom() + 37.;
    }
    let n = o.primary.len();
    let pitch = graph.width() / n as f32;
    let center = |i: usize| graph.left() + (i as f32 + 0.5) * pitch;
    let low = o
        .turn_mean_c
        .iter()
        .copied()
        .fold(f64::INFINITY, f64::min)
        .floor();
    let high = o.peak_c.ceil().max(low + 1.);
    let temperature_y = |t: f64| top.bottom() - top.height() * ((t - low) / (high - low)) as f32;
    let loss_max = o
        .turn_loss_w
        .iter()
        .copied()
        .fold(0., f64::max)
        .max(f64::MIN_POSITIVE);
    let grid = |r: Rect, lo: f64, hi: f64| {
        let divs = if r.height() >= 105. {
            4
        } else if r.height() >= 54. {
            2
        } else {
            1
        };
        for i in 0..=divs {
            let f = i as f32 / divs as f32;
            let at = r.lerp_inside(vec2(0., 1. - f));
            line(
                p,
                at,
                pos2(r.right(), at.y),
                if i == 0 { BORDER } else { BAR },
            );
            label(
                p,
                at - vec2(7., 0.),
                Align2::RIGHT_CENTER,
                number(lo + (hi - lo) * f64::from(f), 1),
                12.,
                MUTED,
            );
        }
        let focus = Rect::from_center_size(
            pos2(center(selected), r.center().y),
            vec2(pitch, r.height()),
        );
        p.rect_filled(focus, 0, Color32::from_rgba_unmultiplied(42, 110, 155, 19));
        line(p, focus.center_top(), focus.center_bottom(), BORDER);
    };
    grid(top, low, high);
    if losses {
        let at = bottom.left_top() - vec2(0., 20.);
        label(p, at, Align2::LEFT_CENTER, "每匝铜损  (W)", 13., INK);
        let mut right = pos2(bottom.right(), at.y);
        for (name, color) in [("副边", TEAL), ("原边", COPPER)] {
            label(p, right, Align2::RIGHT_CENTER, name, 12., MUTED);
            right.x -= caption_width(p, name, 12.) + 11.;
            p.rect_filled(Rect::from_center_size(right, Vec2::splat(9.)), 1, color);
            right.x -= 17.;
        }
        grid(bottom, 0., loss_max);
    }
    let every = (33. / pitch).ceil() as usize;
    for (i, &loss) in o.turn_loss_w.iter().enumerate() {
        let side = if o.primary[i] { COPPER } else { TEAL };
        let at = pos2(center(i), graph.bottom());
        if losses {
            let h = (loss / loss_max) as f32 * bottom.height();
            p.rect_filled(
                Rect::from_center_size(at - vec2(0., h * 0.5), vec2((pitch * 0.69).min(36.), h)),
                0,
                side,
            );
        }
        if i == selected || (i.is_multiple_of(every) && i.abs_diff(selected) >= every) {
            label(
                p,
                at + vec2(0., 12.),
                Align2::CENTER_CENTER,
                turn_name(o, i),
                12.,
                if i == selected { INK } else { side },
            );
        }
    }
    for (data, ink) in [(&o.turn_mean_c, BLUE), (&o.turn_peak_c, COPPER)] {
        let points = data
            .iter()
            .enumerate()
            .map(|(i, &v)| pos2(center(i), temperature_y(v)))
            .collect::<Vec<_>>();
        if pitch > 9. {
            for &pt in &points {
                p.circle_filled(pt, 2.4, ink);
            }
        }
        let focus = points[selected];
        p.add(Shape::line(points, (1.8, ink)));
        p.circle(focus, 4., WHITE, (2., ink));
    }
}

pub(super) fn show(ui: &mut Ui, area: Rect, o: &Output, mesh: bool) {
    show_scaled(ui, area, o, mesh, None);
}
pub(super) fn show_scaled(
    ui: &mut Ui,
    area: Rect,
    o: &Output,
    mesh: bool,
    limits: Option<[f64; 2]>,
) {
    let p = ui.painter_at(area);
    if area.width() < 440. || area.height() < 315. {
        crate::plots::empty(&p, area, "请加大视图区");
        return;
    }
    let (w, h) = (*o.x_mm.last().unwrap(), *o.y_mm.last().unwrap());
    let head = area.with_max_y(area.top() + if area.height() < 400. { 27. } else { 34. });
    let mut bounds = Rect::from_min_max(
        head.left_bottom() + vec2(54., 26.),
        pos2(area.right() - 30., area.top() + area.height() * 0.59 - 61.),
    );
    let size = vec2(h as f32, w as f32);
    let scale = (bounds.width() / size.x).min(bounds.height() / size.y);
    // Give the linked turn charts spare height on long, shallow windows.
    let spare = (bounds.height() - size.y * scale).max(0.);
    bounds.max.y -= (0.82 * spare).min(0.16 * area.height());
    let field = Rect::from_center_size(bounds.center(), size * scale);
    let legend = Rect::from_min_max(
        pos2(area.left(), bounds.bottom() + 23.),
        pos2(area.right(), bounds.bottom() + 60.),
    );
    let chart = area.with_min_y(legend.bottom());
    let chart_hit = Rect::from_min_max(chart.min + vec2(54., 32.), chart.max - vec2(24., 0.));
    let map = Map::get(ui, o, limits);
    let hover = |rect, name| {
        ui.interact(rect, ui.id().with(name), Sense::hover())
            .on_hover_cursor(CursorIcon::Crosshair)
            .hover_pos()
    };
    let pointer = hover(field, "temperature-probe");
    let probe = pointer.map(|pt| Probe::at(o, field, pt));
    let turn = hover(chart_hit, "temperature-turn")
        .map(|pt| {
            let i =
                ((pt.x - chart_hit.left()) / chart_hit.width() * o.primary.len() as f32) as usize;
            i.min(o.primary.len() - 1)
        })
        .or_else(|| probe.as_ref().and_then(|v| v.turn));
    p.rect_filled(area, 0, WHITE);
    header(&p, head, o, probe.as_ref());
    axes(&p, field, w, h);
    map.draw(&p, field, mesh);
    foils(&p, field, o, turn);
    if let Some(pt) = pointer {
        for (a, b) in [
            (pos2(field.left(), pt.y), pos2(field.right(), pt.y)),
            (pos2(pt.x, field.top()), pos2(pt.x, field.bottom())),
        ] {
            p.line_segment([a, b], (0.9, Color32::from_white_alpha(190)));
        }
        p.circle(pt, 4., WHITE, (1.8, NAVY));
    }
    map.legend(&p, legend);
    turns(&p, chart, o, turn.unwrap_or(o.peak_turn));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{self, Language};

    fn field() -> Output {
        let x_mm = vec![0., 0.4, 4., 8.];
        let y_mm = vec![0., 1., 40.];
        let mut temperature_c = vec![];
        for &y in &y_mm {
            for &x in &x_mm {
                temperature_c.push(25. + 0.8 * x + 0.2 * y + 0.3 * x * y);
            }
        }
        Output {
            assembly: None,
            stored_j: None,
            storage_w: None,
            ambient_c: 25.,
            settings: Default::default(),
            x_mm,
            y_mm,
            temperature_c,
            source_w_cm3: vec![1., 0., 3., 4., 0., 6.],
            turn: vec![Some(0), None, Some(1), Some(0), None, Some(1)],
            primary: vec![true, false],
            turn_loss_w: vec![17., 50.],
            turn_mean_c: vec![31., 71.],
            turn_peak_c: vec![38.12, 135.4],
            peak_c: 135.4,
            peak_x_mm: 8.,
            peak_y_mm: 40.,
            peak_turn: 1,
            copper_mean_c: 65.,
            source_w: 67.,
            outward_w: [12., 20., 15., 20.],
            balance_w: 0.,
        }
    }

    #[test]
    fn probe_recovers_a_bilinear_field_on_graded_axes_and_resolves_cell_sources() {
        let o = field();
        let r = Rect::from_min_size(pos2(10., 15.), vec2(400., 80.));
        for (x, y, turn, source) in [
            (0.2, 0.5, Some(0), 1.),
            (3., 20., None, 0.),
            (7., 20., Some(1), 6.),
            (8., 40., Some(1), 6.),
        ] {
            let probe = Probe::at(&o, r, r.min + vec2(x as f32 * 10., y as f32 * 10.).yx());
            let expected = 25. + 0.8 * x + 0.2 * y + 0.3 * x * y;
            assert!((probe.temperature - expected).abs() < 1e-5);
            assert_eq!(probe.source, source);
            assert_eq!(probe.turn, turn);
        }
    }

    #[test]
    fn core_hot_spot_has_its_own_marker_and_extends_the_scale() {
        use wl_studio::heat::{Assembly, CoreStats};
        let mut o = field();
        o.x_mm = vec![0., 1., 3., 5., 7., 8.];
        o.y_mm = vec![0., 1., 39., 40.];
        o.turn = vec![None; 15];
        o.turn[6] = Some(0);
        o.turn[8] = Some(1);
        o.source_w_cm3 = vec![0.23; 15];
        o.temperature_c = vec![25.; 24];
        o.temperature_c[0] = 178.5;
        o.temperature_c[10] = o.peak_c;
        o.peak_x_mm = 7.;
        o.peak_y_mm = 1.;
        let mut region = vec![4; 15];
        region[6..=8].copy_from_slice(&[1, 3, 1]);
        o.assembly = Some(Assembly {
            local: None,
            region,
            thickness_mm: 1.,
            peak_mt: 140.,
            core_w: 5.,
            k_w_mk: [2.; 5],
            capacity_j_m3k: None,
            core: CoreStats {
                peak_c: 178.5,
                ..Default::default()
            },
        });
        let ctx = Context::default();
        setup(&ctx);
        typography(&ctx, 14);
        let old = i18n::current();
        for lang in [Language::English, Language::Chinese] {
            i18n::set(lang);
            for size in [vec2(440., 315.), vec2(860., 730.)] {
                let r = Rect::from_min_size(Pos2::ZERO, size);
                let mut map = Rect::NOTHING;
                for step in 0..=2 {
                    let event = match step {
                        0 => Event::PointerGone,
                        1 => Event::PointerMoved(map.lerp_inside(vec2(0.5, 0.04))),
                        _ => Event::PointerMoved(map.center()),
                    };
                    let result = ctx.run(
                        RawInput {
                            screen_rect: Some(r),
                            events: vec![event],
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default()
                                .frame(Frame::NONE)
                                .show(ctx, |ui| show(ui, r, &o, step == 1));
                        },
                    );
                    let mut labels = vec![];
                    let mut marker = false;
                    for item in result.shapes {
                        match item.shape {
                            Shape::Mesh(m) if m.texture_id != TextureId::default() => {
                                map = m.calc_bounds()
                            }
                            Shape::Path(path) if path.fill == NAVY && path.points.len() == 4 => {
                                marker |=
                                    Rect::from_points(&path.points).center().distance(map.min)
                                        < 0.1;
                            }
                            Shape::Text(t) => {
                                let s = t.galley.text();
                                let bounds = t.visual_bounding_rect();
                                assert!(r.contains_rect(bounds), "{s} clipped at {size:?}");
                                for (other, prev) in &labels {
                                    assert!(
                                        !bounds.intersects(*prev),
                                        "{s} overlaps {other} at {size:?}"
                                    );
                                }
                                labels.push((s.to_owned(), bounds));
                            }
                            _ => {}
                        }
                    }
                    assert!(marker);
                    assert!(labels.iter().any(|(s, _)| s == "178.5"));
                    let expected = tr(["磁芯热点", "磁芯", "层间绝缘"][step]);
                    assert!(
                        labels.iter().any(|(s, _)| s.contains(&expected)),
                        "{labels:?}"
                    );
                }
            }
        }
        i18n::set(old);
    }

    #[test]
    fn temperature_view_reuses_raster_and_keeps_readouts_separate() {
        let mut o = field();
        let ctx = Context::default();
        setup(&ctx);
        typography(&ctx, 14);
        let old = i18n::current();
        let mut image = None;
        for lang in [Language::English, Language::Chinese] {
            i18n::set(lang);
            for size in [
                vec2(440., 315.),
                vec2(475., 350.),
                vec2(660., 445.),
                vec2(860., 730.),
            ] {
                let r = Rect::from_min_size(Pos2::ZERO, size);
                let mut center = Pos2::ZERO;
                for step in 0..=2 {
                    let event = if step == 1 {
                        Event::PointerMoved(center)
                    } else {
                        Event::PointerGone
                    };
                    let result = ctx.run(
                        RawInput {
                            screen_rect: Some(r),
                            events: vec![event],
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default()
                                .frame(Frame::NONE)
                                .show(ctx, |ui| show(ui, r, &o, step == 1));
                        },
                    );
                    let mut labels = vec![];
                    for clipped in result.shapes {
                        match clipped.shape {
                            Shape::Mesh(m) if m.texture_id != TextureId::default() => {
                                if step == 0 || step == 1 {
                                    assert_eq!(*image.get_or_insert(m.texture_id), m.texture_id);
                                } else {
                                    assert_ne!(image, Some(m.texture_id));
                                    image = Some(m.texture_id);
                                }
                                center = m.calc_bounds().lerp_inside(vec2(0.52, 0.75));
                            }
                            Shape::Text(t) => {
                                let s = t.galley.text();
                                if lang == Language::English {
                                    assert!(
                                        !s.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)),
                                        "{s}"
                                    );
                                }
                                let bounds = t.visual_bounding_rect();
                                assert!(r.contains_rect(bounds), "{s} clipped at {size:?}");
                                for (other, prev) in &labels {
                                    assert!(
                                        !bounds.intersects(*prev),
                                        "{s} overlaps {other} at {size:?}"
                                    );
                                }
                                labels.push((s.to_owned(), bounds));
                            }
                            _ => {}
                        }
                    }
                    assert!(center != Pos2::ZERO);
                    if step == 1 {
                        assert!(
                            labels.iter().any(|(s, _)| s.contains("6.00 W/cm³")),
                            "{labels:?}"
                        );
                        o.temperature_c[1] += 0.01;
                    }
                }
            }
        }
        i18n::set(old);
    }
}
