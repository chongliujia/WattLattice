use super::*;

use eframe::egui::text::{CCursor, CCursorRange};

impl Browser {
    pub(crate) fn initial_project(&self, font: u8) -> Result<crate::design::Project, String> {
        if self.guided {
            self.wizard
                .as_deref()
                .ok_or("请先完成工作点预览")?
                .project(font)
        } else if matches!(self.template, Template::Sst | Template::SstSwitches) {
            let bytes: &[u8] = if self.template == Template::SstSwitches {
                include_bytes!("../../../fixtures/sst/v1/50kw-switched.wlproj")
            } else {
                include_bytes!("../../../fixtures/sst/v1/50kw.wlproj")
            };
            let (mut project, _) = crate::design::Project::parse(bytes)?;
            project.font = font;
            Ok(project)
        } else {
            Ok(crate::design::Project::with_circuit(
                self.template.graph(),
                font,
            ))
        }
    }

    #[cfg(any(test, feature = "walkthrough"))]
    pub(crate) fn wizard_busy(&self) -> bool {
        self.guided && self.wizard.as_ref().is_none_or(|w| w.busy())
    }

    pub(super) fn available_name(dir: &Path, base: &str) -> String {
        for i in 1..=999 {
            let name = if i == 1 {
                base.to_owned()
            } else {
                format!("{base} {i}")
            };
            if !dir.join(format!("{name}.wlproj")).exists() {
                return name;
            }
        }
        String::new()
    }

    pub(super) fn select_name(ctx: &Context, edit: &mut text_edit::TextEditOutput, count: usize) {
        edit.response.request_focus();
        edit.state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(0),
            CCursor::new(count),
        )));
        edit.state.clone().store(ctx, edit.response.id);
    }
    fn project_folders(&mut self, ui: &mut Ui, icons: &Icons) {
        let mut next = None;
        Frame::NONE
            .fill(BG)
            .stroke((1., BORDER))
            .corner_radius(4)
            .inner_margin(5)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 1.;
                let parent = self.parent_dir();
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(parent.is_some(), Button::new(crate::i18n::tr("上一级")))
                        .clicked()
                    {
                        next = parent;
                    }
                    if ui.button(crate::i18n::tr("刷新")).clicked() {
                        self.refresh();
                    }
                    ui.label(
                        RichText::new(crate::i18n::tr("点击文件夹进入，当前位置即保存位置"))
                            .size(12.)
                            .color(MUTED),
                    );
                });
                ScrollArea::vertical()
                    .id_salt(("project-folders", &self.dir))
                    .max_height(89.)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.entries.is_empty() {
                            ui.label(
                                RichText::new(crate::i18n::tr("当前目录没有可浏览的子文件夹"))
                                    .color(MUTED),
                            );
                        }
                        for (_, name) in &self.entries {
                            let (rect, hit) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 27.),
                                Sense::click(),
                            );
                            if hit.hovered() {
                                ui.painter().rect_filled(rect, 3, MINT);
                            }
                            icons.draw(
                                ui.painter(),
                                rect.left_center() + vec2(14., 0.),
                                "folder",
                                16.,
                                BLUE,
                            );
                            plain_label(
                                &ui.painter_at(rect),
                                rect.left_center() + vec2(30., 0.),
                                Align2::LEFT_CENTER,
                                name,
                                14.,
                                INK,
                            );
                            if hit.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                next = Some(Path::new(&self.dir).join(name));
                            }
                        }
                    });
            });
        if let Some(dir) = next {
            self.enter(dir);
        }
    }

    pub(super) fn new_project(&mut self, ctx: &Context, icons: &Icons) -> Option<Option<PathBuf>> {
        let mut choice = None;
        let id = Id::new("new-project");
        let modal = Modal::new(id)
            .area(Modal::default_area(id).fade_in(false))
            .frame(Frame::popup(&ctx.style()).inner_margin(20).corner_radius(9))
            .show(ctx, |ui| {
                ui.set_width(if self.guided { 724. } else { 510. });
                ui.spacing_mut().item_spacing = vec2(8., 8.);
                let mut submit = false;
                let title = spot(ui, ui.available_width(), 29.);
                icons.draw(
                    ui.painter(),
                    title.left_center() + vec2(11., 0.),
                    "file-plus-2",
                    22.,
                    TEAL,
                );
                label(
                    ui.painter(),
                    title.left_center() + vec2(32., 0.),
                    Align2::LEFT_CENTER,
                    "新建工程",
                    20.,
                    INK,
                );
                let switch = title.with_max_x(title.right() - 38.);
                let mut tabs = ui.new_child(
                    UiBuilder::new()
                        .max_rect(switch)
                        .layout(Layout::right_to_left(Align::Center)),
                );
                let guided_before = self.guided;
                tabs.selectable_value(&mut self.guided, true, crate::i18n::tr("DAB 设计向导"));
                tabs.selectable_value(&mut self.guided, false, crate::i18n::tr("快速创建"));
                if self.guided != guided_before {
                    self.err.clear();
                    if let Some(w) = &mut self.wizard {
                        w.pause();
                    }
                    ctx.request_repaint();
                }
                let close =
                    Rect::from_center_size(title.right_center() - vec2(12., 0.), Vec2::splat(26.));
                let hit = ui.interact(close, ui.id().with("close"), Sense::click());
                icons.draw(
                    ui.painter(),
                    close.center(),
                    "x",
                    17.,
                    if hit.hovered() { INK } else { MUTED },
                );
                if hit.on_hover_text(crate::i18n::tr("取消    Esc")).clicked() {
                    choice = Some(None);
                }
                ui.separator();
                let field = |ui: &mut Ui, txt: &str| {
                    ui.add_sized(
                        [if crate::i18n::english() { 100. } else { 72. }, 30.],
                        Label::new(RichText::new(crate::i18n::tr(txt)).color(MUTED)),
                    );
                };
                ui.horizontal(|ui| {
                    field(ui, "工程名称");
                    let mut edit = TextEdit::singleline(&mut self.name)
                        .hint_text(crate::i18n::tr("输入工程名称"))
                        .desired_width(ui.available_width() - 16.)
                        .margin(Margin::symmetric(8, 7))
                        .show(ui);
                    if self.focus_name {
                        self.focus_name = false;
                        Self::select_name(ctx, &mut edit, self.name.chars().count());
                    }
                    if edit.response.changed() {
                        self.err.clear();
                    }
                    submit = edit.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                });
                ui.horizontal(|ui| {
                    field(ui, "保存位置");
                    let dir = ui.add(
                        TextEdit::singleline(&mut self.dir)
                            .hint_text(crate::i18n::tr("输入目录或点击浏览"))
                            .desired_width(ui.available_width() - 99.)
                            .margin(Margin::symmetric(8, 7)),
                    );
                    if dir.changed() {
                        self.directory_edited();
                        self.folders_visible = false;
                    }
                    if ui
                        .add_sized(
                            [75., 30.],
                            Button::new(crate::i18n::tr(if self.folders_visible {
                                "收起"
                            } else {
                                "浏览…"
                            })),
                        )
                        .clicked()
                    {
                        self.folders_visible = !self.folders_visible;
                        if self.folders_visible {
                            self.refresh();
                        }
                    }
                    if dir.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        self.folders_visible = true;
                        self.refresh();
                    }
                });
                let mut ready = true;
                let max_h = (ctx.screen_rect().height() - 232.).max(135.);
                ScrollArea::vertical()
                    .id_salt(("new-body", self.guided, self.folders_visible))
                    .max_height(max_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        if self.folders_visible {
                            self.project_folders(ui, icons);
                        }
                        if self.guided {
                            ready = self.wizard.get_or_insert_with(Default::default).show(ui);
                            return;
                        }
                        ui.horizontal(|ui| {
                            field(ui, "初始电路");
                            ui.spacing_mut().interact_size.y = 30.;
                            ComboBox::from_id_salt("new-template")
                                .width(ui.available_width())
                                .selected_text(crate::i18n::tr(self.template.title()))
                                .show_ui(ui, |ui| {
                                    for t in [Template::Blank, Template::SstSwitches, Template::Sst]
                                        .into_iter()
                                        .chain(Template::EXAMPLES)
                                    {
                                        ui.selectable_value(
                                            &mut self.template,
                                            t,
                                            crate::i18n::tr(t.title()),
                                        );
                                    }
                                });
                        });
                        ui.label(
                            RichText::new(crate::i18n::tr(
                                if self.template == Template::SstSwitches {
                                    "打开十二管原理图，按开关事件求解两个功率级。"
                                } else if self.template == Template::Sst {
                                    "创建后进入 SST，仿真 25 至 50 kW 负载阶跃。"
                                } else {
                                    "磁件采用默认参数，创建后进入工程总览。"
                                },
                            ))
                            .color(MUTED),
                        );
                    });
                let path = new_project_path(Path::new(self.dir.trim()), &self.name).and_then(|p| {
                    if p.exists() {
                        Err("同名工程已存在，请更换名称或保存位置".to_owned())
                    } else {
                        Ok(p)
                    }
                });
                let (detail, color) = if !self.err.is_empty() {
                    (crate::i18n::tr(&self.err), WARN)
                } else {
                    match &path {
                        Ok(p) => (p.display().to_string(), TEAL),
                        Err(e) => (crate::i18n::tr(e), WARN),
                    }
                };
                let r = spot(ui, ui.available_width(), 34.);
                ui.painter()
                    .rect_filled(r, 4, if color == WARN { rgb(0xfff2e7) } else { BG });
                icons.draw(
                    ui.painter(),
                    r.left_center() + vec2(16., 0.),
                    if color == WARN {
                        "circle-alert"
                    } else {
                        "file-plus-2"
                    },
                    16.,
                    color,
                );
                let clip = Rect::from_min_max(r.min + vec2(31., 0.), r.max - vec2(8., 0.));
                let galley = ui.painter().layout_no_wrap(
                    detail.clone(),
                    FontId::proportional(type_size(ui.painter(), 13.)),
                    color,
                );
                let dx = if color == WARN {
                    0.
                } else {
                    (galley.size().x - clip.width()).max(0.)
                };
                ui.painter_at(clip).galley(
                    clip.left_center() - vec2(dx, galley.size().y / 2.),
                    galley,
                    color,
                );
                ui.interact(r, ui.id().with("new-path"), Sense::hover())
                    .on_hover_text(detail);
                ui.add_space(2.);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let review =
                        self.guided && self.wizard.as_ref().is_some_and(|w| w.needs_review());
                    let create = Button::new(
                        RichText::new(crate::i18n::tr(if review {
                            "保存草稿"
                        } else {
                            "创建工程"
                        }))
                        .color(WHITE),
                    )
                    .min_size(vec2(110., 32.))
                    .fill(TEAL);
                    submit |= ui
                        .add_enabled(
                            path.is_ok() && ready && guided_before == self.guided,
                            create,
                        )
                        .clicked();
                    if ui
                        .add_sized([80., 32.], Button::new(crate::i18n::tr("取消")))
                        .clicked()
                    {
                        choice = Some(None);
                    }
                    if self.guided {
                        let note = crate::i18n::tr(if review {
                            "该工况未满足目标或峰值限制，仍可保存工程继续调整。"
                        } else {
                            "电路预览采用静磁漏感和单移相控制。交流铜损需单独求解。"
                        });
                        ui.add(
                            Label::new(RichText::new(note).size(12.).color(if review {
                                WARN
                            } else {
                                MUTED
                            }))
                            .wrap(),
                        );
                    }
                });
                if ready && submit && choice.is_none() && guided_before == self.guided {
                    if let Ok(path) = path {
                        choice = Some(Some(path));
                    }
                }
            });
        if modal.should_close() {
            Some(None)
        } else {
            choice
        }
    }
}
