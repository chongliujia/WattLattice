#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod ac;
mod ac_plot;
mod bench;
mod circuit;
mod design;
mod files;
mod i18n;
mod magnetic;
mod model;
mod operating;
mod overview;
mod plots;
mod preview;
mod solver;
mod sst;
mod sweep;
mod targets;
mod theme;
#[cfg(feature = "walkthrough")]
mod walkthrough;
mod winding_editor;
mod workbench;

use design::{Design, Project, Results, View};
use eframe::egui::*;
use files::{
    Action::{self, *},
    AfterSave, Browser,
};
use model::Camera;
use std::{path::PathBuf, sync::mpsc};
use theme::*;

struct Evaluation {
    baseline: Results,
    study: Results,
    core: Result<wl_studio::core_fem::Output, String>,
}
type SolveResult = Result<Evaluation, String>;

// Circuit operating points and winding edits share the same transformer.
// Revert the schematic and the corresponding design as a single user edit.
#[derive(PartialEq)]
struct Edit {
    design: Design,
    graph: wl_studio::circuit::Graph,
    ac: wl_studio::ac::Settings,
    thermal: Option<wl_studio::thermal::Settings>,
    heat: Option<wl_studio::ac::HeatRequest>,
    fringing: Option<ac::GapSettings>,
    sweep_settings: operating::Settings,
    sst: Option<wl_studio::sst::Input>,
    sst_layout: Option<sst::LayoutSettings>,
    sst_inactive: Option<wl_studio::sst::Switching>,
    measurement: Option<wl_studio::circuit::measurement::Settings>,
}

struct Studio {
    home: overview::Home,
    icons: Icons,
    doc: Project,
    path: Option<PathBuf>,
    saved: Project,
    result: Option<Evaluation>,
    core_mesh: bool,
    core_lines: bool,
    core_windings: bool,
    worker: Option<mpsc::Receiver<solver::Event>>,
    report: solver::Report,
    tasks: solver::TaskDesk,
    ac: ac::Panel,
    circuit: circuit::Panel,
    operating: operating::Panel,
    sst: sst::Panel,
    auto_monitor: bool,
    logs: Vec<String>,
    error: String,
    bench: bench::Bench,
    scan: sweep::Sweep,
    camera: Camera,
    mesh: bool,
    loss: bool,
    ribbon: usize,
    collapsed: bool,
    left: bool,
    right: bool,
    bottom: bool,
    console: usize,
    cmd: String,
    log_input: bool,
    tree: [bool; 3],
    pub(crate) winding_selection: Option<usize>,
    show_dab: bool,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    before_drag: Option<Edit>,
    browser: Option<Browser>,
    targets: Option<targets::Editor>,
    pending: Option<Action>,
    permit_close: bool,
    help: bool,
    search: Option<String>,
    #[cfg(feature = "walkthrough")]
    test_folder: Option<PathBuf>,
    smoke: Option<PathBuf>,
    capture: usize,
    sent: bool,
}
impl Studio {
    fn new(ctx: &Context, smoke: Option<PathBuf>, file: Option<PathBuf>) -> Self {
        setup(ctx);
        let mut s = Self {
            home: overview::Home::new(smoke.is_none()),
            icons: Icons::new(ctx),
            doc: Project::default(),
            saved: Project::default(),
            path: None,
            result: None,
            core_mesh: false,
            core_lines: true,
            core_windings: false,
            worker: None,
            report: solver::Report::initial(),
            tasks: solver::TaskDesk::default(),
            ac: Default::default(),
            circuit: Default::default(),
            operating: Default::default(),
            sst: Default::default(),
            auto_monitor: true,
            logs: vec![],
            error: String::new(),
            bench: bench::Bench::default(),
            scan: sweep::Sweep::default(),
            camera: Camera::default(),
            mesh: false,
            loss: false,
            ribbon: 0,
            collapsed: false,
            left: true,
            right: true,
            bottom: true,
            console: 0,
            cmd: String::new(),
            log_input: false,
            tree: [true; 3],
            winding_selection: None,
            show_dab: false,
            undo: vec![],
            redo: vec![],
            before_drag: None,
            browser: None,
            targets: None,
            pending: None,
            permit_close: false,
            help: false,
            search: None,
            #[cfg(feature = "walkthrough")]
            test_folder: None,
            smoke,
            capture: 0,
            sent: false,
        };
        if let Some(path) = file {
            s.file_action(Open, path, ctx);
        }
        s
    }
    fn log(&mut self, msg: impl Into<String>) {
        self.logs.push(msg.into());
        if self.logs.len() > 200 {
            self.logs.remove(0);
        }
    }
    fn dirty(&self) -> bool {
        self.doc.design != self.saved.design
            || self.doc.ac != self.saved.ac
            || self.doc.thermal != self.saved.thermal
            || self.doc.heat != self.saved.heat
            || self.doc.fringing != self.saved.fringing
            || self.doc.sweep_settings != self.saved.sweep_settings
            || self.doc.sst != self.saved.sst
            || self.doc.sst_layout != self.saved.sst_layout
            || self.doc.sst_inactive != self.saved.sst_inactive
            || self.doc.measurement != self.saved.measurement
            || self.doc.circuit != self.saved.circuit
            || self.doc.reference != self.saved.reference
            || self.doc.gaps != self.saved.gaps
            || self.doc.font != self.saved.font
    }
    fn current(&self) -> Option<&Results> {
        self.result
            .as_ref()
            .map(|x| &x.study)
            .filter(|r| r.design == self.doc.design)
    }
    fn reference(&self) -> Option<&Results> {
        self.result
            .as_ref()
            .map(|x| &x.baseline)
            .filter(|r| r.design == self.doc.reference)
    }
    fn fail(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        self.log(format!("错误    {msg}"));
        self.error = msg;
    }
    fn file_action(&mut self, action: Action, path: PathBuf, ctx: &Context) -> bool {
        if action == Open {
            return match Project::read(&path) {
                Ok((p, old)) => {
                    self.install(p, ctx);
                    if old {
                        self.log("已导入旧工程 A / B 两个方案，请另存为新工程");
                    } else {
                        self.home.remember(&path);
                        self.path = Some(path);
                    }
                    true
                }
                Err(e) => {
                    self.fail(e);
                    false
                }
            };
        }
        if !matches!(action, MatrixCsv | RecordingJson) {
            if let Err(e) = self.doc.design.check() {
                self.fail(e);
                return false;
            }
        }
        let data = match action {
            SstJson | SstCsv | SstDevices | SstEdges | SstField => match self.sst_export(action) {
                Ok(bytes) => bytes,
                Err(e) => {
                    self.fail(e);
                    return false;
                }
            },
            OperatingJson | OperatingCsv => match self.operating_export(action) {
                Ok(bytes) => bytes,
                Err(e) => {
                    self.fail(e);
                    return false;
                }
            },
            CircuitInput | CircuitCsv | MeasurementCsv | SpectrumCsv | LiveCsv | CircuitOutput => {
                match self.circuit_export(action) {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        self.fail(e);
                        return false;
                    }
                }
            }
            AcInput | AcResults | LoadedTurnsCsv | LoadedHarmonicsCsv | AcCsv | ThermalCsv
            | HeatCsv | FeedbackCsv | TransientCsv | FringingCsv | LocalLossCsv | MaterialsCsv
            | TimeTurnsCsv => match self.ac_export(action) {
                Ok(bytes) => bytes,
                Err(e) => {
                    self.fail(e);
                    return false;
                }
            },
            RecordingJson => match self.recording_json() {
                Ok(bytes) => bytes,
                Err(reason) => {
                    self.fail(reason);
                    return false;
                }
            },
            Save | SaveAs => {
                if let Err(e) = self.doc.circuit.validate() {
                    self.fail(e);
                    return false;
                }
                // Task history belongs to this session. A saved task desk reopens at the project.
                let mut project = self.doc.clone();
                if let Some(input) = &project.sst {
                    if let Err(e) = input.validate() {
                        self.fail(e);
                        return false;
                    }
                } else if project.sst_mode {
                    // Preserve the exact simulation settings if defaults change in a future build.
                    project.sst = Some(Default::default());
                }
                if self.tasks.open {
                    project.overview = true;
                }
                serde_json::to_vec_pretty(&project).unwrap()
            }
            Obj => match self.doc.design.obj() {
                Ok(data) => data.into_bytes(),
                Err(e) => {
                    self.fail(e);
                    return false;
                }
            },
            CoreInput => serde_json::to_vec_pretty(&self.doc.design.core_input()).unwrap(),
            CoreCsv => match self.magnetic_field() {
                Some(Ok(field)) => magnetic::csv(field).into_bytes(),
                _ => {
                    self.fail("请先完成磁芯求解");
                    return false;
                }
            },
            MatrixCsv => self.bench.csv().unwrap().as_bytes().to_vec(),
            Dataset => match self.scan.csv(self.doc.design, &self.doc.gaps) {
                Ok(s) => s.into_bytes(),
                Err(e) => {
                    self.fail(e);
                    return false;
                }
            },
            Export => serde_json::to_vec_pretty(&self.doc.design.window()).unwrap(),
            _ => {
                let Some(r) = self.current() else {
                    self.fail("请先求解当前参数");
                    return false;
                };
                match action {
                    Flux => r.field_csv(),
                    Trace if !r.fem.trace.is_empty() => r.waves_csv(),
                    Bh if !r.core.bh.is_empty() => r.bh_csv(),
                    _ => {
                        self.fail("当前工况没有可导出的曲线");
                        return false;
                    }
                }
                .into_bytes()
            }
        };
        match design::save(&path, &data) {
            Ok(()) => {
                self.error.clear();
                if self.doc.sst_mode {
                    self.sst.written(&path);
                } else if self.doc.operating_view {
                    self.operating.notice(format!(
                        "已写入 {}",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ));
                } else if self.doc.circuit_mode {
                    self.circuit.notice(format!(
                        "已写入 {}",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ));
                }
                if action == RecordingJson {
                    self.tasks.export_note =
                        Some(("回放已导出".into(), TEAL, std::time::Instant::now()));
                }
                if self.doc.ac_mode {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    self.ac.export_note =
                        Some((format!("已写入 {name}"), std::time::Instant::now()));
                }
                self.log(format!("已写入    {}", path.display()));
                if matches!(action, Save | SaveAs) {
                    self.home.remember(&path);
                    self.home.note("工程已保存");
                    self.path = Some(path);
                    if self.doc.sst_mode {
                        self.doc.sst.get_or_insert_default();
                    }
                    self.saved = self.doc.clone();
                }
                true
            }
            Err(e) => {
                self.fail(e.to_string());
                if action == RecordingJson {
                    self.tasks.export_note =
                        Some(("导出失败，详见日志".into(), WARN, std::time::Instant::now()));
                }
                false
            }
        }
    }
    fn install(&mut self, p: Project, ctx: &Context) {
        self.cancel_job();
        self.targets = None;
        self.home.return_to = None;
        self.home.example_name = None;
        self.home.clear_note();
        self.error.clear();
        self.ac = Default::default();
        self.circuit = Default::default();
        self.operating = Default::default();
        self.sst = Default::default();
        self.tasks = solver::TaskDesk::default();
        self.winding_selection = None;
        self.report = solver::Report::initial();
        self.logs.clear();
        self.worker = None;
        self.scan = sweep::Sweep::default();
        self.doc = p.clone();
        self.path = None;
        self.saved = p;
        self.console = 0;
        self.ribbon = 0;
        self.cmd.clear();
        self.camera = Camera::default();
        self.result = None;
        self.undo.clear();
        self.redo.clear();
        self.before_drag = None;
        self.show_dab = false;
        self.loss = false;
        if self.doc.sst_mode {
            self.open_sst(ctx);
        } else if self.doc.ac_mode {
            self.start_ac(ctx);
        } else if self.doc.operating_view {
            self.open_operating(ctx);
        } else if self.doc.circuit_mode {
            self.open_circuit(ctx);
        } else if !self.doc.overview {
            self.start_solve(ctx, false);
        }
    }
    fn select(&mut self, view: View) {
        self.doc.overview = false;
        self.doc.circuit_mode = false;
        self.doc.ac_mode = false;
        self.winding_selection = None;
        self.tasks.open = false;
        self.doc.view = view;
        self.doc.winding_mode = false;
        self.show_dab = false;
    }
    fn dispatch(&mut self, action: Action, ctx: &Context) {
        if matches!(action, New | Open | GapExample | Recent(_) | Close) && self.dirty() {
            self.pending = Some(action);
            return;
        }
        self.perform(action, ctx);
    }
    fn perform(&mut self, action: Action, ctx: &Context) {
        if action == Operating && !self.doc.circuit.is_dab() {
            self.fail("工况扫描适用于 DAB，请先在电力电子工作区载入 DAB 电路");
            return;
        }
        self.navigate(action, ctx);
        match action {
            Overview | Magnetics => {}
            EditTargets => {
                if self.doc.overview && self.doc.circuit.is_dab() {
                    self.targets = Some(targets::Editor::new(&self.doc));
                }
            }
            GapExample => {
                match Project::parse(include_bytes!("../../fixtures/ac/loaded-gap.wlproj")) {
                    Ok((mut project, _)) => {
                        project.font = self.doc.font;
                        self.install(project, ctx);
                        self.home.example_name = Some("带载气隙对照示例");
                    }
                    Err(e) => self.fail(e),
                }
            }
            Recent(i) => {
                if let Some(path) = self.home.recent.get(i).cloned() {
                    self.file_action(Open, path, ctx);
                }
            }
            Run if self.doc.overview => {
                self.home.note("请先进入电路、磁件或交流铜损工作区");
            }
            Sst => self.open_sst(ctx),
            SstImport => self.import_sst(ctx),
            Circuit => self.open_circuit(ctx),
            Operating => self.open_operating(ctx),
            OperatingJson | OperatingCsv | CircuitInput | CircuitCsv | MeasurementCsv
            | SpectrumCsv | LiveCsv | CircuitOutput => {
                self.browser = Some(Browser::new(action, self.path.as_deref()))
            }
            AcLoss => {
                self.doc.ac_mode = true;
                if !self.ac.matches(&self.doc) {
                    self.start_ac(ctx);
                }
            }
            SstCsv | SstJson | SstDevices | SstEdges | SstField | AcInput | LoadedTurnsCsv
            | LoadedHarmonicsCsv | AcCsv | AcResults | ThermalCsv | HeatCsv | FeedbackCsv
            | TransientCsv | FringingCsv | LocalLossCsv | MaterialsCsv | TimeTurnsCsv => {
                let location = self.path.as_deref();
                #[cfg(feature = "walkthrough")]
                let location = location.or(self.test_folder.as_deref());
                self.browser = Some(Browser::new(action, location));
            }
            Tasks => self.open_tasks(false),
            Playback => self.open_tasks(true),
            RecordingJson => {
                self.browser = Some(Browser::new(action, self.path.as_deref()));
            }
            Samples => self.select(View::Samples),
            Matrix => self.select(View::Matrix),
            MatrixCsv => {
                if self.bench.csv().is_some() {
                    self.browser = Some(Browser::new(action, self.path.as_deref()));
                }
            }
            New | Open => {
                let location = self
                    .path
                    .iter()
                    .chain(&self.home.recent)
                    .find(|p| p.parent().is_some_and(|dir| dir.is_dir()))
                    .map(PathBuf::as_path);
                #[cfg(feature = "walkthrough")]
                let location = location.or(self.test_folder.as_deref());
                self.browser = Some(Browser::new(action, location));
            }
            Close => {
                self.permit_close = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Save if self.path.is_some() => {
                self.file_action(Save, self.path.clone().unwrap(), ctx);
            }
            Save | SaveAs | Export | Flux | Trace | Bh | Dataset | CoreCsv | CoreInput | Obj => {
                if action == CoreCsv && !matches!(self.magnetic_field(), Some(Ok(_))) {
                    self.fail("请先完成磁芯求解");
                    return;
                }
                if action == Dataset && !self.scan.complete(self.doc.design, &self.doc.gaps) {
                    self.fail("请先完成当前参数扫描");
                    return;
                }
                if matches!(action, Trace | Flux | Bh) && self.current().is_none() {
                    self.fail("请先求解当前参数");
                    return;
                }
                let mut browser = Browser::new(action, self.path.as_deref());
                if self.path.is_none() && matches!(action, Save | SaveAs) {
                    if let Some(name) = self.home.example_name {
                        browser.suggest_name(&i18n::tr(name));
                    }
                }
                self.browser = Some(browser);
            }
            Undo => {
                if let Some(d) = self.undo.pop() {
                    self.redo.push(self.edit());
                    self.restore_edit(d);
                }
            }
            Redo => {
                if let Some(d) = self.redo.pop() {
                    self.undo.push(self.edit());
                    self.restore_edit(d);
                }
            }
            Run if self.doc.sst_mode => self.run_sst(ctx),
            Run if self.doc.operating_view => self.start_operating(ctx),
            Run if self.doc.circuit_mode => self.start_circuit(ctx),
            Run if self.doc.ac_mode => self.start_ac(ctx),
            Run => self.solve(ctx),
            Model => self.select(View::Model),
            Core => self.select(View::Core),
            Section => self.select(View::Section),
            Winding => {
                self.select(View::Section);
                self.doc.winding_mode = true;
            }
            Field => self.select(View::Field),
            Material | Loss => {
                self.select(View::Material);
                self.loss = action == Loss;
            }
            Scan => self.select(View::Scan),
            Compare => self.select(View::Compare),
            Pin => {
                if self.current().is_some() {
                    self.doc.reference = self.doc.design;
                    self.solve(ctx);
                } else {
                    self.fail("请先求解后再将当前方案设为基准");
                }
            }
            Restore => {
                let prev = self.doc.design;
                self.doc.design = self.doc.reference;
                self.changed(prev, false);
                self.solve(ctx);
            }
            Grid => {
                self.select(View::Model);
                self.doc.grid = !self.doc.grid;
            }
            Mesh => {
                self.select(View::Field);
                self.mesh = !self.mesh;
            }
            Explode => {
                self.select(View::Model);
                self.doc.exploded = !self.doc.exploded;
            }
            Fit => {
                self.select(View::Model);
                self.camera.reset();
            }
            Monitor => self.show_monitor(),
            Wave | Log => {
                self.bottom = true;
                self.console = usize::from(action == Log) * 2;
            }
            Dab => {
                self.show_dab = true;
                self.right = true;
                self.console = 0;
                self.bottom = true;
            }
            Left => {
                if ctx.screen_rect().width() < 1050. && self.right {
                    self.right = false;
                    self.left = true;
                } else {
                    self.left = !self.left;
                }
            }
            Right => self.right = !self.right,
            Bottom => self.bottom = !self.bottom,
            Small => self.doc.font = 12,
            Compact => self.doc.font = DEFAULT_FONT,
            Normal => self.doc.font = 14,
            Large => self.doc.font = 16,
            Collapse => self.collapsed = !self.collapsed,
            Help => self.help = true,
            Search => self.search = Some(String::new()),
        }
    }
    fn edit(&self) -> Edit {
        Edit {
            design: self.doc.design,
            graph: self.doc.circuit.clone(),
            ac: self.doc.ac,
            thermal: self.doc.thermal,
            heat: self.doc.heat,
            fringing: self.doc.fringing,
            sweep_settings: self.doc.sweep_settings.clone(),
            sst: self.doc.sst.clone(),
            sst_layout: self.doc.sst_layout.clone(),
            sst_inactive: self.doc.sst_inactive.clone(),
            measurement: self.doc.measurement,
        }
    }
    fn restore_edit(&mut self, edit: Edit) {
        self.before_drag = None;
        self.home.clear_note();
        self.doc.design = edit.design;
        self.doc.ac = edit.ac;
        self.doc.thermal = edit.thermal;
        self.doc.heat = edit.heat;
        self.doc.fringing = edit.fringing;
        self.doc.sweep_settings = edit.sweep_settings;
        self.doc.sst = edit.sst;
        self.doc.sst_layout = edit.sst_layout;
        self.doc.sst_inactive = edit.sst_inactive;
        self.sst.sync_input(self.doc.sst.as_ref());
        self.doc.measurement = edit.measurement;
        self.doc.circuit = edit.graph;
        self.doc.operating_view &= self.doc.circuit.is_dab();
        self.circuit.canvas.cancel();
        self.error.clear();
    }
    fn changed(&mut self, prev: Design, down: bool) {
        if prev != self.doc.design || self.before_drag.is_some() {
            self.record_edit(
                Edit {
                    design: prev,
                    ..self.edit()
                },
                down,
            );
        }
    }
    fn record_edit(&mut self, prev: Edit, down: bool) {
        let current = self.edit();
        if prev != current {
            self.error.clear();
            self.redo.clear();
            self.before_drag.get_or_insert(prev);
        }
        if !down {
            if let Some(d) = self.before_drag.take() {
                if d != current {
                    self.undo.push(d);
                }
                if self.undo.len() > 100 {
                    self.undo.remove(0);
                }
            }
        }
    }
    fn command(&mut self, ctx: &Context) {
        let input = std::mem::take(&mut self.cmd);
        self.log(format!("›  {input}"));
        match input.trim().to_lowercase().as_str(){
            "home" => self.perform(Overview,ctx),
            "sst" => self.perform(Sst,ctx),
            "circuit" | "schematic" => self.perform(Circuit, ctx),
            "cancel" if self.doc.circuit_mode => self.circuit.cancel(),
            "ac"=>self.perform(AcLoss,ctx),
            "tasks" => self.perform(Tasks, ctx), "replay" => self.perform(Playback, ctx),
            "cancel" if self.doc.ac_mode => self.ac.cancel(),
            "cancel" => self.cancel_job(),
            "monitor"=>self.show_monitor(),"winding"=>self.perform(Winding,ctx),"core"=>self.perform(Core,ctx),"scan"=>self.perform(Scan,ctx),"run"=>self.perform(Run,ctx),"section"=>self.select(View::Section),
            "compare"=>self.select(View::Compare),"field"=>self.select(View::Field),
            "model"=>self.select(View::Model),"material"=>self.perform(Material,ctx),
            s if s.starts_with("gap ")=>{
                if let Ok(g)=s[4..].trim().parse::<f64>(){
                    if (0.0..=1000.).contains(&g){
                        let prev=self.doc.design;self.doc.design.gap=g;self.changed(prev,false);self.solve(ctx);return;
                    }
                }
                self.fail("间距格式应为 gap 1.5");
            }
            _=>self.log("可用命令    circuit   ·   gap 2   ·   run   ·   monitor   ·   tasks   ·   replay   ·   cancel   ·   winding   ·   ac   ·   model   ·   section   ·   field   ·   material   ·   core   ·   scan   ·   compare"),
        }
    }
    fn create_project(
        &mut self,
        path: PathBuf,
        browser: &Browser,
        ctx: &Context,
    ) -> Result<(), String> {
        let project = browser.initial_project(self.doc.font)?;
        // Keep the current project, edits and running jobs intact until the new file exists.
        design::create_project(&path, &project)?;
        self.install(project, ctx);
        self.home.remember(&path);
        self.home.note(&format!(
            "已创建工程    {}",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
        self.log(format!("已创建工程    {}", path.display()));
        self.path = Some(path);
        Ok(())
    }
    fn continue_after_save(&mut self, next: AfterSave, ctx: &Context) {
        match next {
            AfterSave::Perform(action) => self.perform(action, ctx),
            AfterSave::OpenRecent(path) => {
                self.file_action(Open, path, ctx);
            }
        }
    }
    fn save_and_continue(&mut self, action: Action, ctx: &Context) {
        // Saving can reorder or evict recent entries. Keep the selected path.
        let next = if let Recent(i) = action {
            let Some(path) = self.home.recent.get(i) else {
                return;
            };
            AfterSave::OpenRecent(path.clone())
        } else {
            AfterSave::Perform(action)
        };
        self.browser = None;
        if let Some(path) = self.path.clone() {
            if self.file_action(Save, path, ctx) {
                self.continue_after_save(next, ctx);
                return;
            }
            let mut retry = Browser::new(SaveAs, self.path.as_deref());
            retry.set_error(std::mem::take(&mut self.error));
            self.browser = Some(retry);
        } else {
            self.perform(Save, ctx);
        }
        if let Some(browser) = &mut self.browser {
            browser.after_save = Some(next);
        }
    }
    fn dialogs(&mut self, ctx: &Context) {
        if let Some(action) = self.pending {
            Modal::new(Id::new("confirm")).show(ctx, |ui| {
                ui.heading(crate::i18n::tr("工程有未保存的更改"));
                ui.label(crate::i18n::tr(match action {
                    New => "新工程创建成功后才会切换。取消新建仍保留当前修改。",
                    Close => "选择丢弃将关闭工程，未保存的修改会丢失。",
                    _ => "打开其他工程前可以先保存。取消打开仍保留当前修改。",
                }));
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("取消")).clicked()
                        || ui.input(|i| i.key_pressed(Key::Escape))
                    {
                        self.pending = None;
                    }
                    if ui
                        .button(crate::i18n::tr(if action == Close {
                            "保存并关闭"
                        } else {
                            "保存并继续"
                        }))
                        .clicked()
                    {
                        self.pending = None;
                        self.save_and_continue(action, ctx);
                    }
                    if ui.button(crate::i18n::tr("丢弃并继续")).clicked() {
                        self.pending = None;
                        self.perform(action, ctx);
                    }
                });
            });
            return;
        }
        if let Some(mut browser) = self.browser.take() {
            match browser.show(ctx, &self.icons) {
                None => self.browser = Some(browser),
                Some(None) => {}
                Some(Some(path)) if browser.action == New => {
                    if let Err(e) = self.create_project(path, &browser, ctx) {
                        browser.set_error(e);
                        self.browser = Some(browser);
                    }
                }
                Some(Some(path)) => {
                    if !self.file_action(browser.action, path, ctx) {
                        browser.set_error(std::mem::take(&mut self.error));
                        self.browser = Some(browser);
                    } else if let Some(next) = browser.after_save {
                        self.continue_after_save(next, ctx);
                    }
                }
            }
            return;
        }
        if self.targets.is_some() {
            self.targets_dialog(ctx);
            return;
        }
        if self.help {
            let m=Modal::new(Id::new("help")).show(ctx,|ui|{
                ui.set_width(464.);
                ui.heading(crate::i18n::tr("WattLattice Studio    ·    桌面工作台"));
                ScrollArea::vertical()
                    .max_height((ctx.screen_rect().height() - 130.).max(100.))
                    .show(ui, |ui| {
                        ui.label(crate::i18n::tr("点击「新建工程」填写名称，选择目录和初始电路。点击「创建工程」后自动保存为 .wlproj 文件。"));
                        ui.label(crate::i18n::tr("新建时选择「DAB 设计向导」，可输入电压、功率和频率，预览移相角与电流，再决定是否采用建议匝数。"));
                        ui.label(crate::i18n::tr("在工程总览选择「编辑工况」，可对照电路和磁件的 DAB 预览。应用后，打开相应工作区即可复算。"));
                        ui.label(crate::i18n::tr("点击 SST 可运行单模块仿真。默认参数供试算，导入 T1 可复制当前 DAB 工程的匝比和串联阻抗。"));
                        ui.label(crate::i18n::tr("顶部常驻导航可以切换工作区。Ctrl 或 Cmd 配合 1、2、3 切到工程总览、电力电子、磁件设计。切换页面会保留编辑内容。"));
                        ui.label(crate::i18n::tr("在「电力电子」选择 DAB、Buck、Boost、全桥逆变、LLC、RLC 或空白原理图。拖入元件，点击两个端口接线，用接线点分支。按 R 旋转、Delete 删除、F5 仿真。工程变压器与磁件设计共用绕组。"));
                        ui.label(crate::i18n::tr("DAB 电路可点「工况扫描」。输入多组电压、频率和功率或移相角，按 F5。选择格点后可应用到电路，或导出完整 CSV。"));
                        ui.label(crate::i18n::tr("拖动旋转装配，滚轮缩放，双击磁芯或绕组查看截面。剖切可叠加二维磁芯场。绕组按层建模，匝线为分区标示。"));
                        ui.label(crate::i18n::tr("在「磁件设计 → 绕组设计器」调整层序，拖动截面第二层及后续层可改变公共间距。单击属性值输入数值，或左右拖动微调。"));
                        ui.label(crate::i18n::tr("按 F5 可查看求解各阶段用时及残差曲线。点击右上角的求解编号可再次查看。分析 → 设为基准可记录方案 A，修改参数后再次求解，进入方案对比查看差值。"));
                        ui.label(crate::i18n::tr("在「仿真 → 求解任务」查看本工程最近的磁件求解记录。过程回放可逐步检查网格与磁场，点击收敛曲线可定位迭代步。空格播放或暂停，方向键单步，Esc 返回。"));
                        ui.label(crate::i18n::tr("「交流铜损」用逐匝铜箔模型计算正弦或 DAB 谐波下的损耗。按 F5 复算。目标功率模式计入电路外接阻抗，手动移相时使用参考工况。「频变阻抗耦合」重算 DAB 工作点。「电热迭代」估算绕组和磁芯的稳态平均温度，热阻默认值仅作示例。「二维温度场」按四边换热估算铜箔热点。勾选「逐匝电热反馈」可按各匝均温重算交流场，替代双节点热网络。开启「瞬态热仿真」可查看负载阶跃下的温升并回放温度场。"));
                        ui.label(crate::i18n::tr("窗口漏感模型采用矩形边界和均匀电流层。磁芯截面按 N87 无磁滞曲线独立求解，未反馈至 DAB。环形仅显示磁芯。N97 仅供查表。"));
                        ui.label(crate::i18n::tr("Ctrl / Cmd 配合 N、O、S、Shift+S、Z、K 可新建、打开、保存、另存为、撤销与搜索。"));
                    });
                if ui.button(crate::i18n::tr("关闭")).clicked(){ui.close();}
            });
            if m.should_close() {
                self.help = false;
            }
        }
        if let Some(q) = self.search.as_mut() {
            let mut chosen = None;
            let m = Modal::new(Id::new("search")).show(ctx, |ui| {
                ui.set_width(384.);
                ui.heading(crate::i18n::tr("查找命令"));
                let input = ui.add(
                    TextEdit::singleline(q)
                        .hint_text(crate::i18n::tr("输入名称或关键词"))
                        .desired_width(376.),
                );
                input.request_focus();
                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                let mut options = vec![];
                let query = q.to_lowercase();
                for &act in files::FILE
                    .iter()
                    .chain(files::RIBBONS.iter().flat_map(|r| r.1))
                    .chain([Overview, Magnetics, Undo, Redo].iter())
                    .chain((self.doc.overview && self.doc.circuit.is_dab()).then_some(&EditTargets))
                {
                    let (icon, name) = act.info();
                    if !options.contains(&act)
                        && (name.to_lowercase().contains(&query)
                            || i18n::en(name).to_lowercase().contains(&query)
                            || icon.contains(&query))
                    {
                        options.push(act);
                    }
                }
                if enter {
                    chosen = options.first().copied();
                }
                ScrollArea::vertical().max_height(280.).show(ui, |ui| {
                    for a in options {
                        if ui
                            .selectable_label(false, crate::i18n::tr(a.info().1))
                            .clicked()
                        {
                            chosen = Some(a);
                        }
                    }
                });
            });
            if m.should_close() || chosen.is_some() {
                self.search = None;
            }
            if let Some(a) = chosen {
                self.dispatch(a, ctx);
            }
        }
    }
    fn screenshots(&mut self, ctx: &Context) {
        let Some(dir) = &self.smoke else {
            return;
        };
        if self.worker.is_some() || self.ac.running() || self.circuit.running() {
            return;
        }
        assert!(
            self.doc.overview
                || self.doc.circuit_mode
                || self.doc.ac_mode
                || self.current().is_some(),
            "{}",
            self.error
        );
        let frames = [
            ("overview", View::Model),
            ("new-project", View::Model),
            ("model", View::Model),
            ("cutaway", View::Model),
            ("cut-mesh", View::Model),
            ("exploded", View::Model),
            ("section", View::Section),
            ("window-mesh", View::Section),
            ("core", View::Core),
            ("core-mesh", View::Core),
            ("field", View::Field),
            ("materials", View::Material),
            ("compare", View::Compare),
            ("scan", View::Scan),
            ("designer", View::Scan),
            ("prototypes", View::Samples),
            ("dab", View::Matrix),
            ("solve-process", View::Model),
            ("winding-editor", View::Section),
            ("winding-cut", View::Model),
            ("winding-field", View::Field),
            ("solver-tasks", View::Model),
            ("solver-mesh", View::Model),
            ("solver-replay", View::Model),
            ("solver-delta", View::Model),
            ("circuit-dab", View::Model),
            ("circuit-process", View::Model),
            ("circuit-scope", View::Model),
            ("circuit-rlc", View::Model),
            ("circuit-open", View::Model),
            ("circuit-buck", View::Model),
            ("circuit-boost", View::Model),
            ("circuit-inverter", View::Model),
            ("circuit-llc", View::Model),
            ("ac-foil", View::Model),
            ("ac-eddy", View::Model),
            ("ac-loss", View::Model),
            ("ac-process", View::Model),
            ("ac-compact", View::Model),
            ("circuit-compact", View::Model),
            ("solver-compact", View::Model),
            ("workbench-compact", View::Model),
            ("overview-compact", View::Model),
        ];
        let name = frames[self.capture].0;
        let expected = match name.split('-').next().unwrap() {
            "overview" | "new" => Overview,
            "circuit" => Circuit,
            "ac" => AcLoss,
            "solver" => Tasks,
            _ => Magnetics,
        };
        assert_eq!(self.workspace(), expected, "wrong workspace for {name}");
        if !self.sent
            && matches!(
                name,
                "circuit-dab"
                    | "circuit-rlc"
                    | "circuit-llc"
                    | "circuit-inverter"
                    | "circuit-boost"
                    | "circuit-buck"
            )
        {
            design::save(
                &dir.join(format!("{name}.wlproj")),
                &serde_json::to_vec_pretty(&self.doc).unwrap(),
            )
            .unwrap();
            for (action, suffix) in [
                (CircuitInput, "-input.json"),
                (CircuitOutput, "-results.json"),
                (CircuitCsv, ".csv"),
            ] {
                design::save(
                    &dir.join(format!("{name}{suffix}")),
                    &self.circuit_export(action).unwrap(),
                )
                .unwrap();
            }
        }
        if !self.sent && frames[self.capture].0 == "ac-foil" {
            design::save(
                &dir.join("ac-foil.wlproj"),
                &serde_json::to_vec_pretty(&self.doc).unwrap(),
            )
            .unwrap();
            for kind in [AcInput, AcResults, AcCsv] {
                design::save(&dir.join(kind.filename()), &self.ac_export(kind).unwrap()).unwrap();
            }
        }
        if !self.sent && frames[self.capture].0 == "winding-editor" {
            design::save(
                &dir.join("interleaved.wlproj"),
                &serde_json::to_vec_pretty(&self.doc).unwrap(),
            )
            .unwrap();
            design::save(
                &dir.join("interleaved.obj"),
                self.doc.design.obj().unwrap().as_bytes(),
            )
            .unwrap();
            design::save(
                &dir.join("interleaved.json"),
                &serde_json::to_vec_pretty(&self.doc.design.window()).unwrap(),
            )
            .unwrap();
            design::save(
                &dir.join("interleaved-results.json"),
                &serde_json::to_vec_pretty(&self.current().unwrap().fem).unwrap(),
            )
            .unwrap();
            design::save(&dir.join("solve-log.txt"), self.logs.join("\n").as_bytes()).unwrap();
        }
        if name == "model" && !self.sent {
            design::save(
                &dir.join("assembly.obj"),
                self.doc.design.obj().unwrap().as_bytes(),
            )
            .unwrap();
            design::save(
                &dir.join("assembly.wlproj"),
                &serde_json::to_vec_pretty(&self.doc).unwrap(),
            )
            .unwrap();
        }
        if self.doc.view == View::Core && !self.sent && !self.core_mesh {
            let data = self.magnetic_field().unwrap().as_ref().unwrap();
            design::save(&dir.join("core-field.csv"), magnetic::csv(data).as_bytes()).unwrap();
            design::save(
                &dir.join("core-input.json"),
                &serde_json::to_vec_pretty(&self.doc.design.core_input()).unwrap(),
            )
            .unwrap();
            design::save(
                &dir.join("MFT-100kW.wlproj"),
                &serde_json::to_vec_pretty(&self.doc).unwrap(),
            )
            .unwrap();
        }
        if self.doc.view == View::Scan {
            if self.scan.running() {
                return;
            }
            let data = self.scan.csv(self.doc.design, &self.doc.gaps).unwrap();
            if !self.sent {
                let file = if frames[self.capture].0 == "designer" {
                    "iterations.csv"
                } else {
                    "gap-dataset.csv"
                };
                design::save(&dir.join(file), data.as_bytes()).unwrap();
            }
        }
        if matches!(self.doc.view, View::Samples | View::Matrix) && !self.bench.ready() {
            return;
        }
        if self.doc.view == View::Matrix && !self.sent {
            design::save(
                &dir.join("dab-dataset.csv"),
                self.bench.csv().unwrap().as_bytes(),
            )
            .unwrap();
        }
        let mut done = false;
        ctx.input(|i| {
            for event in &i.events {
                if let Event::Screenshot { image, .. } = event {
                    let pixels: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
                    let name = frames[self.capture].0;
                    image::save_buffer(
                        dir.join(format!("{name}.png")),
                        &pixels,
                        image.width() as u32,
                        image.height() as u32,
                        image::ColorType::Rgba8,
                    )
                    .unwrap();
                    done = true;
                }
            }
        });
        if done {
            self.capture += 1;
            self.sent = false;
            if self.capture == frames.len() {
                self.smoke = None;
                self.permit_close = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
                return;
            }
            self.doc.view = frames[self.capture].1;
            let next = frames[self.capture].0;
            self.camera.cut = matches!(
                next,
                "cutaway" | "cut-mesh" | "solve-process" | "winding-cut"
            );
            self.camera.field = self.camera.cut;
            self.camera.wire = next == "cut-mesh";
            self.doc.exploded = next == "exploded";
            self.mesh = next == "window-mesh";
            self.core_mesh = frames[self.capture].0 == "core-mesh";
            self.core_windings = self.core_mesh;
            self.doc.winding_mode = next == "winding-editor";
            if next == "new-project" {
                self.browser = Some(Browser::new(New, Some(&dir.join("example.wlproj"))));
            } else if next == "model" {
                self.browser = None;
                self.perform(Magnetics, ctx);
            } else if next == "overview-compact" {
                self.perform(Overview, ctx);
            } else if next == "solve-process" {
                self.perform(Run, ctx);
            } else if next == "winding-editor" {
                use wl_studio::winding::{
                    Conductor,
                    Side::{Primary, Secondary},
                };
                self.doc
                    .design
                    .winding
                    .set_sequence(&[Primary, Secondary, Primary]);
                self.doc.design.winding.primary = Conductor::Litz;
                self.doc.gaps = "0.5, 1, 1.5, 2, 3".into();
                self.perform(Run, ctx);
            } else if next == "winding-field" {
                self.console = 0;
            } else if next == "solver-tasks" {
                self.perform(Tasks, ctx);
            } else if next == "solver-mesh" {
                self.tasks.inspect_frame(&self.report, 2, 1);
            } else if next == "solver-replay" {
                self.tasks.inspect_frame(&self.report, 2, 4);
                design::save(
                    &dir.join("solve-replay.json"),
                    &self.recording_json().unwrap(),
                )
                .unwrap();
            } else if next == "solver-delta" {
                self.tasks.show_delta();
            } else if next == "circuit-dab" || next == "circuit-compact" {
                self.doc.design = Design::default();
                self.doc.circuit = Default::default();
                self.circuit = Default::default();
                self.perform(Circuit, ctx);
            } else if next == "circuit-process" {
                self.circuit.timeline = true;
            } else if next == "circuit-scope" {
                self.circuit.timeline = false;
                self.circuit.expanded = true;
            } else if next == "circuit-rlc" {
                self.circuit = Default::default();
                self.doc.circuit = wl_studio::circuit::Graph::rlc();
                self.perform(Circuit, ctx);
            } else if next == "circuit-open" {
                self.doc.circuit.wires.pop();
                self.perform(Run, ctx);
                assert!(self.circuit_export(CircuitCsv).is_err());
            } else if next == "circuit-buck" {
                self.circuit = Default::default();
                self.doc.circuit = wl_studio::circuit::Graph::buck();
                self.perform(Circuit, ctx);
            } else if next == "circuit-boost" {
                self.circuit = Default::default();
                self.doc.circuit = wl_studio::circuit::Graph::boost();
                self.perform(Circuit, ctx);
            } else if next == "circuit-inverter" {
                self.circuit = Default::default();
                self.doc.circuit = wl_studio::circuit::Graph::inverter();
                self.perform(Circuit, ctx);
            } else if next == "circuit-llc" {
                self.circuit = Default::default();
                self.doc.circuit = wl_studio::circuit::Graph::llc();
                self.perform(Circuit, ctx);
            } else if next == "ac-foil" {
                self.doc.design = Design::default();
                self.doc.circuit = Default::default();
                self.perform(AcLoss, ctx);
            } else if next == "ac-eddy" {
                self.ac.mode = ac_plot::Mode::Eddy;
            } else if next == "ac-loss" {
                self.ac.mode = ac_plot::Mode::Loss;
                self.ac.selected = 1;
            } else if next == "ac-process" {
                self.ac.history = true;
                self.ac.mode = ac_plot::Mode::Flux;
            } else if next == "ac-compact" {
                self.ac.history = false;
                self.ac.selected = 2;
                self.ac.mode = ac_plot::Mode::Current;
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(960., 630.)));
            } else if next == "solver-compact" {
                self.doc.design = self.result.as_ref().unwrap().study.design;
                self.doc.circuit_mode = false;
                self.doc.ac_mode = false;
                self.open_tasks(false);
                self.tasks.inspect_frame(&self.report, 3, 6);
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(960., 630.)));
            } else if next == "workbench-compact" {
                self.show_monitor();
            } else if next == "designer" {
                self.scan.refine(self.doc.design, &self.doc.gaps, ctx);
            } else if self.doc.view == View::Scan {
                self.scan.start(self.doc.design, &self.doc.gaps, ctx);
            }
        } else if !self.sent {
            #[cfg(feature = "walkthrough")]
            walkthrough::audit_english(ctx, name);
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
            self.sent = true;
        }
        ctx.request_repaint();
    }
}
impl eframe::App for Studio {
    fn raw_input_hook(&mut self, _ctx: &Context, input: &mut RawInput) {
        // The automated capture window shares the desktop with interactive
        // instances. A manual click must never change a recorded example.
        if self.smoke.is_some() {
            input
                .events
                .retain(|ev| matches!(ev, Event::Screenshot { .. }));
        }
    }

    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.permit_close {
            if self.operating.archive_busy() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            } else if self.dirty() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.pending = Some(Close);
            }
        }
        self.poll();
        self.poll_ac();
        self.poll_circuit();
        self.operating.poll();
        self.sst.poll();
        self.scan.poll();
        typography(ctx, self.doc.font);
        if self.browser.is_none()
            && self.targets.is_none()
            && !self.operating.archive_open()
            && !self.sst.importing()
            && self.pending.is_none()
            && self.search.is_none()
            && !self.help
        {
            for (modifiers, key, action) in [
                (Modifiers::NONE, Key::F5, Run),
                (Modifiers::COMMAND, Key::Num1, Overview),
                (Modifiers::COMMAND, Key::Num2, Circuit),
                (Modifiers::COMMAND, Key::Num3, Magnetics),
                (Modifiers::COMMAND, Key::Num4, Sst),
                (Modifiers::COMMAND, Key::K, Search),
                (Modifiers::COMMAND | Modifiers::SHIFT, Key::S, SaveAs),
                (Modifiers::COMMAND, Key::S, Save),
                (Modifiers::COMMAND, Key::O, Open),
                (Modifiers::COMMAND, Key::N, New),
                (Modifiers::COMMAND | Modifiers::SHIFT, Key::Z, Redo),
                (Modifiers::COMMAND, Key::Z, Undo),
                (Modifiers::COMMAND, Key::Y, Redo),
                (Modifiers::NONE, Key::F1, Help),
            ] {
                if (!ctx.wants_keyboard_input() || !matches!(action, Undo | Redo))
                    && ctx.input_mut(|i| i.consume_key(modifiers, key))
                {
                    ctx.memory_mut(|m| m.stop_text_input());
                    self.dispatch(action, ctx);
                }
            }
        }
        self.layout(ctx);
        self.dialogs(ctx);
        self.screenshots(ctx);
    }
}
fn main() -> eframe::Result {
    let mut args = std::env::args_os().skip(1);
    let mut first = args.next();
    #[cfg(feature = "walkthrough")]
    if first.as_deref() == Some(std::ffi::OsStr::new("--walkthrough")) {
        return walkthrough::run(
            PathBuf::from(args.next().expect("--walkthrough NEW_DIRECTORY")),
            args.next().map(PathBuf::from),
        );
    }
    let show_tasks = first.as_deref() == Some(std::ffi::OsStr::new("--tasks"));
    if show_tasks {
        first = args.next();
    }
    let (smoke, file) = if first.as_deref() == Some(std::ffi::OsStr::new("--smoke")) {
        let dir = PathBuf::from(args.next().expect("--smoke DIRECTORY"));
        std::fs::create_dir_all(&dir).unwrap();
        (Some(dir), None)
    } else {
        (None, first.map(PathBuf::from))
    };
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("WattLattice Studio")
            .with_icon(icon_data())
            .with_inner_size([1440., 910.])
            .with_min_inner_size([960., 630.]),
        ..Default::default()
    };
    eframe::run_native(
        "WattLattice Studio",
        options,
        Box::new(move |cc| {
            let mut studio = Studio::new(&cc.egui_ctx, smoke, file);
            if show_tasks {
                studio.perform(Tasks, &cc.egui_ctx);
            }
            Ok(Box::new(studio))
        }),
    )
}

#[cfg(test)]
mod interaction_tests;
