//! Editable core cross-section, cell-constant |B| and contours of nodal Az.
use crate::{
    design::Grade,
    plots::{caption_width, flux_color},
    theme::*,
    workbench::{band, input, row},
    Studio,
};
use eframe::egui::*;
use std::fmt::Write;
use wl_studio::core_fem::Output;

pub fn csv(field: &Output) -> String {
    let mut data=String::from("source,element,region,x0_mm,y0_mm,Az0_Wb_m,x1_mm,y1_mm,Az1_Wb_m,x2_mm,y2_mm,Az2_Wb_m,Bx_mT,By_mT,B_mT,H_A_m\n");
    for (index, t) in field.cells.iter().enumerate() {
        write!(
            data,
            "simulation,{index},{}",
            if t.air { "air" } else { "N87" }
        )
        .unwrap();
        for i in t.ids {
            let [x, y] = field.points_mm[i];
            write!(data, ",{x},{y},{}", field.az_wb_m[i]).unwrap();
        }
        writeln!(
            data,
            ",{},{},{},{}",
            t.b_mt[0],
            t.b_mt[1],
            t.magnitude(),
            t.h_a_m
        )
        .unwrap();
    }
    data
}
pub(crate) fn profile_inputs(ui: &mut Ui, d: &mut crate::design::Design) {
    let g = &mut d.geometry;
    let topo = spot(ui, ui.available_width(), 42.);
    let mut buttons = ui.new_child(
        UiBuilder::new()
            .max_rect(topo.shrink2(vec2(12., 4.)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    buttons.spacing_mut().item_spacing.x = 6.;
    buttons.selectable_value(&mut g.toroid, false, crate::i18n::tr("圆角矩形"));
    if buttons
        .selectable_value(&mut g.toroid, true, crate::i18n::tr("环形磁芯"))
        .changed()
    {
        g.gap_mm = 0.;
    }
    band(ui, "截面尺寸");
    if g.toroid {
        input(ui, "内径", &mut g.diameter_mm, "mm", 1.0..=5000., 0.25);
    } else {
        input(ui, "窗口宽度", &mut d.width, "mm", 1.0..=5000., 0.1);
        input(ui, "窗口高度", &mut d.height, "mm", 1.0..=5000., 0.1);
        input(ui, "内圆角半径", &mut g.radius_mm, "mm", 0.1..=2500., 0.1);
        input(ui, "磁芯气隙", &mut g.gap_mm, "mm", 0.0..=1000., 0.01);
    }
    input(ui, "磁芯壁厚", &mut g.wall_mm, "mm", 0.1..=5000., 0.1);
    input(ui, "有效截面积", &mut d.area, "mm²", 1.0..=1e6, 10.);
    row(ui, "等效叠厚", &format!("{:.2} mm", d.area / g.wall_mm));
    input(ui, "磁芯网格步长", &mut g.mesh_mm, "mm", 0.01..=100., 0.05);
}
impl Studio {
    pub fn magnetic_field(&self) -> Option<&Result<Output, String>> {
        self.result
            .as_ref()
            .filter(|r| r.study.design == self.doc.design)
            .map(|r| &r.core)
    }
    pub fn magnetic_inspector(&mut self, ui: &mut Ui) {
        let prev = self.doc.design;
        ScrollArea::vertical()
            .id_salt("core-editor")
            .show(ui, |ui| {
                let d = &mut self.doc.design;
                profile_inputs(ui, d);
                band(ui, "材料与励磁");
                let line = spot(ui, ui.available_width(), 32.);
                label(
                    ui.painter(),
                    line.left_center() + vec2(13., 0.),
                    Align2::LEFT_CENTER,
                    "材料牌号",
                    13.5,
                    MUTED,
                );
                let mut grades = ui.new_child(
                    UiBuilder::new()
                        .max_rect(line.shrink2(vec2(12., 2.)))
                        .layout(Layout::right_to_left(Align::Center)),
                );
                grades.spacing_mut().item_spacing.x = 5.;
                grades.selectable_value(&mut d.grade, Grade::N97, "N97");
                grades.selectable_value(&mut d.grade, Grade::N87, "N87");
                input(ui, "原边匝数", &mut d.np, "匝", 1..=1000, 0.1);
                input(ui, "方波幅值", &mut d.vin, "V", 1.0..=1e6, 1.);
                input(ui, "开关频率", &mut d.khz, "kHz", 0.001..=1e4, 0.1);
                band(ui, "峰值磁通工作点");
                if let Some(Ok(f)) = self.magnetic_field() {
                    row(ui, "平均磁通密度", &format!("{:.2} mT", f.mean_mt));
                    row(ui, "磁芯最大值", &format!("{:.2} mT", f.max_core_mt));
                    row(ui, "磁动势", &format!("{:.4} A·匝", f.mmf_at));
                    row(ui, "励磁电流", &format!("{:.5} A", f.magnetizing_a));
                    row(ui, "割线励磁电感", &format!("{:.3} mH", f.secant_mh));
                    row(ui, "磁场储能", &format!("{:.4} mJ", f.stored_mj));
                } else {
                    let rect = spot(ui, ui.available_width(), 40.);
                    label(
                        ui.painter(),
                        rect.left_center() + vec2(13., 0.),
                        Align2::LEFT_CENTER,
                        if self.worker.is_some() {
                            "求解中…"
                        } else if self.magnetic_field().is_some() {
                            "磁芯场不可用"
                        } else {
                            "按 F5 更新磁芯场"
                        },
                        13.,
                        WARN,
                    );
                }
            });
        self.changed(prev, ui.input(|i| i.pointer.primary_down()));
    }

    pub fn magnetic_view(&self, ui: &mut Ui, area: Rect) {
        let p = ui.painter_at(area);
        let input = self.doc.design.core_input();
        let ([width, height], radius) = input.dimensions();
        let g = input.geometry;
        let outer_x = width + 2. * g.wall_mm;
        let outer_y = height + 2. * g.wall_mm;
        let wide = area.width() > 590.;
        let side = if wide { 108. } else { 68. };
        let bounds = Rect::from_min_max(area.min + vec2(47., 50.), area.max - vec2(side, 52.));
        let scale = (bounds.width() / outer_y as f32).min(bounds.height() / outer_x as f32);
        if !(scale.is_finite()
            && scale > 0.
            && radius > 0.
            && g.wall_mm > 0.
            && width > 0.
            && height > 0.)
        {
            crate::plots::empty(&p, area, "请检查磁芯尺寸，或扩大视图区");
            return;
        }
        // Match the winding view: window height on screen X, width on screen Y.
        let project = |[x, y]: [f64; 2]| bounds.center() + vec2(y as f32, -(x as f32)) * scale;
        let outer = Rect::from_center_size(
            bounds.center(),
            vec2(outer_y as f32, outer_x as f32) * scale,
        );
        let inner =
            Rect::from_center_size(bounds.center(), vec2(height as f32, width as f32) * scale);
        let field = self.magnetic_field();
        let windings = self.core_windings && !g.toroid && self.doc.design.check().is_ok();
        let mut probe = None;
        let top = area.left_top() + vec2(15., 15.);
        if let Some(Ok(f)) = field {
            let status = if wide {
                format!(
                    "N87    ·    {} 个三角形    ·    Newton {} 次    ·    残差 {:.2e} A",
                    f.cells.len(),
                    f.iterations,
                    f.residual_a
                )
            } else {
                format!(
                    "N87    ·    {} 个三角形    ·    Newton {} 次",
                    f.cells.len(),
                    f.iterations
                )
            };
            label(&p, top, Align2::LEFT_CENTER, status, 13., MUTED);
            let pts: Vec<_> = f.points_mm.iter().copied().map(project).collect();
            let max = f.max_core_mt;
            let mut mesh = Mesh::default();
            let mut overlay = Vec::new();
            let mut contours = Vec::new();
            let hover = ui
                .ctx()
                .pointer_hover_pos()
                .filter(|pt| outer.contains(*pt));
            let delta = f.flux_wb * 1000. / f.depth_mm;
            for (index, cell) in f.cells.iter().enumerate() {
                let tri = cell.ids.map(|i| pts[i]);
                let start = mesh.vertices.len() as u32;
                let color = if cell.air {
                    rgb(0xe6eef4)
                } else {
                    flux_color((cell.magnitude() / max) as f32)
                };
                for pt in tri {
                    mesh.colored_vertex(pt, color);
                }
                mesh.add_triangle(start, start + 1, start + 2);
                if self.core_mesh {
                    overlay.push(Shape::closed_line(
                        tri.to_vec(),
                        Stroke::new(0.47, Color32::from_black_alpha(115)),
                    ));
                }
                if self.core_lines {
                    let values = cell.ids.map(|i| f.az_wb_m[i] / delta);
                    isolines(tri, values, &mut contours);
                }
                if let Some(pt) = hover {
                    if (0..3).all(|i| {
                        let a = tri[i];
                        let b = tri[(i + 1) % 3];
                        (b.x - a.x) * (pt.y - a.y) >= (b.y - a.y) * (pt.x - a.x)
                    }) {
                        probe = Some((pt, index, cell));
                    }
                }
            }
            p.add(Shape::mesh(mesh));
            p.extend(overlay);
            p.extend(contours);
            legend(&p, area, bounds, max, wide);
        } else {
            let text = if self.doc.design.grade == Grade::N97 {
                "N97 仅有厂商数据，需选 N87 求解磁芯场"
            } else if let Some(Err(e)) = field {
                e.as_str()
            } else if self.worker.is_some() {
                "正在生成网格并求解…"
            } else if !self.error.is_empty() {
                &self.error
            } else {
                "尺寸预览    ·    按 F5 更新磁芯场"
            };
            let preview = match input.mesh() {
                Ok(m) => m,
                Err(e) => {
                    crate::plots::empty(&p, area, &e);
                    return;
                }
            };
            label(&p, top, Align2::LEFT_CENTER, text, 13., WARN);
            let mut triangles = Mesh::default();
            for pt in preview.points {
                triangles.colored_vertex(project(pt.map(|x| x * 1000.)), rgb(0x657f93));
            }
            let mut lines = vec![];
            for face in preview.cells {
                let [i, j, k] = face.ids.map(|v| v as u32);
                if !face.air {
                    triangles.add_triangle(i, j, k);
                }
                if self.core_mesh {
                    lines.push(Shape::closed_line(
                        face.ids.map(|v| triangles.vertices[v].pos).to_vec(),
                        Stroke::new(0.52, Color32::from_black_alpha(102)),
                    ));
                }
            }
            p.add(Shape::mesh(triangles));
            p.extend(lines);
        }
        if windings {
            crate::plots::layers(&p, inner, self.doc.design);
        }
        if outer.width() > 72. && outer.height() > 42. {
            let a = outer.left_top() - vec2(0., 8.);
            let b = outer.right_top() - vec2(0., 8.);
            dimension(&p, a, b, format!("{outer_y:.1} mm"));
            let left = outer.left_center() - vec2(10., 0.);
            for pt in [outer.left_bottom(), outer.left_top()] {
                line(&p, left, pt - vec2(10., 0.), MUTED);
                line(&p, pt - vec2(14., 0.), pt - vec2(4., 0.), MUTED);
            }
            label(
                &p,
                left - vec2(5., 0.),
                Align2::RIGHT_CENTER,
                format!("{outer_x:.1}"),
                12.,
                MUTED,
            );
            if !windings && inner.width() > 80. && inner.height() > 27. {
                let text = if g.toroid {
                    format!("内径  {:.1} mm", g.diameter_mm)
                } else {
                    format!("窗口   {height:.1} × {width:.1} mm")
                };
                if inner.width() >= caption_width(&p, &text, 13.) + 12. {
                    label(&p, inner.center(), Align2::CENTER_CENTER, text, 13., INK);
                }
            }
        }
        let bottom = area.center_bottom() - vec2(0., 17.);
        if let Some(margin) = self
            .doc
            .design
            .stack()
            .clearance(&input)
            .filter(|m| windings && *m < -1e-9)
        {
            label(
                &p,
                bottom,
                Align2::CENTER_CENTER,
                format!("绕组与内圆角干涉 {:.3} mm", -margin),
                13.,
                WARN,
            );
        } else if let Some(Ok(f)) = field {
            let mut caption = format!("磁通   {:.3} mWb      ·      Bmax   {:.2} mT      ·      励磁电流   {:.4} A      ·      磁通约束边界",f.flux_wb*1000.,f.max_core_mt,f.magnetizing_a);
            if caption_width(&p, &caption, 13.) > area.width() - 28. {
                caption = format!(
                    "磁通   {:.3} mWb     ·     励磁电流   {:.4} A",
                    f.flux_wb * 1000.,
                    f.magnetizing_a
                );
            }
            label(&p, bottom, Align2::CENTER_CENTER, caption, 13., INK);
        } else {
            label(
                &p,
                bottom,
                Align2::CENTER_CENTER,
                "尺寸单位 mm    ·    等效叠厚 = 截面积 / 壁厚",
                12.,
                MUTED,
            );
        }
        if let Some((pt, index, cell)) = probe {
            p.circle_stroke(pt, 4., (1.6, WHITE));
            let text = format!(
                "{}  #{index}    {:.3} mT     {:.2} A/m",
                if cell.air { "气隙" } else { "N87" },
                cell.magnitude(),
                cell.h_a_m
            );
            let r = Rect::from_min_size(
                pos2((pt.x + 9.).min(area.right() - 272.), pt.y - 32.),
                vec2(268., 26.),
            );
            p.rect_filled(r, 4, NAVY);
            label(&p, r.center(), Align2::CENTER_CENTER, text, 13., WHITE);
        }
    }
}
fn dimension(p: &Painter, a: Pos2, b: Pos2, text: String) {
    line(p, a, b, MUTED);
    for pt in [a, b] {
        line(p, pt - vec2(0., 4.), pt + vec2(0., 6.), MUTED);
    }
    label(
        p,
        a.lerp(b, 0.5) - vec2(0., 3.),
        Align2::CENTER_BOTTOM,
        text,
        12.,
        BLUE,
    );
}
fn legend(p: &Painter, area: Rect, bounds: Rect, max: f64, wide: bool) {
    let center = pos2(
        area.right() - if wide { 76. } else { 53. },
        bounds.center().y,
    );
    let bar = Rect::from_center_size(center, vec2(13., bounds.height().min(268.)));
    for i in 0..128 {
        let y = i as f32 / 128.;
        p.rect_filled(
            Rect::from_min_size(
                bar.lerp_inside(vec2(0., y)),
                vec2(13., bar.height() / 128. + 0.8),
            ),
            0,
            flux_color(1. - y),
        );
    }
    label(
        p,
        bar.center_top() + vec2(10., -16.),
        Align2::CENTER_CENTER,
        "|B|   mT",
        12.,
        INK,
    );
    let count = if bar.height() < 120. { 2 } else { 5 };
    for i in 0..=count {
        let v = i as f32 / count as f32;
        label(
            p,
            bar.lerp_inside(vec2(1., 1. - v)) + vec2(7., 0.),
            Align2::LEFT_CENTER,
            format!("{:.1}", max * f64::from(v)),
            12.,
            MUTED,
        );
    }
}
// Linear Az is continuous across elements. Intersect each contour once per edge.
fn isolines(tri: [Pos2; 3], v: [f64; 3], out: &mut Vec<Shape>) {
    for i in 1..=10 {
        let level = i as f64 / 11.;
        let mut start = None;
        for j in 0..3 {
            let k = (j + 1) % 3;
            if (v[j] > level) != (v[k] > level) {
                let pt = tri[j].lerp(tri[k], ((level - v[j]) / (v[k] - v[j])) as f32);
                if let Some(a) = start {
                    out.push(Shape::line_segment(
                        [a, pt],
                        (0.95, Color32::from_white_alpha(193)),
                    ));
                    break;
                }
                start = Some(pt);
            }
        }
    }
}
