use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fmt::Write as _,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};
use wl_studio::cad::{Assembly, Layer, Stack};
use wl_studio::winding::{Side, Winding};
use wl_studio::Outcome;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum View {
    Model,
    Section,
    Core,
    Field,
    Material,
    Scan,
    Compare,
    Samples,
    Matrix,
}
pub const VIEWS: [(View, &str, &str); 9] = [
    (View::Model, "box", "三维模型"),
    (View::Section, "vector-square", "绕组截面"),
    (View::Core, "magnet", "磁芯截面"),
    (View::Field, "waypoints", "磁场分布"),
    (View::Material, "magnet", "磁性材料"),
    (View::Scan, "chart-column", "参数扫描"),
    (View::Compare, "split", "方案对比"),
    (View::Samples, "list-checks", "样机对照"),
    (View::Matrix, "table-2", "DAB 基准"),
];

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Grade {
    N87,
    N97,
}
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Design {
    pub width: f64,
    pub height: f64,
    pub length: f64,
    pub edge: f64,
    pub np: u32,
    pub ns: u32,
    pub tp: f64,
    pub ts: f64,
    pub coil: f64,
    pub gap: f64,
    pub mesh: f64,
    pub vin: f64,
    pub vout: f64,
    pub khz: f64,
    pub kw: f64,
    pub limit: f64,
    pub grade: Grade,
    pub area: f64,
    pub mass: f64,
    #[serde(default)]
    pub geometry: wl_studio::core_fem::Geometry,
    #[serde(default)]
    pub winding: Winding,
}
impl Default for Design {
    fn default() -> Self {
        Self {
            width: 22.,
            height: 100.,
            length: 300.,
            edge: 2.,
            np: 20,
            ns: 10,
            tp: 6.,
            ts: 6.,
            coil: 94.,
            gap: 1.5,
            mesh: 0.5,
            vin: 800.,
            vout: 320.,
            khz: 50.,
            kw: 100.,
            limit: 260.,
            grade: Grade::N87,
            area: 4000.,
            mass: 3.2,
            geometry: Default::default(),
            winding: Winding::default(),
        }
    }
}
impl Design {
    pub fn stack(self) -> Stack {
        Stack {
            height: self.coil,
            edge: self.edge,
            gap: self.gap,
            turns: [self.np, self.ns],
            thickness: [self.tp, self.ts],
            winding: self.winding,
        }
    }
    pub fn layers(self) -> Vec<(Side, Layer)> {
        self.stack().layers().unwrap_or_default()
    }
    pub fn max_gap(self) -> f64 {
        self.stack().max_gap(self.width)
    }
    pub fn assembly(self, cut: bool) -> Result<Assembly, String> {
        Assembly::build(&self.core_input(), self.stack(), cut)
    }
    pub fn obj(self) -> Result<String, String> {
        self.assembly(false)?.obj()
    }
    pub fn core_input(self) -> wl_studio::core_fem::Input {
        wl_studio::core_fem::Input {
            schema: "wl.core-fem.v1".into(),
            geometry: self.geometry,
            window_mm: [self.width, self.height],
            area_mm2: self.area,
            turns: self.np,
            volts: self.vin,
            frequency_hz: self.khz * 1000.,
            material: format!("{:?}", self.grade),
        }
    }
    pub fn window(self) -> Value {
        let stack = self.stack();
        let bottom = stack.start(self.height);
        let layers: Vec<_> = self
            .layers()
            .into_iter()
            .enumerate()
            .map(|(i, (side, layer))| {
                let sign = if side == Side::Primary { 1 } else { -1 };
                json!({"turns":sign*i64::from(layer.turns),
                "gap_before_mm":if i==0 {self.edge} else {self.gap},
                "thickness_mm":layer.thickness, "height_mm":stack.height, "bottom_mm":bottom})
            })
            .collect();
        json!({"schema":"wl.window.v1","width_mm":self.width,"height_mm":self.height,
        "path_mm":[self.length,0,0],"mesh_mm":self.mesh,"secondary_offsets_mm":[0],
        "layers":layers,
        "dab":{"vin_v":self.vin,"vout_v":self.vout,"frequency_hz":self.khz*1000.,
        "target_w":self.kw*1000.,"peak_limit_a":self.limit,"external_uh":0,"resistance_mohm":0}})
    }
    pub fn check(self) -> Result<(), String> {
        if !(1..=1000).contains(&self.np) || !(1..=1000).contains(&self.ns) {
            return Err("匝数应在 1 至 1000 之间".into());
        }
        if [
            self.height,
            self.width,
            self.coil,
            self.length,
            self.tp,
            self.ts,
            self.mesh,
            self.vin,
            self.vout,
            self.khz,
            self.kw,
            self.limit,
            self.area,
            self.mass,
        ]
        .iter()
        .any(|v| !(0.001..=1e6).contains(v))
            || !self.edge.is_finite()
            || !self.gap.is_finite()
            || self.edge < 0.
            || self.gap < 0.
            || self.area < 1.
            || self.mass > 1e5
            || self.vin < 1.
            || self.khz > 10000.
        {
            return Err("请检查正值参数及材料激励范围".into());
        }
        let stack = self.stack();
        stack.layers()?;
        if self.coil > self.height || self.edge + self.tp + self.ts > self.width * (1. + 1e-12) {
            return Err("绕组超出磁芯窗口，请调整边距、厚度或绕组高度".into());
        }
        if stack.end() > self.width * (1. + 1e-12) {
            return Err(format!(
                "{} 层绕组超出窗口，层间距上限 {:.3} mm",
                self.winding.count,
                self.max_gap()
            ));
        }
        Ok(())
    }
    pub fn solve(self) -> Result<Results, String> {
        self.solve_with_progress(|_| {})
    }
    pub fn solve_with_progress(
        self,
        entering: impl FnMut(wl_studio::WindowStage),
    ) -> Result<Results, String> {
        self.solve_window(|bytes| wl_studio::solve_with_progress(bytes, entering))
    }
    pub fn solve_traced(
        &self,
        entering: impl FnMut(wl_studio::WindowStage) -> bool,
        mesh: impl FnMut(wl_studio::WindowMesh) -> bool,
    ) -> Result<Results, String> {
        self.solve_window(|bytes| wl_studio::solve_traced(bytes, entering, mesh))
    }
    pub fn core_report(self) -> Result<wl_materials::Report, String> {
        wl_materials::evaluate(&wl_materials::Input {
            schema: "wl.core.v1".into(),
            material: format!("{:?}", self.grade),
            area_mm2: self.area,
            mass_kg: self.mass,
            turns: self.np,
            volts: self.vin,
            frequency_hz: self.khz * 1000.,
        })
    }
    fn solve_window(
        self,
        solve: impl FnOnce(&[u8]) -> Result<Outcome, String>,
    ) -> Result<Results, String> {
        self.check()?;
        let core = self.core_report()?;
        let fem = solve(self.window().to_string().as_bytes())?;
        Ok(Results {
            design: self,
            core,
            fem,
        })
    }
}

#[derive(Debug)]
pub struct Results {
    pub design: Design,
    pub fem: Outcome,
    pub core: wl_materials::Report,
}
impl Results {
    pub fn field_csv(&self) -> String {
        let f = &self.fem;
        let mut s = String::from("x0_mm,x1_mm,y0_mm,y1_mm,B_rms_uT_at_1A\n");
        for (i, b) in f.field.iter().enumerate() {
            let x = i % (f.x_mm.len() - 1);
            let y = i / (f.x_mm.len() - 1);
            writeln!(
                &mut s,
                "{},{},{},{},{}",
                f.x_mm[x],
                f.x_mm[x + 1],
                f.y_mm[y],
                f.y_mm[y + 1],
                b
            )
            .unwrap();
        }
        s
    }
    pub fn waves_csv(&self) -> String {
        pairs("time_us,primary_A", &self.fem.trace)
    }
    pub fn bh_csv(&self) -> String {
        pairs("H_A_per_m,B_mT_N87_850Hz_fit", &self.core.bh)
    }
}
fn pairs(header: &str, points: &[(f64, f64)]) -> String {
    let mut s = format!("{header}\n");
    for (x, y) in points {
        writeln!(s, "{x},{y}").unwrap();
    }
    s
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Project {
    schema: String,
    pub design: Design,
    pub reference: Design,
    pub view: View,
    #[serde(default)]
    pub overview: bool,
    #[serde(default)]
    pub winding_mode: bool,
    #[serde(default)]
    pub ac_mode: bool,
    #[serde(default)]
    pub ac: wl_studio::ac::Settings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thermal: Option<wl_studio::thermal::Settings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heat: Option<wl_studio::ac::HeatRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fringing: Option<crate::ac::GapSettings>,
    #[serde(default)]
    pub circuit_mode: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sst_mode: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sst: Option<wl_studio::sst::Input>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sst_layout: Option<crate::sst::LayoutSettings>,
    /// Preserve the user's device parameters while the averaged model is active.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sst_inactive: Option<wl_studio::sst::Switching>,
    #[serde(default)]
    pub circuit: wl_studio::circuit::Graph,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measurement: Option<wl_studio::circuit::measurement::Settings>,
    #[serde(default, skip_serializing_if = "crate::operating::Settings::empty")]
    pub sweep_settings: crate::operating::Settings,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub operating_view: bool,
    pub font: u8,
    pub grid: bool,
    pub exploded: bool,
    #[serde(default = "example_gaps")]
    pub gaps: String,
}
fn example_gaps() -> String {
    crate::sweep::EXAMPLE.into()
}
impl Default for Project {
    fn default() -> Self {
        Self {
            schema: "wl.desktop.v1".into(),
            design: Design::default(),
            reference: Design {
                gap: 2.,
                ..Design::default()
            },
            view: View::Model,
            overview: true,
            winding_mode: false,
            ac_mode: false,
            ac: Default::default(),
            thermal: None,
            heat: None,
            fringing: None,
            circuit_mode: false,
            sst_mode: false,
            sst: None,
            sst_layout: None,
            sst_inactive: None,
            circuit: Default::default(),
            sweep_settings: Default::default(),
            measurement: None,
            operating_view: false,
            font: crate::theme::DEFAULT_FONT,
            grid: true,
            exploded: false,
            gaps: example_gaps(),
        }
    }
}
impl Project {
    pub(super) fn check_heat(&self) -> Result<(), String> {
        if self.fringing.is_some_and(|g| g.loaded) && !self.ac.coupled {
            return Err(wl_studio::ac::loaded::NEED_COUPLED.into());
        }
        if self.fringing.is_some()
            && (!self.ac.dab || self.heat.is_some() || self.thermal.is_some())
        {
            return Err(wl_studio::ac::fringing::NEED_FIXED.into());
        }
        if let Some(heat) = self.heat {
            heat.check()?;
            if heat.assembly.is_some() && !(self.ac.dab && self.ac.coupled) {
                return Err("磁芯热场需要 DAB 频变阻抗耦合".into());
            }
            if heat.feedback && self.thermal.is_some() {
                return Err("逐匝反馈与双节点热网络不能同时启用".into());
            }
            if heat.feedback && self.ac.dab && !self.ac.coupled {
                return Err("逐匝反馈需要开启 DAB 频变阻抗耦合".into());
            }
            if self.thermal.is_some_and(|t| t.ambient_c != heat.ambient_c) {
                return Err("二维热场与热网络须使用相同的环境温度".into());
            }
        }
        Ok(())
    }

    pub fn uses_transformer(&self) -> bool {
        self.circuit
            .parts
            .iter()
            .any(|p| p.kind == wl_studio::circuit::Kind::Transformer)
    }
    // The magnetic analysis uses a power target and no extra series impedance.
    // A manually imposed phase or a series component changes the circuit only.
    pub fn independent_dab(&self) -> bool {
        use wl_studio::circuit::Kind;
        let g = &self.circuit;
        !self.uses_transformer()
            || !g.is_dab()
            || g.manual_phase
            || g.parts
                .iter()
                .any(|p| matches!(p.kind, Kind::Inductor | Kind::Resistor) && p.value != 0.)
    }
    pub fn magnetic_relation(&self) -> &'static str {
        if !self.uses_transformer() {
            "未接入当前电路"
        } else if self.circuit.is_mna() {
            "电路使用匝比和漏感"
        } else if self.independent_dab() {
            "共用磁件，工况独立"
        } else {
            "共用 DAB 目标工况"
        }
    }
    pub fn circuit_inputs(&self) -> String {
        use wl_studio::circuit::Kind;
        let g = &self.circuit;
        let d = self.design;
        if g.parts.is_empty() {
            return "尚未添加元件".into();
        }
        if g.is_dab() {
            let set = if g.manual_phase {
                format!("移相 {}°", g.phase_deg)
            } else {
                format!("{} kW", d.kw)
            };
            return format!("{} / {} V   ·   {} kHz   ·   {set}", d.vin, d.vout, d.khz);
        }
        let mut sources = g.parts.iter().filter(|p| p.kind == Kind::Source);
        let Some(v) = sources.next() else {
            return "尚未接入电源".into();
        };
        let input = if sources.next().is_some() {
            format!("{} {} V", v.label(), v.value)
        } else {
            format!("{} V", v.value)
        };
        if g.is_mna() && g.parts.iter().any(|p| p.kind.is_switch()) {
            format!(
                "{input}   ·   {} kHz   ·   PWM {}%",
                g.pwm.frequency_khz, g.pwm.duty_pct
            )
        } else {
            format!("{input}   ·   {} µs", g.duration_us)
        }
    }
    pub fn with_circuit(circuit: wl_studio::circuit::Graph, font: u8) -> Self {
        Self {
            circuit,
            font,
            ..Self::default()
        }
    }

    pub fn read(path: &Path) -> Result<(Self, bool), String> {
        if fs::metadata(path).map_err(|e| e.to_string())?.len() > 1_048_576 {
            return Err("工程文件超过 1 MiB".into());
        }
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        Self::parse(&bytes)
    }
    pub fn parse(bytes: &[u8]) -> Result<(Self, bool), String> {
        let v: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        let legacy = v["schema"] == "wl.studio.v2";
        let p: Self = if legacy {
            let read = |key: &str, gap: &str| -> Result<Design, String> {
                let index = v[key].as_u64().ok_or("旧工程方案编号无效")?;
                let mut d = Design {
                    gap: v[gap].as_f64().ok_or("缺少绕组间距")?,
                    ..Design::default()
                };
                if index >= 7 {
                    let mut inputs = serde_json::to_value(d).unwrap();
                    let old = v["studies"][(index - 7) as usize]
                        .as_object()
                        .ok_or("找不到原工程方案")?;
                    for k in [
                        "width", "height", "length", "np", "ns", "coil", "tp", "ts", "gap", "edge",
                        "mesh",
                    ] {
                        inputs[k] = old.get(k).ok_or("原工程参数不全")?.clone();
                    }
                    d = serde_json::from_value(inputs).map_err(|e| e.to_string())?;
                }
                Ok(d)
            };
            Self {
                design: read("active", "gap_mm")?,
                reference: read("reference", "base_mm")?,
                view: match v["view"].as_str() {
                    Some("compare") => View::Compare,
                    Some("section") => View::Section,
                    Some("field") => View::Field,
                    _ => View::Model,
                },
                overview: false,
                font: match v["fs"].as_u64() {
                    Some(12) => 12,
                    Some(13) => 13,
                    Some(16) => 16,
                    _ => 14,
                },
                grid: v["grid"].as_bool().unwrap_or(true),
                exploded: v["exploded"].as_bool().unwrap_or(false),
                ..Self::default()
            }
        } else if v["schema"] == "wl.desktop.v1" {
            serde_json::from_value(v).map_err(|e| e.to_string())?
        } else {
            return Err("无法识别的工程版本".into());
        };
        if !matches!(p.font, 12 | 13 | 14 | 16) {
            return Err("工程字号无效".into());
        }
        p.design.check()?;
        p.ac.check()?;
        if let Some(settings) = p.thermal {
            settings.check()?;
            if !p.ac.coupled {
                return Err("电热迭代需要开启频变阻抗耦合".into());
            }
        }
        p.check_heat()?;
        p.circuit.validate()?;
        if let Some(sw) = &p.sst_inactive {
            if p.sst.as_ref().is_some_and(|p| p.switching.is_some()) {
                return Err("Conflicting SST device parameters".into());
            }
            wl_studio::sst::Input {
                switching: Some(sw.clone()),
                ..Default::default()
            }
            .validate()?;
        }
        if let Some(layout) = &p.sst_layout {
            layout.validate()?;
        }
        if let Some(input) = &p.sst {
            input.validate()?;
        }
        if [p.overview, p.ac_mode, p.circuit_mode, p.sst_mode]
            .into_iter()
            .filter(|v| *v)
            .count()
            > 1
        {
            return Err("工程只能指定一个启动页面".into());
        }
        if p.operating_view && (!p.circuit_mode || !p.circuit.is_dab()) {
            return Err("工况扫描需要 DAB 电路工作区".into());
        }
        p.reference.check()?;
        Ok((p, legacy))
    }
}

/// Keep a project name portable and visible in the file browser on all hosts.
pub fn new_project_path(directory: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    let stem = match name.rsplit_once('.') {
        Some((stem, ext)) if ext.eq_ignore_ascii_case("wlproj") => stem.trim_end(),
        _ => name,
    };
    if stem.is_empty() {
        return Err("请输入工程名称".into());
    }
    if stem.starts_with('.') || stem.ends_with('.') {
        return Err("工程名称不能以点开头或结尾".into());
    }
    if stem.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || stem.chars().any(char::is_control)
    {
        return Err(r#"工程名称不能包含 / \ : * ? " < > | 或控制字符"#.into());
    }
    // Windows reserves device names even with an extension, e.g. COM1.v2.
    let base = stem
        .split('.')
        .next()
        .unwrap()
        .trim_end()
        .to_ascii_uppercase();
    let port = base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"));
    if matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || port.is_some_and(|n| n.chars().count() == 1 && "123456789¹²³".contains(n))
    {
        return Err("此名称为 Windows 系统保留名，请更换工程名称".into());
    }
    if !directory.is_dir() {
        return Err("保存目录不存在或无法访问，请选择已有文件夹".into());
    }
    Ok(directory.join(format!("{stem}.wlproj")))
}

/// A new project must never replace an existing file, even on a name race.
pub fn create_project(path: &Path, project: &Project) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(project).map_err(|e| e.to_string())?;
    Project::parse(&bytes)?;
    let mut file = fs::File::create_new(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => "同名工程已存在，请更换名称或保存位置".to_owned(),
        std::io::ErrorKind::PermissionDenied => "没有写入权限，请选择其他保存位置".to_owned(),
        _ => format!("无法创建工程，{e}"),
    })?;
    if let Err(e) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(format!("工程写入失败，{e}"));
    }
    Ok(())
}

// A valid destination may already use the entire filesystem component limit.
// Use short sibling names and claim each one exclusively, even after a crash
// leaves a file from an earlier process with the same PID.
fn create_sibling(path: &Path) -> io::Result<(PathBuf, fs::File)> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    for _ in 0..128 {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let tmp = path.with_file_name(format!(".wl-{}-{id}.tmp", std::process::id()));
        if tmp.as_os_str().eq_ignore_ascii_case(path.as_os_str()) {
            continue;
        }
        match fs::File::create_new(&tmp) {
            Ok(file) => return Ok((tmp, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

// Replace only after a successful write and sync, so a failure preserves the old file.
pub fn save(path: &Path, contents: &[u8]) -> io::Result<()> {
    let (tmp, mut file) = create_sibling(path)?;
    let result = (|| {
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_project_names_are_portable_and_preserve_revisions() {
        let dir = std::env::temp_dir();
        for name in [
            "",
            " ",
            ".wlproj",
            "..",
            "../other",
            r"C:\Temp",
            "v1.",
            "a:b",
            "a*b",
            "con",
            "AuX.v1",
            "NUL.wlproj",
            "COM1",
            "lpt².txt",
            "a\nb",
        ] {
            assert!(new_project_path(&dir, name).is_err(), "{name:?}");
        }
        for name in [
            "变压器 2.v1.0",
            "变压器 2.v1.0.wlproj",
            " 变压器 2.v1.0.WLPROJ ",
        ] {
            assert_eq!(
                new_project_path(&dir, name).unwrap(),
                dir.join("变压器 2.v1.0.wlproj")
            );
        }
    }

    #[test]
    fn new_project_roundtrip_never_overwrites_and_reports_directory_errors() {
        let dir = std::env::temp_dir().join(format!("wl-project-create-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let project = Project::with_circuit(wl_studio::circuit::Graph::buck(), 12);
        let file = new_project_path(&dir, "测试.v1").unwrap();
        let missing = dir.join("missing");
        assert!(new_project_path(&missing, "a").is_err());
        assert!(create_project(&missing.join("a.wlproj"), &project).is_err());
        create_project(&file, &project).unwrap();
        assert!(new_project_path(&file, "a").is_err());
        assert!(create_project(&file.join("a.wlproj"), &project).is_err());
        let other = Project {
            font: 16,
            ..Project::default()
        };
        assert!(create_project(&file, &other)
            .unwrap_err()
            .contains("已存在"));
        assert_eq!(Project::read(&file).unwrap(), (project, false));
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn saving_a_project_with_a_255_character_filename_preserves_changes() {
        let dir = std::env::temp_dir().join(format!("wl-long-name-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = new_project_path(&dir, &"x".repeat(255 - ".wlproj".len())).unwrap();
        let mut project = Project::default();
        create_project(&path, &project).unwrap();
        project.font = 16;
        save(&path, &serde_json::to_vec_pretty(&project).unwrap()).unwrap();
        assert_eq!(Project::read(&path).unwrap(), (project, false));
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn concurrent_saves_in_one_folder_keep_their_own_contents() {
        let dir = std::env::temp_dir().join(format!("wl-parallel-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let barrier = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            for i in 0..4 {
                let path = dir.join(format!("export-{i}.csv"));
                let barrier = &barrier;
                scope.spawn(move || {
                    barrier.wait();
                    save(&path, &[i; 4096]).unwrap();
                });
            }
        });
        for i in 0..4 {
            let path = dir.join(format!("export-{i}.csv"));
            assert_eq!(fs::read(&path).unwrap(), [i; 4096]);
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn failed_replacement_leaves_no_temporary_file() {
        let dir = std::env::temp_dir().join(format!("wl-replace-{}", std::process::id()));
        let target = dir.join("occupied.wlproj");
        fs::create_dir_all(&target).unwrap();
        assert!(save(&target, b"contents").is_err());
        fs::remove_dir(target).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn new_project_reports_read_only_directory() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("wl-read-only-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = new_project_path(&dir, "示例").unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o500)).unwrap();
        // Privileged test runners can bypass directory permissions.
        let probe = dir.join("probe");
        let writable = fs::File::create_new(&probe).is_ok();
        let result = create_project(&file, &Project::default());
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        if writable {
            fs::remove_file(probe).unwrap();
            fs::remove_file(file).unwrap();
        } else {
            assert!(result.unwrap_err().contains("权限"));
            assert!(!file.exists());
        }
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn roundtrip() {
        let p = Project::default();
        let buf = serde_json::to_vec(&p).unwrap();
        assert_eq!(Project::parse(&buf).unwrap(), (p, false));
        assert!(Project::parse(b"{}").is_err());
        let legacy =
            br#"{"schema":"wl.studio.v2","gap_mm":0.5,"base_mm":2,"active":0,"reference":3}"#;
        let (p, imported) = Project::parse(legacy).unwrap();
        assert!(imported);
        assert_eq!(p.design.gap, 0.5);
    }
    #[test]
    fn older_desktop_project_preserves_font_and_defaults_only_missing_geometry() {
        let mut saved = serde_json::to_value(Project::default()).unwrap();
        saved["font"] = json!(14);
        saved["design"].as_object_mut().unwrap().remove("geometry");
        saved["design"].as_object_mut().unwrap().remove("winding");
        saved["reference"]["geometry"]["gap_mm"] = json!(0.5);
        let (p, legacy) = Project::parse(&serde_json::to_vec(&saved).unwrap()).unwrap();
        assert!(!legacy);
        assert_eq!(p.font, 14);
        assert_eq!(p.design.geometry, Default::default());
        assert_eq!(p.design.winding.sequence(), "P-S");
        assert_eq!(p.reference.geometry.gap_mm, 0.5);
        assert_eq!(
            Project::parse(&serde_json::to_vec(&p).unwrap()).unwrap().0,
            p
        );
    }
    #[test]
    fn reference_case() {
        let d = Design::default();
        let r = d.solve().unwrap();
        assert!((r.fem.leakage_uh - 8.474238502382383).abs() < 1e-9);
        assert_eq!(r.field_csv().lines().count(), 8801);
        assert_eq!(r.waves_csv().lines().count(), 258);
        assert_eq!(r.bh_csv().lines().count(), 302);
        assert_eq!(r.core.peak_mt, 50.);
        let r = Design { gap: 5., ..d }.solve().unwrap();
        assert!(r.fem.peak_a.is_none());
        assert_eq!(r.waves_csv().lines().count(), 1);
        assert!(Design { gap: 20., ..d }.check().is_err());
    }
    #[test]
    fn interleaving_changes_leakage_but_keeps_total_turns() {
        use wl_studio::winding::{
            Conductor,
            Side::{Primary as P, Secondary as S},
        };
        let mut d = Design::default();
        d.winding.set_sequence(&[P, S, P]);
        d.winding.primary = Conductor::Litz;
        let p = Project {
            design: d,
            ..Project::default()
        };
        assert_eq!(
            Project::parse(&serde_json::to_vec(&p).unwrap()).unwrap().0,
            p
        );
        assert_eq!(d.max_gap(), 4.);
        let study = d.window();
        let layers = study["layers"].as_array().unwrap();
        assert_eq!(
            layers
                .iter()
                .map(|v| v["turns"].as_i64().unwrap())
                .collect::<Vec<_>>(),
            [10, -10, 10]
        );
        let result = d.solve().unwrap();
        assert_eq!(result.fem.ratio, 2.);
        assert!(result.fem.leakage_uh > 0. && result.fem.leakage_uh < 8.474);
        println!(
            "P-S-P leakage {:.6} uH, status {}",
            result.fem.leakage_uh, result.fem.status
        );
        d.winding.primary = Conductor::Foil;
        assert_eq!(result.fem.leakage_uh, d.solve().unwrap().fem.leakage_uh);
        d.winding.set_sequence(&[S, P, P, S, P]);
        let sections = d.layers();
        assert_eq!(
            sections.iter().map(|(_, l)| l.turns).collect::<Vec<_>>(),
            [5, 7, 7, 5, 6]
        );
        assert!((sections.last().unwrap().1.end() - d.stack().end()).abs() < 1e-10);
        assert_eq!(d.solve().unwrap().fem.ratio, 2.);
        assert!(Design { gap: 2.1, ..d }.check().is_err());
        assert!(Design { np: 2, ..d }.check().is_err());
        d.winding.set_sequence(&[S, S]);
        assert!(d.check().is_err());
        d.winding.count = usize::MAX;
        assert!(d.check().is_err());
    }
}
#[cfg(test)]
mod cad_tests {
    use super::*;
    use wl_studio::cad::{window_grid, Part, Solid};

    fn bounds(s: &Solid, axis: usize) -> [f64; 2] {
        s.points
            .iter()
            .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], p| {
                [lo.min(p[axis]), hi.max(p[axis])]
            })
    }

    fn check_closed(body: &Solid) -> f64 {
        use std::collections::BTreeSet;
        let mut edges = BTreeSet::new();
        let mut volume = 0.;
        for face in &body.faces {
            let [i, j, k] = face.ids;
            for (a, b) in [(i, j), (j, k), (k, i)] {
                assert!(a != b && edges.insert((a, b)));
            }
            let [[x, y, z], [u, v, w], [r, s, t]] = face.ids.map(|i| body.points[i]);
            volume += (x * (v * t - w * s) + y * (w * r - u * t) + z * (u * s - v * r)) / 6.;
        }
        assert!(volume > 0.);
        assert!(edges.iter().all(|&(i, j)| edges.contains(&(j, i))));
        volume
    }
    #[test]
    fn interleaved_cut_and_obj_mark_all_series_layers() {
        use wl_studio::winding::{
            Conductor,
            Side::{Primary as P, Secondary as S},
        };
        let mut d = Design::default();
        d.winding.set_sequence(&[P, S, P, S]);
        d.winding.secondary = Conductor::Litz;
        let cut = d.assembly(true).unwrap();
        assert_eq!(cut.solids.len(), 8);
        let (x, _) = window_grid(d.window().to_string().as_bytes()).unwrap();
        for (body, (side, layer)) in cut.solids.iter().skip(1).step_by(2).zip(d.layers()) {
            check_closed(body);
            assert_eq!(body.turns, layer.turns);
            assert_eq!(body.conductor, Some(d.winding.conductor(side)));
            for &[_, y, z] in &body.points {
                if y == 0. && z < d.width / 2. {
                    assert!(x.iter().any(|a| (a - (d.width / 2. - z)).abs() < 1e-9));
                }
            }
        }
        let obj = d.obj().unwrap();
        assert!(obj.contains("o primary_2\n# turns 10 conductor Foil"));
        assert!(obj.contains("o secondary_2\n# turns 5 conductor Litz"));
        assert!(obj.contains("o interlayer_space_3\n"));
    }
    #[test]
    fn closed_envelopes_and_midplane_match_both_fem_models() {
        let mut d = Design {
            width: 26.,
            height: 108.,
            coil: 91.,
            tp: 5.,
            ts: 7.,
            gap: 2.,
            area: 3600.,
            ..Design::default()
        };
        d.geometry.wall_mm = 24.;
        d.geometry.gap_mm = 0.5;
        let full = d.assembly(false).unwrap();
        let cut = d.assembly(true).unwrap();
        assert_eq!(bounds(&full.solids[0], 0), [-78., 78.]);
        assert_eq!(bounds(&full.solids[0], 1), [-75., 75.]);
        assert_eq!(bounds(&full.solids[0], 2), [-37., 37.]);
        let (x, y) = window_grid(d.window().to_string().as_bytes()).unwrap();
        let mut captured = vec![];
        let f = d
            .solve_traced(
                |_| true,
                |mesh| {
                    captured.push(mesh);
                    true
                },
            )
            .unwrap();
        assert_eq!(captured.len(), 2);
        assert_eq!(captured[1].x_mm, x);
        assert_eq!(captured[1].y_mm, y);
        assert_eq!(x, f.fem.x_mm);
        assert_eq!(y, f.fem.y_mm);
        for (body, slice) in full.solids.iter().zip(&cut.solids) {
            let volume = check_closed(body);
            assert!((check_closed(slice) * 2. / volume - 1.).abs() < 1e-10);
            assert_eq!(bounds(slice, 1)[0], 0.);
            if matches!(slice.part, Part::Primary | Part::Secondary) {
                for &[u, v, w] in &slice.points {
                    if v == 0. && w <= d.width / 2. {
                        assert!(x.iter().any(|a| (a - (d.width / 2. - w)).abs() < 1e-9));
                        assert!(y.iter().any(|b| (b - (d.height / 2. + u)).abs() < 1e-9));
                    }
                }
            }
        }
        let field = d.core_input().solve().unwrap();
        assert_eq!(field.cells.len(), full.cells);
        let mut nt = 0;
        let body = &cut.solids[0];
        for face in &body.faces {
            if let Some(j) = face.cell {
                nt += 1;
                let cell = &field.cells[j];
                assert!(!cell.air);
                let [i, j, k] = cell.ids;
                for (pt, id) in face.ids.iter().zip([i, k, j]) {
                    let [x, y] = field.points_mm[id];
                    assert_eq!(body.points[*pt], [y, 0., x]);
                }
            }
        }
        assert_eq!(nt, field.cells.iter().filter(|c| !c.air).count());
        assert!(nt < field.cells.len());
    }
    #[test]
    fn clearance_zero_gap_and_toroid() {
        let mut d = Design::default();
        assert!(d
            .assembly(false)
            .unwrap()
            .obj()
            .unwrap()
            .contains("o interlayer_space"));
        d.coil = d.height;
        let clash = d.assembly(false).unwrap();
        assert_eq!(clash.clearance, Some(-4.));
        assert!(clash.obj().is_err());
        d.coil = 86.;
        d.edge = 0.;
        d.gap = 0.;
        let full = d.assembly(false).unwrap();
        assert_eq!(full.solids.len(), 3);
        for body in &full.solids {
            check_closed(body);
        }
        d.geometry.toroid = true;
        let ring = d.assembly(false).unwrap();
        assert_eq!(ring.solids.len(), 1);
        assert_eq!(bounds(&ring.solids[0], 0), [-60., 60.]);
        assert!(ring.clearance.is_none());
        check_closed(&ring.solids[0]);
    }
}
