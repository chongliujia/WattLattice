//! Optional real-window acceptance test. Only raw egui events edit the document.
//! Run with --features walkthrough -- --walkthrough NEW_DIRECTORY.
use super::*;
use std::{collections::VecDeque, fs, time::Instant};

enum Step {
    Click(&'static str),
    Field(&'static str),
    Type(&'static str),
    Key(Key),
    Command(Key),
    SaveCopy,
    Inductor,
    Roll,
    Compact,
    Wide,
    Capture(&'static str),
}

fn scenario() -> VecDeque<Step> {
    use Step::{Capture, Click, Command, Field, Key as Press, Type};
    let mut steps: VecDeque<_> = [
        Step::Wide,
        Capture("overview-en"),
        Click("中文"),
        Capture("overview-zh"),
        Command(Key::Num3),
        Capture("magnetics-zh"),
        Click("EN"),
        Capture("magnetics-en"),
        Click("中文"),
        Click("磁芯截面"),
        Capture("core-zh"),
        Click("EN"),
        Capture("core-en"),
        Click("3D Model"),
        Command(Key::Num1),
        Click("中文"),
        Click("新建工程"),
        Type("隔离电源验证"),
        Capture("01-create"),
        Click("创建工程"),
        Capture("02-blank-project"),
        Click("打开原理图"),
        Capture("03-blank-canvas"),
        Click("电路模板"),
        Click("DAB 双有源桥"),
        Capture("04-dab"),
        Click("指定移相角"),
        Field("移相角"),
        Type("45"),
        Press(Key::Enter),
        Capture("05-edited"),
        Press(Key::F5),
        Capture("06-over-limit"),
        Command(Key::S),
        Click("导出"),
        Click("电路算例 JSON"),
        Click("电路算例 JSON"),
        Click("导出"),
        Click("仿真结果 JSON"),
        Click("仿真结果 JSON"),
        Click("导出"),
        Click("电路波形 CSV"),
        Click("电路波形 CSV"),
        Click("绕组设计器"),
        Capture("07-winding"),
        Click("‹   返回电路"),
        Click("‹   工程总览"),
        Capture("08-overview"),
        Command(Key::N),
        Type("降压电源验证"),
        Click("空白原理图"),
        Click("Buck 降压"),
        Click("创建工程"),
        Capture("09-buck-project"),
        Click("打开原理图"),
        Field("占空比"),
        Type("40"),
        Press(Key::Enter),
        Press(Key::F5),
        Capture("10-buck"),
        Command(Key::S),
        Command(Key::Num1),
        Click("另存为"),
        Capture("11-save-copy"),
        Click("另存为"),
        Command(Key::O),
        Capture("12-open"),
        Click("隔离电源验证.wlproj"),
        Click("打开"),
        Capture("13-reopened"),
        Click("绕组设计器"),
        Field("绕组间距"),
        Type("2.5"),
        Press(Key::Enter),
        Capture("14-gap-edited"),
        Click("‹   返回电路"),
        Capture("15-gap-change"),
        Click("目标功率"),
        Press(Key::F5),
        Capture("15b-fixed-power"),
        Command(Key::Z),
        Command(Key::Z),
        Press(Key::F5),
        Capture("16-restored"),
        Command(Key::Num1),
        Click("交流铜损"),
        Capture("17-ac"),
        Command(Key::Num2),
        Click("目标功率"),
        Press(Key::F5),
        Command(Key::Num1),
        Click("方案对比"),
        Click("设为基准"),
        Field("绕组间距"),
        Type("2.5"),
        Press(Key::Enter),
        Press(Key::F5),
        Click("电流波形"),
        Step::SaveCopy,
        Type("同功率对比"),
        Click("另存为"),
        Command(Key::O),
        Click("同功率对比.wlproj"),
        Click("打开"),
        Capture("18-compare"),
        Field("目标功率"),
        Type("90"),
        Press(Key::Enter),
        Press(Key::F5),
        Click("电流波形"),
        Capture("19-mismatch"),
        Command(Key::Z),
        Press(Key::F5),
        Capture("20-reset"),
        Command(Key::O),
        Click("隔离电源验证.wlproj"),
        Click("打开"),
        Click("目标功率"),
        Step::Inductor,
        Field("电感"),
        Type("4"),
        Press(Key::Enter),
        Press(Key::F5),
        Capture("21-series"),
        Click("交流铜损"),
        Capture("22-ac-series"),
        Command(Key::Z),
        Command(Key::Z),
        Capture("23-ac-stale"),
        Command(Key::Num2),
        Click("工况扫描"),
        Capture("24-phase-map"),
        Click("‹   返回原理图"),
        Click("目标功率"),
        Click("工况扫描"),
        Capture("25-power-map"),
        Click("未找到解  33"),
        Capture("25b-no-solution"),
        Click("工况图"),
        Click("工况算例 JSON"),
        Click("工况算例 JSON"),
        Click("工况结果 CSV"),
        Click("工况结果 CSV"),
        Click("数据表"),
        Capture("26-sweep-table"),
        Click("工况图"),
        Click("裕量 A"),
        Click("定位最大峰值"),
        Capture("27-worst"),
        Click("应用到电路"),
        Capture("28-applied"),
        Command(Key::Z),
        Press(Key::F5),
        Click("工况扫描"),
        Click("仅当前值"),
        Capture("29-invalidated"),
        Click("800"),
        Command(Key::A),
        Type("720, 800, 880"),
        Press(Key::Enter),
        Press(Key::F5),
        Capture("30-custom"),
        Step::SaveCopy,
        Type("三点扫描"),
        Click("另存为"),
        Command(Key::O),
        Click("三点扫描.wlproj"),
        Click("打开"),
        Capture("31-reloaded"),
        Step::Compact,
        Capture("32-compact"),
        Click("‹   返回原理图"),
        Click("电路模板"),
        Click("全桥逆变器"),
        Capture("33-inverter-compact"),
        Step::Wide,
        Click("运行仿真    F5"),
        Capture("34-sweeping"),
        Click("暂停"),
        Capture("35-held"),
        Press(Key::Space),
        Capture("36-resumed"),
        Click("全览"),
        Capture("37-full"),
        Click("噪声设置"),
        Capture("38-measurement"),
        Click("应用并回放"),
        Capture("39-measured"),
        Click("全览"),
        Click("噪声分量"),
        Capture("40-noise"),
        Click("含噪"),
        Click("含噪 CSV"),
        Click("含噪波形 CSV"),
        Step::SaveCopy,
        Type("全桥示波器"),
        Click("另存为"),
        Command(Key::O),
        Click("全桥示波器.wlproj"),
        Click("打开"),
        Capture("41-reloaded-noise"),
        Click("全览"),
        Click("循环"),
        Capture("42-loop"),
        Click("全览"),
        Click("频谱"),
        Click("电压 1"),
        Capture("43-spectrum"),
        Click("EMI 初筛"),
        Capture("44-emi"),
        Click("频谱 CSV"),
        Click("频谱 CSV"),
        Click("连续"),
        Step::Roll,
        Capture("45-live"),
        Click("暂停"),
        Capture("46-held"),
        Click("窗口 CSV"),
        Click("连续采样 CSV"),
        Press(Key::Space),
        Capture("47-resumed"),
        Click("示波器"),
        Command(Key::O),
        Click("寄生开关沿.wlproj"),
        Click("打开"),
        Click("全览"),
        Click("下一沿"),
        Click("下一沿"),
        Capture("48-turnoff"),
        Click("电路模板"),
        Click("全桥逆变器"),
        Field("周期抖动上限"),
        Type("1000"),
        Press(Key::Enter),
        Press(Key::F5),
        Step::SaveCopy,
        Type("Full Bridge"),
        Click("另存为"),
        Capture("49-jitter"),
        Click("连续"),
        Click("触发"),
        Click("上升沿"),
        Click("保留余辉"),
        Click("完成"),
        Step::Roll,
        Step::Roll,
        Click("暂停"),
        Capture("trigger-zh"),
        Click("EN"),
        Capture("trigger-en"),
        Click("Trigger"),
        Capture("settings-en"),
        Click("Falling"),
        Click("Done"),
        Click("Resume"),
        Step::Roll,
        Click("Pause"),
        Capture("trigger-falling"),
        Step::Compact,
        Capture("trigger-compact"),
        Click("中文"),
        Capture("trigger-compact-zh"),
    ]
    .into();
    // For an English recording, switch only while the scope is rolling.
    if std::env::var("WL_CAPTURE_SCOPE").as_deref() == Ok("en") {
        let i = steps
            .iter()
            .position(|s| matches!(s, Capture("45-live")))
            .unwrap();
        steps.insert(i, Click("EN"));
        steps.insert(i + 2, Click("中文"));
    }
    steps
}

fn matched_scenario() -> VecDeque<Step> {
    use Step::{Capture, Click, Command};
    [
        Click("中文"),
        Command(Key::O),
        Click("交错绕组.wlproj"),
        Click("打开"),
        Capture("matched-map"),
        Click("ZVS 初筛"),
        Capture("matched-zvs"),
        Click("峰值筛选"),
        Click("27 / 27"),
        Capture("matched-low"),
        Click("定位最大有效值"),
        Capture("matched-rms"),
        Click("工况算例 JSON"),
        Click("工况算例 JSON"),
        Click("工况结果 CSV"),
        Click("工况结果 CSV"),
        Click("定位最大峰值"),
        Click("应用到电路"),
        Capture("matched-point"),
        Command(Key::Z),
        Command(Key::Num1),
        Click("工况扫描"),
        Capture("matched-restored"),
        Step::Compact,
        Capture("matched-compact"),
        Click("ZVS 初筛"),
        Capture("matched-zvs-compact"),
    ]
    .into()
}

struct Walkthrough {
    studio: Studio,
    folder: PathBuf,
    steps: VecDeque<Step>,
    events: VecDeque<Vec<Event>>,
    pending: Option<&'static str>,
    start: Instant,
    wait: usize,
    movie_frame: Option<usize>,
    ticks: usize,
}

fn label_position(ctx: &Context, text: &str, first: bool) -> Pos2 {
    let mut ids = ctx.memory(|m| m.layer_ids().collect::<Vec<_>>());
    ids.insert(0, LayerId::background());
    ids.sort_by_key(|id| id.order);
    ctx.graphics(|layers| {
        for id in ids.iter().rev() {
            if let Some(list) = layers.get(*id) {
                let mut last = None;
                for item in list.all_entries() {
                    if let Shape::Text(t) = &item.shape {
                        let pos = t.pos + t.galley.size() * 0.5;
                        if text == "电感" && pos.x < 500. {
                            continue;
                        }
                        if t.galley.text().trim() == text && item.clip_rect.contains(pos) {
                            if first {
                                return pos;
                            }
                            last = Some(pos);
                        }
                    }
                }
                if let Some(pos) = last {
                    return pos;
                }
            }
        }
        panic!("missing visible control {text:?}");
    })
}

impl Walkthrough {
    fn click(&mut self, pos: Pos2) {
        self.events.push_back(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.events.push_back(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.events.push_back(vec![Event::PointerGone]);
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.events.push_back(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            }]);
        }
    }

    fn verify(&self, ctx: &Context, name: &str) {
        audit_english(ctx, name);
        let s = &self.studio;
        let g = &s.doc.circuit;
        assert!(s.error.is_empty(), "{name} {}", s.error);
        let result = || {
            serde_json::from_slice::<wl_studio::circuit::Output>(
                &s.circuit_export(CircuitOutput).expect("fresh result"),
            )
            .unwrap()
        };
        match name {
            "overview-zh" | "overview-en" | "magnetics-zh" | "magnetics-en" => {
                assert_eq!(crate::i18n::english(), name.ends_with("-en"));
                assert_eq!(
                    s.workspace(),
                    if name.starts_with("overview") {
                        Overview
                    } else {
                        Magnetics
                    }
                );
                label_position(
                    ctx,
                    if crate::i18n::english() {
                        "Overview"
                    } else {
                        "工程总览"
                    },
                    true,
                );
                assert!(!s.dirty());
            }
            "core-zh" | "core-en" => {
                assert_eq!(crate::i18n::english(), name.ends_with("-en"));
                assert_eq!(s.doc.view, View::Core);
                assert!(matches!(s.magnetic_field(), Some(Ok(_))));
                assert!(!s.dirty());
            }
            "49-jitter" => {
                assert!(!s.dirty() && s.doc.measurement.is_none());
                assert_eq!(g.pwm.jitter_ns, 1000.);
                let (saved, _) = Project::read(&self.folder.join("Full Bridge.wlproj")).unwrap();
                assert_eq!(&saved.circuit, g);
                fs::write(
                    self.folder.join("jitter-raw.csv"),
                    s.circuit_export(CircuitCsv).unwrap(),
                )
                .unwrap();
            }
            "trigger-zh" | "trigger-en" | "settings-en" | "trigger-falling" | "trigger-compact"
            | "trigger-compact-zh" => {
                assert_eq!(crate::i18n::english(), !name.ends_with("-zh"));
                assert!(!s.dirty());
                let csv = s.circuit_export(LiveCsv).unwrap();
                let path = self.folder.join(
                    if name.starts_with("trigger-fall") || name.starts_with("trigger-compact") {
                        "trigger-fall.csv"
                    } else {
                        "trigger-rise.csv"
                    },
                );
                if matches!(name, "trigger-zh" | "trigger-falling") {
                    fs::write(path, csv).unwrap();
                } else {
                    assert!(
                        fs::read(path).unwrap() == csv,
                        "Switching language or resizing changed a paused capture"
                    );
                }
            }
            "01-create" => assert!(s.browser.is_some()),
            "02-blank-project" | "03-blank-canvas" => {
                assert!(g.parts.is_empty() && !s.dirty());
                assert!(self.folder.join("隔离电源验证.wlproj").is_file());
                assert_eq!(
                    s.workspace(),
                    if name.starts_with("02") {
                        Overview
                    } else {
                        Circuit
                    }
                );
            }
            "04-dab" => assert_eq!(result().status, "PASS"),
            "05-edited" => {
                assert!(g.manual_phase && g.phase_deg == 45. && s.dirty());
                assert!(s.circuit_export(CircuitCsv).is_err());
            }
            "06-over-limit" | "13-reopened" | "16-restored" => {
                let out = result();
                assert_eq!(out.status, "PEAK_LIMIT");
                assert!(out.peak_a > s.doc.design.limit && g.phase_deg == 45.);
                if name != "06-over-limit" {
                    assert!(!s.dirty() && s.workspace() == Circuit);
                    assert_eq!(
                        s.path.as_ref().unwrap().file_name().unwrap(),
                        "隔离电源验证.wlproj"
                    );
                    let saved = fs::read(self.folder.join("circuit-results.json")).unwrap();
                    assert_eq!(saved, s.circuit_export(CircuitOutput).unwrap());
                    assert_eq!(
                        fs::read(self.folder.join("circuit-waveforms.csv")).unwrap(),
                        s.circuit_export(CircuitCsv).unwrap()
                    );
                }
            }
            "07-winding" => assert!(s.doc.winding_mode && s.current().is_some()),
            "08-overview" => assert!(s.workspace() == Overview && !s.dirty()),
            "09-buck-project" => {
                assert!(s.workspace() == Overview && *g == wl_studio::circuit::Graph::buck())
            }
            "10-buck" => assert!(g.pwm.duty_pct == 40. && result().mode == "MNA"),
            "11-save-copy" => assert_eq!(s.browser.as_ref().unwrap().action, SaveAs),
            "12-open" => assert_eq!(s.browser.as_ref().unwrap().action, Open),
            "14-gap-edited" => {
                assert!(s.dirty() && s.doc.design.gap == 2.5);
                assert!(s.circuit_export(CircuitOutput).is_err());
            }
            "15-gap-change" => {
                let out = result();
                assert!(s.workspace() == Circuit && g.manual_phase && g.phase_deg == 45.);
                assert!(out.leakage_uh.unwrap() > 9.9 && out.peak_a < s.doc.design.limit);
                assert_eq!(out.status, "PASS");
                println!(
                    "gap 2.5 mm: {} µH, {} A, {} W",
                    out.leakage_uh.unwrap(),
                    out.peak_a,
                    out.pout_w.unwrap()
                );
            }
            "15b-fixed-power" => {
                let out = result();
                assert!(!g.manual_phase && s.doc.design.gap == 2.5);
                assert!((out.pout_w.unwrap() - 100_000.).abs() < 0.01);
                println!(
                    "100 kW at 2.5 mm: {}°, {} A",
                    out.phase_deg.unwrap(),
                    out.peak_a
                );
            }
            "17-ac" => {
                assert!(s.workspace() == AcLoss && !s.dirty() && s.ac_export(AcResults).is_ok())
            }
            "18-compare" | "19-mismatch" | "20-reset" => {
                assert_eq!(s.doc.view, View::Compare);
                let (a, b) = (s.reference().unwrap(), s.current().unwrap());
                assert_eq!((a.design.gap, b.design.gap), (1.5, 2.5));
                assert_eq!(a.design.kw, 100.);
                assert_eq!(
                    s.path.as_ref().unwrap().file_name().unwrap(),
                    "同功率对比.wlproj"
                );
                if name == "19-mismatch" {
                    label_position(ctx, "DAB 工况或限值不同，请核对后再比较电流", true);
                    assert!(s.dirty() && b.design.kw == 90.);
                } else {
                    label_position(ctx, "峰值裕量  (A)", true);
                    assert!(!s.dirty() && b.design.kw == 100.);
                    assert!(b.fem.peak_a.unwrap() < a.fem.peak_a.unwrap());
                    assert!(b.fem.rms_a.unwrap() > a.fem.rms_a.unwrap());
                }
            }
            "21-series" => {
                let o = result();
                assert!(!g.manual_phase && o.status == "PEAK_LIMIT");
                assert!((o.series_uh - o.leakage_uh.unwrap() - 4.).abs() < 1e-9);
            }
            "22-ac-series" => {
                let o = result();
                let ac: serde_json::Value =
                    serde_json::from_slice(&s.ac_export(AcResults).unwrap()).unwrap();
                assert_eq!(ac["excitation_status"], "PEAK_LIMIT");
                assert!((ac["total_rms_a"].as_f64().unwrap() - o.rms_a).abs() < 1e-8);
            }
            "23-ac-stale" => {
                assert!(!s.dirty() && g.manual_phase && s.ac_export(AcResults).is_err())
            }
            "24-phase-map" | "25-power-map" | "26-sweep-table" | "27-worst" | "30-custom"
            | "31-reloaded" | "matched-map" | "matched-restored" => {
                assert!(s.doc.operating_view);
                let csv = String::from_utf8(s.operating_export(OperatingCsv).unwrap()).unwrap();
                let n = csv.lines().count() - 1;
                assert_eq!(
                    n,
                    match name {
                        "30-custom" | "31-reloaded" => 3,
                        "matched-map" | "matched-restored" => 108,
                        _ => 270,
                    }
                );
                if name.starts_with("matched") {
                    assert!(!s.dirty());
                    assert_eq!(csv.lines().filter(|l| l.contains("PEAK_LIMIT")).count(), 16);
                } else if name == "24-phase-map" {
                    assert!(csv.contains("PHASE") && !s.dirty());
                } else if n == 270 {
                    assert!(csv.contains("POWER") && csv.contains("NO_PHASE_BRACKET"));
                }
                if name == "31-reloaded" {
                    assert!(!s.dirty());
                }
            }
            "28-applied" | "matched-point" => {
                let csv = std::fs::read_to_string(self.folder.join("dab-sweep.csv")).unwrap();
                let peak = csv
                    .lines()
                    .skip(1)
                    .filter_map(|l| l.split(',').nth(15)?.parse::<f64>().ok())
                    .fold(0., f64::max);
                assert!(
                    s.dirty() && !s.doc.operating_view && (result().peak_a - peak).abs() < 1e-7
                );
            }
            "29-invalidated" => assert!(s.operating_export(OperatingCsv).is_err()),
            "25b-no-solution" => {
                label_position(ctx, "未找到解", true);
                assert!(s.doc.operating_view && s.operating_export(OperatingCsv).is_ok());
            }
            "matched-zvs" | "matched-zvs-compact" => {
                assert!(!s.dirty());
                label_position(ctx, "仅判极性", true);
                if name == "matched-zvs" {
                    label_position(ctx, "联合通过  53", true);
                }
            }
            "33-inverter-compact" | "34-sweeping" | "36-resumed" | "42-loop" => {
                assert_eq!(*g, wl_studio::circuit::Graph::inverter());
                label_position(ctx, "暂停", true);
                if name == "42-loop" {
                    assert!(!s.dirty());
                }
            }
            "43-spectrum" | "44-emi" => {
                assert!(!s.dirty());
                let csv = s.circuit_export(SpectrumCsv).unwrap();
                assert_eq!(
                    csv.split(|&b| b == b'\n').filter(|r| !r.is_empty()).count(),
                    3001
                );
                label_position(ctx, "EMI 初筛", true);
            }
            "45-live" | "46-held" | "47-resumed" => {
                label_position(
                    ctx,
                    &crate::i18n::tr(if name == "46-held" {
                        "继续"
                    } else {
                        "暂停"
                    }),
                    true,
                );
                assert!(!s.dirty());
                let bytes = s.circuit_export(LiveCsv).unwrap();
                if name == "47-resumed" {
                    let saved = fs::read(self.folder.join("scope-stream.csv")).unwrap();
                    assert!(!saved.is_empty());
                    fs::write(
                        self.folder.join("寄生开关沿.wlproj"),
                        include_bytes!("../../fixtures/circuit/bridge-turnoff.wlproj"),
                    )
                    .unwrap();
                }
                assert!(!bytes.is_empty());
            }
            "48-turnoff" => {
                assert!(!s.dirty() && s.doc.measurement.is_none());
                let o = result();
                let peak = o
                    .trace
                    .iter()
                    .filter(|r| (25.0..25.1).contains(&r[0]))
                    .map(|r| r[2])
                    .fold(0., f64::max);
                assert!((486.0..488.0).contains(&peak));
                fs::write(
                    self.folder.join("turnoff.csv"),
                    s.circuit_export(CircuitCsv).unwrap(),
                )
                .unwrap();
                label_position(ctx, "下一沿", true);
            }
            "35-held" => {
                label_position(ctx, "继续", true);
            }
            "37-full" => {
                label_position(ctx, "重播", true);
            }
            "38-measurement" => {
                label_position(ctx, "应用并回放", true);
            }
            "39-measured" | "40-noise" | "41-reloaded-noise" => {
                let settings = s.doc.measurement.expect("noise enabled");
                let raw = result();
                let bytes = s.circuit_export(MeasurementCsv).unwrap();
                assert!(
                    settings.measure(&raw).unwrap().csv() == bytes,
                    "raw JSON roundtrip must reproduce the paired CSV"
                );
                if name == "41-reloaded-noise" {
                    assert!(!s.dirty());
                    assert!(
                        fs::read(self.folder.join("scope-measurement.csv")).unwrap() == bytes,
                        "saved project must reproduce the exported measurement"
                    );
                    fs::write(
                        self.folder.join("inverter-raw.csv"),
                        s.circuit_export(CircuitCsv).unwrap(),
                    )
                    .unwrap();
                }
            }
            "matched-low" => {
                label_position(ctx, "25.000 kW", true);
                assert!(!s.dirty());
            }
            "matched-rms" => {
                label_position(ctx, "211.907 A", true);
                assert!(!s.dirty());
            }
            "32-compact" | "matched-compact" => {
                assert!(
                    !s.dirty() && s.doc.operating_view && s.operating_export(OperatingCsv).is_ok()
                );
                println!("compact size {:?}", ctx.screen_rect().size());
            }
            _ => unreachable!(),
        }
    }
}
impl eframe::App for Walkthrough {
    fn raw_input_hook(&mut self, _ctx: &Context, input: &mut RawInput) {
        // Optional fixed-rate UI capture. Never affects the simulation time grid.
        if self.ticks > 0 {
            input.time = Some(100. + (70 - self.ticks) as f64 * 0.095);
            self.ticks -= 1;
        }
        if let Some(i) = self.movie_frame {
            if self.pending == Some("45-live") {
                input.time = Some(100. + i as f64 / 15.);
            }
        }
        input
            .events
            .retain(|e| matches!(e, Event::Screenshot { .. }));
        if let Some(events) = self.events.pop_front() {
            input.events.extend(events);
        }
    }
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        assert!(
            self.start.elapsed().as_secs() < 300,
            "walkthrough timed out"
        );
        self.studio.update(ctx, frame);
        ctx.request_repaint();
        if let Some(name) = self.pending {
            let shot = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(image) = shot {
                let pixels: Vec<u8> = image.pixels.iter().flat_map(|px| px.to_array()).collect();
                image::save_buffer(
                    self.folder.join(format!("{name}.png")),
                    &pixels,
                    image.width() as u32,
                    image.height() as u32,
                    image::ColorType::Rgba8,
                )
                .unwrap();
                if let Some(i) = &mut self.movie_frame {
                    if name == "45-live" && *i < 120 {
                        let dest = self.folder.join(format!("frame-{i:03}.png"));
                        fs::rename(self.folder.join("45-live.png"), dest).unwrap();
                        *i += 1;
                        ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
                        return;
                    }
                }
                self.verify(ctx, name);
                println!("verified {name}");
                self.pending = None;
            }
            return;
        }
        if !self.events.is_empty()
            || self.studio.worker.is_some()
            || self.studio.circuit.running()
            || self.studio.ac.running()
            || self.studio.operating.running()
        {
            return;
        }
        if self.wait > 0 {
            self.wait -= 1;
            return;
        }
        self.wait = 3;
        match self.steps.pop_front() {
            Some(Step::Click(name)) => {
                let pos = label_position(ctx, name, false);
                println!("click {name} {pos:?}");
                self.click(pos);
            }
            Some(Step::Field(name)) => {
                let y = label_position(ctx, name, true).y;
                self.click(pos2(ctx.screen_rect().right() - 85., y));
            }
            Some(Step::Type(text)) => self.events.push_back(vec![Event::Text(text.into())]),
            Some(Step::Key(key)) => self.key(key, Modifiers::NONE),
            Some(Step::Roll) => {
                // Exercise a block boundary in normal CI too. The display
                // clock advances independently from the numerical time step.
                if self.movie_frame != Some(0) {
                    self.ticks = 70;
                    self.wait = 70;
                }
            }
            Some(Step::Wide) => {
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(1440., 910.)));
                self.wait = 12;
            }
            Some(Step::Compact) => {
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(960., 630.)));
                self.wait = 12;
            }
            Some(Step::Inductor) => {
                let heading = label_position(ctx, "L1  电感", true);
                let value = label_position(ctx, "0 µH", true);
                self.click(heading.lerp(value, 0.5));
            }
            Some(Step::SaveCopy) => self.key(Key::S, Modifiers::COMMAND | Modifiers::SHIFT),
            Some(Step::Command(key)) => self.key(key, Modifiers::COMMAND),
            Some(Step::Capture(name)) => {
                self.pending = Some(name);
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
            }
            None => ctx.send_viewport_cmd(ViewportCommand::Close),
        }
    }
}
pub fn run(folder: PathBuf, matched: Option<PathBuf>) -> eframe::Result {
    if let Some(parent) = folder.parent() {
        fs::create_dir_all(parent).expect("create parent directory");
    }
    fs::create_dir(&folder).expect("choose a new output folder");
    let steps = if let Some(path) = matched {
        let (sample, _) = Project::read(&path).expect("valid 108-point comparison project");
        assert!(sample.operating_view);
        fs::copy(path, folder.join("交错绕组.wlproj")).unwrap();
        matched_scenario()
    } else {
        scenario()
    };
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default().with_inner_size([1440., 910.]),
        ..Default::default()
    };
    eframe::run_native(
        "WattLattice · Project test",
        options,
        Box::new(move |cc| {
            // Isolate recent files and only suggest the new directory for writes.
            let mut studio = Studio::new(&cc.egui_ctx, Some(folder.clone()), None);
            studio.smoke = None;
            studio.test_folder = Some(folder.join("example.wlproj"));
            Ok(Box::new(Walkthrough {
                studio,
                folder,
                steps,
                events: VecDeque::new(),
                pending: None,
                start: Instant::now(),
                wait: 4,
                ticks: 0,
                movie_frame: std::env::var_os("WL_CAPTURE_SCOPE").map(|_| 0),
            }))
        }),
    )
}

/// Inspect actual painted UI, including custom charts and text laid out by egui.
pub fn audit_english(ctx: &Context, screen: &str) {
    if !crate::i18n::english() {
        return;
    }
    let mut ids = ctx.memory(|m| m.layer_ids().collect::<Vec<_>>());
    ids.insert(0, LayerId::background());
    let mut missing = std::collections::BTreeSet::new();
    ctx.graphics(|layers| {
        for id in ids {
            if let Some(list) = layers.get(id) {
                for item in list.all_entries() {
                    if let Shape::Text(t) = &item.shape {
                        let text = t.galley.text();
                        if !["中文", "切换到简体中文"].contains(&text)
                            && !text.contains(".wlproj")
                            && text.chars().any(|c| ('一'..='鿿').contains(&c))
                        {
                            missing.insert(text.to_owned());
                        }
                    }
                }
            }
        }
    });
    assert!(
        missing.is_empty(),
        "Untranslated UI strings in {screen}: {missing:?}"
    );
}
