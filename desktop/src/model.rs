//! Orthographic, depth-tested CAD viewport. Geometry lives in wl-studio.
//! Keep the CPU colour/depth render off the repaint path while the view is idle.
use crate::{design::Design, plots::flux_color, theme::*};
use eframe::egui::*;
use wl_studio::{
    cad::{Assembly, Part},
    core_fem::Output,
    winding::Conductor,
};

pub struct Camera {
    pub angle: f32,
    pub elevation: f32,
    pub zoom: f32,
    pub hidden: [bool; 4],
    pub cut: bool,
    pub field: bool,
    pub wire: bool,
    cache: Option<Render>,
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            angle: -0.54,
            elevation: 0.34,
            zoom: 1.,
            hidden: [false; 4],
            cut: false,
            field: false,
            wire: false,
            cache: None,
        }
    }
}
impl Camera {
    pub fn reset(&mut self) {
        let home = Self::default();
        self.angle = home.angle;
        self.elevation = home.elevation;
        self.zoom = 1.;
    }
    pub fn toggle_cut(&mut self) {
        self.cut = !self.cut;
        if !self.cut {
            self.field = false;
            self.wire = false;
        } else {
            self.reset();
        }
    }
}

pub fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let s = |x: u8, y: u8| (x as f32 * (1. - t) + y as f32 * t) as u8;
    Color32::from_rgb(s(a.r(), b.r()), s(a.g(), b.g()), s(a.b(), b.b()))
}

#[derive(Clone, Copy, PartialEq)]
struct Key {
    design: Design,
    size: [usize; 2],
    angle: f32,
    elevation: f32,
    zoom: f32,
    hidden: [bool; 4],
    exploded: bool,
    cut: bool,
    field: bool,
    wire: bool,
}
struct Render {
    key: Key,
    texture: TextureHandle,
    parts: Vec<u8>,
    cell_ids: Option<Vec<u32>>,
    projection: Projection,
    triangles: usize,
}
type Point = [f32; 3];
fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross([x, y, z]: Point, [a, b, c]: Point) -> Point {
    [y * c - z * b, z * a - x * c, x * b - y * a]
}
fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn unit(p: Point) -> Point {
    let norm = dot(p, p).sqrt().max(f32::MIN_POSITIVE);
    p.map(|v| v / norm)
}

struct Projection {
    right: Point,
    up: Point,
    toward: Point,
    center: Vec2,
    scale: f32,
    bottom: f32,
}
impl Projection {
    fn project(&self, p: Point) -> Point {
        [
            self.center.x + self.scale * dot(self.right, p),
            self.center.y - self.scale * dot(self.up, p),
            dot(self.toward, p),
        ]
    }
    fn fit(key: Key, bodies: &[Vec<Point>]) -> Self {
        let (s, c) = key.angle.sin_cos();
        let (v, u) = key.elevation.sin_cos();
        let mut cam = Self {
            right: [c, -s, 0.],
            up: [s * v, c * v, u],
            toward: [-s * u, -c * u, v],
            center: Vec2::ZERO,
            scale: 1.,
            bottom: f32::INFINITY,
        };
        let mut bounds = Rect::NOTHING;
        for &p in bodies.iter().flatten() {
            let [x, y, _] = cam.project(p);
            bounds.extend_with(pos2(x, y));
            cam.bottom = cam.bottom.min(p[2]);
        }
        let [w, h] = key.size.map(|n| n as f32);
        cam.scale = key.zoom * (0.88 * w / bounds.width()).min(0.86 * h / bounds.height());
        cam.center = vec2(w, h) * 0.5 - bounds.center().to_vec2() * cam.scale;
        cam
    }
}
fn color_scale(c: Color32, factor: f32) -> Color32 {
    let channel = |v: u8| (v as f32 * factor) as u8;
    Color32::from_rgb(channel(c.r()), channel(c.g()), channel(c.b()))
}

struct Raster {
    size: [usize; 2],
    depth: Vec<f32>,
    colors: Vec<Color32>,
    parts: Vec<u8>,
    cell_ids: Option<Vec<u32>>,
}
impl Raster {
    fn new(size: [usize; 2], probe: bool) -> Self {
        let len = size[0] * size[1];
        Self {
            size,
            depth: vec![f32::NEG_INFINITY; len],
            colors: vec![Color32::TRANSPARENT; len],
            parts: vec![0; len],
            cell_ids: probe.then(|| vec![u32::MAX; len]),
        }
    }
    fn draw(
        &mut self,
        key: Key,
        cam: &Projection,
        solid: &wl_studio::cad::Solid,
        verts: &[Point],
        field: Option<&Output>,
    ) {
        let points: Vec<_> = verts.iter().map(|&p| cam.project(p)).collect();
        let [width, height] = self.size;
        let d = key.design;
        let (part, base) = match solid.part {
            Part::Core => (1, rgb(0x4a5969)),
            Part::Primary => (2, rgb(0xd36a2b)),
            Part::Secondary => (3, rgb(0xed993d)),
            Part::Spacing => (4, rgb(0xf3dca7)),
        };
        let turns = solid.turns;
        let litz = solid.conductor == Some(Conductor::Litz);
        let pitch = d.coil as f32 / turns.max(1) as f32;
        let stack_depth = d.core_input().depth_mm() as f32;
        let start = verts[0][0];
        for face in &solid.faces {
            let [a, b, c] = face.ids.map(|i| points[i]);
            let ab = sub(b, a);
            let ac = sub(c, a);
            let det = ab[0] * ac[1] - ab[1] * ac[0];
            if det >= -1e-7 {
                continue;
            }
            let [p, q, r] = face.ids.map(|i| verts[i]);
            let normal = unit(cross(sub(q, p), sub(r, p)));
            let cap = key.cut && p[1] == 0. && q[1] == 0. && r[1] == 0.;
            let coil = turns > 0;
            let mut color = base;
            let scalar = face
                .cell
                .and_then(|j| field.map(|f| (f.cells[j].magnitude() / f.max_core_mt) as f32));
            if let Some(b) = scalar {
                color = flux_color(b);
            } else {
                let light = dot(normal, [-0.32, -0.51, 0.79]).max(0.);
                let shine = dot(normal, unit(sub(cam.toward, [0.35, 0.56, -0.75])))
                    .max(0.)
                    .powi(20);
                let intensity =
                    0.52 + 0.61 * light + 0.12 * normal[2] + 0.13 * dot(normal, cam.toward);
                color = color_scale(color, intensity);
                color = blend(color, WHITE, shine * if coil { 0.49 } else { 0.16 });
                if cap && coil {
                    color = blend(color, WHITE, 0.20);
                }
            }
            let x0 = a[0].min(b[0]).min(c[0]).floor().max(0.) as usize;
            let x1 = (a[0].max(b[0]).max(c[0]).ceil() as usize).min(width);
            let y0 = a[1].min(b[1]).min(c[1]).floor().max(0.) as usize;
            let y1 = (a[1].max(b[1]).max(c[1]).ceil() as usize).min(height);
            let inv_det = 1. / det;
            let edge_scale = |v: Point| -det / v[0].hypot(v[1]).max(1e-6);
            let heights = [edge_scale(ac), edge_scale(ab), edge_scale(sub(c, b))];
            let grooves = coil && normal[0].abs() < 0.95 && pitch * cam.scale > 3.;
            for y in y0..y1 {
                let dy = y as f32 + 0.5 - a[1];
                for x in x0..x1 {
                    let dx = x as f32 + 0.5 - a[0];
                    let u = (dx * ac[1] - dy * ac[0]) * inv_det;
                    let v = (dy * ab[0] - dx * ab[1]) * inv_det;
                    let w = 1. - u - v;
                    if u.min(v).min(w) < -1e-5 {
                        continue;
                    }
                    let i = y * width + x;
                    let z = a[2] + u * ab[2] + v * ac[2];
                    if z <= self.depth[i] {
                        continue;
                    }
                    self.depth[i] = z;
                    self.parts[i] = part;
                    if let Some(cells) = &mut self.cell_ids {
                        cells[i] = face.cell.map_or(u32::MAX, |j| j as u32);
                    }
                    let mut pixel = color;
                    if scalar.is_none() {
                        let local = |j: usize| p[j] + u * (q[j] - p[j]) + v * (r[j] - p[j]);
                        let fx = x as f32 / width as f32;
                        let fy = y as f32 / height as f32;
                        let mut shade = 1.09 - 0.19 * fy;
                        if coil {
                            let streak = ((fx * 4.4 + fy * 0.42 - 0.12).fract() - 0.5).abs();
                            shade *= 0.93 + 0.28 * (1. - streak * 2.).max(0.).powi(3);
                            if grooves {
                                let t =
                                    ((local(0) - start) / pitch).clamp(0., turns as f32).fract();
                                let bevel = (t.min(1. - t) * pitch * cam.scale / 1.5).min(1.);
                                shade *= (0.53 + 0.47 * bevel) * (1.15 - 0.29 * t);
                                if litz && pitch * cam.scale > 12. {
                                    // Visual weave only. Geometry is still the layer envelope.
                                    let strand =
                                        (t * 4. + 0.22 * (local(1) + local(2))).rem_euclid(1.);
                                    shade *= 0.88 + 0.26 * (1. - (2. * strand - 1.).abs());
                                }
                            }
                        } else if part == 1 {
                            shade *= 0.88 + 0.19 * fx;
                            if !cap && normal[1].abs() < 0.1 {
                                let t = (local(1) / stack_depth).abs();
                                if t > 0.493 {
                                    shade *= 1.24;
                                }
                            }
                        }
                        pixel = color_scale(color, shade);
                    }
                    if key.wire && face.cell.is_some() {
                        let distance = (u * heights[0]).min(v * heights[1]).min(w * heights[2]);
                        if distance < 0.78 {
                            pixel = blend(
                                pixel,
                                if scalar.is_some() {
                                    NAVY
                                } else {
                                    rgb(0xa7c4d7)
                                },
                                0.58 * (1. - distance / 0.78),
                            );
                        }
                    }
                    self.colors[i] = pixel;
                }
            }
        }
    }
}

impl Render {
    fn build(ctx: &Context, key: Key, field: Option<&Output>) -> Result<Self, String> {
        let d = key.design;
        let assembly: Assembly = d.assembly(key.cut)?;
        let mut buffer = Raster::new(key.size, field.is_some());
        let mut bodies = vec![];
        let separation = (d.core_input().depth_mm() * 0.44 + d.coil * 0.23) as f32;
        let mut next = ((d.height + d.coil) / 2. + d.geometry.wall_mm) as f32 + separation;
        for body in &assembly.solids {
            let offset = if key.exploded && body.part != Part::Core {
                let offset = next;
                next += d.coil as f32 + separation;
                offset
            } else {
                0.
            };
            bodies.push(
                body.points
                    .iter()
                    .map(|&[x, y, z]| [x as f32 + offset, y as f32, z as f32])
                    .collect(),
            );
        }
        let projection = Projection::fit(key, &bodies);
        for (body, vertices) in assembly.solids.iter().zip(&bodies) {
            if !key.hidden[body.part as usize] {
                buffer.draw(key, &projection, body, vertices, field);
            }
        }
        // A thin silhouette and contact line distinguish overlapping solids.
        let w = key.size[0];
        for i in w..buffer.parts.len() - w {
            let part = buffer.parts[i];
            if i % w != 0
                && i % w != w - 1
                && part != 0
                && [i - w, i + w, i - 1, i + 1]
                    .iter()
                    .any(|&j| buffer.parts[j] != part)
            {
                buffer.colors[i] = blend(buffer.colors[i], NAVY, 0.42);
            }
        }
        let texture = ctx.load_texture(
            "WattLattice CAD",
            ColorImage::new(key.size, buffer.colors),
            TextureOptions::LINEAR,
        );
        Ok(Self {
            key,
            texture,
            parts: buffer.parts,
            cell_ids: buffer.cell_ids,
            projection,
            triangles: assembly.cells,
        })
    }
    fn pick(&self, rect: Rect, pt: Pos2) -> (u8, Option<usize>) {
        let [w, h] = self.key.size;
        let uv = (pt - rect.min) / rect.size();
        let i =
            ((uv.y * h as f32) as usize).min(h - 1) * w + ((uv.x * w as f32) as usize).min(w - 1);
        let id = self
            .cell_ids
            .as_ref()
            .map(|ids| ids[i])
            .filter(|&j| j != u32::MAX);
        (self.parts[i], id.map(|j| j as usize))
    }
    fn guides(&self, p: &Painter, rect: Rect, grid: bool) {
        let cam = &self.projection;
        let sx = rect.width() / self.key.size[0] as f32;
        let to_screen = |pt| {
            let [x, y, _] = cam.project(pt);
            rect.min + vec2(x, y) * sx
        };
        if grid && cam.toward[2] > 0.03 {
            let extent = rect.width().max(rect.height()) / (cam.scale * sx);
            let step = 10f32.powf((extent / 16.).log10().round());
            let n = (extent * 2. / step).ceil().min(120.) as i32;
            let end = n as f32 * step;
            for i in -n..=n {
                let a = i as f32 * step;
                let col = Color32::from_rgba_unmultiplied(
                    128,
                    157,
                    180,
                    if i % 5 == 0 { 56 } else { 27 },
                );
                for (x, y, dx, dy) in [(a, 0., 0., end), (0., a, end, 0.)] {
                    line(
                        p,
                        to_screen([x - dx, y - dy, cam.bottom]),
                        to_screen([x + dx, y + dy, cam.bottom]),
                        col,
                    );
                }
            }
            let d = self.key.design;
            if !self.key.hidden[0] && !self.key.exploded {
                let input = d.core_input();
                let ([_, h], _) = input.dimensions();
                let half = (h / 2. + input.geometry.wall_mm * 0.76) as f32;
                for i in 0..14 {
                    let k = 1. + i as f32 * 0.009;
                    let ys = if self.key.cut { [0., 1.] } else { [-1., 1.] };
                    let depth = input.depth_mm() as f32 * 0.5;
                    let pts = [(-half, ys[0]), (half, ys[0]), (half, ys[1]), (-half, ys[1])]
                        .map(|(x, y)| to_screen([x * k, y * depth * k, cam.bottom]));
                    p.add(Shape::convex_polygon(
                        pts.to_vec(),
                        Color32::from_black_alpha(2),
                        Stroke::NONE,
                    ));
                }
            }
        }
        p.image(
            self.texture.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            WHITE,
        );
        let origin = rect.left_bottom() + vec2(50., -46.);
        for (i, txt, col) in [(0, "X", WARN), (1, "Y", TEAL), (2, "Z", BLUE)] {
            let v = vec2(cam.right[i], -cam.up[i]);
            if v.length() > 0.16 {
                p.arrow(origin, v * 29., (1.7, col));
                label(
                    p,
                    origin + v * 29. + v.normalized() * 10.,
                    Align2::CENTER_CENTER,
                    txt,
                    11.,
                    col,
                );
            }
        }
    }
}

pub struct Display<'a> {
    pub grid: bool,
    pub exploded: bool,
    pub field: Option<&'a Output>,
}

fn assembly_legend(p: &Painter, rect: Rect) {
    let entries = [
        ("磁芯", rgb(0x455561)),
        ("原边绕组", COPPER),
        ("副边绕组", GOLD),
    ]
    .map(|(text, color)| {
        let font = FontId::proportional(type_size(p, 12.));
        (p.layout_no_wrap(crate::i18n::tr(text), font, MUTED), color)
    });
    // Pack the swatches from the right edge and reserve the axis triad at left.
    let width = entries.iter().map(|(g, _)| g.size().x + 15.).sum::<f32>() + 2. * 16.;
    if width + 16. + 105. > rect.width() {
        return;
    }
    let mut end = rect.right_bottom() - vec2(16., 18.);
    for (galley, color) in entries.into_iter().rev() {
        let text = Align2::RIGHT_CENTER.anchor_size(end, galley.size());
        let marker = text.left_center() - vec2(10., 0.);
        p.rect_filled(Rect::from_center_size(marker, Vec2::splat(10.)), 2, color);
        p.galley(text.min, galley, MUTED);
        end = marker - vec2(21., 0.);
    }
}

/// Draw the actual assembly on the overview without installing a second orbit controller.
pub fn thumbnail(p: &Painter, rect: Rect, d: Design, cam: &mut Camera) {
    let key = Key {
        design: d,
        size: [rect.width(), rect.height()].map(|n| (2. * n).round().max(2.) as usize),
        angle: -0.59,
        elevation: 0.40,
        zoom: 0.92,
        hidden: [false; 4],
        exploded: false,
        cut: false,
        field: false,
        wire: false,
    };
    if cam.cache.as_ref().is_none_or(|r| r.key != key) {
        match Render::build(p.ctx(), key, None) {
            Ok(view) => cam.cache = Some(view),
            Err(e) => {
                crate::plots::empty(p, rect, &e);
                return;
            }
        }
    }
    if let Some(view) = &cam.cache {
        view.guides(p, rect, true);
    }
}
/// Returns the picked part on a double-click.
pub fn assembly(
    ui: &mut Ui,
    rect: Rect,
    d: Design,
    cam: &mut Camera,
    display: Display<'_>,
) -> Option<Part> {
    if rect.width() < 10. || rect.height() < 10. {
        return None;
    }
    let response = ui
        .interact(rect, ui.id().with("orbit"), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::Grab);
    if response.dragged() {
        let delta = response.drag_delta();
        cam.angle += delta.x * 0.009;
        cam.elevation = (cam.elevation + delta.y * 0.007).clamp(-1.55, 1.55);
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    }
    if response.hovered() {
        let dy = ui.input(|i| i.smooth_scroll_delta.y);
        cam.zoom = (cam.zoom * (dy * 0.004).exp()).clamp(0.45, 2.8);
    }
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 0, rgb(0xf6f9fc));
    let scale = if response.dragged() {
        1.
    } else {
        2.0f32.min((2_400_000. / rect.area()).sqrt())
    };
    let size = [rect.width(), rect.height()].map(|a| (a * scale).round().max(2.) as usize);
    let field = display.field.filter(|_| cam.field && cam.cut);
    let key = Key {
        design: d,
        size,
        angle: cam.angle,
        elevation: cam.elevation,
        zoom: cam.zoom,
        hidden: cam.hidden,
        exploded: display.exploded,
        cut: cam.cut,
        field: field.is_some(),
        wire: cam.wire,
    };
    if cam.cache.as_ref().is_none_or(|r| r.key != key) {
        match Render::build(ui.ctx(), key, field) {
            Ok(render) => cam.cache = Some(render),
            Err(e) => {
                crate::plots::empty(&p, rect, &e);
                return None;
            }
        }
    }
    let render = cam.cache.as_ref().unwrap();
    render.guides(&p, rect, display.grid);
    let input = d.core_input();
    let ([w, h], _) = input.dimensions();
    let wall = d.geometry.wall_mm;
    let top = rect.left_top() + vec2(16., 17.);
    label(
        &p,
        top,
        Align2::LEFT_CENTER,
        format!(
            "磁芯   {:.1} × {:.1} × {:.1} mm",
            h + 2. * wall,
            w + 2. * wall,
            input.depth_mm()
        ),
        13.,
        INK,
    );
    let text = if d.geometry.toroid {
        format!("独立环形磁芯    ·    内径 {:.1} mm", d.geometry.diameter_mm)
    } else if key.cut {
        format!("Y = 0 mm    ·    磁芯网格 {} 单元", render.triangles)
    } else {
        format!(
            "{}    ·    {} / {} 匝    ·    层间距 {:.2} mm",
            d.winding.sequence(),
            d.np,
            d.ns,
            d.gap
        )
    };
    if rect.height() > 265. {
        label(
            &p,
            top + vec2(0., 21.),
            Align2::LEFT_CENTER,
            text,
            12.5,
            MUTED,
        );
    }
    if let Some(margin) = d.stack().clearance(&input).filter(|m| *m < -1e-9) {
        label(
            &p,
            rect.center_bottom() - vec2(0., 15.),
            Align2::CENTER_CENTER,
            format!(
                "绕组与内圆角干涉 {:.3} mm    ·    请调整边距或绕组高度",
                -margin
            ),
            13.,
            WARN,
        );
    } else if key.hidden[0] && (d.geometry.toroid || key.hidden[1..].iter().all(|v| *v)) {
        crate::plots::empty(&p, rect, "部件已隐藏，可在工程树中恢复");
    } else if cam.field && field.is_none() {
        label(
            &p,
            rect.center_bottom() - vec2(0., 15.),
            Align2::CENTER_CENTER,
            "磁芯场不可用    ·    请检查材料与参数并按 F5",
            13.,
            WARN,
        );
    } else if let Some(f) = field {
        let bar = Rect::from_min_size(rect.right_bottom() - vec2(192., 28.), vec2(104., 9.));
        for i in 0..104 {
            p.rect_filled(
                Rect::from_min_size(bar.min + vec2(i as f32, 0.), vec2(1.1, 9.)),
                0,
                flux_color(i as f32 / 103.),
            );
        }
        label(
            &p,
            bar.left_center() - vec2(6., 0.),
            Align2::RIGHT_CENTER,
            "|B|   0",
            12.,
            INK,
        );
        label(
            &p,
            bar.right_center() + vec2(6., 0.),
            Align2::LEFT_CENTER,
            format!("{:.2} mT", f.max_core_mt),
            12.,
            INK,
        );
    } else if !d.geometry.toroid {
        assembly_legend(&p, rect);
    }
    if let Some(pt) = response.hover_pos() {
        let (hit, cell) = render.pick(rect, pt);
        let (part, mut text) = match hit {
            1 => (
                Part::Core,
                format!(
                    "{:?}   ·   壁厚 {:.2} mm   ·   双击查看磁芯截面",
                    d.grade, wall
                ),
            ),
            2 => (
                Part::Primary,
                format!(
                    "原边{} 共 {} 匝   ·   总厚 {:.2} mm   ·   双击查看绕组",
                    d.winding.primary.label(),
                    d.np,
                    d.tp
                ),
            ),
            3 => (
                Part::Secondary,
                format!(
                    "副边{} 共 {} 匝   ·   总厚 {:.2} mm   ·   双击查看绕组",
                    d.winding.secondary.label(),
                    d.ns,
                    d.ts
                ),
            ),
            4 => (
                Part::Spacing,
                format!("绕组间距 {:.2} mm   ·   双击查看绕组", d.gap),
            ),
            _ => return None,
        };
        if let (Some(i), Some(f)) = (cell, field) {
            let c = &f.cells[i];
            text = format!(
                "单元 {i}    ·    |B| {:.3} mT    ·    H {:.2} A/m",
                c.magnitude(),
                c.h_a_m
            );
        }
        if response.double_clicked() {
            return Some(part);
        }
        if !response.dragged() {
            response.on_hover_text(crate::i18n::tr(text));
        }
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn assembly_legend_keeps_swatches_clear_of_axis_and_text() {
        crate::plots::check_legend(assembly_legend, |width, text| {
            assert_eq!(text.len(), 3);
            assert!(text[0].left() - 15. >= 105.);
            assert!(text
                .windows(2)
                .all(|pair| pair[1].left() - pair[0].right() >= 29.));
            assert!(text[2].right() <= width - 15.);
        });
    }

    #[test]
    fn depth_picking_matches_midplane_and_hides_old_field() {
        let ctx = Context::default();
        let d = Design::default();
        let field = d.core_input().solve().unwrap();
        let mut camera = Camera::default();
        camera.toggle_cut();
        camera.angle = 0.;
        camera.elevation = 0.;
        camera.field = true;
        camera.wire = true;
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(640., 380.));
        let draw = |camera: &mut Camera, design, field: Option<&Output>| {
            let _ = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    assembly(
                        ui,
                        rect,
                        design,
                        camera,
                        Display {
                            grid: false,
                            exploded: false,
                            field,
                        },
                    );
                });
            });
        };
        draw(&mut camera, d, Some(&field));
        let render = camera.cache.as_ref().unwrap();
        let hit = |x, z| {
            let [u, v, _] = render.projection.project([x, 0., z]);
            render.pick(rect, pos2(u / 2., v / 2.))
        };
        assert_eq!(hit(0., 6.), (2, None));
        assert_eq!(hit(0., 2.25), (4, None));
        assert_eq!(hit(0., -2.), (3, None));
        assert_eq!(hit(0., -8.), (0, None));
        let (part, id) = hit(12., -25.);
        assert_eq!(part, 1);
        let tri = field.cells[id.unwrap()].ids.map(|i| field.points_mm[i]);
        for (axis, pos) in [-25., 12.].into_iter().enumerate() {
            let lo = tri.iter().map(|p| p[axis]).fold(f64::INFINITY, f64::min);
            let hi = tri
                .iter()
                .map(|p| p[axis])
                .fold(f64::NEG_INFINITY, f64::max);
            assert!(lo - 0.5 <= pos && pos <= hi + 0.5);
        }
        draw(&mut camera, Design { gap: 2., ..d }, None);
        let render = camera.cache.as_ref().unwrap();
        assert!(render.cell_ids.is_none() && !render.key.field);
        camera.angle = std::f32::consts::PI;
        draw(&mut camera, d, Some(&field));
        let render = camera.cache.as_ref().unwrap();
        assert!(render
            .cell_ids
            .as_ref()
            .unwrap()
            .iter()
            .all(|&j| j == u32::MAX));
    }
}
