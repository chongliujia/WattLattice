use crate::{
    design::{Design, Grade, Results},
    model::blend,
    theme::*,
};
use eframe::egui::*;
use wl_studio::{
    winding::{Conductor, Side},
    Outcome,
};

pub fn empty(p: &Painter, area: Rect, s: &str) {
    label(p, area.center(), Align2::CENTER_CENTER, s, 14., MUTED);
}
/// Match the exact font and translated string used by theme::label.
pub(super) fn caption_width(p: &Painter, text: &str, size: f32) -> f32 {
    let font = FontId::proportional(type_size(p, size));
    p.layout_no_wrap(crate::i18n::tr(text), font, INK).size().x
}
pub fn metrics(r: &Outcome) -> [(&'static str, Option<f64>, &'static str); 4] {
    [
        ("原边漏感", Some(r.leakage_uh), "µH"),
        ("移相角", r.phase_deg, "°"),
        ("原边峰值电流", r.peak_a, "A"),
        ("原边有效电流", r.rms_a, "A"),
    ]
}
pub fn number(v: Option<f64>, precision: usize) -> String {
    v.map(|n| format!("{n:.precision$}"))
        .unwrap_or_else(|| "—".into())
}
fn fit(area: Rect, width: f32, height: f32) -> Rect {
    let k = (area.width() / width).min(area.height() / height);
    Rect::from_center_size(area.center(), vec2(width, height) * k.max(0.))
}
pub fn layers(p: &Painter, rect: Rect, d: Design) -> Vec<Rect> {
    let stack = d.stack();
    let k = rect.width() / d.height as f32;
    let x = rect.left() + stack.start(d.height) as f32 * k;
    let mut positions = Vec::new();
    for (side, data) in d.layers() {
        let c = if side == Side::Primary { COPPER } else { GOLD };
        let litz = d.winding.conductor(side) == Conductor::Litz;
        let n = data.turns;
        let top = rect.top() + data.offset as f32 * k;
        let layer = Rect::from_min_size(
            pos2(x, top),
            vec2(stack.height as f32 * k, data.thickness as f32 * k),
        );
        let w = layer.width() / n as f32;
        if !positions.is_empty() && d.gap > 0. {
            p.rect_filled(
                Rect::from_min_size(
                    pos2(x, top - d.gap as f32 * k),
                    vec2(layer.width(), d.gap as f32 * k),
                ),
                0,
                rgb(0xf6e7c6),
            );
        }
        p.rect_filled(layer, 1, c);
        for i in 0..n {
            if w < 2. || layer.height() < 2. {
                break;
            }
            let r = Rect::from_min_size(pos2(x + w * i as f32, top), vec2(w, layer.height()))
                .shrink(0.65);
            if litz {
                let radius = 0.46 * r.width().min(r.height());
                p.rect_filled(r, radius as u8, blend(c, WHITE, 0.4));
                if radius > 3. {
                    // A bundle symbol, not a physical strand count.
                    p.circle_filled(r.center(), radius * 0.24, c);
                    for j in 0..6 {
                        let angle = std::f32::consts::TAU * j as f32 / 6.;
                        p.circle_filled(
                            r.center() + Vec2::angled(angle) * (radius * 0.61),
                            radius * 0.24,
                            c,
                        );
                    }
                }
            } else {
                p.rect_filled(r, 1, blend(c, WHITE, 0.25));
                line(p, r.left_top(), r.right_top(), rgb(0xffcd96));
                line(p, r.left_top(), r.left_bottom(), rgb(0x944210));
            }
        }
        positions.push(layer);
    }
    positions
}
pub fn section(ui: &mut Ui, area: Rect, d: &mut Design, mesh: bool) {
    let p = ui.painter_at(area);
    if d.check().is_err() {
        empty(&p, area, "请检查窗口及绕组尺寸");
        return;
    }
    let rect = fit(
        area.shrink2(vec2(52., 65.)),
        d.height as f32,
        d.width as f32,
    );
    if rect.width() < 5. || rect.height() < 5. {
        empty(&p, area, "请加大视图区");
        return;
    }
    p.rect_filled(rect, 0, rgb(0xf1f5f9));
    inside(&p, rect, MUTED);
    let k = rect.width() / d.height as f32;
    let stack = d.stack();

    let status = if let Some(margin) = stack.clearance(&d.core_input()) {
        if margin < -1e-9 {
            (format!("绕组与内圆角干涉 {:.3} mm", -margin), WARN)
        } else {
            (
                format!(
                    "窗口边距 {:.2} mm    ·    圆角横向余量 {:.3} mm",
                    d.edge, margin
                ),
                MUTED,
            )
        }
    } else {
        ("独立矩形窗口    ·    环形磁芯未映射绕组".into(), MUTED)
    };
    let status_width = if area.height() > 230. {
        let width = caption_width(&p, &status.0, 13.);
        label(
            &p,
            area.left_top() + vec2(16., 16.),
            Align2::LEFT_CENTER,
            status.0,
            13.,
            status.1,
        );
        width
    } else {
        0.
    };
    let positions = layers(&p, rect, *d);
    if mesh {
        match wl_studio::cad::window_grid(d.window().to_string().as_bytes()) {
            Ok((xs, ys)) => {
                let pt = |x: f64, y: f64| rect.min + vec2(y as f32, x as f32) * k;
                let c = Color32::from_black_alpha(75);
                for &x in &xs {
                    line(&p, pt(x, 0.), pt(x, d.height), c);
                }
                for &y in &ys {
                    line(&p, pt(0., y), pt(d.width, y), c);
                }
                let count = 2 * (xs.len() - 1) * (ys.len() - 1);
                if count <= 60000 && k * d.mesh as f32 >= 3.0 {
                    let stroke = Stroke::new(0.6, Color32::from_black_alpha(72));
                    for x in xs.windows(2) {
                        for y in ys.windows(2) {
                            p.line_segment([pt(x[0], y[0]), pt(x[1], y[1])], stroke);
                        }
                    }
                }
                let mesh_text = format!("窗口 FEM    ·    {count} 个三角形");
                if area.width() >= status_width + caption_width(&p, &mesh_text, 12.) + 46. {
                    label(
                        &p,
                        area.right_top() - vec2(14., -16.),
                        Align2::RIGHT_CENTER,
                        mesh_text,
                        12.,
                        BLUE,
                    );
                }
            }
            Err(e) => empty(&p, area, &e),
        }
    }
    for (i, (r, (side, data))) in positions.into_iter().zip(d.layers()).enumerate() {
        let side_name = if side == Side::Primary {
            "原边"
        } else {
            "副边"
        };
        let re = ui
            .interact(
                r,
                ui.id().with(("winding-layer", i)),
                if i == 0 {
                    Sense::hover()
                } else {
                    Sense::drag()
                },
            )
            .on_hover_text(crate::i18n::tr(format!(
                "第 {} 层    {}    {}    {} 匝    厚 {:.3} mm",
                i + 1,
                side_name,
                d.winding.conductor(side).label(),
                data.turns,
                data.thickness
            )));
        if i == 0 {
            continue;
        }
        let re = re.on_hover_cursor(CursorIcon::ResizeVertical);
        if re.dragged() {
            let v = d.gap + f64::from(re.drag_delta().y / k) / i as f64;
            d.gap = ((v * 100.).round() / 100.).clamp(0., d.max_gap());
        }
    }
    let a = rect.left_top() - vec2(0., 19.);
    let b = rect.right_top() - vec2(0., 19.);
    line(&p, a, b, BLUE);
    for pt in [a, b] {
        line(&p, pt - vec2(0., 6.), pt + vec2(0., 16.), BLUE);
    }
    label(
        &p,
        a.lerp(b, 0.5) - vec2(0., 4.),
        Align2::CENTER_BOTTOM,
        format!("窗口高度  {} mm", d.height),
        13.,
        BLUE,
    );
    label(
        &p,
        rect.right_center() + vec2(5., 0.),
        Align2::LEFT_CENTER,
        format!("{}", d.width),
        12.,
        BLUE,
    );
    let mut turns = format!(
        "{}    ·    原边 {} 匝    ·    副边 {} 匝    ·    层间距 {:.2} mm",
        d.winding.sequence(),
        d.np,
        d.ns,
        d.gap
    );
    if caption_width(&p, &turns, 14.) > area.width() - 24. {
        turns = format!(
            "{}    ·    {} / {} 匝    ·    层间距 {:.2} mm",
            d.winding.sequence(),
            d.np,
            d.ns,
            d.gap
        );
    }
    label(
        &p,
        rect.center_bottom() + vec2(0., 15.),
        Align2::CENTER_TOP,
        turns,
        14.,
        INK,
    );
    label(
        &p,
        area.center_bottom() - vec2(0., 10.),
        Align2::CENTER_BOTTOM,
        "从第二层起上下拖动可统一调整间距    ·    单位 mm",
        12.,
        MUTED,
    );
}
pub fn flux_color(value: f32) -> Color32 {
    let palette = [
        0x192f64, 0x235ea8, 0x1091b4, 0x22b9a1, 0x9cdb85, 0xf5e36b, 0xf49a42, 0xc53e26,
    ];
    let v = value.clamp(0., 1.) * 7.;
    let i = (v as usize).min(6);
    blend(rgb(palette[i]), rgb(palette[i + 1]), v - i as f32)
}
fn map_field(p: &Painter, area: Rect, r: &Outcome, max: f64, mesh: bool) {
    let x = *r.x_mm.last().unwrap();
    let y = *r.y_mm.last().unwrap();
    let rect = fit(area, y as f32, x as f32);
    let pos =
        |i: usize, j: usize| rect.lerp_inside(vec2((r.y_mm[j] / y) as f32, (r.x_mm[i] / x) as f32));
    let mut data = Mesh::default();
    let nx = r.x_mm.len() - 1;
    for (index, v) in r.field.iter().enumerate() {
        let (i, j) = (index % nx, index / nx);
        data.add_colored_rect(
            Rect::from_min_max(pos(i, j), pos(i + 1, j + 1)),
            flux_color((v / max) as f32),
        );
    }
    p.add(Shape::mesh(data));
    if mesh {
        let c = Color32::from_black_alpha(80);
        for i in 0..=nx {
            line(p, pos(i, 0), pos(i, r.y_mm.len() - 1), c);
        }
        for j in 0..r.y_mm.len() {
            line(p, pos(0, j), pos(nx, j), c);
        }
    }
    inside(p, rect, NAVY);
    if let Some(pt) = p.ctx().pointer_hover_pos().filter(|p| rect.contains(*p)) {
        let x0 = x * f64::from((pt.y - rect.top()) / rect.height());
        let y0 = y * f64::from((pt.x - rect.left()) / rect.width());
        let i = r
            .x_mm
            .partition_point(|v| *v < x0)
            .saturating_sub(1)
            .min(nx - 1);
        let j = r
            .y_mm
            .partition_point(|v| *v < y0)
            .saturating_sub(1)
            .min(r.y_mm.len() - 2);
        p.circle_stroke(pt, 4., (1.5, WHITE));
        let boxr = Rect::from_min_size(
            pos2(
                (pt.x - 50.).clamp(rect.left(), (rect.right() - 122.).max(rect.left())),
                pt.y - 32.,
            ),
            vec2(122., 24.),
        );
        p.rect_filled(boxr, 3, NAVY);
        label(
            p,
            boxr.center(),
            Align2::CENTER_CENTER,
            format!("|B|  {:.2} µT", r.field[i + nx * j]),
            13.,
            WHITE,
        );
    }
}
fn legend(p: &Painter, area: Rect, max: f64) {
    let bar = Rect::from_center_size(
        area.center_bottom() - vec2(0., 39.),
        vec2((area.width() * 0.65).min(425.), 10.),
    );
    for i in 0..128 {
        let a = bar.lerp_inside(vec2(i as f32 / 128., 0.));
        p.rect_filled(
            Rect::from_min_size(a, vec2(bar.width() / 128. + 1., 10.)),
            0,
            flux_color(i as f32 / 127.),
        );
    }
    for i in 0..=4 {
        label(
            p,
            bar.lerp_inside(vec2(i as f32 / 4., 1.)) + vec2(0., 5.),
            Align2::CENTER_TOP,
            format!("{:.0}", max * i as f64 / 4.),
            12.,
            MUTED,
        );
    }
    label(
        p,
        bar.right_center() + vec2(12., 0.),
        Align2::LEFT_CENTER,
        "µT",
        13.,
        MUTED,
    );
}
pub fn field(p: &Painter, area: Rect, r: &Outcome, mesh: bool) {
    let max = r.field.iter().copied().fold(0., f64::max);
    map_field(p, area.shrink2(vec2(30., 60.)), r, max, mesh);
    label(
        p,
        area.center_top() + vec2(0., 16.),
        Align2::CENTER_TOP,
        format!(
            "原边 1 A     ·     {} 个三角形     ·     峰值 {:.2} µT",
            r.field.len() * 2,
            max
        ),
        14.,
        INK,
    );
    legend(p, area, max);
}
pub fn compare(p: &Painter, area: Rect, a: &Results, b: &Results) {
    let max = a
        .fem
        .field
        .iter()
        .chain(&b.fem.field)
        .copied()
        .fold(0., f64::max);
    let mut m = area.shrink2(vec2(16., 0.));
    let operating_point = |d: Design| {
        format!(
            "{} / {} V   ·   {} kHz   ·   {} kW",
            d.vin, d.vout, d.khz, d.kw
        )
    };
    let (left, right) = (operating_point(a.design), operating_point(b.design));
    let conditions = |d: Design| (d.vin, d.vout, d.khz, d.kw, d.limit);
    let same = conditions(a.design) == conditions(b.design);
    let note = if same {
        format!(
            "DAB 同工况对比    ·    {left}    ·    峰值限制 {} A",
            b.design.limit
        )
    } else {
        "DAB 工况或限值不同，请核对后再比较电流".to_owned()
    };
    let header = Rect::from_min_size(m.min, vec2(m.width(), if same { 28. } else { 68. }));
    p.rect_filled(header, 4, if same { MINT } else { rgb(0xffeee3) });
    label(
        p,
        header.left_top() + vec2(10., 14.),
        Align2::LEFT_CENTER,
        note,
        13.5,
        if same { TEAL } else { WARN },
    );
    if !same {
        for (offset, name, op, limit) in [
            (34., "A", left, a.design.limit),
            (54., "B", right, b.design.limit),
        ] {
            label(
                p,
                header.left_top() + vec2(10., offset),
                Align2::LEFT_CENTER,
                format!("{name}   {op}   ·   峰值限制 {limit} A"),
                13.,
                INK,
            );
        }
    }
    m.min.y = header.bottom();
    let h = (m.height() - 240.).clamp(0., 138.);
    if h >= 56. {
        for (i, n, r) in [(0.25, "A  基准", a), (0.75, "B  当前", b)] {
            let c = pos2(m.left() + m.width() * i, m.top() + 20.);
            let mut title = format!("{}    {} mm    ·    原边 1 A 漏磁场", n, r.design.gap);
            if caption_width(p, &title, 14.) > m.width() * 0.46 {
                title = format!("{}    {} mm", n, r.design.gap);
            }
            label(
                p,
                c,
                Align2::CENTER_CENTER,
                title,
                14.,
                if i < 0.5 { BLUE } else { TEAL },
            );
            map_field(
                p,
                Rect::from_center_size(c + vec2(0., h / 2. + 17.), vec2(m.width() * 0.46, h)),
                &r.fem,
                max,
                false,
            );
        }
    }
    let top = if h >= 56. {
        m.top() + h + 46.
    } else {
        m.top() + 5.
    };
    let row = ((m.bottom() - top - if h >= 56. { 56. } else { 5. }) / 6.).min(36.);
    if row < 18. {
        empty(p, m, "请加大视图区");
        return;
    }
    let cols = [0.02, 0.5, 0.74, 0.98];
    let heads = if h >= 56. {
        [
            "指标".into(),
            "A  基准".into(),
            "B  当前".into(),
            "B − A".into(),
        ]
    } else {
        [
            "指标".into(),
            format!("A  {} mm", a.design.gap),
            format!("B  {} mm", b.design.gap),
            "B − A".into(),
        ]
    };
    for (i, head) in heads.iter().enumerate() {
        label(
            p,
            pos2(m.left() + m.width() * cols[i], top + row * 0.5),
            if i == 0 {
                Align2::LEFT_CENTER
            } else {
                Align2::RIGHT_CENTER
            },
            head,
            13.,
            MUTED,
        );
    }
    let values = |r: &Results| {
        let margin = r.fem.peak_a.map(|peak| r.design.limit - peak);
        metrics(&r.fem)
            .into_iter()
            .chain([("峰值裕量", margin, "A")])
    };
    for (i, ((n, x, u), (_, y, _))) in values(a).zip(values(b)).enumerate() {
        let r = Rect::from_min_size(
            pos2(m.left(), top + row * (i + 1) as f32),
            vec2(m.width(), row),
        );
        if i % 2 == 0 {
            p.rect_filled(r, 0, BG);
        }
        let precision = if i == 0 { 3 } else { 2 };
        label(
            p,
            r.left_center() + vec2(m.width() * cols[0], 0.),
            Align2::LEFT_CENTER,
            format!("{n}  ({u})"),
            13.,
            INK,
        );
        for (j, v) in [x, y, x.zip(y).map(|(u, v)| v - u)].into_iter().enumerate() {
            label(
                p,
                r.lerp_inside(vec2(cols[j + 1], 0.5)),
                Align2::RIGHT_CENTER,
                match (j, v) {
                    (2, Some(value)) if value != 0. => format!("{value:+.precision$}"),
                    _ => number(v, precision),
                },
                14.,
                if i == 4 && j < 2 && v.is_some_and(|v| v < 0.) {
                    WARN
                } else {
                    [BLUE, TEAL, INK][j]
                },
            );
        }
    }
    if h >= 56. {
        legend(p, area, max);
    }
}

fn chart(
    p: &Painter,
    r: Rect,
    data: &[(f64, f64)],
    other: &[(f64, f64)],
    bounds: [f64; 4],
    limit: Option<f64>,
) {
    if data.is_empty() && other.is_empty() {
        empty(p, r, "目标功率未夹根，当前工况无电流波形");
        return;
    }
    let [x0, x1, y0, y1] = bounds;
    let pos = |x: f64, y: f64| {
        r.lerp_inside(vec2(
            ((x - x0) / (x1 - x0)) as f32,
            ((y1 - y) / (y1 - y0)) as f32,
        ))
    };
    for i in 0..=4 {
        let v = y0 + (y1 - y0) * i as f64 / 4.;
        line(
            p,
            pos(x0, v),
            pos(x1, v),
            if v.abs() < 1e-9 { rgb(0xaec1d2) } else { BAR },
        );
        label(
            p,
            pos(x0, v) - vec2(7., 0.),
            Align2::RIGHT_CENTER,
            if y1 < 5. {
                format!("{v:.2}")
            } else {
                format!("{v:.0}")
            },
            12.,
            MUTED,
        );
        let x = x0 + (x1 - x0) * i as f64 / 4.;
        line(
            p,
            pos(x, y0),
            pos(x, y1),
            if x.abs() < 1e-9 { BORDER } else { BAR },
        );
        label(
            p,
            pos(x, y0) + vec2(0., 6.),
            Align2::CENTER_TOP,
            format!("{:.3}", x)
                .trim_end_matches('0')
                .trim_end_matches('.'),
            12.,
            MUTED,
        );
    }
    if let Some(l) = limit {
        for y in [-l, l] {
            p.extend(Shape::dashed_line(
                &[pos(x0, y), pos(x1, y)],
                (1., rgb(0xe5774f)),
                6.,
                4.,
            ));
        }
    }
    let hover = p.ctx().pointer_hover_pos().filter(|pt| r.contains(*pt));
    for (values, color, j) in [(other, BLUE, 1.), (data, TEAL, 0.)] {
        if values.is_empty() {
            continue;
        }
        p.add(Shape::line(
            values.iter().map(|&(x, y)| pos(x, y)).collect(),
            (2., color),
        ));
        if let Some(t) = hover {
            let x = x0 + (x1 - x0) * f64::from((t.x - r.left()) / r.width());
            let i = values
                .partition_point(|v| v.0 < x)
                .clamp(1, values.len() - 1);
            let (a, b) = values[i - 1];
            let (c, d) = values[i];
            if x < a || x > c {
                continue;
            }
            let y = b + (d - b) * (x - a) / (c - a);
            p.line_segment([pos(x, y0), pos(x, y1)], (1., BORDER));
            p.circle_filled(pos(x, y), 3.6, color);
            let txt = format!("{x:.2}   ·   {y:.3}");
            let rect = Rect::from_min_size(
                pos2((t.x + 8.).min(r.right() - 143.), r.top() + 4. + j * 25.),
                vec2(143., 23.),
            );
            p.rect_filled(rect, 3, color);
            label(p, rect.center(), Align2::CENTER_CENTER, txt, 12., WHITE);
        }
    }
}
fn wave_legend(p: &Painter, area: Rect, limit: &str, summary: &str, compare: bool) {
    let top = area.left_top() + vec2(16., 15.);
    let right = area.right() - 14.;
    let limit_width = caption_width(p, limit, 13.);
    let primary = "原边电流 (A)";
    let dash_start = |text: &str| top + vec2(27. + caption_width(p, text, 13.) + 18., 0.);
    let primary = if dash_start(primary).x + 28. + limit_width <= right {
        primary
    } else {
        "I (A)"
    };
    p.line_segment([top, top + vec2(20., 0.)], (2., TEAL));
    label(
        p,
        top + vec2(27., 0.),
        Align2::LEFT_CENTER,
        primary,
        13.,
        MUTED,
    );
    let dash = dash_start(primary);
    p.extend(Shape::dashed_line(
        &[dash, dash + vec2(21., 0.)],
        (1.5, WARN),
        6.,
        3.,
    ));
    let limit_origin = dash + vec2(28., 0.);
    label(p, limit_origin, Align2::LEFT_CENTER, limit, 13., MUTED);
    if right - caption_width(p, summary, 13.) >= limit_origin.x + limit_width + 18. {
        label(
            p,
            pos2(right, top.y),
            Align2::RIGHT_CENTER,
            summary,
            13.,
            if compare { BLUE } else { MUTED },
        );
    }
}

pub fn wave(p: &Painter, area: Rect, b: &Results, a: Option<&Results>) {
    let d = b.design;
    let f = &b.fem;
    let end = (1000. / d.khz).max(a.map_or(0., |a| 1000. / a.design.khz));
    let max = f
        .peak_a
        .unwrap_or_default()
        .max(a.and_then(|a| a.fem.peak_a).unwrap_or_default())
        .max(d.limit);
    let step = 10f64.powf(max.log10().floor()) / 2.;
    let bound = (max * 1.05 / step).ceil() * step;
    let limit = if a.is_some_and(|a| a.design.limit != d.limit) {
        format!("B 限值 ±{} A", d.limit)
    } else {
        format!("峰值限值 ±{} A", d.limit)
    };
    let summary = if a.is_some() {
        "A 基准 (蓝)     B 当前 (绿)".into()
    } else {
        format!(
            "峰值 {} A     有效值 {} A",
            number(f.peak_a, 2),
            number(f.rms_a, 2)
        )
    };
    wave_legend(p, area, &limit, &summary, a.is_some());
    let r = Rect::from_min_max(
        area.left_top() + vec2(54., 38.),
        area.right_bottom() - vec2(37., 29.),
    );
    chart(
        p,
        r,
        &f.trace,
        a.map_or(&[], |r| &r.fem.trace),
        [0., end, -bound, bound],
        Some(d.limit),
    );
    label(
        p,
        area.right_bottom() - vec2(6., 15.),
        Align2::RIGHT_CENTER,
        "µs",
        12.,
        MUTED,
    );
}
pub fn material(p: &Painter, area: Rect, r: &Results, loss: bool) {
    let c = &r.core;
    let d = r.design;
    let m = area.shrink2(vec2(23., 8.));
    let text = |dy: f32, s: &str, col| {
        label(
            p,
            m.left_top() + vec2(0., dy),
            Align2::LEFT_TOP,
            s,
            14.,
            col,
        )
    };
    let catalog: serde_json::Value = serde_json::from_str(wl_materials::CATALOG).unwrap();
    let item = &catalog[usize::from(d.grade == Grade::N97)];
    text(
        2.,
        &format!(
            "TDK  {:?}      µi  {}      Bs  {} mT (25 °C)     /     {} mT (100 °C)",
            d.grade, item["mu_i_25"], item["bs_25_mt"], item["bs_100_mt"]
        ),
        INK,
    );
    text(
        31.,
        &format!(
            "Bpk   {:.2} mT       比损耗   {} W/kg       磁芯损耗   {} W",
            c.peak_mt,
            number(c.specific_w_kg, 3),
            number(c.loss_w, 2)
        ),
        TEAL,
    );
    if d.grade == Grade::N97 {
        text(72., "100 °C 典型体积损耗    ·    TDK 数据表", BLUE);
        for (i, s) in [
            "25 kHz     200 mT",
            "100 kHz   200 mT",
            "300 kHz   100 mT",
            "500 kHz     50 mT",
        ]
        .iter()
        .enumerate()
        {
            text(
                108. + i as f32 * 29.,
                &format!("{s}           {} kW/m³", item["loss_kw_m3"][i]),
                INK,
            );
        }
        text(233., "仅供查表，未拟合 B-H 与损耗曲线", WARN);
        return;
    }
    let plot = Rect::from_min_max(
        m.left_top() + vec2(53., 95.),
        m.right_bottom() - vec2(25., 71.),
    );
    if plot.height() < 55. {
        return;
    }
    if loss {
        text(62., "比损耗 (W/kg)     /     峰值磁通密度 (mT)", MUTED);
        if let Some((_, v)) = c.loss_curve.last() {
            chart(p, plot, &c.loss_curve, &[], [15., 60., 0., v * 1.1], None);
        } else {
            empty(p, plot, "当前频率超出估算范围");
        }
    } else {
        text(
            62.,
            "B (mT)     /     H (A/m)       ·       850 Hz 无磁滞拟合",
            MUTED,
        );
        chart(p, plot, &c.bh, &[], [-300., 300., -500., 500.], None);
    }
    label(
        p,
        m.left_bottom() - vec2(0., 26.),
        Align2::LEFT_BOTTOM,
        "NETL N87   ·   对称三角磁通，近室温，10–200 kHz，15–60 mT",
        12.,
        MUTED,
    );
    label(
        p,
        m.left_bottom() - vec2(0., 6.),
        Align2::LEFT_BOTTOM,
        if c.loss_w.is_none() {
            "超出估算区间，停止外推"
        } else {
            "独立磁芯估算，未耦合至二维漏磁场"
        },
        12.,
        if c.loss_w.is_none() { WARN } else { MUTED },
    );
}

#[cfg(test)]
pub(super) fn check_legend(draw: impl Fn(&Painter, Rect), check: impl Fn(f32, &[Rect])) {
    use crate::i18n::{self, Language};
    let ctx = Context::default();
    setup(&ctx);
    let previous = i18n::current();
    for language in [Language::English, Language::Chinese] {
        i18n::set(language);
        for width in [470., 904.] {
            let output = ctx.run(RawInput::default(), |ctx| {
                let p = ctx.layer_painter(LayerId::background());
                draw(&p, Rect::from_min_size(Pos2::ZERO, vec2(width, 100.)));
            });
            let mut text: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Text(t) => Some(Rect::from_min_size(t.pos, t.galley.size())),
                    _ => None,
                })
                .collect();
            text.sort_by(|a, b| a.left().total_cmp(&b.left()));
            check(width, &text);
        }
    }
    i18n::set(previous);
}

#[test]
fn wave_legend_fits_limit_marker_between_translated_labels() {
    check_legend(
        |p, area| {
            wave_legend(
                p,
                area,
                "峰值限值 ±260 A",
                "峰值 252.50 A     有效值 172.78 A",
                false,
            )
        },
        |width, text| {
            assert!(text.len() >= 2);
            assert!(text[1].left() - text[0].right() >= 44.);
            assert!(text[1].right() <= width - 13.);
            if width >= 900. {
                assert_eq!(text.len(), 3);
            }
            if let Some(summary) = text.get(2) {
                assert!(summary.left() - text[1].right() >= 16.);
                assert!(summary.right() <= width - 13.);
            }
        },
    );
}
