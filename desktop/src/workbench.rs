use crate::{
    design::{Grade, View, VIEWS},
    files::{
        Action::{self, *},
        FILE, RIBBONS,
    },
    model,
    plots::{self, number},
    theme::*,
    Studio,
};
use eframe::egui::*;
use Action::Grid;

fn panel(ui: &mut Ui) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    ui.spacing_mut().button_padding = vec2(6., 3.);
}
fn header(ui: &mut Ui, name: &str, icons: &Icons, button: &str) -> bool {
    let r = spot(ui, ui.available_width(), 35.);
    let p = ui.painter();
    p.rect_filled(r, 0, BG);
    line(p, r.left_bottom(), r.right_bottom(), BORDER);
    label(
        p,
        r.left_center() + vec2(13., 0.),
        Align2::LEFT_CENTER,
        name,
        14.,
        INK,
    );
    if button.is_empty() {
        return false;
    }
    let at = r.right_center() - vec2(17., 0.);
    let hot = ui.interact(
        Rect::from_center_size(at, Vec2::splat(25.)),
        ui.id().with(name),
        Sense::click(),
    );
    icons.draw(p, at, button, 15., if hot.hovered() { TEAL } else { MUTED });
    hot.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
pub(crate) fn band(ui: &mut Ui, title: &str) {
    let r = spot(ui, ui.available_width(), 31.);
    let p = ui.painter();
    p.rect_filled(r, 0, BG);
    line(p, r.left_top(), r.right_top(), BORDER);
    label(
        p,
        r.left_center() + vec2(13., 0.),
        Align2::LEFT_CENTER,
        title,
        13.5,
        INK,
    );
}
pub(crate) fn row(ui: &mut Ui, key: &str, value: &str) {
    let r = spot(ui, ui.available_width(), 30.);
    label(
        ui.painter(),
        r.left_center() + vec2(13., 0.),
        Align2::LEFT_CENTER,
        key,
        13.5,
        MUTED,
    );
    ui.painter().text(
        r.right_center() - vec2(15., 0.),
        Align2::RIGHT_CENTER,
        crate::i18n::tr(value),
        TextStyle::Monospace.resolve(ui.style()),
        INK,
    );
}
pub(crate) fn input<T: emath::Numeric>(
    ui: &mut Ui,
    key: &str,
    x: &mut T,
    unit: &str,
    range: std::ops::RangeInclusive<T>,
    speed: f64,
) {
    let r = spot(ui, ui.available_width(), 31.);
    label(
        ui.painter(),
        r.left_center() + vec2(13., 0.),
        Align2::LEFT_CENTER,
        key,
        13.5,
        MUTED,
    );
    let edit = Rect::from_center_size(r.right_center() - vec2(85., 0.), vec2(80., 24.));
    label(
        ui.painter(),
        r.right_center() - vec2(36., 0.),
        Align2::LEFT_CENTER,
        unit,
        13.,
        MUTED,
    );
    ui.push_id(key, |ui| {
        ui.place(
            edit,
            DragValue::new(x)
                .range(range)
                .speed(speed)
                .max_decimals(if T::INTEGRAL { 0 } else { 3 })
                .clamp_existing_to_range(false),
        );
    });
}
fn tab(ui: &mut Ui, icons: &Icons, icon: &str, txt: &str, w: f32, selected: bool) -> bool {
    let (r, re) = ui.allocate_exact_size(vec2(w, 35.), Sense::click());
    let p = ui.painter();
    if selected || re.hovered() {
        p.rect_filled(r, 0, if selected { WHITE } else { BG });
    }
    if selected {
        p.rect_filled(Rect::from_min_size(r.min, vec2(w, 2.)), 0, TEAL);
    }
    let col = if selected { TEAL } else { MUTED };
    line(p, r.right_top(), r.right_bottom(), BORDER);
    let full = crate::i18n::tr(txt);
    let caption = if crate::i18n::english() {
        match txt {
            "绕组截面" => "Winding",
            "磁芯截面" => "Core",
            "样机对照" => "Tests",
            "DAB 基准" => "DAB",
            "求解过程" => "Details",
            _ => &full,
        }
    } else {
        &full
    };
    let compact = w < 94.;
    let font = FontId::proportional(type_size(p, if compact { 12.5 } else { 13.5 }));
    let galley = p.layout_no_wrap(caption.to_owned(), font, col);
    let width = galley.size().x;
    let re = re.on_hover_cursor(CursorIcon::PointingHand);
    if w < 60. || width + 8. > w {
        icons.draw(p, r.center(), icon, 18., col);
        return re.on_hover_text(full).clicked();
    }
    let gap = if compact { 19. } else { 22. };
    let mut x = r.center().x - width * 0.5;
    if w >= 80. && width + gap + 10. <= w {
        x += gap * 0.5;
        icons.draw(
            p,
            pos2(x - gap + 8., r.center().y),
            icon,
            if compact { 14. } else { 16. },
            col,
        );
    }
    p.galley(pos2(x, r.center().y - galley.size().y * 0.5), galley, col);
    if caption != full {
        re.on_hover_text(full).clicked()
    } else {
        re.clicked()
    }
}

impl Studio {
    pub fn layout(&mut self, ctx: &Context) {
        TopBottomPanel::top("navigation")
            .frame(Frame::NONE.fill(NAVY))
            .exact_height(39.)
            .show(ctx, |ui| {
                panel(ui);
                self.navigation(ui);
            });
        if self.workspace() != Magnetics {
            CentralPanel::default()
                .frame(Frame::NONE.fill(WHITE))
                .show(ctx, |ui| match self.workspace() {
                    Overview => self.overview(ui),
                    Sst => self.show_sst(ui),
                    Circuit if self.doc.operating_view => self.show_operating(ui),
                    Circuit => self.show_circuit(ui),
                    AcLoss => self.show_ac(ui),
                    _ => self.show_tasks(ui),
                });
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape))
            && self.browser.is_none()
            && self.pending.is_none()
            && self.search.is_none()
            && !self.help
            && !ctx.wants_keyboard_input()
            && !Popup::is_any_open(ctx)
        {
            self.perform(self.home.return_to.unwrap_or(Overview), ctx);
            return;
        }
        let width = ctx.screen_rect().width();
        TopBottomPanel::top("commands")
            .frame(Frame::NONE.fill(BG))
            .exact_height(if self.collapsed { 35. } else { 121. })
            .show(ctx, |ui| {
                panel(ui);
                self.menus(ui);
                if !self.collapsed {
                    self.ribbon(ui);
                }
            });
        TopBottomPanel::bottom("status")
            .frame(Frame::NONE.fill(BAR))
            .exact_height(28.)
            .show(ctx, |ui| {
                panel(ui);
                self.status_bar(ui);
            });
        let narrow = width < 1050.;
        let mut center = ctx.available_rect().width();
        if self.left && (!narrow || !self.right) {
            let res = SidePanel::left("tree")
                .frame(frame(WHITE))
                .default_width((width * 0.17).clamp(197., 245.))
                .width_range(175.0..=width * 0.26)
                .show(ctx, |ui| {
                    panel(ui);
                    self.project_tree(ui);
                });
            center -= res.response.rect.width();
        }
        if self.right {
            SidePanel::right("inspector")
                .frame(frame(WHITE))
                .default_width((width * 0.202).clamp(254., 296.))
                .width_range(238.0..=(center - 405.).clamp(240., 409.))
                .show(ctx, |ui| {
                    panel(ui);
                    self.inspector(ui);
                });
        }
        if self.bottom {
            let height = ctx.available_rect().height();
            TopBottomPanel::bottom("plots")
                .frame(frame(WHITE))
                .resizable(true)
                .default_height((height * 0.33).clamp(180., 235.))
                .height_range(160.0..=(height - 184.).max(161.))
                .show(ctx, |ui| {
                    panel(ui);
                    ui.set_min_height(ui.available_height());
                    self.bottom_panel(ui);
                });
        }
        CentralPanel::default().frame(frame(WHITE)).show(ctx, |ui| {
            panel(ui);
            self.viewport(ui);
        });
    }
    fn menus(&mut self, ui: &mut Ui) {
        let r = spot(ui, ui.available_width(), 35.);
        let p = ui.painter();
        p.rect_filled(r, 0, WHITE);
        line(p, r.left_bottom(), r.right_bottom(), BORDER);
        let mut chosen = None;
        {
            let mut menu = ui.new_child(
                UiBuilder::new()
                    .max_rect(Rect::from_min_size(r.min + vec2(14., 4.), vec2(78., 27.)))
                    .layout(Layout::left_to_right(Align::Center)),
            );
            let ui = &mut menu;
            ui.visuals_mut().widgets.inactive.weak_bg_fill = WHITE;
            ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
            ui.menu_button(RichText::new(crate::i18n::tr(" 文件      ")), |ui| {
                ui.set_min_width(166.);
                for &a in FILE {
                    if a == Export {
                        ui.separator();
                    }
                    if ui
                        .add_sized(
                            vec2(166., 28.),
                            Button::new(crate::i18n::tr(a.info().1)).frame(false),
                        )
                        .clicked()
                    {
                        chosen = Some(a);
                        ui.close();
                    }
                }
            });
            self.icons.draw(
                ui.painter(),
                r.left_center() + vec2(68., 0.),
                "chevron-down",
                13.,
                INK,
            );
        }
        let mut x = r.left() + 90.;
        for (i, (txt, _)) in RIBBONS.iter().enumerate() {
            let w = if i == 1 { 94. } else { 66. };
            let rect = Rect::from_min_size(pos2(x, r.top()), vec2(w, r.height()));
            let re = ui
                .interact(rect, ui.id().with(("menu", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if re.clicked() {
                self.ribbon = i;
                self.collapsed = false;
            }
            let sel = i == self.ribbon;
            if sel {
                ui.painter()
                    .line_segment([rect.left_bottom(), rect.right_bottom()], (2., TEAL));
            }
            label(
                ui.painter(),
                rect.center(),
                Align2::CENTER_CENTER,
                txt,
                14.,
                if sel || re.hovered() { TEAL } else { INK },
            );
            x += w;
        }
        let dest = self.home.return_to.unwrap_or(Overview);
        let txt = match dest {
            Circuit => "‹   返回电路",
            AcLoss => "‹   返回交流铜损",
            _ => "‹   工程总览",
        };
        let rect = Rect::from_center_size(pos2(x + 54., r.center().y), vec2(106., 25.));
        if ui
            .put(
                rect,
                Button::new(RichText::new(crate::i18n::tr(txt)).color(TEAL)),
            )
            .on_hover_text("Esc")
            .clicked()
        {
            chosen = Some(dest);
        }
        let at = r.right_center() - vec2(24., 0.);
        self.icons.draw(
            ui.painter(),
            at,
            if self.collapsed {
                "chevron-down"
            } else {
                "chevron-up"
            },
            16.,
            INK,
        );
        if ui
            .interact(
                Rect::from_center_size(at, Vec2::splat(28.)),
                ui.id().with("collapse"),
                Sense::click(),
            )
            .clicked()
        {
            self.collapsed = !self.collapsed;
        }
        self.solve_badge(ui, at - vec2(26., 0.));
        if let Some(a) = chosen {
            self.dispatch(a, ui.ctx());
        }
    }
    fn ribbon(&mut self, ui: &mut Ui) {
        let r = spot(ui, ui.available_width(), 86.);
        let p = ui.painter();
        p.rect_filled(r, 0, BG);
        let actions = RIBBONS[self.ribbon].1;
        let mut x = r.left() + 14.;
        let mut start = x;
        let mut chosen = None;
        let compact = r.width() < 1130.;
        let receipt = self.report.matches(self) && self.report.flash();
        // Budget the whole ribbon before painting. A receipt must never move
        // a tool or push the last action off-screen at the largest font size.
        let button_width = |a: &Action| {
            if a.info().1.chars().count() <= 2 {
                51.
            } else if compact {
                65.
            } else {
                79.
            }
        };
        let separators = if self.ribbon == 0 { 4. * 17. } else { 0. };
        let available = r.width() - 28. - separators;
        let scale = (available / actions.iter().map(button_width).sum::<f32>()).min(1.);
        for (i, &a) in actions.iter().enumerate() {
            let (mut icon, mut txt) = a.info();
            if a == Normal && self.ribbon == 0 {
                txt = "界面字号";
            }
            if a == Run && self.worker.is_some() {
                txt = "求解中";
                icon = "refresh-cw";
            } else if a == Run && receipt {
                (icon, txt) = self.report.receipt();
            }
            let display = match a {
                Run if receipt && txt.chars().count() > 4 => "求解警告",
                Winding if compact => "绕组设计",
                CoreCsv if compact => "磁芯 CSV",
                Collapse if compact => "折叠",
                _ => txt,
            };
            let w = button_width(&a) * scale;
            let rect = Rect::from_min_size(pos2(x, r.top() + 6.), vec2(w - 3., 56.));
            let re = ui
                .interact(rect, ui.id().with(("ribbon", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let hot = re.hovered();
            let active = a == Left && self.left && (!self.right || r.width() >= 1050.)
                || a == Right && self.right
                || a == Bottom && self.bottom
                || a == Explode && self.doc.exploded
                || a == Grid && self.doc.grid
                || a == Mesh && self.mesh
                || self.ribbon == 4
                    && matches!(
                        (a, self.doc.font),
                        (Small, 12) | (Compact, 13) | (Normal, 14) | (Large, 16)
                    );
            if a == Run || hot || active {
                p.rect_filled(
                    rect,
                    4,
                    if a == Run {
                        if self.worker.is_some() {
                            BLUE
                        } else if receipt {
                            self.report.color()
                        } else if hot {
                            rgb(0x00665d)
                        } else {
                            TEAL
                        }
                    } else {
                        MINT
                    },
                );
            }
            let color = match a {
                Run => WHITE,
                Section | Loss | AcLoss => COPPER,
                Material | Field | Wave | Compare | Save | Fit | Circuit => TEAL,
                _ => BLUE,
            };
            self.icons
                .draw(p, rect.center_top() + vec2(0., 16.), icon, 22., color);
            // Fit the actual glyphs. The slot size stays fixed when a solve
            // finishes or the language changes, preserving the click target.
            let font = FontId::proportional(type_size(p, if compact { 12. } else { 13. }));
            let ink = if a == Run { WHITE } else { INK };
            let layout = |name: String| p.layout_no_wrap(name, font.clone(), ink);
            let mut caption = layout(crate::i18n::tr(display));
            if crate::i18n::english() && caption.size().x + 4. > rect.width() {
                let short = match a {
                    Material => "Material",
                    Section => "Winding",
                    Core => "Core",
                    Winding => "Editor",
                    Field => "Field",
                    Loss => "Loss",
                    CoreCsv => "Core CSV",
                    Export => "Export",
                    Samples => "Tests",
                    Operating => "DAB grid",
                    Matrix => "DAB",
                    Monitor => "Details",
                    Pin => "Set A",
                    Restore => "Load A",
                    Normal if self.ribbon == 0 => "Font",
                    Left => "Project",
                    Right => "Inspector",
                    Run if receipt => "Check",
                    _ => &caption.job.text,
                };
                caption = layout(short.to_owned());
            }
            if caption.size().x + 2. <= rect.width() {
                let at = rect.center_bottom() - vec2(0., 14.) - caption.size() * 0.5;
                p.galley(at, caption, ink);
            } else {
                // Keep the full action accessible through its tooltip.
                let mut job = caption.job.as_ref().clone();
                job.wrap = epaint::text::TextWrapping::truncate_at_width(rect.width() - 2.);
                let fit = p.layout_job(job);
                let at = rect.center_bottom() - vec2(0., 14.) - fit.size() * 0.5;
                p.galley(at, fit, ink);
            }
            if re
                .on_hover_text(crate::i18n::tr(if a == Run {
                    "运行求解  F5"
                } else {
                    txt
                }))
                .clicked()
            {
                chosen = Some(a);
            }
            x += w;
            let group = if self.ribbon == 0 {
                match i {
                    2 => "文件",
                    4 => "磁件建模",
                    7 => "电路与仿真",
                    12 => "结果分析",
                    15 => "工作区",
                    _ => "",
                }
            } else if i + 1 == actions.len() {
                RIBBONS[self.ribbon].0
            } else {
                ""
            };
            if !group.is_empty() {
                label(
                    p,
                    pos2((start + x) / 2., r.bottom() - 12.),
                    Align2::CENTER_CENTER,
                    group,
                    12.,
                    MUTED,
                );
                if i + 1 < actions.len() {
                    x += 7.;
                    line(p, pos2(x, r.top() + 6.), pos2(x, r.bottom() - 6.), BORDER);
                    x += 10.;
                    start = x;
                }
            }
        }
        if let Some(a) = chosen {
            if a == Normal && self.ribbon == 0 {
                self.ribbon = 4;
            } else {
                self.dispatch(a, ui.ctx());
            }
        }
    }
    fn status_bar(&mut self, ui: &mut Ui) {
        let r = spot(ui, ui.available_width(), 28.);
        let p = ui.painter();
        let start = r.left_center() + vec2(17., 0.);
        let core = self.doc.view == View::Core
            || (self.doc.view == View::Model
                && (self.camera.field || self.doc.design.geometry.toroid));
        let stale = !self.report.matches(self);
        let color = if stale || !self.error.is_empty() {
            WARN
        } else {
            self.report.color()
        };
        let icon = if color == WARN {
            "circle-alert"
        } else if self.worker.is_some() {
            "cpu"
        } else {
            "circle-check"
        };
        self.icons.draw(p, start, icon, 15., color);
        let text = if !self.error.is_empty() {
            self.error.clone()
        } else if stale {
            if self.worker.is_some() {
                format!("输入已修改，任务 #{:03} 仍在计算原参数", self.report.id)
            } else {
                "输入已修改，按 F5 重新求解".into()
            }
        } else if self.worker.is_some() {
            format!(
                "求解 #{:03}    ·    {}    ·    {}",
                self.report.id,
                self.report.title(),
                self.report.elapsed()
            )
        } else if color == WARN {
            format!(
                "#{:03}    {}    ·    {}",
                self.report.id,
                self.report.title(),
                self.report.summary
            )
        } else if core {
            match self.magnetic_field() {
                Some(Ok(field)) => format!(
                    "就绪     ·     磁芯 FEM     {} 单元     ·     N87     ·     磁通约束边界",
                    field.cells.len()
                ),
                Some(Err(e)) => e.clone(),
                None => "输入已修改，按 F5 重新求解".into(),
            }
        } else if let Some(r) = self.current() {
            format!(
                "就绪     ·     2D FEM     {} 单元     ·     DAB 参考工况     {} kHz     ·     {} kW",
                r.fem.field.len() * 2,
                r.design.khz,
                r.design.kw
            )
        } else {
            "输入已修改，按 F5 重新求解".into()
        };
        label(
            &p.with_clip_rect(Rect::from_min_max(r.min, r.right_bottom() - vec2(150., 0.))),
            start + vec2(16., 0.),
            Align2::LEFT_CENTER,
            text,
            12.5,
            color,
        );
        let mut chosen = None;
        for (i, (a, on)) in [
            (Right, self.right),
            (Bottom, self.bottom),
            (
                Left,
                self.left && (!self.right || ui.ctx().screen_rect().width() >= 1050.),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let pos = r.right_center() - vec2(24. + 27. * i as f32, 0.);
            self.icons
                .draw(p, pos, a.info().0, 15., if on { TEAL } else { MUTED });
            if ui
                .interact(
                    Rect::from_center_size(pos, Vec2::splat(23.)),
                    ui.id().with(("status", a)),
                    Sense::click(),
                )
                .on_hover_text(crate::i18n::tr(a.info().1))
                .clicked()
            {
                chosen = Some(a);
            }
        }
        label(
            p,
            r.right_center() - vec2(101., 0.),
            Align2::RIGHT_CENTER,
            format!("{} px", self.doc.font),
            12.,
            MUTED,
        );
        if let Some(a) = chosen {
            self.dispatch(a, ui.ctx());
        }
    }
    fn project_tree(&mut self, ui: &mut Ui) {
        if header(ui, "工程浏览器", &self.icons, "panel-left") {
            self.left = false;
        }
        if ui.available_height() > 490. {
            TopBottomPanel::bottom("workspace")
                .frame(Frame::NONE)
                .exact_height(231.)
                .show_inside(ui, |ui| {
                    panel(ui);
                    header(ui, "工作区", &self.icons, "");
                    let d = self.doc.design;
                    for (i, (n, v, u)) in [
                        ("变量", "值".into(), "单位"),
                        ("V_in", d.vin.to_string(), "V"),
                        ("V_out", d.vout.to_string(), "V"),
                        ("f_sw", d.khz.to_string(), "kHz"),
                        ("P_ref", d.kw.to_string(), "kW"),
                        (
                            "L_lk",
                            number(self.current().map(|r| r.fem.leakage_uh), 3),
                            "µH",
                        ),
                        ("I_max", d.limit.to_string(), "A"),
                    ]
                    .iter()
                    .enumerate()
                    {
                        let r = spot(ui, ui.available_width(), 28.);
                        let p = ui.painter();
                        if i == 0 {
                            p.rect_filled(r, 0, BG);
                        }
                        line(p, r.left_bottom(), r.right_bottom(), BAR);
                        for (j, (x, value)) in [(0.05, *n), (0.67, v.as_str()), (0.94, *u)]
                            .into_iter()
                            .enumerate()
                        {
                            let font = if i == 0 || j == 2 {
                                FontId::proportional(type_size(ui.painter(), 12.5))
                            } else {
                                FontId::monospace(type_size(ui.painter(), 12.5))
                            };
                            p.text(
                                r.lerp_inside(vec2(x, 0.5)),
                                if j == 0 {
                                    Align2::LEFT_CENTER
                                } else {
                                    Align2::RIGHT_CENTER
                                },
                                crate::i18n::tr(value),
                                font,
                                if i == 0 || j == 2 { MUTED } else { INK },
                            );
                        }
                    }
                });
        }
        let mut act = None;
        ScrollArea::vertical().id_salt("project").show(ui, |ui| {
            let base = spot(ui, ui.available_width(), 36.);
            let root = ui
                .interact(base, ui.id().with("project-root"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(crate::i18n::tr("工程总览"));
            if root.hovered() {
                ui.painter().rect_filled(base, 0, BG);
            }
            if root.clicked() {
                act = Some((Overview, 0));
            }
            self.icons.draw(
                ui.painter(),
                base.left_center() + vec2(18., 0.),
                "chevron-down",
                15.,
                BLUE,
            );
            self.icons.draw(
                ui.painter(),
                base.left_center() + vec2(43., 0.),
                "folder-root",
                17.,
                BLUE,
            );
            let project = self
                .path
                .as_ref()
                .and_then(|x| x.file_stem()?.to_str())
                .unwrap_or("未命名工程");
            label(
                ui.painter(),
                base.left_center() + vec2(59., 0.),
                Align2::LEFT_CENTER,
                project,
                14.,
                INK,
            );
            for (i, (name, icon, action, children)) in [
                (
                    "中频变压器",
                    "box",
                    Model,
                    &[
                        ("磁芯", "magnet", Core),
                        ("原边绕组", "layers", Section),
                        ("副边绕组", "layers-2", Section),
                        ("层间间隔", "layers", Section),
                    ][..],
                ),
                (
                    "电力电子",
                    "circuit-board",
                    Circuit,
                    &[
                        ("电路设计", "workflow", Circuit),
                        ("DAB 工况", "sliders-horizontal", Dab),
                    ][..],
                ),
                (
                    "仿真结果",
                    "folder-open",
                    Field,
                    &[
                        ("磁场分布", "waypoints", Field),
                        ("电流波形", "activity", Wave),
                        ("磁芯损耗", "chart-line", Loss),
                        ("参数扫描", "chart-column", Scan),
                        ("方案对比", "split", Compare),
                    ][..],
                ),
            ]
            .into_iter()
            .enumerate()
            {
                for (j, &(txt, id, a)) in std::iter::once(&(name, icon, action))
                    .chain(children)
                    .enumerate()
                {
                    if j > 0 && !self.tree[i] {
                        break;
                    }
                    let (r, re) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
                    let p = ui.painter();
                    let dx = if j == 0 { 58. } else { 76. };
                    let selected = match a {
                        _ if self.tasks.open => false,
                        Model => self.doc.view == View::Model && !self.show_dab,
                        Section => {
                            self.doc.view == View::Section
                                && !self.doc.winding_mode
                                && !self.show_dab
                                && self.winding_selection == Some(j)
                        }
                        Core => self.doc.view == View::Core && !self.show_dab,
                        Material | Loss => {
                            self.doc.view == View::Material
                                && self.loss == (a == Loss)
                                && !self.show_dab
                        }
                        Field => self.doc.view == View::Field && j > 0 && !self.show_dab,
                        Scan => self.doc.view == View::Scan && !self.show_dab,
                        Compare => self.doc.view == View::Compare && !self.show_dab,
                        Dab => self.show_dab && j == 2,
                        _ => false,
                    };
                    if selected || re.hovered() {
                        p.rect_filled(r, 0, if selected { MINT } else { BG });
                    }
                    if j == 0 {
                        self.icons.draw(
                            p,
                            r.left_center() + vec2(32., 0.),
                            if self.tree[i] {
                                "chevron-down"
                            } else {
                                "chevron-right"
                            },
                            15.,
                            BLUE,
                        );
                    }
                    self.icons
                        .draw(p, r.left_center() + vec2(dx, 0.), id, 16., BLUE);
                    label(
                        p,
                        r.left_center() + vec2(dx + 16., 0.),
                        Align2::LEFT_CENTER,
                        txt,
                        13.5,
                        if selected { TEAL } else { INK },
                    );
                    let eye = i == 0 && j > 0;
                    if eye {
                        self.icons.draw(
                            p,
                            r.right_center() - vec2(17., 0.),
                            if self.camera.hidden[j - 1] {
                                "eye-off"
                            } else {
                                "eye"
                            },
                            14.,
                            MUTED,
                        );
                    }
                    if re.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        let x = ui.ctx().pointer_latest_pos().unwrap_or_default().x;
                        if j == 0 && x < r.left() + 46. {
                            self.tree[i] = !self.tree[i];
                        } else if eye && x > r.right() - 31. {
                            self.camera.hidden[j - 1] = !self.camera.hidden[j - 1];
                            act = Some((Model, j));
                        } else {
                            act = Some((a, j));
                        }
                    }
                }
            }
        });
        if let Some((a, row)) = act {
            self.dispatch(a, ui.ctx());
            if a == Section {
                self.winding_selection = Some(row);
            }
        }
    }
    fn inspector(&mut self, ui: &mut Ui) {
        if header(ui, "属性检查器", &self.icons, "x") {
            self.right = false;
        }
        if self.doc.view == View::Core && !self.show_dab {
            self.magnetic_inspector(ui);
            return;
        }
        let full = self.doc.view == View::Section && !self.show_dab;
        let model = self.doc.view == View::Model && !self.show_dab;
        let mat = self.doc.view == View::Material && !self.show_dab;
        let r = spot(ui, ui.available_width(), 46.);
        let (name, icon) = if self.show_dab {
            ("DAB 变换器", "circuit-board")
        } else if mat {
            ("磁芯与材料", "magnet")
        } else if full {
            ("窗口与绕组", "layers")
        } else {
            ("中频变压器", "box")
        };
        self.icons.draw(
            ui.painter(),
            r.left_center() + vec2(22., 0.),
            icon,
            19.,
            INK,
        );
        label(
            ui.painter(),
            r.left_center() + vec2(42., 0.),
            Align2::LEFT_CENTER,
            name,
            14.,
            INK,
        );
        let prev = self.doc.design;
        ScrollArea::vertical()
            .id_salt(("params", name))
            .show(ui, |ui| {
                let d = &mut self.doc.design;
                if mat {
                    band(ui, "磁芯参数");
                    ui.horizontal(|ui| {
                        ui.add_space(12.);
                        ui.label(crate::i18n::tr("材料牌号"));
                        ui.add_space(31.);
                        for grade in [Grade::N87, Grade::N97] {
                            ui.selectable_value(&mut d.grade, grade, format!("{grade:?}"));
                        }
                    });
                    input(ui, "有效截面积", &mut d.area, "mm²", 1.0..=1e6, 10.);
                    input(ui, "磁芯质量", &mut d.mass, "kg", 0.001..=1e5, 0.01);
                }
                if !(self.show_dab || model && d.geometry.toroid) {
                    band(ui, if mat { "励磁参数" } else { "结构参数" });
                    input(ui, "原边匝数", &mut d.np, "匝", 1..=1000, 0.1);
                    if !mat {
                        input(ui, "副边匝数", &mut d.ns, "匝", 1..=1000, 0.1);
                        row(
                            ui,
                            "变比",
                            &format!("{:.3}  :  1", d.np as f64 / d.ns as f64),
                        );
                        if full {
                            for (name, x) in [
                                ("窗口宽度", &mut d.width),
                                ("窗口高度", &mut d.height),
                                ("等效长度", &mut d.length),
                                ("绕组高度", &mut d.coil),
                                ("原边厚度", &mut d.tp),
                                ("副边厚度", &mut d.ts),
                            ] {
                                input(ui, name, x, "mm", 0.01..=10000., 0.05);
                            }
                            input(ui, "窗口边距", &mut d.edge, "mm", 0.0..=1000., 0.01);
                            input(ui, "网格步长", &mut d.mesh, "mm", 0.01..=100., 0.01);
                        }
                    }
                }
                if !(mat || model && d.geometry.toroid) {
                    input(ui, "绕组间距", &mut d.gap, "mm", 0.0..=1000., 0.01);
                    let max = d.max_gap().clamp(0.01, 5.).max(d.gap);
                    let track = spot(ui, ui.available_width(), 44.).shrink2(vec2(14., 0.));
                    let rect = Rect::from_min_size(track.min, vec2(track.width(), 22.));
                    let re = ui.interact(rect, ui.id().with("gap-slider"), Sense::click_and_drag());
                    if let Some(pt) = re.interact_pointer_pos() {
                        d.gap = (100.
                            * max
                            * f64::from(((pt.x - rect.left()) / rect.width()).clamp(0., 1.)))
                        .round()
                            / 100.;
                    }
                    let pt = rect.lerp_inside(vec2((d.gap / max) as f32, 0.5));
                    ui.painter()
                        .line_segment([rect.left_center(), rect.right_center()], (5., BORDER));
                    ui.painter()
                        .line_segment([rect.left_center(), pt], (5., TEAL));
                    ui.painter().circle_filled(pt, 7., TEAL);
                    label(
                        ui.painter(),
                        track.left_bottom() - vec2(0., 2.),
                        Align2::LEFT_BOTTOM,
                        "0 mm",
                        12.,
                        MUTED,
                    );
                    label(
                        ui.painter(),
                        track.right_bottom() - vec2(0., 2.),
                        Align2::RIGHT_BOTTOM,
                        format!("{max:.1} mm"),
                        12.,
                        MUTED,
                    );
                }
                if model {
                    crate::magnetic::profile_inputs(ui, d);
                    if !d.geometry.toroid {
                        band(ui, "绕组尺寸");
                        for (name, value) in [
                            ("绕组高度", &mut d.coil),
                            ("原边厚度", &mut d.tp),
                            ("副边厚度", &mut d.ts),
                        ] {
                            input(ui, name, value, "mm", 0.01..=10000., 0.05);
                        }
                        input(ui, "窗口边距", &mut d.edge, "mm", 0.0..=1000., 0.01);
                    } else {
                        row(ui, "环形磁芯", "独立截面");
                        return;
                    }
                }
                if model || full {
                    if let Some(value) = d.stack().clearance(&d.core_input()) {
                        row(ui, "圆角横向余量", &format!("{value:.3} mm"));
                    }
                }
                if !mat {
                    band(ui, "DAB 参考工况");
                }
                input(ui, "输入电压", &mut d.vin, "V", 1.0..=1e6, 1.);
                if !mat {
                    input(ui, "输出电压", &mut d.vout, "V", 0.1..=1e6, 1.);
                }
                input(ui, "开关频率", &mut d.khz, "kHz", 0.001..=1e4, 0.1);
                if !mat {
                    input(ui, "目标功率", &mut d.kw, "kW", 0.001..=1e6, 0.1);
                    input(ui, "峰值上限", &mut d.limit, "A", 0.01..=1e6, 0.5);
                }
                band(
                    ui,
                    if mat {
                        "仿真结果"
                    } else {
                        "磁件与参考工况结果"
                    },
                );
                let mut ok = false;
                let status = if let Some(r) = self.current() {
                    if mat {
                        row(ui, "峰值磁通密度", &format!("{:.3} mT", r.core.peak_mt));
                        row(
                            ui,
                            "磁场强度",
                            &format!("{} A/m", number(r.core.h_at_peak_a_m, 2)),
                        );
                        row(ui, "估算损耗", &format!("{} W", number(r.core.loss_w, 3)));
                        ok = r.core.loss_w.is_some();
                        match r.core.status {
                            "ESTIMATE" => "独立磁芯估算",
                            "REFERENCE_ONLY" => "仅有厂商参考数据",
                            _ => "已超出损耗估算范围",
                        }
                        .into()
                    } else {
                        for (name, v, unit) in plots::metrics(&r.fem) {
                            row(
                                ui,
                                name,
                                &format!("{}  {unit}", number(v, if unit == "µH" { 3 } else { 2 })),
                            );
                        }
                        ok = r.fem.status == "PASS";
                        match r.fem.peak_a {
                            Some(value) if ok => {
                                format!("参考工况裕量 {:.1} A", r.design.limit - value)
                            }
                            Some(value) => format!("参考工况超限 {:.1} A", value - r.design.limit),
                            None => "目标功率未夹根".into(),
                        }
                    }
                } else if self.worker.is_some() {
                    "正在计算…".into()
                } else {
                    "参数已修改，请按 F5 求解".into()
                };
                let r = spot(ui, ui.available_width(), 47.).shrink2(vec2(12., 5.));
                let p = ui.painter();
                let col = if ok { TEAL } else { WARN };
                p.rect_filled(r, 5, if ok { rgb(0xe1f6ee) } else { rgb(0xfff0e5) });
                self.icons.draw(
                    p,
                    r.left_center() + vec2(17., 0.),
                    if ok { "circle-check" } else { "circle-alert" },
                    16.,
                    col,
                );
                label(
                    p,
                    r.left_center() + vec2(31., 0.),
                    Align2::LEFT_CENTER,
                    status,
                    13.,
                    col,
                );
            });
        self.changed(prev, ui.input(|i| i.pointer.primary_down()));
    }
    fn bottom_panel(&mut self, ui: &mut Ui) {
        let r = spot(ui, ui.available_width(), 35.);
        ui.painter().rect_filled(r, 0, BG);
        let mut tabs = ui.new_child(
            UiBuilder::new()
                .max_rect(r)
                .layout(Layout::left_to_right(Align::Center)),
        );
        for (i, (id, name)) in [
            (
                "activity",
                if self.doc.independent_dab() {
                    "参考波形"
                } else {
                    "电流波形"
                },
            ),
            ("square-terminal", "命令窗口"),
            ("logs", "求解日志"),
            ("chart-column", "求解过程"),
        ]
        .iter()
        .enumerate()
        {
            if tab(
                &mut tabs,
                &self.icons,
                id,
                name,
                ((r.width() - if r.width() >= 590. { 196. } else { 105. }) / 4.).min(104.),
                self.console == i,
            ) {
                self.console = i;
                self.log_input = i == 1;
            }
        }
        let mut links = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_min_max(
                    r.left_top() + vec2(4., 0.),
                    r.right_bottom() - vec2(37., 0.),
                ))
                .layout(Layout::right_to_left(Align::Center)),
        );
        links.spacing_mut().item_spacing.x = 5.;
        for action in [Tasks, Playback] {
            let (icon, name) = action.info();
            let clicked = if r.width() < 590. {
                self.icons.tool(&mut links, icon, name, false)
            } else {
                let (rect, resp) = links.allocate_exact_size(vec2(74., 25.), Sense::click());
                if resp.hovered() {
                    links.painter().rect_filled(rect, 4, MINT);
                }
                let c = if action == Playback { TEAL } else { BLUE };
                self.icons.draw(
                    links.painter(),
                    rect.left_center() + vec2(8., 0.),
                    icon,
                    15.,
                    c,
                );
                label(
                    links.painter(),
                    rect.left_center() + vec2(20., 0.),
                    Align2::LEFT_CENTER,
                    name,
                    13.,
                    c,
                );
                resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
            };
            if clicked {
                self.perform(action, ui.ctx());
            }
        }
        let at = r.right_center() - vec2(17., 0.);
        self.icons.draw(ui.painter(), at, "x", 15., MUTED);
        if ui
            .interact(
                Rect::from_center_size(at, Vec2::splat(24.)),
                ui.id().with("dismiss"),
                Sense::click(),
            )
            .clicked()
        {
            self.bottom = false;
        }
        let rect = ui.available_rect_before_wrap();
        if self.console == crate::solver::MONITOR {
            self.monitor(ui, rect);
        } else if self.console == 0 {
            let p = ui.painter_at(rect);
            if let Some(b) = self.current() {
                let mut plot = rect;
                if self.doc.independent_dab() && self.doc.view != View::Compare {
                    let line = Rect::from_min_size(rect.min, vec2(rect.width(), 25.));
                    let (txt, col) = if self.doc.circuit.is_dab() {
                        if let Some(out) = self.circuit.current(&self.doc) {
                            (format!("下图为 {} kW 参考工况    ·    电路仿真峰值 {:.2} A    /    限值 {} A",b.design.kw,out.peak_a,b.design.limit),if out.status=="PEAK_LIMIT"{WARN}else{BLUE})
                        } else {
                            (
                                format!(
                                    "下图为 {} kW 参考工况，未计入电路的移相设定及外接阻抗",
                                    b.design.kw
                                ),
                                BLUE,
                            )
                        }
                    } else {
                        (
                            format!(
                                "独立 DAB 参考工况    ·    {} kW    /    {} kHz    ·    {}",
                                b.design.kw,
                                b.design.khz,
                                self.doc.magnetic_relation()
                            ),
                            BLUE,
                        )
                    };
                    p.rect_filled(line, 0, if col == WARN { rgb(0xffeee3) } else { BG });
                    label(
                        &p,
                        line.left_center() + vec2(14., 0.),
                        Align2::LEFT_CENTER,
                        txt,
                        13.,
                        col,
                    );
                    plot.min.y += 25.;
                }
                plots::wave(
                    &p,
                    plot,
                    b,
                    if self.doc.view == View::Compare {
                        self.reference()
                    } else {
                        None
                    },
                );
            } else {
                plots::empty(&p, rect, self.stale_text());
            }
        } else {
            let area = rect.shrink2(vec2(12., 7.));
            let mut console = ui.new_child(UiBuilder::new().max_rect(area));
            ScrollArea::vertical()
                .id_salt("log")
                .stick_to_bottom(true)
                .max_height(area.height() - if self.console == 1 { 34. } else { 0. })
                .show(&mut console, |ui| {
                    for msg in &self.logs {
                        ui.add_space(4.);
                        ui.label(RichText::new(crate::i18n::tr(msg)).monospace());
                    }
                });
            if self.console == 1 {
                let rect = Rect::from_min_size(
                    area.left_bottom() - vec2(0., 28.),
                    vec2(area.width(), 28.),
                );
                let re = ui.place(
                    rect,
                    TextEdit::singleline(&mut self.cmd)
                        .hint_text(crate::i18n::tr("输入 help 查看命令")),
                );
                if self.log_input {
                    re.request_focus();
                    self.log_input = false;
                }
                if re.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    self.command(ui.ctx());
                    re.request_focus();
                }
            }
        }
    }
    fn stale_text(&self) -> &str {
        if self.worker.is_some() {
            "Rust 求解器正在计算…"
        } else if !self.error.is_empty() {
            &self.error
        } else {
            "输入已修改，按 F5 重新求解"
        }
    }
    fn viewport(&mut self, ui: &mut Ui) {
        let r = spot(ui, ui.available_width(), 35.);
        ui.painter().rect_filled(r, 0, BAR);
        let mut tabs = ui.new_child(
            UiBuilder::new()
                .max_rect(r)
                .layout(Layout::left_to_right(Align::Center)),
        );
        let w = (r.width() / VIEWS.len() as f32).min(107.);
        for (view, id, txt) in VIEWS {
            if tab(&mut tabs, &self.icons, id, txt, w, self.doc.view == view) {
                self.select(view);
            }
        }
        let strip = spot(ui, ui.available_width(), 42.);
        let p = ui.painter();
        p.rect_filled(strip, 0, rgb(0xfafcfd));
        let title = match self.doc.view {
            View::Core if strip.width() < 505. => "磁芯截面",
            View::Core => "磁芯截面   /   非线性 FEM",
            View::Model if strip.width() < 640. => "装配",
            View::Model if self.doc.design.geometry.toroid => "环形磁芯   /   参数建模",
            View::Model => "中频变压器   /   参数装配",
            View::Section if self.doc.winding_mode => "绕组设计器",
            View::Section if strip.width() < 550. => "截面",
            View::Section => "绕组截面   /   参数建模",
            View::Field => "二维静磁场   /   |B|",
            View::Material => "材料库   /   磁芯筛选",
            View::Samples => "样机对照   /   漏感验证",
            View::Matrix => "DAB 基准   /   独立工况",
            View::Scan => "参数扫描   /   绕组间距",
            View::Compare => "方案对比   /   A 与 B",
        };
        label(
            p,
            strip.left_center() + vec2(16., 0.),
            Align2::LEFT_CENTER,
            title,
            13.5,
            INK,
        );
        let mut tools = ui.new_child(
            UiBuilder::new()
                .max_rect(strip.shrink2(vec2(12., 4.)))
                .layout(Layout::right_to_left(Align::Center)),
        );
        tools.spacing_mut().item_spacing.x = 3.;
        match self.doc.view {
            View::Core => {
                if self
                    .icons
                    .tool(&mut tools, "file-down", "导出逐单元磁芯场 CSV", false)
                {
                    self.perform(CoreCsv, ui.ctx());
                }
                if self
                    .icons
                    .tool(&mut tools, "file-plus-2", "导出磁芯算例 JSON", false)
                {
                    self.perform(CoreInput, ui.ctx());
                }
                if self
                    .icons
                    .tool(&mut tools, "grid-3x3", "三角形网格", self.core_mesh)
                {
                    self.core_mesh = !self.core_mesh;
                }
                if self
                    .icons
                    .tool(&mut tools, "waypoints", "磁通线", self.core_lines)
                {
                    self.core_lines = !self.core_lines;
                }
                if tools.button(crate::i18n::tr("求解  F5")).clicked() {
                    self.solve(ui.ctx());
                }
                if !self.doc.design.geometry.toroid
                    && tools
                        .selectable_label(self.core_windings, crate::i18n::tr("绕组"))
                        .on_hover_text(crate::i18n::tr("仅叠加窗口内的绕组位置，磁芯场仍独立求解"))
                        .clicked()
                {
                    self.core_windings = !self.core_windings;
                }
            }
            View::Model => {
                if self
                    .icons
                    .tool(&mut tools, "file-down", "导出完整装配 OBJ（毫米）", false)
                {
                    self.perform(Obj, ui.ctx());
                }
                if self
                    .icons
                    .tool(&mut tools, "grid-3x3", "背景网格", self.doc.grid)
                {
                    self.doc.grid = !self.doc.grid;
                }
                if self
                    .icons
                    .tool(&mut tools, "layers-2", "分解视图", self.doc.exploded)
                {
                    self.doc.exploded = !self.doc.exploded;
                }
                if self.icons.tool(&mut tools, "focus", "重置相机", false) {
                    self.camera.reset();
                }
                if strip.width() > 535.
                    && tools
                        .button(crate::i18n::tr("正视"))
                        .on_hover_text(crate::i18n::tr("沿叠厚方向正对截面"))
                        .clicked()
                {
                    self.camera.angle = 0.;
                    self.camera.elevation = 0.;
                    self.camera.zoom = 1.;
                }
                if self.icons.tool(&mut tools, "zoom-in", "放大", false) {
                    self.camera.zoom = (self.camera.zoom * 1.15).min(2.8);
                }
                if self.icons.tool(&mut tools, "zoom-out", "缩小", false) {
                    self.camera.zoom = (self.camera.zoom / 1.15).max(0.45);
                }
                if tools
                    .selectable_label(self.camera.wire, crate::i18n::tr("网格"))
                    .on_hover_text(crate::i18n::tr("在剖面上显示磁芯 FEM 单元"))
                    .clicked()
                {
                    if !self.camera.cut {
                        self.camera.toggle_cut();
                    }
                    self.camera.wire = !self.camera.wire;
                }
                if tools
                    .selectable_label(self.camera.field, crate::i18n::tr("磁芯场"))
                    .on_hover_text(crate::i18n::tr("在剖面上显示二维峰值磁通密度"))
                    .clicked()
                {
                    if !self.camera.cut {
                        self.camera.toggle_cut();
                    }
                    self.camera.field = !self.camera.field;
                }
                if tools
                    .selectable_label(self.camera.cut, crate::i18n::tr("剖切"))
                    .on_hover_text(crate::i18n::tr("沿叠厚中面剖切装配"))
                    .clicked()
                {
                    self.camera.toggle_cut();
                }
            }
            View::Material => {
                if tools
                    .selectable_label(self.loss, crate::i18n::tr("损耗曲线"))
                    .clicked()
                {
                    self.loss = true;
                }
                if tools
                    .selectable_label(!self.loss, crate::i18n::tr("B-H 曲线"))
                    .clicked()
                {
                    self.loss = false;
                }
            }
            View::Field => {
                if self
                    .icons
                    .tool(&mut tools, "file-down", "导出磁场 CSV", false)
                {
                    self.perform(Flux, ui.ctx());
                }
                if self
                    .icons
                    .tool(&mut tools, "grid-3x3", "矩形单元网格", self.mesh)
                {
                    self.mesh = !self.mesh;
                }
            }
            View::Samples => {}
            View::Matrix => {
                if self.doc.circuit.is_dab()
                    && tools.button(crate::i18n::tr("扫描当前工程")).clicked()
                {
                    self.perform(Operating, ui.ctx());
                }
                if tools
                    .add_enabled(
                        self.bench.csv().is_some(),
                        Button::new(crate::i18n::tr("导出 DAB CSV")),
                    )
                    .clicked()
                {
                    self.perform(MatrixCsv, ui.ctx());
                }
            }
            View::Scan => {
                if tools
                    .add_enabled(
                        self.scan.complete(self.doc.design, &self.doc.gaps),
                        Button::new(crate::i18n::tr("导出扫描 CSV")),
                    )
                    .clicked()
                {
                    self.perform(Dataset, ui.ctx());
                }
            }
            View::Compare => {
                if tools.button(crate::i18n::tr("设为基准")).clicked() {
                    self.perform(Pin, ui.ctx());
                }
                if tools.button(crate::i18n::tr("载入 A")).clicked() {
                    self.perform(Restore, ui.ctx());
                }
            }
            View::Section => {
                if !self.doc.winding_mode
                    && tools
                        .selectable_label(self.mesh, crate::i18n::tr("窗口网格"))
                        .clicked()
                {
                    self.mesh = !self.mesh;
                }
                if tools.button(crate::i18n::tr("运行求解   F5")).clicked() {
                    self.solve(ui.ctx());
                }
                if tools
                    .button(crate::i18n::tr(if self.doc.winding_mode {
                        "返回截面"
                    } else {
                        "绕组设计器"
                    }))
                    .clicked()
                {
                    self.doc.winding_mode = !self.doc.winding_mode;
                }
            }
        }
        let area = ui.available_rect_before_wrap();
        let p = ui.painter_at(area);
        if matches!(self.doc.view, View::Material | View::Compare)
            && (area.height() < 288. || area.width() < 520.)
        {
            if let Some(b) = self.current() {
                ScrollArea::both().id_salt("small-plot").show(ui, |ui| {
                    let r = spot(ui, area.width().max(550.), area.height().max(310.));
                    if self.doc.view == View::Material {
                        plots::material(ui.painter(), r, b, self.loss);
                    } else if let Some(a) = self.reference() {
                        plots::compare(ui.painter(), r, a, b);
                    } else {
                        plots::empty(ui.painter(), r, "按 F5 更新基准方案");
                    }
                });
                return;
            }
        }
        match self.doc.view {
            View::Samples | View::Matrix => {
                self.bench.show(ui, area, self.doc.view == View::Matrix)
            }
            View::Core => self.magnetic_view(ui, area),
            View::Scan => self.scan_view(ui, area),
            View::Model => {
                let field = self
                    .result
                    .as_ref()
                    .filter(|r| r.study.design == self.doc.design)
                    .and_then(|r| r.core.as_ref().ok());
                let display = model::Display {
                    grid: self.doc.grid,
                    exploded: self.doc.exploded,
                    field,
                };
                if let Some(part) =
                    model::assembly(ui, area, self.doc.design, &mut self.camera, display)
                {
                    self.select(if part == wl_studio::cad::Part::Core {
                        View::Core
                    } else {
                        View::Section
                    });
                }
            }
            View::Section if self.doc.winding_mode => self.winding_editor(ui, area),
            View::Section => {
                let prev = self.doc.design;
                plots::section(ui, area, &mut self.doc.design, self.mesh);
                self.changed(prev, ui.input(|i| i.pointer.primary_down()));
            }
            _ => {
                if let Some(b) = self.current() {
                    match self.doc.view {
                        View::Field => plots::field(&p, area, &b.fem, self.mesh),
                        View::Material => plots::material(&p, area, b, self.loss),
                        View::Compare => {
                            if let Some(a) = self.reference() {
                                plots::compare(&p, area, a, b);
                            } else {
                                plots::empty(&p, area, "按 F5 更新基准方案");
                            }
                        }
                        _ => {}
                    }
                } else {
                    plots::empty(&p, area, self.stale_text());
                }
            }
        }
    }
}
