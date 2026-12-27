//! The graph stores centres and terminal pairs in drawing coordinates.
//! Routes, selections and unfinished drag gestures are local to this view.
use crate::{design::Design, theme::*};
use eframe::egui::*;
use wl_studio::circuit::{Gate, Graph, Kind, Part, Pin, Wire};

mod geometry;
mod routing;
mod symbols;

use geometry::*;
use routing::*;
use symbols::*;

const SHEET: Color32 = rgb(0xf9fbfd);
const NET: Color32 = rgb(0x315570);
const PITCH: f32 = 10.;
const ROW: f32 = 54.;

pub struct Canvas {
    pub selected: Option<u32>,
    pub tool: Option<Kind>,
    pub grid: bool,
    pub zoom: f32,
    pan: Vec2,
    bounds: Option<Rect>,
    wire: Option<Wire>,
    from: Option<Pin>,
    gesture: Option<Gesture>,
}

impl Default for Canvas {
    fn default() -> Self {
        Self {
            selected: None,
            tool: None,
            grid: true,
            zoom: 1.,
            pan: Vec2::ZERO,
            bounds: None,
            wire: None,
            from: None,
            gesture: None,
        }
    }
}

#[derive(Clone, Copy)]
enum Gesture {
    Pan,
    Move(u32, Vec2),
    Link(Pin),
}

#[derive(Clone, Copy)]
struct View {
    centre: Pos2,
    origin: Pos2,
    scale: f32,
}

impl View {
    fn screen(self, v: Pos2) -> Pos2 {
        self.centre + (v - self.origin) * self.scale
    }
    fn world(self, q: Pos2) -> Pos2 {
        self.origin + (q - self.centre) / self.scale
    }
    fn rect(self, r: Rect) -> Rect {
        Rect::from_min_max(self.screen(r.min), self.screen(r.max))
    }
}

fn get_part(g: &Graph, pin: Pin) -> Option<&Part> {
    g.parts
        .iter()
        .find(|v| v.id == pin.part && pin.port < v.kind.pins())
}

fn occupied(g: &Graph, pin: Pin) -> bool {
    g.wires.iter().any(|w| w.a == pin || w.b == pin)
}

fn branch(g: &Graph, pin: Pin) -> bool {
    get_part(g, pin).is_some_and(|part| part.kind == Kind::Junction)
}

fn locked(g: &Graph, pin: Pin) -> bool {
    !branch(g, pin) && occupied(g, pin)
}

fn duplicate(g: &Graph, a: Pin, b: Pin) -> bool {
    g.wires
        .iter()
        .any(|w| (w.a == a && w.b == b) || (w.a == b && w.b == a))
}

fn endpoint(g: &Graph, pin: Pin) -> Option<String> {
    let part = get_part(g, pin)?;
    let left = pin.port < 2;
    let side = match part.kind {
        Kind::Junction => return Some(format!("{} · 点击接线，拖动外框移位", part.label())),
        Kind::Mosfet | Kind::Igbt | Kind::Diode => {
            let names = match part.kind {
                Kind::Mosfet => ["D 漏极", "S 源极"],
                Kind::Igbt => ["C 集电极", "E 发射极"],
                _ => ["A 阳极", "K 阴极"],
            };
            return Some(format!("{} · {}", part.label(), names[pin.port as usize]));
        }
        Kind::Transformer if left => "原边",
        Kind::Transformer => "副边",
        Kind::Primary if !left => "AC",
        Kind::Secondary if left => "AC",
        Kind::Resistor | Kind::Inductor | Kind::Capacitor => {
            return Some(format!("{} · 端口 {}", part.label(), pin.port + 1));
        }
        _ => "DC",
    };
    let sign = if pin.port.is_multiple_of(2) {
        "+"
    } else {
        "−"
    };
    Some(format!("{} · {side}{sign}", part.label()))
}

fn hit_pin(g: &Graph, view: View, pt: Pos2) -> Option<Pin> {
    let mut distance = (9. * view.scale).clamp(7., 15.);
    let mut best = None;
    for part in &g.parts {
        for port in 0..part.kind.pins() {
            let d = view.screen(terminal(part, port)).distance(pt);
            if part.kind == Kind::Junction && d > (6. * view.scale).clamp(6., 11.) {
                continue;
            }
            if d < distance {
                best = Some(Pin {
                    part: part.id,
                    port,
                });
                distance = d;
            }
        }
    }
    best
}

fn hit_part(g: &Graph, v: View, pt: Pos2) -> Option<&Part> {
    let world = v.world(pt);
    g.parts.iter().rev().find(|p| {
        if p.kind == Kind::Junction {
            let d = v.screen(centre(p)) - pt;
            d.x.abs().max(d.y.abs()) <= (13. * v.scale).clamp(11., 21.)
        } else {
            footprint(p).contains(world)
        }
    })
}

impl Canvas {
    pub fn fit(&mut self) {
        self.pan = Vec2::ZERO;
        self.bounds = None;
        self.zoom = 1.;
    }
    pub fn cancel(&mut self) {
        self.selected = None;
        self.tool = None;
        self.from = None;
        self.gesture = None;
        self.wire = None;
    }
    pub fn busy(&self) -> bool {
        self.tool.is_some() || self.from.is_some() || self.gesture.is_some()
    }
    pub fn rotate(&mut self, graph: &mut Graph) -> bool {
        let Some(index) = graph
            .parts
            .iter()
            .position(|p| Some(p.id) == self.selected && rotatable(p.kind))
        else {
            return false;
        };
        let mut next = graph.parts[index].clone();
        next.rotation = (rotation(&next) + 1) % 4;
        // A horizontal component may need a little more room for upright
        // labels when turned. Try the original centre, then nearby grid slots.
        let at = centre(&next);
        for shift in [0., -PITCH, PITCH, -2. * PITCH, 2. * PITCH] {
            next.x = (at.x + shift).clamp(-10000., 10000.);
            if free(graph, &next) {
                graph.parts[index] = next;
                return true;
            }
        }
        false
    }
    pub fn delete(&mut self, graph: &mut Graph) -> bool {
        let count = graph.parts.len() + graph.wires.len();
        if let Some(id) = self.selected {
            graph.parts.retain(|p| p.id != id);
            for probe in [
                &mut graph.pwm.current,
                &mut graph.pwm.voltage1,
                &mut graph.pwm.voltage2,
            ] {
                if *probe == id {
                    *probe = 0;
                }
            }
            graph.wires.retain(|w| w.a.part != id && w.b.part != id);
        } else if let Some(w) = self.wire {
            graph.wires.retain(|v| *v != w);
        }
        self.cancel();
        count != graph.parts.len() + graph.wires.len()
    }
    fn view(&self, rect: Rect) -> View {
        let r = self.bounds.unwrap_or_else(default_bounds);
        View {
            centre: rect.center(),
            origin: r.center() - self.pan,
            scale: (rect.width() / r.width())
                .min(rect.height() / r.height())
                .max(0.001)
                * self.zoom,
        }
    }
    pub fn project(&self, rect: Rect, point: Pos2) -> Pos2 {
        self.view(rect).screen(point)
    }
    pub fn pin_pos(&self, rect: Rect, part: &Part, port: u8) -> Pos2 {
        self.project(rect, terminal(part, port))
    }
    fn connect(&mut self, graph: &mut Graph, a: Pin, b: Pin) -> String {
        if a == b {
            self.cancel();
            return "已取消接线".into();
        }
        if a.part == b.part {
            return "请选择另一个元件的端口".into();
        }
        if graph.wires.len() >= 128 {
            return "最多添加 128 条导线".into();
        }
        if duplicate(graph, a, b) {
            return "这两个端口已直接相连".into();
        }
        if locked(graph, a) || locked(graph, b) {
            return "端口已有连接，选中导线后按 Delete 断开".into();
        }
        let (Some(first), Some(last)) = (get_part(graph, a), get_part(graph, b)) else {
            self.cancel();
            return "端口已删除".into();
        };
        let note = format!("已连接  {}  与  {}", first.label(), last.label());
        graph.wires.push(Wire { a, b });
        self.cancel();
        note
    }
    fn pin_click(&mut self, g: &mut Graph, pin: Pin) -> String {
        if let Some(a) = self.from {
            return self.connect(g, a, pin);
        }
        self.cancel();
        if branch(g, pin) {
            self.selected = Some(pin.part);
            self.from = Some(pin);
            "已选中接线点，可继续接线或拖动外框移位".into()
        } else if let Some(w) = g.wires.iter().find(|w| w.a == pin || w.b == pin) {
            self.wire = Some(*w);
            "已选中导线，按 Delete 断开".into()
        } else {
            self.from = Some(pin);
            "请选择另一端口，按 Esc 取消".into()
        }
    }
}

fn default_bounds() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(920., 360.))
}

fn bounds(graph: &Graph) -> Rect {
    let r = graph
        .parts
        .iter()
        .fold(Rect::NOTHING, |a, p| a.union(footprint(p)));
    if graph.is_mna() && r.is_positive() && graph.parts.len() >= 4 {
        // Keep long bridge/rectifier runs visible while centring shorter
        // converter examples on their actual terminals.
        Rect::from_center_size(r.center(), r.expand(34.).size().max(vec2(820., 340.)))
    } else if !r.is_positive() || default_bounds().contains_rect(r) {
        default_bounds()
    } else {
        r.expand(42.)
    }
}

pub(super) fn glyph(p: &Painter, at: Pos2, kind: Kind) {
    glyph_impl(p, at, kind);
}

/// Read-only miniature for the start page. Preserve the caller's background.
pub(crate) fn preview(p: &Painter, rect: Rect, graph: &Graph, design: &Design) {
    if !rect.is_positive() || graph.parts.is_empty() {
        return;
    }
    let p = p.with_clip_rect(rect);
    let area = graph
        .parts
        .iter()
        .fold(Rect::NOTHING, |r, part| r.union(footprint(part)))
        .expand(18.);
    let view = View {
        centre: rect.center(),
        origin: area.center(),
        scale: (rect.width() / area.width())
            .min(rect.height() / area.height())
            .min(1.),
    };
    paint_routes(&p, &routes(graph, view), view.scale, None, None);
    let dab = graph.is_dab();
    for part in &graph.parts {
        draw_part(&p, view, part, design, dab, None, true);
    }
}

fn grid(p: &Painter, r: Rect, v: View) {
    let mut step = PITCH * v.scale;
    while step < 12. {
        step *= 2.;
    }
    let origin = v.screen(Pos2::ZERO);
    let mut x = r.left() + (origin.x - r.left()).rem_euclid(step);
    while x < r.right() {
        let mut y = r.top() + (origin.y - r.top()).rem_euclid(step);
        while y < r.bottom() {
            p.circle_filled(pos2(x, y), 0.85, rgb(0xd6e2eb));
            y += step;
        }
        x += step;
    }
}

impl Canvas {
    fn click(&mut self, g: &mut Graph, v: View, pt: Pos2) -> Option<String> {
        if let Some(pin) = hit_pin(g, v, pt) {
            return Some(self.pin_click(g, pin));
        }
        self.cancel();
        if let Some(part) = hit_part(g, v, pt) {
            self.selected = Some(part.id);
        } else if let Some(w) = hit_wire(&routes(g, v), pt) {
            self.wire = Some(w);
            return Some("已选中导线，按 Delete 断开".into());
        }
        None
    }
    fn drag_start(&mut self, g: &Graph, v: View, pt: Pos2) -> Gesture {
        if let Some(pin) = hit_pin(g, v, pt) {
            if !locked(g, pin) {
                self.cancel();
                self.from = Some(pin);
                return Gesture::Link(pin);
            }
        } else if let Some(p) = hit_part(g, v, pt) {
            self.cancel();
            self.selected = Some(p.id);
            return Gesture::Move(p.id, centre(p) - v.world(pt));
        }
        Gesture::Pan
    }
    fn add(&mut self, g: &mut Graph, part: Part, split: Option<Wire>) -> String {
        if g.parts.len() >= 64 {
            return "最多添加 64 个元件".into();
        }
        if !free(g, &part) {
            return "元件间距不足，请在空白处放置".into();
        }
        self.cancel();
        self.selected = Some(part.id);
        let note = if let Some(w) = split {
            let pin = Pin {
                part: part.id,
                port: 0,
            };
            g.wires.retain(|line| *line != w);
            g.wires
                .extend([Wire { a: w.a, b: pin }, Wire { a: pin, b: w.b }]);
            format!("已插入接线点 {}，可从圆点引出支路", part.label())
        } else {
            format!("已添加  {}  {}", part.label(), part.kind.name())
        };
        g.parts.push(part);
        note
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        graph: &mut Graph,
        design: &Design,
    ) -> (Option<String>, bool) {
        let hit = ui.interact(
            rect,
            ui.id().with("circuit-canvas"),
            Sense::click_and_drag(),
        );
        let p = ui.painter_at(rect);
        let mut message = None;
        let mut inspect = false;
        if hit.double_clicked()
            && !self.busy()
            && hit
                .interact_pointer_pos()
                .is_some_and(|pt| hit_part(graph, self.view(rect), pt).is_none())
        {
            self.fit();
        }
        self.bounds.get_or_insert_with(|| bounds(graph));
        self.zoom = self.zoom.clamp(0.25, 12.);
        let mut view = self.view(rect);
        let pointer = ui
            .input(|i| i.pointer.interact_pos())
            .filter(|pt| hit.contains_pointer() && rect.contains(*pt));
        if let Some(pt) = pointer {
            if self.gesture.is_none() {
                let factor = ui.input(|i| i.zoom_delta() * (i.smooth_scroll_delta.y * 0.004).exp());
                if factor != 1. {
                    self.zoom = (self.zoom * factor).clamp(0.25, 12.);
                    self.pan += self.view(rect).world(pt) - view.world(pt);
                    view = self.view(rect);
                }
            }
        }
        let drop = hit.dnd_release_payload::<Kind>();
        let tool = drop
            .as_deref()
            .copied()
            .or_else(|| hit.dnd_hover_payload::<Kind>().as_deref().copied())
            .or(self.tool);
        if tool.is_some() {
            self.from = None;
            self.wire = None;
        }
        if hit.drag_started() {
            let initial = ui.input(|i| i.pointer.press_origin());
            self.gesture = Some(match initial {
                Some(pt) if tool.is_none() && hit.drag_started_by(PointerButton::Primary) => {
                    self.drag_start(graph, view, pt)
                }
                _ => Gesture::Pan,
            });
        }
        if matches!(self.gesture, Some(Gesture::Pan)) {
            self.pan += hit.drag_delta() / view.scale;
            view = self.view(rect);
        }
        let mut ghost = None;
        let mut split = None;
        if let Some(pt) = pointer {
            if let Some(kind) = tool {
                let mut next = Part::new(graph.next_id(kind), kind, 0., 0.);
                snap(graph, &mut next, view.world(pt), self.grid, view.scale);
                split = on_wire(graph, &mut next, view);
                if drop.is_some() || hit.clicked() {
                    message = Some(self.add(graph, next, split.take()));
                } else {
                    ghost = Some(next);
                }
            } else if hit.clicked() {
                message = self.click(graph, view, pt);
                inspect = self.selected.is_some() && !self.busy();
            }
        }
        // Keep drag previews out of the saved graph and undo history.
        let mut moving = None;
        if let Some(Gesture::Move(id, offset)) = self.gesture {
            if let (Some(pt), Some(part)) = (pointer, graph.parts.iter().find(|p| p.id == id)) {
                let mut next = part.clone();
                snap(
                    graph,
                    &mut next,
                    view.world(pt) + offset,
                    self.grid,
                    view.scale,
                );
                if free(graph, &next) {
                    if hit.drag_stopped() {
                        if let Some(dst) = graph.parts.iter_mut().find(|p| p.id == id) {
                            *dst = next;
                        }
                    } else {
                        let mut preview = graph.clone();
                        if let Some(dst) = preview.parts.iter_mut().find(|p| p.id == id) {
                            *dst = next;
                        }
                        moving = Some(preview);
                    }
                } else if hit.drag_stopped() {
                    message = Some("元件重叠，已恢复原位".into());
                } else {
                    ghost = Some(next);
                }
            }
        }
        if hit.drag_stopped() {
            if let Some(Gesture::Link(a)) = self.gesture {
                if let Some(b) = pointer.and_then(|pt| hit_pin(graph, view, pt)) {
                    message = Some(self.connect(graph, a, b));
                } else {
                    self.from = None;
                }
            }
            self.gesture = None;
        }
        if !ui.input(|i| i.pointer.any_down()) {
            self.gesture = None;
        }
        let graph = moving.as_ref().unwrap_or(graph);
        p.rect_filled(rect, 0, SHEET);
        if self.grid {
            grid(&p, rect, view);
        }
        let paths = routes(graph, view);
        let hot_pin = pointer.and_then(|pt| hit_pin(graph, view, pt));
        let hot = pointer
            .and_then(|pt| hit_part(graph, view, pt))
            .map(|p| p.id);
        let hot_wire = pointer
            .filter(|_| {
                hot.is_none() && self.gesture.is_none() && self.from.is_none() && tool.is_none()
            })
            .and_then(|pt| hit_wire(&paths, pt));
        let mark = |part: &Part| {
            if self.selected == Some(part.id) {
                Some(TEAL)
            } else if hot == Some(part.id) && !self.busy() && tool.is_none() {
                Some(BLUE)
            } else {
                None
            }
        };
        // The highlight extends past each terminal, so draw leads above it.
        for part in &graph.parts {
            if let Some(c) = mark(part) {
                highlight_part(&p, view, part, c);
            }
        }
        paint_routes(&p, &paths, view.scale, self.wire, hot_wire.or(split));
        let dab = graph.is_dab();
        for part in &graph.parts {
            draw_part(&p, view, part, design, dab, mark(part), false);
        }
        if let (Some(a), Some(pt)) = (self.from, pointer) {
            if let Some(part) = get_part(graph, a) {
                let start = self.pin_pos(rect, part, a.port);
                let end = hot_pin
                    .and_then(|b| {
                        get_part(graph, b).map(|other| view.screen(terminal(other, b.port)))
                    })
                    .unwrap_or(pt);
                let x = (start.x + end.x) * 0.5;
                let c = if hot_pin
                    .is_some_and(|b| b.part == a.part || locked(graph, b) || duplicate(graph, a, b))
                {
                    WARN
                } else {
                    TEAL
                };
                let mut path = hot_pin
                    .filter(|_| c == TEAL)
                    .and_then(|b| path(graph, Wire { a, b }, view))
                    .unwrap_or_else(|| vec![start, pos2(x, start.y), pos2(x, end.y), end]);
                path.dedup();
                if path.len() > 1 {
                    p.extend(Shape::dashed_line(&path, (2., c), 6., 4.));
                }
            }
        }
        for part in &graph.parts {
            for port in 0..part.kind.pins() {
                let pin = Pin {
                    part: part.id,
                    port,
                };
                let used = occupied(graph, pin);
                let active = hot_pin == Some(pin) || self.from == Some(pin);
                let target = self.from.map(|a| {
                    a == pin
                        || (!locked(graph, pin) && a.part != part.id && !duplicate(graph, a, pin))
                });
                if part.kind == Kind::Junction {
                    if active || target == Some(true) {
                        let color = if target == Some(false) { WARN } else { TEAL };
                        p.circle_stroke(
                            view.screen(centre(part)),
                            (8. * view.scale).clamp(6., 12.),
                            (1.7, color),
                        );
                    }
                    continue;
                }
                draw_pin(
                    &p,
                    self.pin_pos(rect, part, port),
                    view.scale,
                    used,
                    active,
                    target.filter(|ok| *ok || active),
                );
            }
        }
        if graph.parts.is_empty() && ghost.is_none() && tool.is_none() {
            label(
                &p,
                rect.center() - vec2(0., 14.),
                Align2::CENTER_CENTER,
                "从元件库拖入第一个元件",
                18.,
                INK,
            );
            label(
                &p,
                rect.center() + vec2(0., 14.),
                Align2::CENTER_CENTER,
                "也可以先点选元件，再单击画布放置",
                14.,
                MUTED,
            );
        }
        let mut cursor = match self.gesture {
            Some(Gesture::Pan | Gesture::Move(..)) => CursorIcon::Grabbing,
            _ if self.from.is_some() || tool.is_some() => CursorIcon::Crosshair,
            _ if hot_pin.is_some() || hot_wire.is_some() => CursorIcon::PointingHand,
            _ if hot.is_some() => CursorIcon::Grab,
            _ => CursorIcon::Default,
        };
        if let Some(part) = ghost {
            let color = if free(graph, &part) {
                TEAL
            } else {
                cursor = CursorIcon::NotAllowed;
                WARN
            };
            highlight_part(&p, view, &part, color);
            draw_part(&p, view, &part, design, dab, Some(color), false);
        }
        if self.gesture.is_none() && tool.is_none() {
            if let Some(tip) = hot_pin.and_then(|pin| endpoint(graph, pin)) {
                hit.on_hover_text_at_pointer(tip);
            } else if let Some(w) = hot_wire {
                if let (Some(a), Some(b)) = (endpoint(graph, w.a), endpoint(graph, w.b)) {
                    hit.on_hover_text_at_pointer(format!("{a}    —    {b}"));
                }
            } else if let Some(part) = graph.parts.iter().find(|part| hot == Some(part.id)) {
                let gate = if part.kind.is_switch() {
                    let side = if part.gate == Gate::High {
                        "正向 H"
                    } else {
                        "互补 L"
                    };
                    format!("    PWM {side}    {:.1}°", part.phase_deg)
                } else {
                    String::new()
                };
                hit.on_hover_text_at_pointer(format!(
                    "{}  {}    {}{gate}",
                    part.label(),
                    part.kind.name(),
                    value(part, design, dab)
                ));
            }
        }
        if pointer.is_some() {
            ui.ctx().set_cursor_icon(cursor);
        }
        (message, inspect)
    }
}

#[cfg(test)]
mod tests;
