//! A one-line power path. Values below the symbols are setpoints or ratings.
use super::*;

fn sine(p: &Painter, c: Pos2, w: f32, h: f32, color: Color32) {
    p.add(Shape::line(
        (0..=24)
            .map(|i| {
                let t = i as f32 / 24.;
                c + vec2((t - 0.5) * w, -h * (std::f32::consts::TAU * t).sin())
            })
            .collect(),
        Stroke::new(1.6, color),
    ));
}
fn bridge(p: &Painter, c: Pos2, s: f32, rectify: bool, color: Color32) {
    let r = Rect::from_center_size(c, vec2(2.6 * s, 2. * s));
    p.rect_filled(r, 3, WHITE);
    p.rect_stroke(r, 3, (1.6, color), StrokeKind::Inside);
    line(p, r.left_bottom(), r.right_top(), color);
    let offset = vec2(-s * 0.56, -s * 0.37) * if rectify { 1. } else { -1. };
    sine(p, c + offset, s * 0.95, s * 0.16, color);
    for y in [-1.6, 1.6] {
        let m = c - offset + vec2(0., y);
        line(p, m - vec2(0.36 * s, 0.), m + vec2(0.36 * s, 0.), color);
    }
}

pub(super) fn draw(ui: &Ui, r: Rect, x: &Input) {
    let p = ui.painter_at(r);
    p.rect_filled(r, 0, BG);
    let w = r.width() / 8.;
    let s = (r.height() * 0.125).min(w * 0.217);
    let center = |i: usize| pos2(r.left() + w * (0.5 + i as f32), r.center().y);
    let size = if w < 90. { 12. } else { 14. };
    let titles = [
        "交流输入",
        "Q1–Q4",
        "母线设定",
        "Q5–Q8",
        "T1",
        "Q9–Q12",
        "输出设定",
        "负载",
    ];
    let values = [
        format!("{} V", x.grid_rms_v),
        format!("{} kHz", x.afe_khz),
        format!("{} V", x.link_ref_v),
        format!("{} kHz", x.dab_khz),
        format!("{:.3} : 1", x.ratio),
        format!("{} kHz", x.dab_khz),
        format!("{} V", x.output_ref_v),
        format!("{} kW", x.step_kw),
    ];
    for i in 0..8 {
        let c = center(i);
        let color = if i < 4 {
            BLUE
        } else if i > 4 {
            TEAL
        } else {
            COPPER
        };
        let gap = s + (r.height() * 0.136).max(14.);
        let at = c - vec2(0., gap);
        label(&p, at, Align2::CENTER_CENTER, titles[i], size, MUTED);
        let font = FontId::proportional(type_size(&p, size + 1.));
        let mut galley = p.layout_no_wrap(values[i].clone(), font.clone(), color);
        if galley.size().x > w - 4. {
            galley = p.layout_no_wrap(values[i].clone(), FontId::proportional(11.), color);
        }
        if galley.size().x < w - 3. {
            p.galley(c + vec2(0., gap) - 0.5 * galley.size(), galley, color);
        }
        if i < 7 {
            let a = c + vec2(1.45 * s, 0.);
            let b = center(i + 1) - vec2(1.45 * s, 0.);
            line(&p, a, b, MUTED);
            p.add(Shape::convex_polygon(
                vec![b, b + vec2(-5., -3.), b + vec2(-5., 3.)],
                MUTED,
                Stroke::NONE,
            ));
        }
        match i {
            0 => {
                p.circle_stroke(c, s, (1.6, color));
                sine(&p, c, 1.5 * s, 0.4 * s, color);
            }
            1 | 3 | 5 => bridge(&p, c, s, i != 3, color),
            2 | 6 => {
                for sign in [-1., 1.] {
                    let mid = c + vec2(0., sign * s * 0.15);
                    p.line_segment(
                        [mid - vec2(0.63 * s, 0.), mid + vec2(0.63 * s, 0.)],
                        (2., color),
                    );
                    p.line_segment([mid, c + vec2(0., sign * s * 0.96)], (1.5, color));
                }
            }
            4 => {
                for sign in [-1., 1.] {
                    let mid = c + vec2(sign * s * 0.08, 0.);
                    line(&p, mid - vec2(0., s), mid + vec2(0., s), color);
                    let coil = (0..=40)
                        .map(|i| {
                            let t = i as f32 / 40.;
                            c + vec2(
                                sign * s
                                    * (0.76 - 0.46 * (t * 4. * std::f32::consts::PI).sin().abs()),
                                s * (2. * t - 1.),
                            )
                        })
                        .collect();
                    p.add(Shape::line(coil, Stroke::new(1.6, color)));
                }
            }
            _ => {
                let b = Rect::from_center_size(c, vec2(s * 0.79, s * 1.33));
                p.rect_stroke(b, 0, (1.6, color), StrokeKind::Middle);
                line(&p, b.center_top(), c - vec2(0., s), color);
                line(&p, b.center_bottom(), c + vec2(0., s), color);
            }
        }
    }
    if r.height() > 138. {
        for (i, j, color, name) in [
            (0, 2, BLUE, "电流环与母线电压环"),
            (3, 7, TEAL, "输出电压环"),
        ] {
            let y = r.bottom() - 13.;
            let a = pos2(center(i).x, y);
            let b = pos2(center(j).x, y);
            let title = tr(name);
            let font = FontId::proportional(type_size(&p, 12.));
            let half = p
                .layout_no_wrap(title.clone(), font.clone(), color)
                .size()
                .x
                * 0.5
                + 10.;
            let mid = a.lerp(b, 0.5);
            if mid.x - half > a.x + 4. {
                line(&p, a, mid - vec2(half, 0.), BORDER);
                line(&p, b, mid + vec2(half, 0.), BORDER);
                p.text(mid, Align2::CENTER_CENTER, title, font, color);
            }
        }
    }
    line(&p, r.left_bottom(), r.right_bottom(), BORDER);
}
