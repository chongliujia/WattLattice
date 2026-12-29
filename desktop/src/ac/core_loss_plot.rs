//! The magnetic and thermal domains share an orientation, but have different
//! origins and different corners. Probe each mesh in its own coordinates.
use super::{
    assembly::TemperatureSlice,
    heat_plot::{core_marker, number, temperature_at},
};
use crate::{
    i18n::tr,
    plots::{caption_width, flux_color},
    theme::*,
};
use eframe::egui::*;
use wl_studio::heat::{LocalLoss, Output};

struct Scale {
    min: f64,
    max: f64,
    peak: usize,
    unit: &'static str,
}

impl Scale {
    fn new(values: impl Iterator<Item = (usize, f64)>, unit: &'static str) -> Self {
        let mut s = Self {
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
            peak: 0,
            unit,
        };
        for (i, v) in values {
            s.min = s.min.min(v);
            if v > s.max {
                s.max = v;
                s.peak = i;
            }
        }
        s
    }
    fn fraction(&self, v: f64) -> f32 {
        if self.min == self.max {
            0.5
        } else {
            ((v - self.min) / (self.max - self.min)) as f32
        }
    }
    fn color(&self, v: f64) -> Color32 {
        flux_color(self.fraction(v))
    }
    fn draw(&self, p: &Painter, r: Rect, active: f64) {
        label(
            p,
            r.center_top() + vec2(22., -17.),
            Align2::CENTER_CENTER,
            self.unit,
            12.5,
            INK,
        );
        let mut mesh = Mesh::default();
        let flat = self.min == self.max;
        // Same seven linear intervals as plots::flux_color.
        for i in 0..=7 {
            let v = i as f32 / 7.;
            let c = flux_color(if flat { 0.5 } else { v });
            for u in [0., 1.] {
                mesh.colored_vertex(r.lerp_inside(vec2(u, 1. - v)), c);
            }
            if i > 0 {
                let k = 2 * i;
                mesh.add_triangle(k - 2, k - 1, k);
                mesh.add_triangle(k - 1, k, k + 1);
            }
        }
        p.add(Shape::mesh(mesh));
        let n = if flat {
            0
        } else if r.height() > 150. {
            6
        } else if r.height() > 93. {
            4
        } else {
            2
        };
        let digits = (1..5)
            .find(|&d| (self.max - self.min) * 10f64.powi(d) >= n as f64)
            .unwrap_or(5);
        for i in 0..=n {
            let v = if flat { 0.5 } else { i as f64 / n as f64 };
            let pt = r.lerp_inside(vec2(1., 1. - v as f32));
            line(p, pt, pt + vec2(4., 0.), MUTED);
            label(
                p,
                pt + vec2(8., 0.),
                Align2::LEFT_CENTER,
                number(self.min + (self.max - self.min) * v, digits as usize),
                12.,
                MUTED,
            );
        }
        let at = r.lerp_inside(vec2(0., 1. - self.fraction(active)));
        p.add(Shape::convex_polygon(
            vec![at, at - vec2(7., 4.), at - vec2(7., -4.)],
            NAVY,
            Stroke::NONE,
        ));
    }
}

struct View {
    header: Rect,
    field: Rect,
    legend: Rect,
    lo: [f64; 2],
    hi: [f64; 2],
}

impl View {
    fn new(p: &Painter, r: Rect, lo: [f64; 2], hi: [f64; 2]) -> Self {
        let header = r.with_max_y(r.top() + if r.height() < 205. { 31. } else { 37. });
        p.rect_filled(header, 0, BG);
        line(p, header.left_bottom(), header.right_bottom(), BORDER);
        let available = Rect::from_min_max(
            header.left_bottom() + vec2(58., 22.),
            r.max - vec2(105., 24.),
        );
        let size = vec2((hi[1] - lo[1]) as f32, (hi[0] - lo[0]) as f32);
        let field = Rect::from_center_size(
            available.center(),
            size * (available.width() / size.x).min(available.height() / size.y),
        );
        let legend = Rect::from_min_max(
            pos2(field.right() + 25., available.top() + 10.),
            pos2(field.right() + 37., available.bottom() + 4.),
        );
        let view = Self {
            header,
            field,
            legend,
            lo,
            hi,
        };
        view.axes(p);
        view
    }
    fn project(&self, [x, y]: [f64; 2]) -> Pos2 {
        let unit = |i: usize, v| ((v - self.lo[i]) / (self.hi[i] - self.lo[i])) as f32;
        self.field.lerp_inside(vec2(unit(1, y), unit(0, x)))
    }
    fn physical(&self, pt: Pos2) -> [f64; 2] {
        let x = (pt.y - self.field.top()) / self.field.height();
        let y = (pt.x - self.field.left()) / self.field.width();
        [
            lerp(self.lo[0]..=self.hi[0], f64::from(x)),
            lerp(self.lo[1]..=self.hi[1], f64::from(y)),
        ]
    }
    fn axes(&self, p: &Painter) {
        let r = self.field;
        for axis in 0..=1 {
            let vertical = axis == 0;
            let length = if vertical { r.height() } else { r.width() };
            if length < if vertical { 23. } else { 63. } {
                continue;
            }
            let count = if length > if vertical { 120. } else { 275. } {
                4
            } else if length > if vertical { 55. } else { 127. } {
                2
            } else {
                1
            };
            let (at, unit) = if vertical {
                (r.left_top() - vec2(7., 15.), "x (mm)")
            } else {
                (r.left_bottom() + vec2(-22., 13.), "y (mm)")
            };
            label(p, at, Align2::RIGHT_CENTER, unit, 12., INK);
            for i in 0..=count {
                let f = i as f64 / count as f64;
                let v = lerp(self.lo[axis]..=self.hi[axis], f);
                let text = number(if v.abs() < 1e-9 { 0. } else { v }, 1);
                let (pt, dir, align, offset) = if vertical {
                    (
                        r.lerp_inside(vec2(0., f as f32)),
                        -Vec2::X,
                        Align2::RIGHT_CENTER,
                        7.,
                    )
                } else {
                    (
                        r.lerp_inside(vec2(f as f32, 1.)),
                        Vec2::Y,
                        Align2::CENTER_CENTER,
                        13.,
                    )
                };
                line(p, pt, pt + 4. * dir, MUTED);
                label(p, pt + dir * offset, align, text, 12., MUTED);
            }
        }
    }
    fn readout(
        &self,
        p: &Painter,
        left: f32,
        s: &Scale,
        hot_mm: [f64; 2],
        probe: Option<(Pos2, f64, usize)>,
    ) {
        let hot = self.project(hot_mm);
        p.circle_stroke(hot, 5., (3.6, NAVY));
        p.circle_stroke(hot, 5., (1.8, WHITE));
        p.circle_filled(hot, 1.6, WHITE);
        let (at, value, i) = probe.unwrap_or((hot, s.max, s.peak));
        let ink = if probe.is_some() { TEAL } else { WARN };
        let title = if probe.is_some() {
            "场探针"
        } else {
            "峰值"
        };
        let primary = format!("{}    {} {}", tr(title), number(value, 3), s.unit);
        let mut end = self.header.right_center() - vec2(12., 0.);
        label(p, end, Align2::RIGHT_CENTER, &primary, 13., ink);
        end.x -= caption_width(p, &primary, 13.) + 11.;
        p.circle(end, 4., WHITE, (1.8, ink));
        p.circle_filled(end, 1.5, ink);
        end.x -= 16.;
        let [x, y] = if probe.is_some() {
            self.physical(at)
        } else {
            hot_mm
        };
        let coords = format!("x {}   y {} mm", number(x, 2), number(y, 2));
        for text in [format!("ID {i}    {coords}"), coords, format!("ID {i}")] {
            if caption_width(p, &text, 12.) + 10. < end.x - left {
                label(p, end, Align2::RIGHT_CENTER, text, 12., MUTED);
                break;
            }
        }
        if probe.is_some() {
            p.circle(at, 3.5, WHITE, (1.8, TEAL));
        }
        s.draw(p, self.legend, value);
    }
}

fn select(ui: &mut Ui, p: &Painter, r: Rect) -> (bool, f32) {
    label(
        p,
        r.left_center() + vec2(12., 0.),
        Align2::LEFT_CENTER,
        "FEM",
        13.,
        INK,
    );
    let id = ui.id().with("core-loss-component");
    let mut flux = ui.data(|d| d.get_temp::<bool>(id).unwrap_or_default());
    let mut left = r.left() + 51.;
    let options = [("比损耗", false), ("磁密", true)].map(|(key, b)| {
        let width = caption_width(p, key, 12.5) + 20.;
        let rect = Rect::from_center_size(pos2(left + width / 2., r.center().y), vec2(width, 23.));
        let resp = ui
            .interact(rect, id.with(b), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if resp.clicked() {
            flux = b;
            ui.data_mut(|d| d.insert_temp(id, flux));
        }
        left += width + 2.;
        (key, b, rect, resp.hovered())
    });
    for (key, b, rect, hover) in options {
        p.rect_filled(
            rect,
            3,
            if b == flux {
                NAVY
            } else if hover {
                MINT
            } else {
                BAR
            },
        );
        label(
            p,
            rect.center(),
            Align2::CENTER_CENTER,
            key,
            12.5,
            if b == flux { WHITE } else { INK },
        );
    }
    (flux, left)
}

// The orientation reverses when x points down, so accept either winding.
fn inside_triangle([a, b, c]: [Pos2; 3], p: Pos2) -> bool {
    let cross = |a: Pos2, b: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
    let signs = [cross(a, b), cross(b, c), cross(c, a)];
    signs.iter().all(|&v| v >= 0.) || signs.iter().all(|&v| v <= 0.)
}

fn magnetic(ui: &mut Ui, p: &Painter, r: Rect, local: &LocalLoss) {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for point in &local.points_mm {
        for d in 0..2 {
            lo[d] = lo[d].min(point[d]);
            hi[d] = hi[d].max(point[d]);
        }
    }
    let view = View::new(p, r, lo, hi);
    let (flux, left) = select(ui, p, view.header);
    let value = |i: usize| {
        let cell = &local.cells[i];
        if flux {
            cell.b_mt
        } else {
            cell.specific_w_kg
        }
    };
    let scale = Scale::new(
        (0..local.cells.len()).map(|i| (i, value(i))),
        if flux { "mT" } else { "W/kg" },
    );
    let points: Vec<_> = local.points_mm.iter().map(|&v| view.project(v)).collect();
    let triangle = |i: usize| local.cells[i].ids.map(|j| points[j]);
    let hover = ui
        .interact(view.field, ui.id().with("loss-fem"), Sense::hover())
        .on_hover_cursor(CursorIcon::Crosshair);
    let pointer = hover.hover_pos();
    let mut probe = None;
    let mut mesh = Mesh::default();
    for i in 0..local.cells.len() {
        let tri = triangle(i);
        let start = mesh.vertices.len() as u32;
        let color = scale.color(value(i));
        for pt in tri {
            mesh.colored_vertex(pt, color);
        }
        mesh.add_triangle(start, start + 1, start + 2);
        if let Some(at) = pointer.filter(|&pt| probe.is_none() && inside_triangle(tri, pt)) {
            probe = Some((at, value(i), i));
        }
    }
    p.add(Shape::mesh(mesh));
    if let Some((at, _, i)) = probe {
        let tri = triangle(i);
        p.add(Shape::closed_line(tri.to_vec(), (2.3, NAVY)));
        p.add(Shape::closed_line(tri.to_vec(), (1., WHITE)));
        let cell = &local.cells[i];
        let [x, y] = view.physical(at);
        hover.on_hover_text(format!(
            "FEM ID {i}    x {}    y {} mm\n{} mT    {} W/kg\n{} g    {} mW",
            number(x, 3),
            number(y, 3),
            number(cell.b_mt, 3),
            number(cell.specific_w_kg, 3),
            number(cell.mass_kg * 1e3, 3),
            number(cell.loss_w * 1e3, 3)
        ));
    }
    // The CSV uses the zero-based triangle ID and its physical centroid.
    let [a, b, c] = local.cells[scale.peak].ids.map(|j| local.points_mm[j]);
    let hot = [0, 1].map(|d| (a[d] + b[d] + c[d]) / 3.);
    view.readout(p, left, &scale, hot, probe);
}

struct FrameGrid<'a> {
    x: &'a [f64],
    y: &'a [f64],
    region: &'a [u8],
    source: &'a [f64],
    slice: TemperatureSlice<'a>,
}

fn thermal(ui: &mut Ui, p: &Painter, r: Rect, g: &FrameGrid<'_>) {
    let view = View::new(p, r, [0., 0.], [*g.x.last().unwrap(), *g.y.last().unwrap()]);
    let title = "等效热框发热密度";
    label(
        p,
        view.header.left_center() + vec2(12., 0.),
        Align2::LEFT_CENTER,
        title,
        13.,
        INK,
    );
    let left = r.left() + 12. + caption_width(p, title, 13.);
    let cells = g
        .region
        .iter()
        .enumerate()
        .filter_map(|(i, &key)| (key == 4).then_some(i));
    let value = |i: usize| g.source[i] * 1e3;
    let scale = Scale::new(cells.clone().map(|i| (i, value(i))), "mW/cm³");
    let nx = g.x.len() - 1;
    let rect = |i: usize| {
        let (a, b) = (i % nx, i / nx);
        Rect::from_min_max(
            view.project([g.x[a], g.y[b]]),
            view.project([g.x[a + 1], g.y[b + 1]]),
        )
    };
    let mut mesh = Mesh::default();
    for i in cells {
        mesh.add_colored_rect(rect(i), scale.color(value(i)));
    }
    p.add(Shape::mesh(mesh));
    let hover = ui
        .interact(view.field, ui.id().with("loss-frame"), Sense::hover())
        .on_hover_cursor(CursorIcon::Crosshair);
    let probe = hover.hover_pos().and_then(|pt| {
        let [x, y] = view.physical(pt);
        let index =
            |axis: &[f64], v| axis.partition_point(|&a| a <= v).clamp(1, axis.len() - 1) - 1;
        let i = index(g.x, x) + index(g.y, y) * nx;
        (g.region[i] == 4).then(|| (pt, value(i), i))
    });
    if let Some((pt, _, i)) = probe {
        p.rect_stroke(rect(i), 0, (2.3, NAVY), StrokeKind::Middle);
        p.rect_stroke(rect(i), 0, (1., WHITE), StrokeKind::Middle);
        let [x, y] = view.physical(pt);
        let (a, b) = (i % nx, i / nx);
        hover.on_hover_text(format!(
            "ID {i}   x {}    y {} mm\nΔx {}    Δy {} mm\n{} mW/cm³     {} °C",
            number(x, 3),
            number(y, 3),
            number(g.x[a + 1] - g.x[a], 3),
            number(g.y[b + 1] - g.y[b], 3),
            number(value(i), 3),
            number(temperature_at(g.slice.values, g.x, g.y, x, y), 2)
        ));
    }
    let (a, b) = (scale.peak % nx, scale.peak / nx);
    let hot = [(g.x[a] + g.x[a + 1]) / 2., (g.y[b] + g.y[b + 1]) / 2.];
    view.readout(p, left, &scale, hot, probe);
    let core = g.slice.core;
    let pos = view.project([core.peak_x_mm, core.peak_y_mm]);
    core_marker(p, pos, 6.);
}

fn plot(ui: &mut Ui, area: Rect, local: &LocalLoss, grid: &FrameGrid<'_>) {
    let p = ui.painter_at(area);
    if area.width() < 425. || area.height() < 310. {
        crate::plots::empty(&p, area, "请加大视图区");
        return;
    }
    p.rect_filled(area, 0, WHITE);
    magnetic(ui, &p, area.with_max_y(area.center().y), local);
    thermal(ui, &p, area.with_min_y(area.center().y), grid);
    line(&p, area.left_center(), area.right_center(), BORDER);
}

pub(super) fn show(ui: &mut Ui, area: Rect, f: &Output, slice: TemperatureSlice<'_>) {
    let Some(a) = &f.assembly else {
        return;
    };
    let Some(local) = a.local.as_deref() else {
        return;
    };
    plot(
        ui,
        area,
        local,
        &FrameGrid {
            x: &f.x_mm,
            y: &f.y_mm,
            region: &a.region,
            source: &f.source_w_cm3,
            slice,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{self, Language};
    use wl_studio::heat::LossCell;

    fn fixture() -> LocalLoss {
        let triangle = |ids, b_mt, specific_w_kg| LossCell {
            ids,
            b_mt,
            specific_w_kg,
            mass_kg: 1.,
            loss_w: specific_w_kg,
        };
        LocalLoss {
            // Opposite triangle winding, with a hole between them.
            points_mm: vec![
                [-6., -18.],
                [-5., -18.],
                [-6., 18.],
                [6., 18.],
                [6., -18.],
                [5., 18.],
            ],
            cells: vec![
                triangle([0, 1, 2], 21., 1.25),
                triangle([3, 4, 5], 53., 7.875),
            ],
            min_mt: 21.,
            max_mt: 53.,
            total_w: 9.125,
            reference_w: 8.,
            scale: 1.,
            iterations: 4,
            residual_a: 0.,
        }
    }

    #[test]
    fn probes_respect_the_mesh_origins_units_and_empty_window() {
        let local = fixture();
        let grid = FrameGrid {
            slice: TemperatureSlice {
                values: &[25.; 16],
                core: Default::default(),
                time_s: None,
            },
            x: &[0., 1., 9., 10.],
            y: &[0., 1., 29., 30.],
            region: &[4, 4, 4, 4, 1, 4, 4, 4, 4],
            source: &[0.014, 0.121, 0.06, 0.033, 998., 0.008, 0.064, 0.02, 0.011],
        };
        let old = i18n::current();
        for lang in [Language::English, Language::Chinese] {
            i18n::set(lang);
            for size in [
                vec2(425., 310.),
                vec2(500., 430.),
                vec2(720., 520.),
                vec2(880., 720.),
            ] {
                let ctx = Context::default();
                setup(&ctx);
                typography(&ctx, 14);
                let area = Rect::from_min_size(Pos2::ZERO, size);
                let mut fem = Rect::NOTHING;
                let mut frame = Rect::NOTHING;
                let mut toggle = Pos2::ZERO;
                for step in 0..=5 {
                    let events = match step {
                        0 => vec![Event::PointerGone],
                        1 | 3 => vec![Event::PointerMoved(fem.lerp_inside(vec2(0.2, 0.03)))],
                        2 => {
                            let click = |pressed| Event::PointerButton {
                                pos: toggle,
                                button: PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            };
                            vec![Event::PointerMoved(toggle), click(true), click(false)]
                        }
                        4 => vec![Event::PointerMoved(frame.lerp_inside(vec2(0.5, 0.05)))],
                        _ => vec![Event::PointerMoved(frame.center())],
                    };
                    let output = ctx.run(
                        RawInput {
                            screen_rect: Some(area),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default()
                                .frame(Frame::NONE)
                                .show(ctx, |ui| plot(ui, area, &local, &grid));
                        },
                    );
                    let mut labels = vec![];
                    for shape in output.shapes {
                        match shape.shape {
                            Shape::Mesh(m) if m.vertices.len() == 6 => fem = m.calc_bounds(),
                            Shape::Mesh(m) if m.vertices.len() == 32 => frame = m.calc_bounds(),
                            Shape::Text(t) => {
                                let s = t.galley.text();
                                if lang == Language::English {
                                    assert!(
                                        !s.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)),
                                        "{s}"
                                    );
                                }
                                let bounds = t.visual_bounding_rect();
                                if s == tr("磁密") {
                                    toggle = bounds.center();
                                }
                                assert!(
                                    area.contains_rect(bounds),
                                    "{s} clipped at {size:?} ({bounds:?})"
                                );
                                for (other, prev) in &labels {
                                    assert!(
                                        !bounds.intersects(*prev),
                                        "{s} ({bounds:?}) overlaps {other} ({prev:?}) at {size:?}"
                                    );
                                }
                                labels.push((s.to_owned(), bounds));
                            }
                            _ => {}
                        }
                    }
                    for r in [fem, frame] {
                        assert!((r.aspect_ratio() - 3.).abs() < 1e-4);
                    }
                    assert_ne!(toggle, Pos2::ZERO);
                    let has = |key: &str| labels.iter().any(|(s, _)| s.contains(key));
                    let top = match step {
                        0 => "7.875 W/kg",
                        1 => "1.250 W/kg",
                        3 => "21.000 mT",
                        _ => "53.000 mT",
                    };
                    let bottom = if step == 4 {
                        "33.000 mW/cm³"
                    } else {
                        "121.000 mW/cm³"
                    };
                    assert!(has(top) && has(bottom), "{step}: {labels:?}");
                    assert_eq!(has(&tr("场探针")), matches!(step, 1 | 3 | 4));
                    assert!(!has("998000"));
                    if size.x >= 720. {
                        let centroid_or_pointer = if matches!(step, 1 | 3) {
                            "ID 0    x -5.64   y -10.80 mm"
                        } else {
                            "ID 1    x 5.67   y 6.00 mm"
                        };
                        let thermal_point = if step == 4 {
                            "ID 3    x 0.50   y 15.00 mm"
                        } else {
                            "ID 1    x 5.00   y 0.50 mm"
                        };
                        assert!(has(centroid_or_pointer) && has(thermal_point), "{labels:?}");
                    }
                }
            }
        }
        i18n::set(old);
    }
}
