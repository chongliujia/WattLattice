//! RMS cell fields and integral losses for a single AC solve.
//! In the window view physical y goes right and physical x goes down.
use crate::{
    plots::{caption_width, flux_color},
    theme::*,
};
use eframe::egui::*;
use wl_studio::ac::Harmonic;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Mode {
    #[default]
    Current,
    Eddy,
    Loss,
    Flux,
}

impl Mode {
    fn quantity(self) -> (&'static str, &'static str) {
        match self {
            Self::Current => ("电流密度", "A/mm²"),
            Self::Eddy => ("涡流密度", "A/mm²"),
            Self::Loss => ("铜损密度", "W/cm³"),
            Self::Flux => ("磁通密度", "mT"),
        }
    }
    fn value(self, h: &Harmonic, i: usize) -> f64 {
        let c = &h.cells[i];
        match self {
            Self::Current => c.j_a_mm2,
            Self::Eddy => c.eddy_a_mm2,
            Self::Loss => c.loss_w_cm3,
            Self::Flux => c.b_mt,
        }
    }
}

fn number(v: f64) -> String {
    match v.abs() {
        0. => "0".into(),
        x if !(0.01..1_000_000.).contains(&x) => format!("{v:.1e}"),
        x if x < 1. => format!("{v:.3}"),
        x if x < 100. => format!("{v:.2}"),
        _ => format!("{v:.1}"),
    }
}

fn foil(h: &Harmonic, t: usize) -> String {
    let side = h.primary[t];
    let n = h.primary[..=t].iter().filter(|&&v| v == side).count();
    format!("{}{n}", if side { "P" } else { "S" })
}

// Preproject each mesh break, preserving the nonuniform grading near foil edges.
struct Map {
    rows: Vec<f32>,
    cols: Vec<f32>,
}

impl Map {
    fn new(h: &Harmonic, r: Rect) -> Self {
        let project = |axis: &[f64], lo: f32, hi: f32| {
            let scale = (hi - lo) / *axis.last().unwrap() as f32;
            axis.iter().map(|&v| lo + v as f32 * scale).collect()
        };
        Self {
            rows: project(&h.x_mm, r.top(), r.bottom()),
            cols: project(&h.y_mm, r.left(), r.right()),
        }
    }
    fn rect(&self, i: usize) -> Rect {
        let stride = self.rows.len() - 1;
        let (x, y) = (i % stride, i / stride);
        Rect::from_min_max(
            pos2(self.cols[y], self.rows[x]),
            pos2(self.cols[y + 1], self.rows[x + 1]),
        )
    }
    fn probe(&self, pt: Pos2) -> usize {
        let index =
            |axis: &[f32], v| axis.partition_point(|&s| s <= v).clamp(1, axis.len() - 1) - 1;
        index(&self.cols, pt.x) * (self.rows.len() - 1) + index(&self.rows, pt.y)
    }
    fn paint(&self, p: &Painter, clip: Rect, colors: &[Color32], wire: bool) {
        let p = p.with_clip_rect(clip);
        let mut mesh = Mesh::default();
        let stride = self.rows.len() - 1;
        for (y, pair) in self.cols.windows(2).enumerate() {
            if pair[1] < clip.left() || pair[0] > clip.right() {
                continue;
            }
            for (x, &c) in colors[y * stride..(y + 1) * stride].iter().enumerate() {
                let rect = self.rect(y * stride + x);
                if rect.intersects(clip) {
                    mesh.add_colored_rect(rect, c);
                }
            }
        }
        p.add(Shape::mesh(mesh));
        if wire {
            let stroke = Stroke::new(0.6, Color32::from_black_alpha(105));
            for &y in &self.rows {
                p.line_segment([pos2(clip.left(), y), pos2(clip.right(), y)], stroke);
            }
            for &x in &self.cols {
                p.line_segment([pos2(x, clip.top()), pos2(x, clip.bottom())], stroke);
            }
        }
        inside(&p, clip, BLUE);
    }
}

fn legend(p: &Painter, r: Rect, max: f64, unit: &str) {
    // Uniform ramp in sqrt(value), with tick labels in the original physical unit.
    let left = r.left() + caption_width(p, "平方根色标", 12.) + 30.;
    let right = r.right() - caption_width(p, unit, 12.5) - 30.;
    let width = (right - left).min(395.);
    let x = (r.center().x - 0.5 * width).clamp(left, (right - width).max(left));
    let bar = Rect::from_min_size(pos2(x, r.center().y - 11.), vec2(width, 8.));
    label(
        p,
        bar.left_center() - vec2(19., 0.),
        Align2::RIGHT_CENTER,
        "平方根色标",
        12.,
        MUTED,
    );
    for n in 0..128 {
        let tl = bar.lerp_inside(vec2(n as f32 / 128., 0.));
        p.rect_filled(
            Rect::from_min_size(tl, vec2(width / 128. + 0.7, 8.)),
            0,
            flux_color(n as f32 / 127.),
        );
    }
    for i in 0..=4 {
        let u = i as f64 / 4.;
        label(
            p,
            bar.lerp_inside(vec2(u as f32, 1.)) + vec2(0., 9.),
            Align2::CENTER_CENTER,
            number(max * u * u),
            11.5,
            MUTED,
        );
    }
    label(
        p,
        bar.right_center() + vec2(19., 0.),
        Align2::LEFT_CENTER,
        unit,
        12.5,
        INK,
    );
}

fn turn_legend(p: &Painter, area: Rect) {
    let title = "每匝铜损  (W)";
    let start = area.left_top() - vec2(35., 18.);
    let mut end = pos2(area.right(), start.y);
    label(p, start, Align2::LEFT_CENTER, title, 13., INK);
    let names = caption_width(p, "原边", 12.) + caption_width(p, "副边", 12.);
    // Reserve space for two swatches, a gap between entries and the title.
    let short = end.x - start.x < caption_width(p, title, 13.) + names + 2. * 14. + 2. * 12.;
    for (name, initial, color) in [("副边", "S", TEAL), ("原边", "P", COPPER)] {
        let text = if short { initial } else { name };
        label(p, end, Align2::RIGHT_CENTER, text, 12., MUTED);
        let swatch = end - vec2(caption_width(p, text, 12.) + 9., 0.);
        p.rect_filled(Rect::from_center_size(swatch, Vec2::splat(9.)), 1, color);
        end = swatch - vec2(17., 0.);
    }
}

fn bars(p: &Painter, area: Rect, h: &Harmonic, selected: Option<usize>) {
    turn_legend(p, area);
    let max = h.turn_loss_w.iter().copied().fold(0., f64::max);
    let divs = if area.height() < 90. { 2 } else { 4 };
    for n in 0..=divs {
        let t = n as f32 / divs as f32;
        let pt = area.lerp_inside(vec2(0., 1. - t));
        line(
            p,
            pt,
            pos2(area.right(), pt.y),
            if n == 0 { BORDER } else { BAR },
        );
        label(
            p,
            pt - vec2(6., 0.),
            Align2::RIGHT_CENTER,
            number(max * f64::from(t)),
            11.5,
            MUTED,
        );
    }
    let pitch = area.width() / h.turn_loss_w.len() as f32;
    let step = (28. / pitch).ceil() as usize;
    for (t, &value) in h.turn_loss_w.iter().enumerate() {
        let center = area.left_bottom() + vec2((t as f32 + 0.5) * pitch, 0.);
        let color = if h.primary[t] { COPPER } else { TEAL };
        let height = area.height() * (value / max.max(f64::MIN_POSITIVE)) as f32;
        let rect = Rect::from_center_size(
            center - vec2(0., height * 0.5),
            vec2((0.72 * pitch).min(35.), height),
        );
        if selected == Some(t) {
            p.rect_filled(
                Rect::from_min_size(
                    pos2(center.x - pitch * 0.5, area.top()),
                    vec2(pitch, area.height()),
                ),
                0,
                BAR,
            );
            p.circle_filled(rect.center_top(), 3.2, NAVY);
        }
        p.rect_filled(rect, 0, color);
        if t.is_multiple_of(step) && selected.is_none_or(|i| i.abs_diff(t) >= step)
            || selected == Some(t)
        {
            label(
                p,
                center + vec2(0., 12.),
                Align2::CENTER_CENTER,
                foil(h, t),
                11.5,
                if selected == Some(t) { color } else { MUTED },
            );
        }
    }
}

pub fn plot(ui: &mut Ui, area: Rect, h: &Harmonic, mode: Mode, wire: bool) {
    let p = ui.painter_at(area);
    let nx = h.x_mm.len().saturating_sub(1);
    let ny = h.y_mm.len().saturating_sub(1);
    if nx == 0 || ny == 0 || h.cells.len() != nx * ny || h.turn_loss_w.is_empty() {
        crate::plots::empty(&p, area, "没有可用的场数据");
        return;
    }
    if area.width() < 395. || area.height() < 255. {
        crate::plots::empty(&p, area, "请扩大视图查看交流场");
        return;
    }
    let divider = area.top() + area.height() * 0.61;
    let bounds = Rect::from_min_max(
        area.min + vec2(47., 30.),
        pos2(area.right() - 22., divider - 55.),
    );
    let size = vec2(h.y_mm[ny] as f32, h.x_mm[nx] as f32);
    let scale = (bounds.width() / size.x).min(bounds.height() / size.y);
    let full = Rect::from_center_size(bounds.center(), size * scale);
    let inset = Rect::from_min_max(
        pos2(area.left() + 18., divider + 33.),
        pos2(area.left() + area.width() * 0.31, area.bottom() - 25.),
    );
    let chart = Rect::from_min_max(
        pos2(inset.right() + 68., inset.top()),
        pos2(area.right() - 20., inset.bottom()),
    );
    let hit = ui.interact(area, ui.id().with("ac-probe"), Sense::hover());
    let pointer = hit.hover_pos();
    if pointer.is_some_and(|pt| full.contains(pt) || inset.contains(pt) || chart.contains(pt)) {
        hit.on_hover_cursor(CursorIcon::Crosshair);
    }
    let bar_turn = pointer.filter(|pt| chart.contains(*pt)).map(|pt| {
        (((pt.x - chart.left()) / chart.width() * h.turn_loss_w.len() as f32) as usize)
            .min(h.turn_loss_w.len() - 1)
    });
    let map = Map::new(h, full);
    let hovered = pointer
        .filter(|pt| full.contains(*pt))
        .map(|pt| map.probe(pt));
    let max_cell = |turn: Option<usize>| {
        h.cells
            .iter()
            .enumerate()
            .filter(|(_, c)| turn.is_none_or(|t| c.turn == Some(t)))
            .max_by(|(i, _), (j, _)| mode.value(h, *i).total_cmp(&mode.value(h, *j)))
            .map_or(0, |(idx, _)| idx)
    };
    let hottest = max_cell(None);
    let max = mode.value(h, hottest);
    let colors: Vec<_> = h
        .cells
        .iter()
        .enumerate()
        .map(|(i, c)| {
            if c.turn.is_none() && mode != Mode::Flux {
                BAR
            } else {
                flux_color((mode.value(h, i) / max.max(f64::MIN_POSITIVE)).sqrt() as f32)
            }
        })
        .collect();
    map.paint(&p, full, &colors, wire);
    // Keep the last crop in place as the pointer moves to the inset. Leaving the
    // plot or switching solve / field restores the maximum-value cell.
    let key = ui
        .id()
        .with(("ac-crop", mode as u8, h.order, max.to_bits(), nx, ny));
    let focus = ui.data_mut(|cache| {
        if let Some(i) = hovered.or_else(|| bar_turn.map(|t| max_cell(Some(t)))) {
            cache.insert_temp(key, i);
            i
        } else if pointer.is_some() {
            cache.get_temp::<usize>(key).unwrap_or(hottest)
        } else {
            cache.remove::<usize>(key);
            hottest
        }
    });
    // The zoomed view is a crop of the same physical cells, including end regions.
    let zoom = (inset.width() / full.width()).max(inset.height() / full.height()) * 5.;
    let half = inset.size() / (2. * zoom);
    let center = map
        .rect(focus)
        .center()
        .clamp(full.min + half, full.max - half);
    let crop = Rect::from_center_size(center, 2. * half);
    p.rect_stroke(crop.expand(0.8), 0, (2., WHITE), StrokeKind::Outside);
    p.rect_stroke(crop, 0, (1.1, NAVY), StrokeKind::Outside);
    let enlarged =
        Rect::from_min_size(inset.min + (full.min - crop.min) * zoom, full.size() * zoom);
    let detail = Map::new(h, enlarged);
    detail.paint(&p, inset, &colors, wire);
    let local = pointer
        .filter(|pt| inset.contains(*pt))
        .map(|pt| detail.probe(pt));
    let idx = local.unwrap_or(focus);
    let selected = h.cells[idx].turn;
    let (name, unit) = mode.quantity();
    let is_probe = hovered.is_some() || local.is_some() || bar_turn.is_some();
    let turn = selected.map_or_else(|| "非导体".to_owned(), |t| foil(h, t));
    let title = if is_probe {
        let cell = detail.rect(idx);
        let cp = p.with_clip_rect(inset);
        cp.circle_stroke(cell.center(), 4., (2.5, NAVY));
        cp.circle_stroke(cell.center(), 4., (1., WHITE));
        let (i, j) = (idx % nx, idx / nx);
        format!(
            "{turn}    ·    {name}  {} {unit}    ·    单元中心  x {:.3}   y {:.3} mm",
            number(mode.value(h, idx)),
            (h.x_mm[i] + h.x_mm[i + 1]) * 0.5,
            (h.y_mm[j] + h.y_mm[j + 1]) * 0.5
        )
    } else {
        format!(
            "{} 次    ·    {} kHz    ·    {name}最大值  {} {unit}    ·    铜损  {} W",
            h.order,
            number(h.frequency_hz / 1000.),
            number(max),
            number(h.loss_w)
        )
    };
    label(
        &p,
        area.center_top() + vec2(0., 14.),
        Align2::CENTER_CENTER,
        title,
        13.,
        INK,
    );
    for t in [0., 0.5, 1.] {
        let pos = full.lerp_inside(vec2(0., t));
        if full.height() > 55. || t != 0.5 {
            line(&p, pos - vec2(4., 0.), pos, MUTED);
            label(
                &p,
                pos - vec2(6., 0.),
                Align2::RIGHT_CENTER,
                format!("{:.1}", size.y * t),
                11.5,
                MUTED,
            );
        }
    }
    if full.width() > 220. {
        for t in [0., 0.25, 0.5, 0.75, 1.] {
            let pos = full.lerp_inside(vec2(t, 1.));
            line(&p, pos, pos + vec2(0., 3.), MUTED);
            label(
                &p,
                pos + vec2(0., 10.),
                Align2::CENTER_CENTER,
                format!("{:.1}", size.x * t),
                11.5,
                MUTED,
            );
        }
        label(
            &p,
            pos2(full.left() - 21., full.bottom() + 10.),
            Align2::CENTER_CENTER,
            "mm",
            11.5,
            MUTED,
        );
    }
    legend(
        &p,
        Rect::from_min_max(
            pos2(area.left(), divider - 36.),
            pos2(area.right(), divider),
        ),
        max,
        unit,
    );
    line(
        &p,
        pos2(area.left(), divider),
        pos2(area.right(), divider),
        BORDER,
    );
    label(
        &p,
        inset.center_top() - vec2(0., 18.),
        Align2::CENTER_CENTER,
        format!("局部放大   ×{zoom:.1}"),
        13.,
        INK,
    );
    let note = selected.map_or_else(
        || turn.clone(),
        |t| format!("{turn}     {} W", number(h.turn_loss_w[t])),
    );
    label(
        &p,
        inset.center_bottom() + vec2(0., 12.),
        Align2::CENTER_CENTER,
        note,
        12.,
        INK,
    );
    bars(&p, chart, h, selected);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translated_loss_keys_fit_the_chart_and_leave_room_for_swatches() {
        crate::plots::check_legend(
            |p, area| {
                let chart = Rect::from_min_max(
                    pos2(area.width() * 0.31 + 68., 33.),
                    area.max - vec2(20., 25.),
                );
                turn_legend(p, chart);
            },
            |width, text| {
                assert_eq!(text.len(), 3);
                for pair in text.windows(2) {
                    assert!(pair[1].left() - pair[0].right() >= 24.);
                }
                assert!(text[2].right() <= width - 19.);
                assert!(text[1].width() > 14. && text[2].width() > 14.);
            },
        );
    }

    #[test]
    fn translated_scale_and_units_stay_inside_the_field() {
        crate::plots::check_legend(
            |p, area| legend(p, area, 213.2, "A/mm²"),
            |width, text| {
                assert_eq!(text.len(), 7);
                assert!(text[0].left() >= 9.);
                assert!(text[6].right() <= width - 9.);
                for pair in text.windows(2) {
                    assert!(pair[1].left() >= pair[0].right());
                }
            },
        );
    }

    #[test]
    fn probe_uses_the_short_axis_as_fast_index_and_respects_graded_edges() {
        let map = Map {
            rows: vec![2., 2.5, 10., 11.],
            cols: vec![23., 26., 78.],
        };
        for i in 0..6 {
            assert_eq!(map.probe(map.rect(i).center()), i);
        }
        assert_eq!(map.probe(pos2(24., 2.6)), 1);
        assert_eq!(map.probe(pos2(27., 2.25)), 3);
        assert_eq!(map.probe(pos2(78., 11.)), 5);
    }
}
