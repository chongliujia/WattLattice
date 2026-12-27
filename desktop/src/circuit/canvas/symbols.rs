use super::*;

pub(super) fn value(part: &Part, d: &Design, dab: bool) -> String {
    let (n, unit) = match part.kind {
        Kind::Source => (if dab { d.vin } else { part.value }, "V"),
        Kind::Sink => (d.vout, "V"),
        Kind::Primary | Kind::Secondary => (d.khz, "kHz"),
        Kind::Transformer => return format!("{} : {} 匝", d.np, d.ns),
        Kind::Resistor if part.value >= 1000. => (part.value / 1000., "Ω"),
        Kind::Resistor | Kind::Mosfet | Kind::Igbt => (part.value, "mΩ"),
        Kind::Diode => (part.value, "V"),
        Kind::Junction => return String::new(),
        Kind::Inductor => (part.value, "µH"),
        Kind::Capacitor => (part.value, "µF"),
    };
    if n != 0. && !(0.001..100000.).contains(&n.abs()) {
        return format!("{n:.2e} {unit}");
    }
    let s = format!("{n:.3}");
    format!("{} {unit}", s.trim_end_matches('0').trim_end_matches('.'))
}

struct Symbol<'a> {
    p: &'a Painter,
    at: Pos2,
    scale: f32,
    turns: u8,
}

impl Symbol<'_> {
    fn point(&self, x: f32, y: f32) -> Pos2 {
        self.at + rotated(vec2(x, y), self.turns) * self.scale
    }
    fn stroke(&self, color: Color32) -> Stroke {
        Stroke::new((2. * self.scale).clamp(1., 4.), color)
    }
    fn path(&self, pts: &[(f32, f32)], c: Color32) {
        self.p.add(Shape::line(
            pts.iter().map(|&(x, y)| self.point(x, y)).collect(),
            self.stroke(c),
        ));
    }
    fn dot(&self, x: f32, y: f32, r: f32, c: Color32) {
        self.p.circle_filled(self.point(x, y), r * self.scale, c);
    }
    fn dc(&self, side: f32, c: Color32) {
        for s in [-1., 1.] {
            self.path(&[(side * 37., s * ROW), (0., s * ROW), (0., s * 22.)], INK);
        }
        self.p
            .circle(self.at, 23. * self.scale, WHITE, self.stroke(c));
        let plus = self.point(0., -9.);
        let minus = self.point(0., 9.);
        let x = vec2(6., 0.) * self.scale;
        let y = vec2(0., 6.) * self.scale;
        for segment in [
            [plus - x, plus + x],
            [plus - y, plus + y],
            [minus - x, minus + x],
        ] {
            self.p.line_segment(segment, self.stroke(c));
        }
    }
    fn coil(&self, side: f32) {
        let c = if side < 0. { COPPER } else { TEAL };
        for s in [-1., 1.] {
            self.path(
                &[
                    (side * 51., s * ROW),
                    (side * 26., s * ROW),
                    (side * 26., s * 40.),
                ],
                INK,
            );
        }
        let pts = (0..=80)
            .map(|i| {
                let t = i as f32 / 16.;
                self.point(
                    side * (26. - 10. * (t * std::f32::consts::PI).sin().abs()),
                    t * 16. - 40.,
                )
            })
            .collect();
        self.p.add(Shape::line(pts, self.stroke(c)));
        self.path(&[(side * 4., -42.), (side * 4., 42.)], INK);
        self.dot(side * 35., -40., 3.4, INK);
    }
    fn bridge(&self, side: f32, c: Color32) {
        let panel = Rect::from_center_size(self.at, vec2(110., 135.) * self.scale);
        self.p.rect(
            panel,
            6,
            WHITE,
            (
                1.2,
                if side > 0. {
                    rgb(0xa9c5d8)
                } else {
                    rgb(0x9ecfc6)
                },
            ),
            StrokeKind::Inside,
        );
        for s in [-1., 1.] {
            self.path(&[(-side * 55., s * ROW), (side * 12., s * ROW)], INK);
            self.dot(-side * 21., s * ROW, 2.7, INK);
            for x in [-side * 21., side * 12.] {
                self.path(&[(x, s * ROW), (x, s * 41.)], INK);
                self.path(&[(x, s * 19.), (x, 0.)], INK);
                self.dot(x, s * 41., 2.6, INK);
                self.dot(x, s * 19., 2.6, INK);
                self.path(&[(x, s * 19.), (x + side * 9., s * 38.)], c);
            }
            let plus_x = -side * 43.;
            self.path(&[(plus_x - 4., s * 42.), (plus_x + 4., s * 42.)], MUTED);
            if s < 0. {
                self.path(&[(plus_x, -46.), (plus_x, -38.)], MUTED);
            }
        }
        // A small jump over the opposite leg avoids a false centre junction.
        self.dot(side * 12., -11., 3.8, WHITE);
        self.path(
            &[
                (-side * 21., -7.),
                (side * 7., -7.),
                (side * 10., -11.),
                (side * 14., -11.),
                (side * 17., -7.),
                (side * 37., -7.),
                (side * 37., -ROW),
                (side * 55., -ROW),
            ],
            INK,
        );
        self.path(
            &[
                (side * 12., 7.),
                (side * 37., 7.),
                (side * 37., ROW),
                (side * 55., ROW),
            ],
            INK,
        );
        self.dot(-side * 21., -7., 3., INK);
        self.dot(side * 12., 7., 3., INK);
    }
    fn triangle(&self, pts: [(f32, f32); 3], c: Color32) {
        let vertices = pts.map(|(x, y)| self.point(x, y));
        self.p
            .add(Shape::convex_polygon(vertices.to_vec(), c, Stroke::NONE));
    }
    fn switch(&self, igbt: bool) {
        // Canonical direction is D→S (C→E). The diode points the other way.
        // Gate leads end in a short bar: PWM is an attribute, not a third pin.
        for s in [-1., 1.] {
            self.path(&[(46. * s, 0.), (17. * s, 0.)], INK);
            self.path(&[(24. * s, 0.), (24. * s, -15.), (5. * s, -15.)], INK);
            self.dot(24. * s, 0., 2.5, INK);
        }
        self.triangle([(6., -21.), (6., -9.), (-5., -15.)], BLUE);
        self.path(&[(-5., -22.), (-5., -8.)], BLUE);
        self.path(&[(-16., 14.), (16., 14.)], TEAL);
        self.path(&[(10., 14.), (10., 27.)], TEAL);
        self.path(&[(6., 27.), (14., 27.)], TEAL);
        if igbt {
            self.path(&[(-17., 0.), (-7., 8.)], INK);
            self.path(&[(17., 0.), (7., 8.)], INK);
            self.path(&[(-14., 8.), (14., 8.)], INK);
            self.triangle([(18., -1.), (13., 7.), (9., 2.)], INK);
        } else {
            for s in [-1., 1.] {
                self.path(&[(17. * s, 0.), (13. * s, 0.), (13. * s, 8.)], INK);
            }
            for x in [-13., 0., 13.] {
                self.path(&[(x - 4.5, 8.), (x + 4.5, 8.)], INK);
            }
            self.path(&[(0., 8.), (0., 0.), (13., 0.)], INK);
            self.triangle([(-3.5, 2.), (3.5, 2.), (0., 8.)], INK);
        }
    }
    fn draw(&self, kind: Kind) {
        match kind {
            Kind::Mosfet | Kind::Igbt => self.switch(kind == Kind::Igbt),
            Kind::Diode => {
                self.path(&[(-39., 0.), (-11., 0.)], INK);
                self.path(&[(11., 0.), (39., 0.)], INK);
                self.triangle([(-11., -13.), (-11., 13.), (11., 0.)], BLUE);
                self.path(&[(11., -14.), (11., 14.)], INK);
            }
            Kind::Junction => {
                self.p
                    .circle_filled(self.at, (5.5 * self.scale).clamp(3.2, 8.), NET);
            }
            Kind::Source => self.dc(1., BLUE),
            Kind::Sink => self.dc(-1., TEAL),
            Kind::Primary => self.bridge(1., BLUE),
            Kind::Secondary => self.bridge(-1., TEAL),
            Kind::Transformer => {
                self.coil(-1.);
                self.coil(1.);
            }
            Kind::Capacitor => {
                for s in [-1., 1.] {
                    self.path(&[(39. * s, 0.), (5. * s, 0.)], INK);
                    self.path(&[(5. * s, -16.), (5. * s, 16.)], TEAL);
                }
            }
            Kind::Inductor => {
                let pts = (0..=64)
                    .map(|i| {
                        let t = i as f32 / 16.;
                        self.point(t * 12. - 24., -12. * (t * std::f32::consts::PI).sin().abs())
                    })
                    .collect();
                self.p.add(Shape::line(pts, self.stroke(BLUE)));
                for s in [-1., 1.] {
                    self.path(&[(39. * s, 0.), (24. * s, 0.)], INK);
                }
            }
            Kind::Resistor => self.path(
                &[
                    (-39., 0.),
                    (-24., 0.),
                    (-20., -9.),
                    (-12., 9.),
                    (-4., -9.),
                    (4., 9.),
                    (12., -9.),
                    (20., 9.),
                    (24., 0.),
                    (39., 0.),
                ],
                INK,
            ),
        }
    }
    // Text remains horizontal at all rotations. If the body is too small,
    // prefer a readable ID over clipped text; full values remain on hover.
    fn caption(&self, offset: Vec2, width: f32, text: &str, short: &str, c: Color32) {
        let at = self.at + offset * self.scale;
        let size = (type_size(self.p, if offset.y < 0. { 14.8 } else { 14. }) * self.scale)
            .clamp(9.5, 20.);
        let available = width * self.scale;
        for visible in [text, short] {
            if visible.is_empty() {
                continue;
            }
            let mut galley =
                self.p
                    .layout_no_wrap(crate::i18n::tr(visible), FontId::proportional(size), c);
            if galley.size().x > available {
                let smaller = size * available / galley.size().x;
                if smaller < (size * 0.84).max(9.) {
                    continue;
                }
                galley = self.p.layout_no_wrap(
                    crate::i18n::tr(visible),
                    FontId::proportional(smaller),
                    c,
                );
            }
            if galley.size().x <= available + 0.25 {
                self.p.galley(at - galley.size() * 0.5, galley, c);
                return;
            }
        }
    }
    fn gate_marker(&self, offset: Vec2, gate: Gate) {
        let at = self.at + offset * self.scale;
        let (name, fill, ink) = match gate {
            Gate::High => ("H", rgb(0xdeeefc), rgb(0x1e5e96)),
            Gate::Low => ("L", MINT, TEAL),
        };
        let side = (16. * self.scale).clamp(10., 24.);
        let card = Rect::from_center_size(at, vec2(1.16, 1.) * side);
        self.p.rect_filled(card, 2, fill);
        self.p.text(
            at,
            Align2::CENTER_CENTER,
            crate::i18n::tr(name),
            FontId::proportional(0.83 * side),
            ink,
        );
    }
}

pub(super) fn glyph_impl(p: &Painter, at: Pos2, kind: Kind) {
    let scale = match kind {
        Kind::Mosfet | Kind::Igbt => 0.36,
        Kind::Junction => 0.96,
        _ if large(kind) => 0.22,
        _ => 0.42,
    };
    if kind == Kind::Junction {
        p.line_segment([at - vec2(16., 0.), at + vec2(16., 0.)], (1.2, NET));
        p.line_segment([at, at + vec2(0., 13.)], (1.2, NET));
    }
    Symbol {
        p,
        at,
        scale,
        turns: 0,
    }
    .draw(kind);
}

pub(super) fn highlight_part(p: &Painter, v: View, part: &Part, c: Color32) {
    let fill = if c == WARN {
        rgb(0xffeee2)
    } else if c == TEAL {
        rgb(0xe6f6f2)
    } else {
        rgb(0xeaf3fb)
    };
    let rect = if part.kind == Kind::Junction {
        Rect::from_center_size(
            v.screen(centre(part)),
            Vec2::splat((26. * v.scale).clamp(22., 42.)),
        )
    } else {
        v.rect(footprint(part))
    };
    let border = c.gamma_multiply(if c == BLUE { 0.52 } else { 0.83 });
    p.rect(rect, 4, fill, (1., border), StrokeKind::Inside);
    if c == TEAL && rect.width() > 38. && rect.height() > 38. {
        for corner in [
            rect.left_top(),
            rect.right_top(),
            rect.left_bottom(),
            rect.right_bottom(),
        ] {
            let delta = rect.center() - corner;
            let dir = vec2(delta.x.signum(), delta.y.signum());
            let points = vec![
                corner + vec2(0., dir.y * 7.),
                corner,
                corner + vec2(dir.x * 7., 0.),
            ];
            p.add(Shape::line(points, (1.7, c)));
        }
    }
}

pub(super) fn draw_part(
    p: &Painter,
    v: View,
    part: &Part,
    d: &Design,
    dab: bool,
    mark: Option<Color32>,
    miniature: bool,
) {
    if !p.clip_rect().intersects(v.rect(footprint(part))) {
        return;
    }
    let sym = Symbol {
        p,
        at: v.screen(centre(part)),
        scale: v.scale,
        turns: rotation(part),
    };
    sym.draw(part.kind);
    if part.kind == Kind::Junction || v.scale < 0.30 {
        return;
    }
    let id = part.label();
    let switch = part.kind.is_switch();
    let side = vertical(part) && !large(part.kind);
    let y = match part.kind {
        Kind::Source | Kind::Sink if vertical(part) => 58.,
        _ if large(part.kind) => 85.,
        _ if side => 12.,
        _ if switch => 42.,
        _ => 30.,
    };
    let width = if side {
        46.
    } else if vertical(part) {
        90.
    } else {
        footprint(part).width() - 5.
    };
    let x = if !side {
        0.
    } else if switch {
        48.
    } else {
        43.
    };
    let ink = mark.unwrap_or(INK);
    let compact = miniature || v.scale < 0.56;
    if compact {
        if large(part.kind) || v.scale > 0.43 {
            sym.caption(vec2(x, -y), width, &id, "", ink);
        }
        return;
    }
    let text = if side {
        id.clone()
    } else {
        format!("{id}  {}", part.kind.name())
    };
    let badge = if switch { 21. } else { 0. };
    sym.caption(vec2(x - badge * 0.5, -y), width - badge, &text, &id, ink);
    if switch {
        sym.gate_marker(vec2(x + width * 0.5 - 10., -y), part.gate);
    }
    let detail = value(part, d, dab);
    sym.caption(vec2(x, y), width, &detail, &detail.replace(' ', ""), MUTED);
}

pub(super) fn paint_routes(
    p: &Painter,
    paths: &[(Wire, Vec<Pos2>)],
    scale: f32,
    active: Option<Wire>,
    hover: Option<Wire>,
) {
    let width = (1.85 * scale).clamp(1.25, 3.4);
    for (wire, points) in paths {
        let highlight = active == Some(*wire) || hover == Some(*wire);
        let (c, w) = if highlight {
            (TEAL, width + 1.5)
        } else {
            (NET, width)
        };
        p.add(Shape::line(points.clone(), (w + 3., SHEET)));
        p.add(Shape::line(points.clone(), (w, c)));
    }
}

pub(super) fn draw_pin(
    p: &Painter,
    pos: Pos2,
    scale: f32,
    linked: bool,
    hot: bool,
    target: Option<bool>,
) {
    let c = match target {
        Some(false) => WARN,
        Some(true) => TEAL,
        None if linked => NET,
        None => COPPER,
    };
    let r = (2.7 * scale).clamp(2., 5.);
    if hot {
        p.circle_stroke(pos, r + 4., (1.5, c));
    }
    if linked {
        p.circle_filled(pos, r, c);
    } else {
        p.circle(pos, r + 0.3, WHITE, (1.4, c));
    }
}

/// Snapshot overlays use the scope's exact time and the solver's PWM convention.
/// A highlighted gate is a drive command, not a conduction-path estimate.
impl Canvas {
    pub(in crate::circuit) fn probes(
        &self,
        ui: &mut Ui,
        area: Rect,
        info: Rect,
        graph: &Graph,
        row: [f64; 4],
    ) {
        let p = ui.painter_at(area);
        let v = self.view(area);
        let [time, current, primary, secondary] = row;
        let mut high = Vec::new();
        let mut gates = false;
        let dab = graph.is_dab();
        for part in &graph.parts {
            let sym = Symbol {
                p: &p,
                at: v.screen(centre(part)),
                scale: v.scale,
                turns: rotation(part),
            };
            if let Some(on) = part.gate_high(graph.pwm, time) {
                gates = true;
                if on {
                    high.push(part.label());
                }
                if self.gesture.is_some() {
                    continue;
                }
                let c = if on { TEAL } else { rgb(0x8195a5) };
                let t = sym.point(10., 27.);
                let r = (v.scale * 7.).clamp(3., 13.);
                if on {
                    p.circle_filled(t, r * 1.75, TEAL.gamma_multiply(0.16));
                }
                p.circle(t, r, if on { c } else { WHITE }, (1.2, c));
                if r > 4.5 {
                    p.text(
                        t,
                        Align2::CENTER_CENTER,
                        crate::i18n::tr(if on { "1" } else { "0" }),
                        FontId::proportional(r * 1.5),
                        if on { WHITE } else { MUTED },
                    );
                }
                sym.path(&[(-16., 14.), (16., 14.)], c);
            } else if dab
                && matches!(part.kind, Kind::Primary | Kind::Secondary)
                && self.gesture.is_none()
            {
                let (side, u, c) = if part.kind == Kind::Primary {
                    (1., primary, BLUE)
                } else {
                    (-1., secondary, COPPER)
                };
                // Opposite diagonals are commanded for opposite bridge voltages.
                for sign in [-1., 1.] {
                    let x = if f64::from(sign) * u < 0. {
                        -side * 21.
                    } else {
                        side * 12.
                    };
                    let a = sym.point(x, sign * 19.);
                    let b = sym.point(x, sign * 41.);
                    p.line_segment(
                        [a, b],
                        ((v.scale * 8.).clamp(3., 14.), c.gamma_multiply(0.18)),
                    );
                    p.line_segment([a, b], ((v.scale * 3.).clamp(1.4, 6.), c));
                }
            }
        }
        let hint = if dab {
            format!(
                "桥压    原 {}    副 {}",
                if primary > 0. { "+" } else { "−" },
                if secondary > 0. { "+" } else { "−" }
            )
        } else if gates {
            format!(
                "门极高电平    {}",
                if high.is_empty() {
                    "无".into()
                } else {
                    high.join("   ")
                }
            )
        } else {
            format!("电流  {current:.3} A")
        };
        let hint = crate::i18n::tr(hint);
        if info.width() > 58. {
            let p = ui.painter_at(info);
            let font = FontId::proportional(type_size(&p, 13.));
            let short = p.layout_no_wrap(hint.clone(), font.clone(), TEAL);
            let full = p.layout_no_wrap(format!("{time:.2} µs     {hint}"), font, TEAL);
            let text = if full.size().x + 14. < info.width() {
                full
            } else {
                short
            };
            let card = Rect::from_min_size(
                info.left_center() - vec2(0., 11.),
                vec2(text.size().x + 14., 22.),
            );
            p.rect_filled(card, 4, MINT);
            p.galley(
                card.left_center() + vec2(7., -0.5 * text.size().y),
                text,
                TEAL,
            );
            ui.interact(
                card.intersect(info),
                ui.id().with("probe-label"),
                Sense::hover(),
            )
            .on_hover_text(crate::i18n::tr(if gates {
                format!("{hint}。门极指令由 PWM、相位和死区决定，器件实际电流需用探针测量。")
            } else {
                format!("示波器游标   {time:.3} µs     {hint}")
            }));
        }
    }
}
