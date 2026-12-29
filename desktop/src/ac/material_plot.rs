//! Material map on the thermal mesh. As on the temperature plot, physical
//! y points right and x down. The detail strip follows x from left to right.
use super::heat_plot::{axes, number, turn_name};
use crate::{i18n::tr, plots::caption_width, theme::*};
use eframe::egui::*;
use wl_studio::heat::{Assembly, Output};

const COLORS: [Color32; 5] = [
    rgb(0xd9e5ee),
    COPPER,
    rgb(0x95e4d5),
    rgb(0x207e89),
    rgb(0x334f67),
];

pub(super) fn name(region: u8) -> &'static str {
    match region {
        0 => "窗口填充",
        1 => "铜箔",
        2 => "匝间绝缘",
        3 => "层间绝缘",
        4 => "磁芯",
        _ => "—",
    }
}

fn index(axis: &[f64], pos: f64) -> usize {
    axis.partition_point(|&x| x <= pos).clamp(1, axis.len() - 1) - 1
}

// Group neighbouring cells of the same material and winding identity. The
// width of an insulation layer should not depend on the skin-depth refinement.
#[derive(Clone, Copy)]
struct Band {
    lo: f64,
    hi: f64,
    material: u8,
    foil: Option<usize>,
}

fn bands(o: &Output, a: &Assembly, j: usize) -> Vec<Band> {
    let nx = o.x_mm.len() - 1;
    let start = j * nx;
    let mut row = Vec::new();
    let mut i = 0;
    while i < nx {
        let material = a.region[start + i];
        let foil = o.turn[start + i];
        let lo = o.x_mm[i];
        i += 1;
        while i < nx && a.region[start + i] == material && o.turn[start + i] == foil {
            i += 1;
        }
        row.push(Band {
            lo,
            hi: o.x_mm[i],
            material,
            foil,
        });
    }
    row
}

fn section(p: &Painter, r: Rect, o: &Output, a: &Assembly) -> [f64; 5] {
    let nx = o.x_mm.len() - 1;
    let w = o.x_mm[nx];
    let h = *o.y_mm.last().unwrap();
    let mut areas = [0.; 5];
    let mut j = 0;
    // Merge identical rows as well. A refined 50,000-cell solution typically
    // needs only a few dozen rectangles, each with its exact physical area.
    while j < o.y_mm.len() - 1 {
        let first = j;
        let row = &a.region[j * nx..(j + 1) * nx];
        j += 1;
        while j < o.y_mm.len() - 1 && *row == a.region[j * nx..(j + 1) * nx] {
            j += 1;
        }
        let (y0, y1) = (o.y_mm[first], o.y_mm[j]);
        let at = |x: f64, y: f64| r.lerp_inside(vec2((y / h) as f32, (x / w) as f32));
        for b in bands(o, a, first) {
            let m = b.material as usize;
            areas[m] += (b.hi - b.lo) * (y1 - y0);
            let rect = Rect::from_min_max(at(b.lo, y0), at(b.hi, y1));
            p.rect_filled(rect, 0, COLORS[m]);
        }
    }
    inside(p, r, NAVY);
    areas
}

fn head(p: &Painter, r: Rect, o: &Output, a: &Assembly, b: Band, x: f64, y: f64) {
    p.rect_filled(r, 0, BG);
    line(p, r.left_bottom(), r.right_bottom(), BORDER);
    let m = b.material as usize;
    let narrow = r.height() > 40.;
    let top = if narrow { r.top() + 13. } else { r.center().y };
    let mut title = tr(name(b.material));
    if let Some(t) = b.foil {
        title.push_str(&format!("   {}  ·  #{}", turn_name(o, t), t + 1));
    }
    p.rect_filled(
        Rect::from_center_size(pos2(r.left() + 17., top), Vec2::splat(11.)),
        1,
        COLORS[m],
    );
    label(
        p,
        pos2(r.left() + 28., top),
        Align2::LEFT_CENTER,
        &title,
        13.5,
        INK,
    );
    let coords = format!("x {}    y {} mm", number(x, 3), number(y, 3));
    label(
        p,
        pos2(r.right() - 14., top),
        Align2::RIGHT_CENTER,
        &coords,
        12.5,
        MUTED,
    );
    let mut props = format!("k   {} W/(m·K)", number(a.k_w_mk[m], 3));
    if let Some(cv) = a.capacity_j_m3k {
        props.push_str(&format!(
            "        ρc   {} MJ/(m³·K)",
            number(cv[m] * 1e-6, 3)
        ));
    }
    let at = if narrow {
        pos2(r.left() + 14., r.bottom() - 12.)
    } else {
        pos2(r.left() + 50. + caption_width(p, &title, 13.5), top)
    };
    label(p, at, Align2::LEFT_CENTER, props, 12.5, INK);
}

fn detail(p: &Painter, r: Rect, o: &Output, row: &[Band], probe: f64, [lo, hi]: [f64; 2]) {
    let at = |x: f64| lerp(r.x_range(), ((x - lo) / (hi - lo)) as f32);
    for b in row.iter().filter(|b| b.hi > lo && b.lo < hi) {
        let rect = Rect::from_x_y_ranges(at(b.lo.max(lo))..=at(b.hi.min(hi)), r.y_range());
        p.rect_filled(rect, 0, COLORS[b.material as usize]);
        let text = b
            .foil
            .map_or_else(|| tr(name(b.material)), |t| turn_name(o, t));
        let width = format!("{} mm", number(b.hi - b.lo, 3));
        let ink = if matches!(b.material, 0 | 2) {
            INK
        } else {
            WHITE
        };
        let title = caption_width(p, &text, 13.) + 7. < rect.width();
        let size = b.lo >= lo
            && b.hi <= hi
            && r.height() > 45.
            && caption_width(p, &width, 12.) + 7. < rect.width();
        if title {
            label(
                p,
                rect.center() - vec2(0., if size { 9. } else { 0. }),
                Align2::CENTER_CENTER,
                &text,
                13.,
                ink,
            );
        }
        if size {
            label(
                p,
                rect.center() + vec2(0., if title { 9. } else { 0. }),
                Align2::CENTER_CENTER,
                width,
                12.,
                ink,
            );
        }
    }
    inside(p, r, NAVY);
    let n = (r.width() / 97.).clamp(2., 8.) as usize;
    for i in 0..=n {
        let x = lo + (hi - lo) * i as f64 / n as f64;
        let tick = pos2(at(x), r.bottom());
        line(p, tick, tick + vec2(0., 4.), MUTED);
        label(
            p,
            tick + vec2(0., 14.),
            Align2::CENTER_CENTER,
            number(x, 3),
            12.,
            MUTED,
        );
    }
    let tick = pos2(at(probe), r.top());
    p.add(Shape::convex_polygon(
        vec![tick, tick + vec2(-5., -6.), tick + vec2(5., -6.)],
        NAVY,
        Stroke::NONE,
    ));
    let foot = pos2(tick.x, r.bottom());
    p.add(Shape::convex_polygon(
        vec![foot, foot + vec2(-5., 6.), foot + vec2(5., 6.)],
        NAVY,
        Stroke::NONE,
    ));
}

// The small layout retains all material keys and moves their properties to
// the probe above. On wide/tall workbenches the legend doubles as an area audit.
fn legend(p: &Painter, r: Rect, a: &Assembly, areas: [f64; 5], active: u8) {
    let order = [4, 1, 2, 3, 0];
    let chip = |m: usize, pt: Pos2| {
        p.rect_filled(Rect::from_center_size(pt, Vec2::splat(10.)), 1, COLORS[m]);
        label(
            p,
            pt + vec2(10., 0.),
            Align2::LEFT_CENTER,
            name(m as u8),
            12.5,
            INK,
        );
    };
    line(p, r.left_top(), r.right_top(), BORDER);
    if r.height() < 110. {
        let widths = order.map(|id| caption_width(p, name(id), 12.5) + 16.);
        let gap = (r.width() - widths.iter().sum::<f32>()) / 6.;
        let mut left = r.left();
        for (m, w) in order.into_iter().zip(widths) {
            left += gap;
            chip(m as usize, pos2(left + 5., r.center().y));
            left += w;
        }
        return;
    }
    let height = r.height() / 6.;
    let at = |i: usize, f: f32| {
        pos2(
            lerp(r.x_range(), f) - 13.,
            r.top() + (i as f32 + 0.5) * height,
        )
    };
    let narrow = r.width() < 540.;
    let capacity = a.capacity_j_m3k.is_some();
    let fractions = match (narrow, capacity) {
        (false, true) => [0.35, 0.57, 0.78, 1.],
        (false, false) => [0.43, 0.74, 1., 1.],
        (true, true) => [0.5, 0., 0.73, 1.],
        (true, false) => [0.6, 0., 1., 1.],
    };
    p.rect_filled(r.with_max_y(r.top() + height), 0, BG);
    label(
        p,
        pos2(r.left() + 14., at(0, 0.).y),
        Align2::LEFT_CENTER,
        "材料区",
        12.5,
        MUTED,
    );
    let row = |i: usize, data: [String; 4]| {
        for (v, f) in data.into_iter().zip(fractions) {
            if f > 0. && !v.is_empty() {
                label(
                    p,
                    at(i, f),
                    Align2::RIGHT_CENTER,
                    v,
                    12.5,
                    if i == 0 { MUTED } else { INK },
                );
            }
        }
    };
    row(
        0,
        [
            "面积 mm²".into(),
            "面积占比".into(),
            "k   W/(m·K)".into(),
            if capacity {
                "ρc   MJ/(m³·K)".into()
            } else {
                String::new()
            },
        ],
    );
    let sum = areas.iter().sum::<f64>();
    for (i, m) in order.into_iter().enumerate() {
        let i = i + 1;
        let rect = r
            .with_min_y(r.top() + i as f32 * height)
            .with_max_y(r.top() + (i + 1) as f32 * height);
        if m == active {
            p.rect_filled(rect, 0, MINT);
        }
        line(p, rect.left_top(), rect.right_top(), BAR);
        let j = m as usize;
        chip(j, pos2(r.left() + 19., rect.center().y));
        let pct = areas[j] / sum;
        if !narrow {
            let end = at(i, fractions[1]) - vec2(55., 0.);
            let sz = vec2(r.width() * (fractions[1] - fractions[0]) - 72., 6.);
            let rail = Rect::from_min_size(end - vec2(sz.x, 3.), sz);
            p.rect_filled(rail, 1, BAR);
            p.rect_filled(
                rail.with_max_x(rail.left() + sz.x * pct as f32),
                1,
                COLORS[j],
            );
        }
        row(
            i,
            [
                number(areas[j], 2),
                format!("{:.2}%", 100. * pct),
                number(a.k_w_mk[j], 3),
                a.capacity_j_m3k
                    .map_or_else(String::new, |cv| number(cv[j] * 1e-6, 3)),
            ],
        );
    }
}

pub(super) fn show(ui: &mut Ui, area: Rect, o: &Output) {
    let p = ui.painter_at(area);
    let Some(a) = &o.assembly else {
        return;
    };
    if area.width() < 425. || area.height() < 310. {
        crate::plots::empty(&p, area, "请加大视图区");
        return;
    }
    let w = *o.x_mm.last().unwrap();
    let h = *o.y_mm.last().unwrap();
    let top = area.with_max_y(area.top() + if area.width() < 710. { 48. } else { 34. });
    let table_h = if area.height() >= 505. {
        (area.height() * 0.245).clamp(125., 183.)
    } else {
        36.
    };
    let table = area.with_min_y(area.bottom() - table_h);
    let bar = Rect::from_min_max(
        pos2(
            area.left() + 33.,
            table.top() - (area.height() * 0.115).clamp(34., 83.) - 30.,
        ),
        pos2(area.right() - 33., table.top() - 30.),
    );
    let title = area.with_min_y(bar.top() - 39.).with_max_y(bar.top() - 8.);
    let bounds = Rect::from_min_max(
        top.left_bottom() + vec2(61., 22.),
        title.right_top() - vec2(29., 27.),
    );
    let aspect = vec2(h as f32, w as f32);
    let rect = Rect::from_center_size(
        bounds.center(),
        aspect * (bounds.width() / aspect.x).min(bounds.height() / aspect.y),
    );

    let id = ui
        .id()
        .with(("pinned-section", w.to_bits(), h.to_bits(), o.primary.len()));
    let field = ui
        .interact(rect, ui.id().with("material-map"), Sense::click())
        .on_hover_cursor(CursorIcon::Crosshair);
    let hovered = field.hover_pos().map(|pt| {
        [
            w * f64::from((pt.y - rect.top()) / rect.height()),
            h * f64::from((pt.x - rect.left()) / rect.width()),
        ]
    });
    let mut pinned = ui.data(|d| d.get_temp::<Option<[f64; 2]>>(id).flatten());
    if field.clicked() {
        pinned = if pinned.is_some() { None } else { hovered };
        ui.data_mut(|d| d.insert_temp(id, pinned));
    }
    let [center, y] = pinned.or(hovered).unwrap_or([w * 0.5, h * 0.5]);
    let row = bands(o, a, index(&o.y_mm, y));
    let mid = row.partition_point(|b| b.hi <= center).min(row.len() - 1);
    let slice = &row[mid.saturating_sub(5)..(mid + 6).min(row.len())];
    let (mut lo, mut hi) = (slice[0].lo, slice.last().unwrap().hi);
    // Keep a thin gap under the map probe at least five points wide.
    // Cropping its neighbours preserves the scale across the whole strip.
    if matches!(row[mid].material, 2 | 3) {
        let half = (row[mid].hi - row[mid].lo) * f64::from(bar.width()) / 10.;
        lo = lo.max(center - half);
        hi = hi.min(center + half);
    }
    let x = ui
        .interact(bar, ui.id().with("material-detail"), Sense::hover())
        .on_hover_cursor(CursorIcon::Crosshair)
        .hover_pos()
        .map_or(center, |pt| {
            lo + (hi - lo) * f64::from((pt.x - bar.left()) / bar.width())
        });
    let b = slice[slice.partition_point(|b| b.hi <= x).min(slice.len() - 1)];
    p.rect_filled(area, 0, WHITE);
    head(&p, top, o, a, b, x, y);
    let areas = section(&p, rect, o, a);
    axes(&p, rect, w, h);
    let point = |u: f64| rect.lerp_inside(vec2((y / h) as f32, (u / w) as f32));
    let dot = point(x);
    let (start, end) = (point(lo), point(hi));
    p.add(Shape::dashed_line(
        &[point(0.), point(w)],
        (1., WHITE),
        4.,
        4.,
    ));
    for (stroke, color) in [(3.5, WHITE), (1.5, NAVY)] {
        p.line_segment([start, end], (stroke, color));
        for pt in [start, end] {
            p.line_segment([pt - vec2(5., 0.), pt + vec2(5., 0.)], (stroke, color));
        }
    }
    p.circle(dot, 4., WHITE, (1.8, NAVY));
    p.rect_filled(title, 0, BG);
    let before = title.left_center() + vec2(14., 0.);
    let focus = if area.width() > 530. {
        format!("{}   ·   y {} mm", tr("沿 x 放大"), number(y, 2))
    } else {
        tr("沿 x 放大")
    };
    label(&p, before, Align2::LEFT_CENTER, focus, 13., INK);
    let lock = if pinned.is_some() {
        "剖面已固定"
    } else {
        "点击固定剖面"
    };
    label(
        &p,
        title.right_center() - vec2(14., 0.),
        Align2::RIGHT_CENTER,
        lock,
        12.,
        TEAL,
    );
    label(
        &p,
        title.center(),
        Align2::CENTER_CENTER,
        format!("Δx   {} mm", number(b.hi - b.lo, 3)),
        13.,
        INK,
    );
    ui.interact(title, ui.id().with("material-help"), Sense::hover())
        .on_hover_text(tr(
            "点击截面固定探针，再次点击解除。下图沿 x 展开所选位置附近的材料，宽度按实际比例绘制。",
        ));
    detail(&p, bar, o, slice, x, [lo, hi]);
    legend(&p, table, a, areas, b.material);
    ui.interact(table, ui.id().with("material-area"), Sense::hover())
        .on_hover_text(tr("截面面积按各单元的真实尺寸求和。ρc 表示材料体积热容。"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{self, Language};
    use wl_studio::heat::CoreStats;

    fn field() -> Output {
        // Explicitly split copper and the layer gap. Two central rows have
        // identical materials, but cover quite different physical areas.
        let x_mm = vec![
            0., 1., 1.5, 2., 2.1, 2.14, 3., 3.5, 4., 4.99, 5.01, 8., 8.5, 9., 10.,
        ];
        let y_mm = vec![0., 1., 3., 7., 36., 39., 40.];
        let mut region = vec![];
        let mut turn = vec![];
        for j in 0..6 {
            for (i, m) in [4, 0, 1, 1, 3, 3, 1, 1, 1, 2, 1, 0, 0, 4]
                .into_iter()
                .enumerate()
            {
                let key = match j {
                    0 | 5 => 4,
                    1 | 4 if m != 4 => 0,
                    _ => m,
                };
                region.push(key);
                turn.push((key == 1).then_some(match i {
                    2 | 3 => 0,
                    10 => 2,
                    _ => 1,
                }));
            }
        }
        Output {
            assembly: Some(Assembly {
                local: None,
                region,
                thickness_mm: 1.,
                core_w: 2.,
                peak_mt: 110.,
                k_w_mk: [1., 385., 0.2, 0.65, 4.],
                capacity_j_m3k: Some([1e6, 3.45e6, 1.7e6, 2e6, 3.1e6]),
                core: CoreStats::default(),
            }),
            x_mm,
            y_mm,
            primary: vec![true, false, false],
            turn,
            settings: Default::default(),
            temperature_c: vec![],
            source_w_cm3: vec![],
            ambient_c: 25.,
            turn_loss_w: vec![],
            turn_mean_c: vec![],
            turn_peak_c: vec![],
            peak_c: 0.,
            peak_x_mm: 0.,
            peak_y_mm: 0.,
            peak_turn: 1,
            copper_mean_c: 0.,
            source_w: 0.,
            outward_w: [0.; 4],
            balance_w: 0.,
            storage_w: None,
            stored_j: None,
        }
    }

    #[test]
    fn material_readouts_fit_and_pin_on_a_graded_cross_section() {
        let ctx = Context::default();
        setup(&ctx);
        typography(&ctx, 14);
        let old = i18n::current();
        for lang in [Language::English, Language::Chinese] {
            i18n::set(lang);
            for (width, height) in [
                (425., 310.),
                (475., 360.),
                (425., 505.),
                (500., 505.),
                (540., 540.),
                (541., 540.),
                (710., 550.),
                (860., 730.),
            ] {
                let mut o = field();
                if width == 540. || width == 475. {
                    o.assembly.as_mut().unwrap().capacity_j_m3k = None;
                }
                let r = Rect::from_min_size(Pos2::ZERO, vec2(width, height));
                let mut core = Pos2::ZERO;
                let mut foil = Pos2::ZERO;
                for step in 0..=4 {
                    let mut events = vec![Event::PointerGone];
                    if step == 1 {
                        events = vec![Event::PointerMoved(foil)];
                    } else if step == 2 || step == 4 {
                        events = vec![Event::PointerMoved(core)];
                        events.extend([true, false].map(|pressed| Event::PointerButton {
                            pos: core,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        }));
                    }
                    let output = ctx.run(
                        RawInput {
                            screen_rect: Some(r),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default()
                                .frame(Frame::NONE)
                                .show(ctx, |ui| show(ui, r, &o));
                        },
                    );
                    let mut labels = vec![];
                    for clipped in output.shapes {
                        match clipped.shape {
                            Shape::Rect(s)
                                if s.fill == COLORS[4]
                                    && s.rect.height() > 24.
                                    && s.rect.top() < height * 0.55 =>
                            {
                                core = s.rect.center();
                            }
                            Shape::Rect(s)
                                if s.fill == COPPER
                                    && s.rect.height() > 24.
                                    && s.rect.width() > 35. =>
                            {
                                foil = s.rect.center();
                            }
                            Shape::Rect(s) if s.fill == COLORS[2] && s.rect.height() > 24. => {
                                assert!(s.rect.width() >= 4.99);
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
                                assert!(
                                    r.contains_rect(bounds),
                                    "{s} at {bounds:?} clipped in {r:?}"
                                );
                                for (other, prev) in &labels {
                                    assert!(
                                        !bounds.intersects(*prev),
                                        "{s} ({bounds:?}) overlaps {other} ({prev:?}) in {r:?}"
                                    );
                                }
                                labels.push((s.to_owned(), bounds));
                            }
                            _ => {}
                        }
                    }
                    assert_ne!(core, Pos2::ZERO);
                    let has = |v: &str| labels.iter().any(|(s, _)| s.contains(v));
                    for m in 0..5 {
                        assert!(has(&tr(name(m))));
                    }
                    assert_eq!(
                        has("ρc"),
                        o.assembly.as_ref().unwrap().capacity_j_m3k.is_some()
                    );
                    if step == 0 {
                        assert!(has("0.200 W/(m·K)"));
                        assert!(has("0.020 mm"));
                        if height >= 505. {
                            assert!(has("96.00") && has("0.66") && has("29.70"), "{labels:?}");
                        }
                    } else if step == 1 {
                        assert!(
                            has("385.000 W/(m·K)") && has("S2  ·  #3") && has("2.990 mm"),
                            "{labels:?}"
                        );
                    } else if step == 3 {
                        assert!(has(&tr("剖面已固定")) && has("4.000 W/(m·K)"), "{labels:?}");
                    }
                }
            }
        }
        i18n::set(old);
    }
}
