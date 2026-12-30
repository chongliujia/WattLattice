//! The six leg locations are also the attachment points for their AC ports.
//! A wire hop has no junction. Filled dots denote connected terminals.
use super::*;
use Part::*;

const SHEET: Color32 = rgb(0xf9fbfd);
const NET: Color32 = rgb(0x315570);
const EXTENT: Vec2 = vec2(1160., 394.);
const TOP: f32 = 30.;
const HIGH: f32 = 145.;
const LOW: f32 = 249.;
const BOTTOM: f32 = 364.;
const MID: f32 = 197.;

struct Sheet {
    p: Painter,
    origin: Pos2,
    scale: f32,
    x: [f32; 15],
    dy: [i16; 12],
}

impl Sheet {
    fn point(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.scale
    }

    fn location(&self, part: Part) -> Pos2 {
        self.point(
            self.x[part.column()],
            match part {
                Q(n) => (if n % 2 == 0 { 89. } else { 305. }) + self.dy[n] as f32,
                L1 | L2 => HIGH,
                R1 | R2 => LOW,
                _ => MID,
            },
        )
    }

    fn bounds(&self, part: Part) -> Rect {
        let (height, offset, width) = match part {
            Q(_) => (80., -8., 68.),
            Grid => (114., -12., 62.),
            L1 | L2 => (62., -10., 60.),
            R1 | R2 => (62., 10., 60.),
            T1 => (168., 0., 93.),
            Load => (126., -8., 70.),
            _ => (100., -6., 70.),
        };
        Rect::from_center_size(
            self.location(part) + vec2(0., offset) * self.scale,
            vec2(width, height) * self.scale,
        )
    }

    fn hit(&self, pt: Pos2) -> Option<Part> {
        Part::all().find(|&part| self.bounds(part).contains(pt))
    }

    fn wire(&self, a: (f32, f32), b: (f32, f32)) {
        self.p.line_segment(
            [self.point(a.0, a.1), self.point(b.0, b.1)],
            ((self.scale * 1.8).clamp(1.2, 3.5), NET),
        );
    }

    fn dot(&self, x: f32, y: f32) {
        self.p
            .circle_filled(self.point(x, y), (3. * self.scale).clamp(2., 6.), NET);
    }

    fn hop(&self, x: f32, y: f32) {
        let d = (self.scale * 7.).max(4.);
        let c = self.point(x, y);
        self.p
            .line_segment([c - vec2(d, 0.), c + vec2(d, 0.)], (d * 0.95, SHEET));
        let coords = (0..=12)
            .map(|i| {
                let a = i as f32 * std::f32::consts::PI / 12.;
                c - vec2(d * a.cos(), d * a.sin())
            })
            .collect();
        self.p.add(Shape::line(
            coords,
            ((self.scale * 1.8).clamp(1.2, 3.5), NET),
        ));
    }

    fn wiring(&self) {
        let x = &self.x;
        for y in [TOP, BOTTOM] {
            self.wire((x[3], y), (x[7], y));
            self.wire((x[11], y), (x[14], y));
            for i in [4, 5, 6, 12, 13] {
                self.dot(x[i], y);
            }
        }
        for i in [3, 4, 6, 7, 11, 12] {
            self.wire((x[i], TOP), (x[i], BOTTOM));
        }
        for i in [5, 13, 14] {
            let gap = if i == 14 { 29. } else { 6. };
            self.wire((x[i], TOP), (x[i], MID - gap));
            self.wire((x[i], BOTTOM), (x[i], MID + gap));
        }
        self.wire((x[0], HIGH), (x[0], MID - 23.));
        self.wire((x[0], LOW), (x[0], MID + 23.));
        for (y, line, series, a, b, c) in [(HIGH, 1, 8, 3, 6, 11), (LOW, 2, 9, 4, 7, 12)] {
            self.wire((x[0], y), (x[line] - 23., y));
            self.wire((x[line] + 23., y), (x[a], y));
            self.wire((x[b], y), (x[series] - 23., y));
            self.wire((x[series] + 23., y), (x[10] - 27., y));
            self.wire((x[10] + 27., y), (x[c], y));
            for i in [a, b, c] {
                self.dot(x[i], y);
            }
        }
        self.hop(x[3], LOW);
        self.hop(x[7], HIGH);
        self.hop(x[11], LOW);
    }

    fn component(&self, part: Part, selected: bool, hot: bool, gates: Option<(u16, u16)>) {
        let c = self.location(part);
        let s = self.scale;
        let p = &self.p;
        let rect = self.bounds(part);
        if selected || hot {
            let color = if selected { TEAL } else { BLUE };
            p.rect(
                rect,
                4,
                color.gamma_multiply(0.07),
                (1., color),
                StrokeKind::Inside,
            );
        }
        let path = |pts: &[(f32, f32)], color| {
            p.add(Shape::line(
                pts.iter().map(|&(x, y)| c + vec2(x, y) * s).collect(),
                ((s * 2.1).clamp(1.3, 4.), color),
            ));
        };
        let label_at = match part {
            Q(n) => {
                let (gate, diode) = gates.unwrap_or_default();
                let on = gate & (1 << n) != 0;
                let freewheel = diode & (1 << n) != 0;
                let channel = if on { TEAL } else { INK };
                let diode = if freewheel { COPPER } else { BLUE };
                if on || freewheel {
                    p.rect_filled(
                        Rect::from_center_size(c, vec2(56., 54.) * s),
                        4,
                        if on { MINT } else { rgb(0xffebd8) },
                    );
                }
                // An interrupted vertical channel with insulated gate on the
                // left. The body diode on the right points from S to D.
                p.line_segment(
                    [c - vec2(0., 22.) * s, c + vec2(0., 22.) * s],
                    ((s * 6.).max(4.), SHEET),
                );
                for sign in [-1., 1.] {
                    let y = sign * 23.;
                    path(&[(0., y), (0., sign * 12.), (-8., sign * 12.)], channel);
                    path(&[(0., y), (15., y), (15., sign * 6.)], diode);
                    p.circle_filled(c + vec2(0., y) * s, (s * 2.2).max(1.25), NET);
                    path(&[(-8., sign * 16.), (-8., sign * 8.)], channel);
                }
                path(&[(-8., -4.), (-8., 4.)], channel);
                path(&[(-8., 0.), (0., 0.), (0., 12.)], channel);
                path(&[(-15., -15.), (-15., 15.)], channel);
                path(&[(-15., 10.), (-26., 10.)], channel);
                p.circle_filled(c + vec2(-26., 10.) * s, (s * 2.3).max(1.5), channel);
                p.add(Shape::convex_polygon(
                    vec![
                        c + vec2(8., 6.) * s,
                        c + vec2(22., 6.) * s,
                        c + vec2(15., -6.) * s,
                    ],
                    diode,
                    Stroke::NONE,
                ));
                path(&[(7., -6.), (23., -6.)], diode);
                vec2(-6., -35.)
            }
            L1 | L2 => {
                let pts = (0..=60)
                    .map(|i| {
                        let f = i as f32 / 60.;
                        (
                            46. * f - 23.,
                            -13. * (f * 4. * std::f32::consts::PI).sin().abs(),
                        )
                    })
                    .collect::<Vec<_>>();
                path(&pts, COPPER);
                vec2(0., -30.)
            }
            R1 | R2 => {
                path(
                    &[
                        (-23., 0.),
                        (-19., 0.),
                        (-15., -9.),
                        (-9., 9.),
                        (-3., -9.),
                        (3., 9.),
                        (9., -9.),
                        (15., 9.),
                        (19., 0.),
                        (23., 0.),
                    ],
                    INK,
                );
                vec2(0., 28.)
            }
            T1 => {
                for sign in [-1., 1.] {
                    let pts = (0..=80)
                        .map(|i| {
                            let f = i as f32 / 80.;
                            (
                                sign * (27. - 13. * (f * 5. * std::f32::consts::PI).sin().abs()),
                                104. * f - 52.,
                            )
                        })
                        .collect::<Vec<_>>();
                    path(&pts, if sign < 0. { COPPER } else { TEAL });
                    path(&[(sign * 4., -52.), (sign * 4., 52.)], INK);
                    p.circle_filled(c + vec2(sign * 36., -43.) * s, 3. * s, INK);
                }
                vec2(0., -70.)
            }
            C1 | C2 => {
                for sign in [-1., 1.] {
                    path(
                        &[(-22., sign * 6.), (22., sign * 6.)],
                        if part == C1 { BLUE } else { TEAL },
                    );
                }
                path(&[(12., -22.), (24., -22.)], MUTED);
                path(&[(18., -28.), (18., -16.)], MUTED);
                vec2(-6., -35.)
            }
            Load => {
                path(
                    &[
                        (0., -29.),
                        (-10., -23.),
                        (10., -14.),
                        (-10., -5.),
                        (10., 5.),
                        (-10., 14.),
                        (10., 23.),
                        (0., 29.),
                    ],
                    TEAL,
                );
                vec2(-6., -47.)
            }
            Grid => {
                p.circle(c, 23. * s, WHITE, ((2. * s).max(1.3), BLUE));
                let pts = (0..=28)
                    .map(|i| {
                        let t = i as f32 / 28.;
                        (30. * t - 15., -10. * (t * std::f32::consts::TAU).sin())
                    })
                    .collect::<Vec<_>>();
                path(&pts, BLUE);
                vec2(-6., -37.)
            }
        };
        let anchor = if label_at.x < 0. {
            Align2::RIGHT_CENTER
        } else {
            Align2::CENTER_CENTER
        };
        let font = FontId::proportional(type_size(p, (s * 15.).clamp(12., 20.)));
        let color = if selected { TEAL } else { INK };
        let name = p.layout_no_wrap(part.name(), font, color);
        let mut place = anchor.anchor_size(c + label_at * s, name.size());
        if place.left() < rect.left() + 1. {
            place = place.translate(vec2(rect.left() + 1. - place.left(), 0.));
        }
        if place.contains(pos2(c.x, place.center().y)) {
            p.rect_filled(place.expand(0.5), 2, SHEET);
        }
        p.galley(place.min, name, color);
    }
}

fn sheet(ui: &Ui, area: Rect, state: &Editor) -> Sheet {
    let fit = ((area.width() - 16.) / EXTENT.x)
        .min((area.height() - 68.) / EXTENT.y)
        .max(0.25);
    let scale = fit * state.zoom;
    let size = EXTENT * scale;
    let overflow = ((size + vec2(16., 68.) - area.size()) * 0.5).max(Vec2::ZERO);
    Sheet {
        p: ui.painter_at(area),
        origin: area.center() - size * 0.5 + state.pan.clamp(-overflow, overflow),
        scale,
        x: state.layout.positions(),
        dy: state.layout.dy,
    }
}

fn sections(sheet: &Sheet, input: &Input) {
    let p = &sheet.p;
    let x = &sheet.x;
    let fg = if sheet.scale < 0.7 { 12. } else { 14. };
    // Reference labels describe inputs, not cursor measurements.
    for (left, right, name, value, color) in [
        (
            0.,
            140.,
            "交流输入",
            format!("{} V", input.grid_rms_v),
            BLUE,
        ),
        (140., 309., "整流桥", format!("{} kHz", input.afe_khz), BLUE),
        (
            309.,
            411.,
            "中压母线",
            format!("{} V", input.link_ref_v),
            BLUE,
        ),
        (
            411.,
            571.,
            "DAB · MV",
            format!("{} kHz", input.dab_khz),
            BLUE,
        ),
        (
            571.,
            792.,
            "隔离变压器",
            format!("{:.3} : 1", input.ratio),
            COPPER,
        ),
        (
            792.,
            986.,
            "DAB · LV",
            format!("{} kHz", input.dab_khz),
            TEAL,
        ),
        (
            986.,
            1160.,
            "低压输出",
            format!("{} V", input.output_ref_v),
            TEAL,
        ),
    ] {
        let center = 0.5 * (left + right);
        let cap = sheet.point(center, 0.) - vec2(0., 16.);
        let foot = sheet.point(center, EXTENT.y) + vec2(0., 16.);
        label(p, cap, Align2::CENTER_CENTER, name, fg, color);
        plain_label(p, foot, Align2::CENTER_CENTER, value, fg, INK);
        let y = sheet.point(center, 0.);
        let half = (right - left) * sheet.scale * 0.46;
        p.line_segment(
            [y - vec2(half, 0.), y + vec2(half, 0.)],
            (2., color.gamma_multiply(0.5)),
        );
    }
    // Indicate isolation without suggesting a common return.
    for (a, b) in [(10., HIGH - 15.), (LOW + 15., EXTENT.y - 10.)] {
        p.extend(Shape::dashed_line(
            &[sheet.point(x[10], a), sheet.point(x[10], b)],
            (1., rgb(0xdfaf8a)),
            4.,
            5.,
        ));
    }
}

pub(super) fn show(
    ui: &mut Ui,
    area: Rect,
    state: &mut Editor,
    input: &Input,
    gates: Option<(u16, u16)>,
) {
    let re = ui.interact(
        area,
        ui.id().with("sst-stage-drawing"),
        Sense::click_and_drag(),
    );
    let v = sheet(ui, area, state);
    let hot = re.hover_pos().and_then(|pt| v.hit(pt));
    let origin = ui.input(|i| i.pointer.press_origin());
    if re.drag_started() {
        let start = origin.and_then(|p| v.hit(p));
        state.drag = Some(match start {
            Some(part) => {
                state.selected = part;
                Drag::Component(part, state.layout.clone())
            }
            None => Drag::Pan(state.pan),
        });
    }
    if let (Some(from), Some(to), Some(drag)) = (origin, re.interact_pointer_pos(), &state.drag) {
        match drag {
            Drag::Component(part, initial) => {
                let scale = v.scale;
                state.layout.shift(*part, initial, (to - from) / scale);
            }
            Drag::Pan(pan) => state.pan = *pan + (to - from),
        }
    }
    if re.drag_stopped() || !ui.input(|i| i.pointer.primary_down()) {
        state.drag = None;
    }
    if re.clicked() {
        if let Some(part) = hot {
            state.selected = part;
        }
    }
    if re.double_clicked() && hot.is_none() {
        state.fit();
    }
    if let Some(at) = re.hover_pos() {
        let factor = ui.input(|i| i.zoom_delta() * (i.smooth_scroll_delta.y * 0.004).exp());
        if factor != 1. {
            state.zoom_at(factor, at - area.center());
        }
    }
    let view = sheet(ui, area, state);
    state.pan = view.origin + EXTENT * (view.scale * 0.5) - area.center();
    let p = &view.p;
    p.rect_filled(area, 0, SHEET);
    let step = (view.scale * 19.).clamp(13., 26.);
    let mut x = area.left() + (view.origin.x - area.left()).rem_euclid(step);
    while x < area.right() {
        let mut y = area.top() + (view.origin.y - area.top()).rem_euclid(step);
        while y < area.bottom() {
            p.circle_filled(pos2(x, y), 0.8, rgb(0xd7e4ee));
            y += step;
        }
        x += step;
    }
    sections(&view, input);
    view.wiring();
    for part in Part::all() {
        view.component(part, state.selected == part, Some(part) == hot, gates);
    }
    if state.drag.is_some() {
        re.on_hover_cursor(CursorIcon::Grabbing);
    } else if let Some(part) = hot {
        re.on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(part.title());
    } else if state.zoom > 1. {
        re.on_hover_cursor(CursorIcon::Grab);
    }
}
