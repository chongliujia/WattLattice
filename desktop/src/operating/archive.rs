//! The archive is independent of the project. Opening a history, saving a
//! sweep and checking a run must all leave the user's design untouched.
use super::{Input, Output, Panel};
use crate::{i18n::tr, theme::*};
use eframe::egui::*;
use std::{
    io,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Duration,
};
use wl_dataset::Run;

enum Completed {
    Listed(Vec<Run>),
    Archived(Run, io::Result<Vec<Run>>),
    Verified(Run),
    Replayed(Run),
}

#[derive(Default)]
pub(super) struct Dialog {
    open: bool,
    project: Option<PathBuf>,
    directory: String,
    history: Vec<Run>,
    selected: usize,
    worker: Option<Receiver<io::Result<Completed>>>,
    message: Option<&'static str>,
    error: String,
}

impl Panel {
    pub fn archive_open(&self) -> bool {
        self.archive.open
    }
    pub fn archive_busy(&self) -> bool {
        self.archive.worker.is_some()
    }
    #[cfg(any(test, feature = "walkthrough"))]
    pub fn archive_status(&self) -> Option<&'static str> {
        self.archive.message
    }
}

impl Dialog {
    pub(super) fn open(&mut self, ctx: &Context, project: Option<&Path>) {
        if self.project.as_deref() != project {
            self.project = project.map(Path::to_owned);
            self.directory = project
                .and_then(|p| {
                    p.with_extension("wldata")
                        .file_name()?
                        .to_str()
                        .map(str::to_owned)
                })
                .unwrap_or_default();
        }
        self.open = true;
        self.refresh(ctx);
    }

    fn root(&self) -> Option<PathBuf> {
        if self.directory.trim().is_empty() {
            return None;
        }
        let root = Path::new(&self.directory);
        if root.is_absolute() {
            return Some(root.to_owned());
        }
        // A saved project may be opened with a relative CLI argument.
        let project = std::path::absolute(self.project.as_ref()?).ok()?;
        Some(project.parent()?.join(root))
    }

    fn reset(&mut self) {
        self.selected = 0;
        self.history.clear();
        self.message = None;
        self.error.clear();
    }

    fn start(
        &mut self,
        ctx: &Context,
        text: &'static str,
        work: impl FnOnce(&Path) -> io::Result<Completed> + Send + 'static,
    ) {
        let Some(root) = self.root() else { return };
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.message = Some(text);
        self.error.clear();
        self.worker = Some(rx);
        std::thread::spawn(move || {
            let reply = work(&root);
            if tx.send(reply).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    fn refresh(&mut self, ctx: &Context) {
        self.reset();
        self.start(ctx, "正在读取归档", |root| {
            wl_dataset::list(root).map(Completed::Listed)
        });
    }

    fn poll(&mut self, ctx: &Context) {
        let Some(rx) = &self.worker else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(50));
                return;
            }
            Err(TryRecvError::Disconnected) => Err(io::Error::other(tr("归档任务中断"))),
        };
        self.worker = None;
        self.message = match result {
            Ok(Completed::Listed(runs)) => {
                self.history = runs;
                None
            }
            Ok(Completed::Archived(run, history)) => {
                // The write succeeded even if rereading the index fails.
                self.history = history.unwrap_or_else(|e| {
                    self.error = e.to_string();
                    Vec::new()
                });
                self.history.retain(|r| r.id != run.id);
                self.history.insert(0, run);
                self.selected = 0;
                Some("归档完成")
            }
            Ok(Completed::Verified(run)) => {
                self.history[self.selected] = run;
                Some("校验通过")
            }
            Ok(Completed::Replayed(run)) => {
                self.history[self.selected] = run;
                Some("复算一致")
            }
            Err(e) => {
                self.error = e.to_string();
                Some("数据集操作失败")
            }
        };
    }

    fn header(&self, ui: &mut Ui, icons: &Icons, current: Option<&Output>) {
        let r = spot(ui, ui.available_width(), 30.);
        icons.draw(
            ui.painter(),
            r.left_center() + vec2(11., 0.),
            "database",
            21.,
            TEAL,
        );
        label(
            ui.painter(),
            r.left_center() + vec2(34., 0.),
            Align2::LEFT_CENTER,
            "DAB 扫描数据集",
            19.,
            INK,
        );
        let (caption, color) = match current {
            Some(o) => (
                format!(
                    "{}    ·    {}",
                    tr("仿真数据"),
                    tr(format!("{} 个工况", o.rows.len()))
                ),
                TEAL,
            ),
            None => (tr("请先扫描当前工况，再归档结果。"), WARN),
        };
        plain_label(
            ui.painter(),
            r.right_center(),
            Align2::RIGHT_CENTER,
            caption,
            14.,
            color,
        );
    }

    fn destination(&mut self, ui: &mut Ui, current: Option<(&Input, &Output)>) {
        ui.horizontal(|ui| {
            ui.label(tr(
                if self.project.is_some() && !Path::new(&self.directory).is_absolute() {
                    "工程目录下"
                } else {
                    "保存位置"
                },
            ));
            let hint = if self.project.is_some() {
                "可填写相对工程文件的目录或绝对路径"
            } else {
                "输入数据集目录的绝对路径"
            };
            let edit = ui.add(
                TextEdit::singleline(&mut self.directory)
                    .id_salt("dataset-path")
                    .hint_text(tr(hint))
                    .desired_width(ui.available_width() - 212.)
                    .margin(Margin::symmetric(7, 7)),
            );
            if edit.changed() {
                self.reset();
            }
            if let Some(root) = self.root() {
                edit.clone()
                    .on_hover_text(format!("{}\n{}", root.display(), tr(hint)));
            }
            let valid = self.root().is_some();
            let refresh = ui.add_enabled(valid, Button::new(tr("刷新")).min_size(vec2(70., 30.)));
            if refresh.clicked()
                || valid && edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
            {
                self.refresh(ui.ctx());
            }
            let save = Button::new(RichText::new(tr("归档扫描")).color(WHITE))
                .min_size(vec2(106., 30.))
                .fill(TEAL);
            if ui
                .add_enabled(valid && current.is_some() && self.worker.is_none(), save)
                .clicked()
            {
                if let Some((input, output)) = current {
                    let (input, output) = (input.clone(), output.clone());
                    self.start(ui.ctx(), "正在写入数据集", move |root| {
                        let run = wl_dataset::archive(root, &input, &output)?;
                        Ok(Completed::Archived(run, wl_dataset::list(root)))
                    });
                }
            }
        });
        ui.colored_label(
            MUTED,
            tr("保存算例、Parquet 表与校验清单，包含超限及未找到解的工况。"),
        );
    }

    fn history(&mut self, ui: &mut Ui) {
        let r = spot(ui, ui.available_width(), 172.);
        let head = r.with_max_y(r.top() + 32.);
        let p = ui.painter_at(r);
        p.rect_filled(head, 4, BG);
        let columns = [14., 179., 355., 430., 526., 614.];
        let align = |i| {
            if i < 2 {
                Align2::LEFT_CENTER
            } else {
                Align2::CENTER_CENTER
            }
        };
        for (i, title) in [
            "归档时间 (UTC)",
            "扫描编号",
            "全部",
            "峰值合格",
            "峰值超限",
            "未找到解",
        ]
        .iter()
        .enumerate()
        {
            label(
                &p,
                head.left_center() + vec2(columns[i], 0.),
                align(i),
                title,
                13.5,
                MUTED,
            );
        }
        let body = r.with_min_y(head.bottom()).shrink(1.);
        if self.history.is_empty() {
            let hint = if self.worker.is_some() {
                self.message.unwrap_or_default()
            } else if self.root().is_none() {
                "输入数据集目录的绝对路径"
            } else if !self.error.is_empty() {
                "请检查归档目录"
            } else {
                "未显示归档记录。刷新目录或归档本次扫描。"
            };
            label(&p, body.center(), Align2::CENTER_CENTER, hint, 14., MUTED);
        } else {
            let mut list = ui.new_child(UiBuilder::new().max_rect(body));
            list.spacing_mut().item_spacing = Vec2::ZERO;
            ScrollArea::vertical().id_salt("dataset-runs").show_rows(
                &mut list,
                34.,
                self.history.len(),
                |ui, range| {
                    for i in range {
                        let entry = &self.history[i];
                        let (row, hit) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
                        if hit.clicked() && i != self.selected {
                            self.selected = i;
                            self.message = None;
                            self.error.clear();
                        }
                        if i == self.selected || hit.hovered() {
                            ui.painter().rect_filled(
                                row,
                                0,
                                if self.selected == i { MINT } else { BG },
                            );
                        }
                        hit.on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text(format!(
                                "{}\n{}\nSHA-256  {}",
                                entry.id, entry.model, entry.input_sha256
                            ));
                        let stamp = chrono::DateTime::from_timestamp_millis(entry.created_ms)
                            .map_or_else(
                                || entry.created_ms.to_string(),
                                |t| t.format("%Y-%m-%d %H:%M:%S").to_string(),
                            );
                        let id = entry.id.rsplit('-').next().unwrap_or_default();
                        for (j, text) in [
                            stamp,
                            id.chars().take(16).collect(),
                            entry.rows.to_string(),
                            entry.passed.to_string(),
                            entry.peak_limit.to_string(),
                            entry.unreachable.to_string(),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            let color = match j {
                                3 => TEAL,
                                4 if entry.peak_limit > 0 => WARN,
                                5 => MUTED,
                                _ => INK,
                            };
                            plain_label(
                                ui.painter(),
                                row.left_center() + vec2(columns[j] - 1., 0.),
                                align(j),
                                text,
                                13.5,
                                color,
                            );
                        }
                    }
                },
            );
        }
        p.rect_stroke(r, 4, (1., BORDER), StrokeKind::Inside);
    }

    fn selected(&mut self, ui: &mut Ui) {
        let id = self.history.get(self.selected).map(|r| r.id.clone());
        let path = id
            .as_ref()
            .and_then(|key| self.root().map(|r| r.join("runs").join(key)));
        ui.horizontal(|ui| {
            let tooltip = path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            let text = id.as_ref().map_or_else(
                || tr("选择一条记录以查看目录并校验文件。"),
                |_| {
                    format!(
                        "{}    ·    points.parquet",
                        self.history[self.selected].model
                    )
                },
            );
            ui.add_sized(
                [ui.available_width() - 326., 30.],
                Label::new(RichText::new(text).color(MUTED)).truncate(),
            )
            .on_hover_text(&tooltip);
            if ui
                .add_enabled(
                    path.is_some(),
                    Button::new(tr("复制目录")).min_size(vec2(96., 30.)),
                )
                .clicked()
            {
                ui.ctx().copy_text(tooltip);
                self.message = Some("已复制目录");
                self.error.clear();
            }
            if ui
                .add_enabled(
                    id.is_some(),
                    Button::new(tr("校验文件")).min_size(vec2(99., 30.)),
                )
                .on_hover_text(tr("检查文件完整性与数据结构。物理精度需另行验证。"))
                .clicked()
            {
                if let Some(id) = id.clone() {
                    self.start(ui.ctx(), "正在校验文件", move |root| {
                        wl_dataset::verify(root, &id).map(Completed::Verified)
                    });
                }
            }
            if ui
                .add_enabled(
                    id.is_some(),
                    Button::new(tr("复算核对")).min_size(vec2(100., 30.)),
                )
                .on_hover_text(tr("用归档输入重新求解并逐列比较。当前工程保持不变。"))
                .clicked()
            {
                if let Some(id) = id {
                    self.start(ui.ctx(), "正在复算", move |root| {
                        wl_dataset::replay(root, &id).map(Completed::Replayed)
                    });
                }
            }
        });
    }

    pub(super) fn show(
        &mut self,
        ctx: &Context,
        icons: &Icons,
        current: Option<(&Input, &Output)>,
    ) {
        self.poll(ctx);
        let busy = self.worker.is_some();
        let id = Id::new("sweep-dataset");
        let modal = Modal::new(id)
            .area(Modal::default_area(id).fade_in(false))
            .frame(Frame::popup(&ctx.style()).inner_margin(20).corner_radius(9))
            .show(ctx, |ui| {
                ui.set_width(680.);
                ui.spacing_mut().item_spacing = vec2(8., 10.);
                self.header(ui, icons, current.map(|(_, o)| o));
                ui.add_enabled_ui(!busy, |ui| {
                    self.destination(ui, current);
                });
                ui.add_enabled_ui(self.worker.is_none(), |ui| {
                    self.history(ui);
                    self.selected(ui);
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if self.worker.is_some() {
                        ui.spinner();
                    }
                    if let Some(msg) = self.message {
                        let color = if !self.error.is_empty() {
                            WARN
                        } else if self.worker.is_some() {
                            BLUE
                        } else {
                            TEAL
                        };
                        ui.colored_label(color, tr(msg));
                    }
                    let note = if !self.error.is_empty() {
                        self.error.clone()
                    } else if self.message == Some("正在复算") {
                        tr("用归档输入重新求解并逐列比较。当前工程保持不变。")
                    } else if self.message == Some("复算一致") {
                        tr("已用当前求解器核对全部归档工况。")
                    } else {
                        tr("校验范围为文件完整性与数据结构。")
                    };
                    ui.add_sized(
                        [ui.available_width() - 104., 31.],
                        Label::new(RichText::new(&note).color(if self.error.is_empty() {
                            MUTED
                        } else {
                            WARN
                        }))
                        .truncate(),
                    )
                    .on_hover_text(&note);
                    if ui
                        .add_enabled(
                            self.worker.is_none(),
                            Button::new(tr("关闭")).min_size(vec2(94., 31.)),
                        )
                        .clicked()
                    {
                        ui.close();
                    }
                });
            });
        if modal.should_close() && self.worker.is_none() {
            self.open = false;
        }
    }
}
