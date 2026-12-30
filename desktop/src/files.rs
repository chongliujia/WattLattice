use crate::{design::new_project_path, overview::Template, theme::*};
mod dab_plan;
mod dab_wizard;
mod new_project;
#[cfg(test)]
mod tests;
use eframe::egui::*;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Action {
    Overview,
    EditTargets,
    Magnetics,
    Recent(usize),
    New,
    Open,
    Save,
    SaveAs,
    Undo,
    Redo,
    Run,
    Circuit,
    CircuitInput,
    CircuitOutput,
    CircuitCsv,
    MeasurementCsv,
    SpectrumCsv,
    LiveCsv,
    Sst,
    SstJson,
    SstCsv,
    SstEdges,
    SstField,
    SstDevices,
    SstImport,
    Operating,
    OperatingCsv,
    OperatingJson,
    AcLoss,
    GapExample,
    LoadedTurnsCsv,
    LoadedHarmonicsCsv,
    AcInput,
    AcResults,
    AcCsv,
    ThermalCsv,
    HeatCsv,
    FeedbackCsv,
    FringingCsv,
    LocalLossCsv,
    MaterialsCsv,
    TransientCsv,
    TimeTurnsCsv,
    Model,
    Section,
    Winding,
    Core,
    CoreCsv,
    Obj,
    CoreInput,
    Field,
    Material,
    Samples,
    Matrix,
    MatrixCsv,
    Scan,
    Dataset,
    Compare,
    Pin,
    Restore,
    Grid,
    Explode,
    Fit,
    Mesh,
    Wave,
    Log,
    Monitor,
    Tasks,
    Playback,
    RecordingJson,
    Left,
    Right,
    Bottom,
    Small,
    Compact,
    Normal,
    Large,
    Export,
    Flux,
    Trace,
    Bh,
    Help,
    Search,
    Dab,
    Loss,
    Collapse,
    Close,
}
use Action::*;
pub const FILE: &[Action] = &[
    New, Open, Save, SaveAs, Export, Obj, Flux, Trace, Bh, CoreInput, CoreCsv, Dataset,
];
pub const HOME: &[Action] = &[
    New, Open, Save, Material, Section, Dab, Run, Circuit, AcLoss, Field, Wave, Scan, Compare,
    Export, Fit, Normal,
];
pub const MAG: &[Action] = &[
    Model, Core, Material, Loss, Section, Winding, AcLoss, Grid, Explode, Run, Field, CoreCsv, Bh,
];
pub const SIM: &[Action] = &[
    Dab, Section, Circuit, Operating, Sst, Run, Monitor, Tasks, Playback, Log, Field, Mesh, Wave,
    Export, Samples, Matrix,
];
pub const ANALYZE: &[Action] = &[
    Field, Wave, Material, Loss, AcLoss, Scan, Dataset, Pin, Compare, Restore, Trace, Flux, Bh,
];
pub const LAYOUT: &[Action] = &[
    Left, Right, Bottom, Fit, Grid, Explode, Small, Compact, Normal, Large, Collapse,
];
pub const HELP: &[Action] = &[Help, Search, Log];
pub const RIBBONS: [(&str, &[Action]); 6] = [
    ("常用", HOME),
    ("建模", MAG),
    ("仿真", SIM),
    ("分析", ANALYZE),
    ("视图", LAYOUT),
    ("帮助", HELP),
];
impl Action {
    pub fn info(self) -> (&'static str, &'static str) {
        match self {
            Overview => ("panels-top-left", "工程总览"),
            EditTargets => ("sliders-horizontal", "编辑工况"),
            Magnetics => ("magnet", "磁件设计"),
            Recent(_) => ("folder-open", "最近工程"),
            New => ("file-plus-2", "新建"),
            Open => ("folder-open", "打开"),
            Save => ("save", "保存"),
            SaveAs => ("file-down", "另存为"),
            Undo => ("undo-2", "撤销"),
            Redo => ("redo-2", "重做"),
            Run => ("play", "运行求解"),
            Circuit => ("circuit-board", "电力电子"),
            Sst => ("workflow", "SST"),
            SstJson => ("file-down", "SST 算例 JSON"),
            SstCsv => ("table-2", "SST 波形 CSV"),
            SstField => ("table-2", "T1 场 CSV"),
            SstEdges => ("table-2", "开关事件 CSV"),
            SstDevices => ("table-2", "器件应力 CSV"),
            SstImport => ("magnet", "导入 T1"),
            Operating => ("grid-3x3", "工况扫描"),
            OperatingJson => ("file-down", "工况算例 JSON"),
            OperatingCsv => ("table-2", "工况结果 CSV"),
            CircuitInput => ("file-down", "电路算例 JSON"),
            CircuitOutput => ("database", "仿真结果 JSON"),
            SpectrumCsv => ("table-2", "频谱 CSV"),
            LiveCsv => ("table-2", "连续采样 CSV"),
            MeasurementCsv => ("table-2", "含噪波形 CSV"),
            CircuitCsv => ("table-2", "电路波形 CSV"),
            AcLoss => ("zap", "交流铜损"),
            GapExample => ("zap", "带载气隙示例"),
            LoadedTurnsCsv => ("table-2", "带载逐匝 CSV"),
            LoadedHarmonicsCsv => ("table-2", "带载谐波 CSV"),
            AcInput => ("file-down", "交流算例 JSON"),
            AcResults => ("database", "交流场 JSON"),
            AcCsv => ("table-2", "谐波铜损 CSV"),
            ThermalCsv => ("table-2", "电热迭代 CSV"),
            HeatCsv => ("table-2", "逐匝温度 CSV"),
            FeedbackCsv => ("table-2", "逐匝迭代 CSV"),
            FringingCsv => ("table-2", "气隙逐匝 CSV"),
            LocalLossCsv => ("table-2", "局部铁损 CSV"),
            MaterialsCsv => ("table-2", "材料 CSV"),
            TransientCsv => ("table-2", "瞬态 CSV"),
            TimeTurnsCsv => ("table-2", "逐匝时序 CSV"),
            Model => ("box", "三维模型"),
            Section => ("layers", "绕组截面"),
            Winding => ("layers-2", "绕组设计器"),
            Core => ("magnet", "磁芯截面"),
            Obj => ("box", "导出装配 OBJ"),
            CoreCsv => ("table-2", "磁芯场 CSV"),
            CoreInput => ("file-down", "磁芯算例 JSON"),
            Material => ("magnet", "磁芯材料"),
            Loss => ("chart-line", "磁芯损耗"),
            Field => ("waypoints", "磁场分布"),
            Samples => ("list-checks", "样机对照"),
            Matrix => ("table-2", "DAB 基准"),
            MatrixCsv => ("table-2", "DAB CSV"),
            Scan => ("chart-column", "参数扫描"),
            Dataset => ("table-2", "扫描 CSV"),
            Compare => ("split", "方案对比"),
            Pin => ("badge-check", "设为基准"),
            Restore => ("history", "载入基准"),
            Grid => ("grid-3x3", "背景网格"),
            Mesh => ("grid-3x3", "场图网格"),
            Explode => ("layers-2", "分解视图"),
            Fit => ("focus", "适应窗口"),
            Wave => ("activity", "电流波形"),
            Log => ("logs", "求解日志"),
            Monitor => ("chart-column", "求解过程"),
            Tasks => ("list-checks", "求解任务"),
            Playback => ("history", "过程回放"),
            RecordingJson => ("file-down", "导出回放"),
            Dab => ("sliders-horizontal", "工况设置"),
            Left => ("panel-left", "工程树"),
            Right => ("panel-right", "属性面板"),
            Bottom => ("panel-bottom", "底部面板"),
            Small => ("type", "小号 12"),
            Compact => ("type", "默认 13"),
            Normal => ("type", "标准 14"),
            Large => ("type", "大号 16"),
            Export => ("file-down", "导出算例"),
            Trace => ("activity", "波形 CSV"),
            Flux => ("table-2", "磁场 CSV"),
            Bh => ("chart-line", "B-H CSV"),
            Help => ("circle-help", "使用说明"),
            Search => ("search", "查找命令"),
            Collapse => ("chevron-up", "折叠工具栏"),
            Close => ("x", "关闭"),
        }
    }
    pub fn filename(self) -> &'static str {
        match self {
            SstJson => "sst-input.json",
            SstCsv => "sst-waveforms.csv",
            SstEdges => "sst-edges.csv",
            SstField => "sst-field.csv",
            SstDevices => "sst-devices.csv",
            OperatingJson => "dab-sweep.json",
            OperatingCsv => "dab-sweep.csv",
            CircuitInput => "circuit-input.json",
            CircuitOutput => "circuit-results.json",
            CircuitCsv => "circuit-waveforms.csv",
            MeasurementCsv => "scope-measurement.csv",
            SpectrumCsv => "scope-spectrum.csv",
            LiveCsv => "scope-stream.csv",
            AcInput => "ac-input.json",
            AcResults => "ac-results.json",
            AcCsv => "ac-loss.csv",
            LoadedTurnsCsv => "loaded-turns.csv",
            LoadedHarmonicsCsv => "loaded-harmonics.csv",
            ThermalCsv => "thermal-steps.csv",
            HeatCsv => "turn-temperatures.csv",
            FeedbackCsv => "turn-feedback.csv",
            FringingCsv => "fringing-turns.csv",
            LocalLossCsv => "local-loss.csv",
            MaterialsCsv => "materials.csv",
            TransientCsv => "transient.csv",
            TimeTurnsCsv => "turn-transient.csv",
            CoreCsv => "core-field.csv",
            RecordingJson => "solve-replay.json",
            Obj => "assembly.obj",
            CoreInput => "core-input.json",
            MatrixCsv => "dab-dataset.csv",
            Dataset => "gap-dataset.csv",
            Export => "design.json",
            Flux => "field.csv",
            Trace => "waveforms.csv",
            Bh => "bh.csv",
            _ => "未命名工程.wlproj",
        }
    }
}
pub enum AfterSave {
    Perform(Action),
    OpenRecent(PathBuf),
}
pub struct Browser {
    pub action: Action,
    template: Template,
    guided: bool,
    wizard: Option<Box<dab_wizard::Wizard>>,
    pub after_save: Option<AfterSave>,
    focus_name: bool,
    folders_visible: bool,
    dir: String,
    name: String,
    entries: Vec<(bool, String)>,
    err: String,
    confirm: Option<PathBuf>,
    dir_edited: bool,
}
impl Browser {
    pub fn new(action: Action, path: Option<&Path>) -> Self {
        let dir = path
            .and_then(|p| p.parent())
            .map(|dir| {
                if dir.as_os_str().is_empty() {
                    PathBuf::from(".")
                } else {
                    dir.to_owned()
                }
            })
            .or_else(|| {
                std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                    .map(PathBuf::from)
            })
            .unwrap_or_else(|| PathBuf::from("."));
        let name = match action {
            Open => String::new(),
            New => Self::available_name(&dir, &crate::i18n::tr("新工程")),
            Save | SaveAs => {
                let stem = path
                    .filter(|_| action == SaveAs)
                    .and_then(Path::file_stem)
                    .and_then(|s| s.to_str())
                    .map_or_else(
                        || crate::i18n::tr("未命名工程"),
                        |s| {
                            if crate::i18n::english() {
                                format!("{s} - Copy")
                            } else {
                                format!("{s} - 副本")
                            }
                        },
                    );
                format!("{}.wlproj", Self::available_name(&dir, &stem))
            }
            _ => action.filename().to_owned(),
        };
        let mut b = Self {
            action,
            template: Template::Blank,
            guided: false,
            wizard: None,
            after_save: None,
            focus_name: matches!(action, New | Save | SaveAs),
            folders_visible: false,
            dir: dir.display().to_string(),
            name,
            entries: vec![],
            err: String::new(),
            confirm: None,
            dir_edited: false,
        };
        if action != New {
            b.refresh();
        }
        b
    }
    pub fn suggest_name(&mut self, stem: &str) {
        self.name = format!(
            "{}.wlproj",
            Self::available_name(Path::new(&self.dir), stem)
        );
    }
    pub fn set_error(&mut self, message: String) {
        self.err = message;
        self.confirm = None;
    }
    fn extension(&self) -> &'static str {
        self.action.filename().rsplit_once('.').unwrap().1
    }
    fn matches_extension(&self, path: &Path) -> bool {
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(self.extension()))
    }
    fn clear_feedback(&mut self) {
        self.confirm = None;
        self.err.clear();
    }
    fn directory_edited(&mut self) {
        self.dir_edited = true;
        self.entries.clear();
        self.clear_feedback();
        // Never open the previous selection in a different folder by accident.
        if self.action == Open {
            self.name.clear();
        }
    }
    fn parent_dir(&self) -> Option<PathBuf> {
        let dir = Path::new(self.dir.trim());
        if dir.as_os_str().is_empty() {
            return None;
        }
        std::path::absolute(dir).ok()?.parent().map(Path::to_owned)
    }
    fn enter(&mut self, dir: PathBuf) {
        self.dir = dir.display().to_string();
        self.directory_edited();
        self.refresh();
    }
    fn refresh(&mut self) {
        self.entries.clear();
        self.dir_edited = false;
        self.clear_feedback();
        self.dir = self.dir.trim().into();
        match fs::read_dir(&self.dir) {
            Ok(items) => {
                self.entries = items
                    .flatten()
                    .filter_map(|x| {
                        let n = x.file_name().into_string().ok()?;
                        let isdir = x.path().is_dir();
                        let matches = self.action != New && self.matches_extension(Path::new(&n));
                        (!n.starts_with('.') && (isdir || matches)).then_some((isdir, n))
                    })
                    .collect();
                self.entries
                    .sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
            }
            Err(e) => self.err = format!("无法读取目录，请检查路径或访问权限。{e}"),
        }
    }
    fn target_path(&self) -> Result<PathBuf, String> {
        let dir = Path::new(self.dir.trim());
        let name = self.name.trim();
        let ext = self.extension();
        if name.is_empty() {
            return Err(if self.action == Open {
                "请选择工程文件".into()
            } else {
                "请输入文件名".into()
            });
        }
        let mut path = dir.join(name);
        if matches!(self.action, Save | SaveAs) {
            // Match the creation dialog for names such as "电源 V1.2".
            let normalized = new_project_path(dir, name)?;
            if !self.matches_extension(&path) || !path.exists() {
                path = normalized;
            }
        } else if self.action == Open {
            if !self.matches_extension(&path) {
                path.as_mut_os_string().push(".wlproj");
            }
        } else if path.extension().is_none() {
            path.set_extension(ext);
        }
        if !self.matches_extension(&path) {
            return Err(format!("请选择 .{ext} 文件"));
        }
        if self.action == Open && !path.is_file() {
            return Err("找不到工程文件，请检查目录和文件名".into());
        }
        if !path.parent().is_some_and(Path::is_dir) {
            return Err("保存目录不存在或无法访问，请选择已有文件夹".into());
        }
        if path.is_dir() {
            return Err("此名称已用于文件夹，请更换文件名".into());
        }
        Ok(path)
    }
    fn submit(&mut self) -> Option<PathBuf> {
        let path = match self.target_path() {
            Err(message) => {
                self.set_error(message);
                return None;
            }
            Ok(path) => path,
        };
        self.err.clear();
        if self.action != Open && path.exists() && self.confirm.as_ref() != Some(&path) {
            self.confirm = Some(path);
            return None;
        }
        Some(path)
    }
    pub fn show(&mut self, ctx: &Context, icons: &Icons) -> Option<Option<PathBuf>> {
        if self.action == New {
            return self.new_project(ctx, icons);
        }
        let mut choice = None;
        let mut submit = false;
        let id = Id::new(("files", self.action));
        let modal = Modal::new(id)
            .area(Modal::default_area(id).fade_in(false))
            .frame(Frame::popup(&ctx.style()).inner_margin(18).corner_radius(9))
            .show(ctx, |ui| {
                ui.set_width(510.);
                ui.spacing_mut().item_spacing = vec2(7., 7.);
                let title = spot(ui, ui.available_width(), 28.);
                let (icon, caption) = self.action.info();
                icons.draw(
                    ui.painter(),
                    title.left_center() + vec2(11., 0.),
                    icon,
                    21.,
                    TEAL,
                );
                label(
                    ui.painter(),
                    title.left_center() + vec2(32., 0.),
                    Align2::LEFT_CENTER,
                    caption,
                    19.,
                    INK,
                );
                label(
                    ui.painter(),
                    title.right_center(),
                    Align2::RIGHT_CENTER,
                    format!(".{}", self.extension()),
                    14.,
                    MUTED,
                );
                ui.horizontal(|ui| {
                    let parent = self.parent_dir();
                    if ui
                        .add_enabled(parent.is_some(), Button::new(crate::i18n::tr("上一级")))
                        .clicked()
                    {
                        if let Some(dir) = parent {
                            self.enter(dir);
                        }
                    }
                    let e = ui.add(TextEdit::singleline(&mut self.dir).desired_width(376.));
                    if e.changed() {
                        self.directory_edited();
                    }
                    if ui.button(crate::i18n::tr("转到")).clicked()
                        || e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                    {
                        self.refresh();
                    }
                });
                let mut next = None;
                Frame::NONE
                    .fill(BG)
                    .stroke((1., BORDER))
                    .corner_radius(4)
                    .inner_margin(5)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 1.;
                        let list = ScrollArea::vertical()
                            .id_salt(("files", &self.dir))
                            .max_height(224.)
                            .auto_shrink([false, false]);
                        if self.entries.is_empty() {
                            list.show(ui, |ui| {
                                let message = if self.dir_edited {
                                    "按 Enter 或点击「转到」查看该目录"
                                } else if !self.err.is_empty() {
                                    "请检查目录或点击「上一级」"
                                } else {
                                    "当前目录没有可显示的文件或子文件夹"
                                };
                                ui.label(RichText::new(crate::i18n::tr(message)).color(MUTED));
                            });
                        } else {
                            list.show_rows(ui, 27., self.entries.len(), |ui, range| {
                                for (folder, n) in &self.entries[range] {
                                    let (rect, hit) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), 27.),
                                        Sense::click(),
                                    );
                                    let selected = !*folder && self.name == *n;
                                    if selected || hit.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            3,
                                            if selected { MINT } else { BAR },
                                        );
                                    }
                                    icons.draw(
                                        ui.painter(),
                                        rect.left_center() + vec2(14., 0.),
                                        if *folder { "folder" } else { "file-down" },
                                        16.,
                                        if *folder { BLUE } else { MUTED },
                                    );
                                    plain_label(
                                        &ui.painter_at(rect),
                                        rect.left_center() + vec2(30., 0.),
                                        Align2::LEFT_CENTER,
                                        n,
                                        14.,
                                        if selected { TEAL } else { INK },
                                    );
                                    let hit = hit
                                        .on_hover_cursor(CursorIcon::PointingHand)
                                        .on_hover_text(n);
                                    if hit.clicked() {
                                        if *folder {
                                            next = Some(Path::new(&self.dir).join(n));
                                        } else {
                                            self.name.clone_from(n);
                                            self.err.clear();
                                            self.confirm = None;
                                            submit = self.action == Open
                                                && selected
                                                && hit.double_clicked();
                                        }
                                    }
                                }
                            });
                        }
                    });
                if let Some(dir) = next {
                    self.enter(dir);
                }
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("文件名"));
                    let mut edit = TextEdit::singleline(&mut self.name)
                        .desired_width(445.)
                        .margin(Margin::symmetric(7, 6))
                        .show(ui);
                    if self.focus_name {
                        Self::select_name(ctx, &mut edit, self.name.chars().count());
                        self.focus_name = false;
                    }
                    if edit.response.changed() {
                        self.clear_feedback();
                    }
                    submit |= edit.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                });
                if !self.err.is_empty() {
                    ui.colored_label(WARN, crate::i18n::tr(&self.err));
                } else if let Some(path) = &self.confirm {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    ui.colored_label(
                        WARN,
                        crate::i18n::tr(format!("「{name}」已存在。再次确认将替换该文件。")),
                    );
                } else {
                    let hint = match self.action {
                        Open => "双击工程文件直接打开，或选中后点击「打开」。",
                        SaveAs => "另存后将编辑新文件，原工程保持不变。",
                        Save => "输入工程名称，自动补全 .wlproj 扩展名。",
                        _ => "可更改文件名和导出目录。",
                    };
                    ui.label(RichText::new(crate::i18n::tr(hint)).color(MUTED));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (caption, color) = if self.confirm.is_some() {
                        ("确认覆盖", WARN)
                    } else {
                        (caption, TEAL)
                    };
                    submit |= ui
                        .add(
                            Button::new(RichText::new(crate::i18n::tr(caption)).color(WHITE))
                                .min_size(vec2(106., 31.))
                                .fill(color),
                        )
                        .clicked();
                    if ui
                        .add_sized([80., 31.], Button::new(crate::i18n::tr("取消")))
                        .clicked()
                    {
                        choice = Some(None);
                    }
                });
            });
        if modal.should_close() {
            Some(None)
        } else if submit && choice.is_none() {
            self.submit().map(Some)
        } else {
            choice
        }
    }
}
