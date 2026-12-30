//! Optional real-window acceptance test. Only raw egui events edit the document.
//! Run with --features walkthrough -- --walkthrough NEW_DIRECTORY.
//! Append --dab-wizard to create a DAB project, reopen it and edit its targets.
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
        Click("AC Loss"),
        Click("Impedance feedback"),
        Press(Key::F5),
        Capture("coupled-en"),
        Click("Thermal feedback"),
        Press(Key::F5),
        Capture("thermal-en"),
        Click("中文"),
        Capture("thermal-zh"),
        Click("耦合工作点"),
        Capture("thermal-dab"),
        Click("损耗密度"),
        Capture("thermal-field"),
        Click("热平衡"),
        Step::Compact,
        Capture("thermal-compact-zh"),
        Click("EN"),
        Capture("thermal-compact-en"),
        Step::Wide,
        Click("Thermal feedback"),
        Press(Key::F5),
        Capture("thermal-off"),
        Click("Power sweep"),
        Capture("foil-sweep-en"),
        Click("中文"),
        Capture("foil-sweep-zh"),
        Step::Compact,
        Capture("foil-sweep-compact-zh"),
        Click("EN"),
        Capture("foil-sweep-compact-en"),
        Step::Wide,
        Click("‹   AC Loss"),
        Capture("foil-reopened"),
        Click("Power sweep"),
        Click("75"),
        Click("Apply to AC Loss"),
        Capture("foil-applied"),
        Command(Key::Z),
        Press(Key::F5),
        Capture("foil-restored"),
        Command(Key::Z),
        Click("中文"),
        Capture("coupled-zh"),
        Click("损耗密度"),
        Capture("coupled-field"),
        Click("耦合工作点"),
        Step::Compact,
        Capture("coupled-compact-zh"),
        Click("EN"),
        Capture("coupled-compact-en"),
        Step::Wide,
        Click("7"),
        Press(Key::F5),
        Capture("coupled-h7"),
        Command(Key::Z),
        Click("Impedance feedback"),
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

fn switched_scenario() -> VecDeque<Step> {
    use Step::{Capture, Click, Command, Field, Key as Press, Type};
    [
        Step::Wide,
        Command(Key::N),
        Type("SST switches"),
        Click("Blank schematic"),
        Click("50 kW SST · 12 switches"),
        Click("Create"),
        Capture("switch-editor-en"),
        Click("Q9"),
        Field("On-resistance"),
        Type("31"),
        Press(Key::Enter),
        Press(Key::F5),
        Capture("switch-edited-en"),
        Command(Key::Z),
        Press(Key::F5),
        Capture("switch-undo-en"),
        Click("T1"),
        Capture("switch-t1-en"),
        Click("Waveforms"),
        Capture("switch-scope-en"),
        Click("Gate timing"),
        Click("Go to peak"),
        Capture("switch-gates-en"),
        Click("Events CSV"),
        Click("Events CSV"),
        Click("SiC devices"),
        Capture("switch-devices-en"),
        Click("Devices CSV"),
        Click("Devices CSV"),
        Click("T1 field"),
        Capture("switch-field-en"),
        Click("T1 field CSV"),
        Click("T1 field CSV"),
        Click("中文"),
        Capture("switch-field-zh"),
        Click("电流密度"),
        Capture("switch-current-zh"),
        Click("SiC 器件"),
        Capture("switch-devices-zh"),
        Click("门极时序"),
        Capture("switch-gates-zh"),
        Click("系统波形"),
        Click("开关周期"),
        Capture("switch-cycle-zh"),
        Click("母线响应"),
        Capture("switch-scope-zh"),
        Click("SST 波形 CSV"),
        Click("SST 波形 CSV"),
        Click("功率原理图"),
        Click("Q5"),
        Capture("switch-editor-zh"),
        Step::Compact,
        Capture("switch-small-zh"),
        Click("EN"),
        Capture("switch-small-en"),
        Click("Gate timing"),
        Capture("switch-small-gates-en"),
        Click("SiC devices"),
        Capture("switch-small-devices-en"),
        Click("T1 field"),
        Capture("switch-small-field-en"),
        Step::Wide,
        Click("Power schematic"),
        Click("Cycle average"),
        Press(Key::F5),
        Capture("switch-average-en"),
        Click("12 switches"),
        Press(Key::F5),
        Command(Key::S),
        Command(Key::Num1),
        Command(Key::O),
        Click("SST switches.wlproj"),
        Click("Open"),
        Capture("switch-reopened-en"),
    ]
    .into()
}

fn sst_scenario() -> VecDeque<Step> {
    use Step::{Capture, Click, Command, Type};
    [
        Step::Wide,
        Capture("overview-en"),
        Click("中文"),
        Capture("overview-zh"),
        Click("EN"),
        Command(Key::N),
        Type("SST study"),
        Click("Blank schematic"),
        Click("50 kW SST"),
        Capture("sst-new-en"),
        Click("Create"),
        Capture("sst-en"),
        Click("Grid side"),
        Capture("sst-grid-en"),
        Click("Power flow"),
        Capture("sst-power-en"),
        Click("DAB currents"),
        Click("T1 record peak  58.14 A"),
        Capture("sst-current-en"),
        Click("Switching cycle"),
        Capture("sst-bridge-en"),
        Step::Compact,
        Capture("sst-compact-en"),
        Click("中文"),
        Capture("sst-compact-zh"),
        Step::Wide,
        Capture("sst-bridge-zh"),
        Click("全程 T1 峰值  58.14 A"),
        Capture("sst-current-zh"),
        Click("母线响应"),
        Capture("sst-zh"),
        Click("阶跃附近"),
        Click("输出最低点  1447.4 V"),
        Capture("sst-low-zh"),
        Click("回放波形"),
        Click("暂停回放"),
        Click("全部时段"),
        Click("导入 T1"),
        Capture("sst-import-zh"),
        Click("采用并仿真"),
        Capture("sst-applied-zh"),
        Click("运行 SST    F5"),
        Capture("sst-rerun-zh"),
        Click("SST 算例 JSON"),
        Click("SST 算例 JSON"),
        Click("SST 波形 CSV"),
        Click("SST 波形 CSV"),
        Command(Key::S),
        Command(Key::Num1),
        Command(Key::O),
        Click("SST study.wlproj"),
        Click("打开"),
        Capture("sst-reopened-zh"),
        Click("EN"),
        Command(Key::Num1),
        Click("SST"),
        Capture("sst-return-en"),
    ]
    .into()
}

fn wizard_scenario() -> VecDeque<Step> {
    use Step::{Capture, Click, Command, Type};
    [
        Step::Wide,
        Command(Key::N),
        Type("DAB study"),
        Click("DAB design"),
        Capture("wizard-en"),
        Click("10"),
        Command(Key::A),
        Type("20"),
        Capture("wizard-unreachable-en"),
        Click("Apply turn count"),
        Capture("wizard-recovered-en"),
        Click("15 kW · P–S–P"),
        Capture("wizard-15kw-en"),
        Click("15"),
        Command(Key::A),
        Type("0"),
        Capture("wizard-invalid-en"),
        Command(Key::A),
        Type("12"),
        Capture("wizard-12kw-en"),
        Click("Apply turn count"),
        Capture("wizard-applied-en"),
        Click("Restore secondary turns   6"),
        Step::Compact,
        Capture("wizard-compact-en"),
        Click("Cancel"),
        Capture("wizard-cancelled-en"),
        Step::Wide,
        Click("中文"),
        Command(Key::N),
        Type("DAB study"),
        Click("DAB 设计向导"),
        Capture("wizard-zh"),
        Click("15 kW · P–S–P"),
        Click("15"),
        Command(Key::A),
        Type("12"),
        Step::Compact,
        Capture("wizard-compact-zh"),
        Click("创建工程"),
        Capture("wizard-created-zh"),
        Step::Wide,
        Click("打开原理图"),
        Capture("wizard-circuit-zh"),
        Command(Key::O),
        Click("DAB study.wlproj"),
        Click("打开"),
        Capture("wizard-reopened-zh"),
        // Keep a solved 12 kW point in memory while editing the reopened project.
        Click("打开原理图"),
        Command(Key::Num1),
        Click("编辑工况"),
        Click("12"),
        Command(Key::A),
        Type("10"),
        Capture("targets-zh"),
        Step::Compact,
        Capture("targets-compact-zh"),
        Click("取消"),
        Capture("targets-cancelled-zh"),
        Step::Wide,
        Click("EN"),
        Click("Edit targets"),
        Click("12"),
        Command(Key::A),
        Type("0"),
        Capture("targets-invalid-en"),
        Command(Key::A),
        Type("1000"),
        Capture("targets-unreachable-en"),
        Click("Reset"),
        Capture("targets-reset-en"),
        Click("12"),
        Command(Key::A),
        Type("10"),
        Capture("targets-en"),
        Step::Compact,
        Capture("targets-compact-en"),
        Click("Apply targets"),
        Capture("targets-applied-en"),
        Command(Key::Z),
        Capture("targets-undo-en"),
        Command(Key::Y),
        Capture("targets-redo-en"),
        Step::Wide,
        Click("Open schematic"),
        Capture("targets-circuit-en"),
        Command(Key::Num1),
        Command(Key::Z),
        Capture("targets-restored-en"),
        Click("DAB sweep"),
        Capture("dataset-sweep-en"),
        Click("Datasets"),
        Capture("dataset-empty-en"),
        Click("Archive run"),
        Capture("dataset-saved-en"),
        Click("Verify files"),
        Capture("dataset-verified-en"),
        Click("Recompute"),
        Capture("dataset-en"),
        Step::Compact,
        Capture("dataset-compact-en"),
        Click("Close"),
        Click("中文"),
        Click("数据集"),
        Click("校验文件"),
        Capture("dataset-verified-zh"),
        Click("复算核对"),
        Capture("dataset-compact-zh"),
        Step::Wide,
        Capture("dataset-zh"),
        Click("关闭"),
        Command(Key::Num1),
        Click("EN"),
        Capture("dataset-closed-en"),
    ]
    .into()
}

fn loaded_scenario() -> VecDeque<Step> {
    use Step::{Capture, Click};
    [
        Step::Wide,
        Capture("loaded-overview-en"),
        Click("中文"),
        Capture("loaded-overview-zh"),
        Step::Compact,
        Capture("loaded-overview-compact-zh"),
        Click("EN"),
        Capture("loaded-overview-compact-en"),
        Step::Wide,
        Click("DAB gap example"),
        Capture("loaded-gap-en"),
        Click("中文"),
        Capture("loaded-gap-zh"),
        Click("EN"),
        Click("S6"),
        Click("H3"),
        Click("Eddy current"),
        Capture("loaded-h3-en"),
        Click("Ungapped"),
        Capture("loaded-closed-en"),
        Click("Gapped"),
        Click("S6"),
        Click("H1"),
        Click("Flux density"),
        Click("Turn loss CSV"),
        Click("Turn loss CSV"),
        Click("Harmonics CSV"),
        Click("Harmonics CSV"),
        Click("Solve details"),
        Capture("loaded-stages-en"),
        Click("Results"),
        Step::Compact,
        Capture("loaded-compact-en"),
        Click("Settings"),
        Capture("loaded-settings-en"),
        Click("中文"),
        Capture("loaded-settings-zh"),
        Click("参数"),
        Capture("loaded-compact-zh"),
        Step::Wide,
        Click("空载"),
        Capture("loaded-stale"),
        Click("撤销修改"),
        Capture("loaded-restored"),
        Click("EN"),
        Click("No load"),
        Click("Solve again"),
        Capture("loaded-to-open-en"),
        Click("Loaded DAB"),
        Step::Key(Key::F5),
        Capture("loaded-rerun-en"),
    ]
    .into()
}

fn fringing_scenario() -> VecDeque<Step> {
    use Step::{Capture, Click, Command};
    [
        Step::Wide,
        Command(Key::O),
        Click("Fringing.wlproj"),
        Click("Open"),
        Capture("fringing-en"),
        Click("Ungapped"),
        Capture("fringing-closed-en"),
        Click("Gapped"),
        Click("Eddy current"),
        Capture("fringing-eddy-en"),
        Click("中文"),
        Click("磁密"),
        Capture("fringing-zh"),
        Click("气隙逐匝 CSV"),
        Click("气隙逐匝 CSV"),
        Click("窗口工作点"),
        Capture("fringing-point-zh"),
        Click("气隙边缘场"),
        Step::Compact,
        Capture("fringing-compact-zh"),
        Click("EN"),
        Capture("fringing-compact-en"),
        Step::Wide,
        Click("Compare core gap"),
        Capture("fringing-stale"),
        Command(Key::Z),
        Capture("fringing-restored"),
    ]
    .into()
}

fn local_loss_scenario() -> VecDeque<Step> {
    use Step::{Capture, Click, Command};
    [
        Command(Key::O),
        Click("Local loss.wlproj"),
        Click("Open"),
        Capture("local-loss-en"),
        Click("Flux density"),
        Capture("local-flux-en"),
        Click("中文"),
        Capture("local-flux-zh"),
        Click("比损耗"),
        Capture("local-loss-zh"),
        Click("局部铁损 CSV"),
        Click("局部铁损 CSV"),
        Click("热响应"),
        Capture("local-time-zh"),
        Click("瞬态 CSV"),
        Click("瞬态 CSV"),
        Click("温度场"),
        Capture("local-heat-zh"),
        Click("回放热场"),
        Click("暂停回放"),
        Click("局部铁损"),
        Capture("local-early-zh"),
        Step::Compact,
        Capture("local-compact-zh"),
        Click("EN"),
        Capture("local-compact-en"),
        Step::Wide,
        Click("Use local flux density"),
        Capture("local-stale"),
        Command(Key::Z),
        Capture("local-restored"),
    ]
    .into()
}

fn assembly_scenario() -> VecDeque<Step> {
    use Step::{Capture, Click, Command};
    [
        Command(Key::O),
        Click("Assembly.wlproj"),
        Click("Open"),
        Capture("assembly-en"),
        Click("Materials"),
        Capture("materials-en"),
        Click("中文"),
        Capture("materials-zh"),
        Click("材料 CSV"),
        Click("材料 CSV"),
        Click("热响应"),
        Capture("assembly-zh"),
        Click("瞬态 CSV"),
        Click("瞬态 CSV"),
        Click("逐匝时序 CSV"),
        Click("逐匝时序 CSV"),
        Click("温度场"),
        Capture("frame-heat-zh"),
        Click("回放热场"),
        Click("暂停回放"),
        Capture("frame-replay-zh"),
        Click("热响应"),
        Step::Compact,
        Capture("assembly-compact-zh"),
        Click("EN"),
        Click("Materials"),
        Capture("materials-compact-en"),
        Step::Wide,
        Click("Core & insulation"),
        Capture("assembly-stale"),
        Command(Key::Z),
        Capture("assembly-restored"),
    ]
    .into()
}

fn transient_scenario() -> VecDeque<Step> {
    use Step::{Capture, Click, Command};
    [
        Command(Key::O),
        Click("Transient.wlproj"),
        Click("Open"),
        Capture("transient-en"),
        Click("中文"),
        Capture("transient-zh"),
        Click("瞬态 CSV"),
        Click("瞬态 CSV"),
        Click("逐匝时序 CSV"),
        Click("逐匝时序 CSV"),
        Click("温度场"),
        Capture("transient-final-zh"),
        Click("回放热场"),
        Click("暂停回放"),
        Capture("transient-replay-zh"),
        Click("热响应"),
        Step::Compact,
        Capture("transient-compact-zh"),
        Click("EN"),
        Capture("transient-compact-en"),
        Step::Wide,
        Click("Transient heat"),
        Capture("transient-stale"),
        Command(Key::Z),
        Capture("transient-restored"),
    ]
    .into()
}

fn turn_scenario() -> VecDeque<Step> {
    use Step::{Capture, Click, Command};
    [
        Command(Key::O),
        Click("Turn-feedback.wlproj"),
        Click("Open"),
        Capture("turn-en"),
        Click("Convergence"),
        Capture("turn-convergence-en"),
        Click("中文"),
        Capture("turn-convergence-zh"),
        Click("温度场"),
        Capture("turn-zh"),
        Click("逐匝温度 CSV"),
        Click("逐匝温度 CSV"),
        Click("逐匝收敛"),
        Click("逐匝迭代 CSV"),
        Click("逐匝迭代 CSV"),
        Step::Compact,
        Capture("turn-compact-zh"),
        Click("EN"),
        Capture("turn-compact-en"),
        Step::Wide,
        Click("Turn feedback"),
        Capture("turn-stale"),
        Command(Key::Z),
        Capture("turn-restored"),
    ]
    .into()
}

fn heat_scenario() -> VecDeque<Step> {
    use Step::{Capture, Click, Command};
    [
        Command(Key::O),
        Click("DAB-heat.wlproj"),
        Click("Open"),
        Capture("heat-en"),
        Click("中文"),
        Capture("heat-zh"),
        Click("逐匝温度 CSV"),
        Click("逐匝温度 CSV"),
        Click("热平衡"),
        Capture("heat-network"),
        Click("温度场"),
        Click("网格"),
        Capture("heat-mesh"),
        Click("网格"),
        Step::Compact,
        Capture("heat-compact-zh"),
        Click("EN"),
        Capture("heat-compact-en"),
        Step::Wide,
        Click("2D heat transfer"),
        Capture("heat-stale"),
        Command(Key::Z),
        Capture("heat-restored"),
    ]
    .into()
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
    last_step: Instant,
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

    fn verify_wizard(&self, ctx: &Context, name: &str) {
        let s = &self.studio;
        let path = self.folder.join("DAB study.wlproj");
        assert_eq!(i18n::english(), name.ends_with("-en"));
        assert!(!s.dirty());
        match name {
            "wizard-created-zh" | "wizard-reopened-zh" => {
                assert!(s.workspace() == Overview && s.browser.is_none());
                assert_eq!(s.path.as_ref(), Some(&path));
                assert_eq!(Project::read(&path).unwrap().0, s.doc);
                let d = s.doc.design;
                assert_eq!((d.kw, d.vin, d.vout, d.khz), (12., 400., 160., 50.));
                assert_eq!((d.np, d.ns), (12, 6));
                assert_eq!(s.doc.reference.kw, d.kw);
                assert_eq!(s.doc.circuit.dab_series(2.).unwrap(), (5., 0.));
                assert!(s.doc.fringing.is_some_and(|g| g.loaded));
            }
            "wizard-circuit-zh" => {
                assert_eq!(s.workspace(), Circuit);
                let point = s.circuit.current(&s.doc).expect("wizard circuit solved");
                assert!((point.pout_w.unwrap() - 12_000.).abs() < 1e-6);
                assert_eq!(point.status, "PASS");
            }
            _ => {
                assert!(s.workspace() == Overview && s.path.is_none());
                assert!(!path.exists());
                if name == "wizard-cancelled-en" {
                    assert!(s.browser.is_none());
                    return;
                }
                let browser = s.browser.as_ref().unwrap();
                assert_eq!(browser.action, New);
                let draft = browser.initial_project(s.doc.font);
                if name == "wizard-unreachable-en" {
                    label_position(ctx, "Save draft", true);
                    label_position(ctx, "Unreachable", true);
                    let draft = draft.unwrap();
                    assert_eq!(draft.design.ns, 20);
                    assert!(circuit::request(&draft).solve(|_| true).is_err());
                    return;
                }
                label_position(ctx, &i18n::tr("创建工程"), true);
                if name == "wizard-invalid-en" {
                    assert!(
                        draft.is_err(),
                        "zero power cannot reuse the previous preview"
                    );
                    return;
                }
                let draft = draft.unwrap();
                let (kw, ns) = match name {
                    "wizard-en" | "wizard-zh" => (100., 10),
                    "wizard-recovered-en" => (100., 8),
                    "wizard-15kw-en" => (15., 6),
                    "wizard-applied-en" => (12., 5),
                    "wizard-12kw-en" | "wizard-compact-en" | "wizard-compact-zh" => (12., 6),
                    _ => unreachable!(),
                };
                assert_eq!((draft.design.kw, draft.design.ns), (kw, ns));
                // Check the actual values on screen against a single circuit run,
                // independent of the sweep used for the preview.
                let expected = circuit::request(&draft).solve(|_| true).unwrap();
                for value in [
                    format!("{:.3} µH", expected.leakage_uh.unwrap()),
                    format!("{:.2}°", expected.phase_deg.unwrap()),
                    format!("{:.2} A", expected.rms_a),
                    format!("{:.2} A", expected.peak_a),
                ] {
                    label_position(ctx, &value, true);
                }
            }
        }
    }

    fn verify_targets(&self, ctx: &Context, name: &str) {
        let s = &self.studio;
        assert_eq!(i18n::english(), name.ends_with("-en"));
        let path = self.folder.join("DAB study.wlproj");
        assert_eq!(s.path.as_ref(), Some(&path));
        let mut expected = Project::read(&path).unwrap().0;
        assert_eq!(expected, s.saved);
        assert_eq!((expected.design.kw, expected.reference.kw), (12., 12.));
        let applied = matches!(
            name,
            "targets-applied-en" | "targets-redo-en" | "targets-circuit-en"
        );
        assert_eq!(s.dirty(), applied);
        if applied {
            expected.design.kw = 10.;
        }
        if name == "targets-circuit-en" {
            expected.overview = false;
            expected.circuit_mode = true;
        }
        // A preview, reset or cancel must never alter the project. Apply changes
        // only the edited target, preserving the baseline and loaded gap setup.
        assert_eq!(s.doc, expected);
        match name {
            "targets-invalid-en" => assert_eq!(s.targets.as_ref().unwrap().ready(), None),
            "targets-unreachable-en" => {
                assert_eq!(s.targets.as_ref().unwrap().ready(), Some(1000.));
                label_position(ctx, &i18n::tr("应用草稿"), true);
            }
            "targets-reset-en" => assert_eq!(s.targets.as_ref().unwrap().ready(), Some(12.)),
            "targets-en" | "targets-zh" | "targets-compact-en" | "targets-compact-zh" => {
                assert_eq!(s.targets.as_ref().unwrap().ready(), Some(10.));
                label_position(ctx, &i18n::tr("应用工况"), true);
                label_position(ctx, &i18n::tr("取消"), true);
            }
            _ => assert!(s.targets.is_none()),
        }
        // Undo can reuse the 12 kW result until the first run at 10 kW.
        // Once that run finishes, undo must invalidate it in turn.
        if matches!(
            name,
            "targets-applied-en" | "targets-redo-en" | "targets-restored-en"
        ) {
            assert!(s.circuit_export(CircuitOutput).is_err());
            label_position(ctx, &i18n::tr("需复算"), true);
        } else {
            if matches!(name, "targets-undo-en" | "targets-cancelled-zh") {
                label_position(ctx, &i18n::tr("结果已同步"), true);
            }
            let point = s.circuit.current(&s.doc).expect("current DAB simulation");
            assert_eq!(point.status, "PASS");
            assert!((point.pout_w.unwrap() - expected.design.kw * 1e3).abs() < 1e-6);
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
            name if name.starts_with("switch-") => {
                assert_eq!(s.workspace(), Sst);
                assert_eq!(i18n::english(), name.ends_with("-en"));
                let input = s.doc.sst.as_ref().unwrap();
                let out = s.sst.current(input).expect("switched simulation is ready");
                assert!(out.summary.energy_error_j.abs() < 1e-5);
                assert_eq!(out.samples.len(), 16001);
                if name == "switch-average-en" {
                    assert!(input.switching.is_none() && out.switching.is_none());
                } else {
                    let sw = input.switching.as_ref().unwrap();
                    assert_eq!(
                        sw.ron_mohm[8],
                        if name == "switch-edited-en" { 31. } else { 20. }
                    );
                    assert_eq!(
                        out.switching.as_ref().unwrap().primary_a.len(),
                        out.samples.len()
                    );
                }
                if name.contains("field") || name == "switch-current-zh" {
                    assert!(s.sst_export(SstField).unwrap().len() > 100);
                }
                if name == "switch-reopened-en" {
                    assert!(!s.dirty());
                    for action in [SstCsv, SstDevices] {
                        assert_eq!(
                            fs::read(self.folder.join(action.filename())).unwrap(),
                            s.sst_export(action).unwrap()
                        );
                    }
                }
            }
            name if name.starts_with("sst-") => {
                assert_eq!(i18n::english(), name.ends_with("-en"));
                if name == "sst-new-en" {
                    assert!(s.browser.is_some());
                    label_position(ctx, "50 kW SST", true);
                } else {
                    assert_eq!(s.workspace(), Sst);
                    let input = s.doc.sst.as_ref().unwrap();
                    let out = s.sst.current(input).expect("completed SST solve");
                    assert_eq!(out.samples.len(), 16001);
                    assert!((out.summary.load_kw - 50.).abs() < 0.05);
                    assert!(out
                        .samples
                        .iter()
                        .any(|r| r.time_ms > 60. && r.output_v < 1450.));
                    assert!(out.summary.energy_error_j.abs() < 1e-5);
                    if name == "sst-import-zh" {
                        assert!(s.sst.importing());
                        label_position(ctx, "采用并仿真", true);
                    } else {
                        assert!(!s.sst.importing());
                        label_position(ctx, &i18n::tr("运行 SST    F5"), true);
                    }
                    if name == "sst-reopened-zh" {
                        assert!(!s.dirty());
                        for action in [SstJson, SstCsv] {
                            assert_eq!(
                                fs::read(self.folder.join(action.filename())).unwrap(),
                                s.sst_export(action).unwrap()
                            );
                        }
                    }
                }
            }
            name if name.starts_with("dataset-") => {
                assert_eq!(i18n::english(), name.ends_with("-en"));
                assert!(!s.dirty());
                let root = self.folder.join("DAB study.wldata");
                assert_eq!(s.doc.design.kw, 12.);
                if name == "dataset-sweep-en" {
                    assert!(s.doc.operating_view && !root.exists());
                    label_position(ctx, "Datasets", true);
                } else if name == "dataset-empty-en" {
                    assert!(s.operating.archive_open() && !root.exists());
                    label_position(ctx, "Archive run", true);
                } else {
                    let runs = wl_dataset::list(&root).unwrap();
                    assert_eq!(runs.len(), 1);
                    let r = &runs[0];
                    assert_eq!(
                        r.rows,
                        s.operating_export(OperatingCsv)
                            .unwrap()
                            .iter()
                            .filter(|&&c| c == b'\n')
                            .count()
                            - 1
                    );
                    assert_eq!(r.rows, r.passed + r.peak_limit + r.unreachable);
                    if name == "dataset-closed-en" {
                        assert!(s.doc.overview && !s.operating.archive_open());
                        assert_eq!(&wl_dataset::replay(&root, &r.id).unwrap(), r);
                    } else {
                        let expected = if name == "dataset-saved-en" {
                            "归档完成"
                        } else if name.starts_with("dataset-verified-") {
                            "校验通过"
                        } else {
                            "复算一致"
                        };
                        assert_eq!(s.operating.archive_status(), Some(expected));
                        label_position(ctx, &i18n::tr("校验文件"), true);
                        label_position(ctx, &i18n::tr("复算核对"), true);
                    }
                }
            }
            name if name.starts_with("wizard-") => self.verify_wizard(ctx, name),
            name if name.starts_with("targets-") => self.verify_targets(ctx, name),
            name if name.starts_with("loaded-overview-") => {
                assert!(s.workspace() == Overview && !s.dirty())
            }
            "loaded-stale" => {
                assert!(s.dirty() && s.doc.fringing.is_some_and(|g| !g.loaded));
                for kind in [AcResults, LoadedTurnsCsv, LoadedHarmonicsCsv, FringingCsv] {
                    assert!(s.ac_export(kind).is_err());
                }
            }
            "loaded-to-open-en" => {
                let o = s.ac.current(&s.doc).unwrap();
                assert!(o.loaded_gap.is_none() && o.fringing.is_some());
                assert!(s.ac_export(LoadedTurnsCsv).is_err());
            }
            name if name.starts_with("loaded-") => {
                assert_eq!(crate::i18n::english(), name.ends_with("-en"));
                assert!(s.workspace() == AcLoss && !s.dirty() && s.path.is_none());
                let o = s.ac.current(&s.doc).unwrap();
                assert!(s.ac.showing_fringing() && o.fringing.is_none());
                if matches!(name, "loaded-gap-en" | "loaded-gap-zh") {
                    label_position(ctx, &crate::i18n::tr("带载气隙对照示例"), true);
                }
                let data = o.loaded_gap.as_ref().unwrap();
                assert_eq!(data.harmonics.len(), 2);
                assert_eq!(
                    s.ac.selected,
                    usize::from(matches!(name, "loaded-h3-en" | "loaded-closed-en"))
                );
                assert!(data.delta_loss_w < 0. && data.turns.last().unwrap().delta_w > 0.);
                if name == "loaded-gap-en" {
                    for (act, file) in [
                        (AcInput, "loaded-input.json"),
                        (AcResults, "loaded-results.json"),
                    ] {
                        fs::write(self.folder.join(file), s.ac_export(act).unwrap()).unwrap();
                    }
                } else if matches!(name, "loaded-restored" | "loaded-rerun-en") {
                    for (act, file) in [
                        (LoadedTurnsCsv, "loaded-turns.csv"),
                        (LoadedHarmonicsCsv, "loaded-harmonics.csv"),
                    ] {
                        assert_eq!(
                            s.ac_export(act).unwrap(),
                            fs::read(self.folder.join(file)).unwrap()
                        );
                    }
                }
            }
            "fringing-stale" => {
                assert!(s.dirty() && s.doc.fringing.is_none());
                for action in [AcResults, AcCsv, FringingCsv] {
                    assert!(s.ac_export(action).is_err());
                }
            }
            name if name.starts_with("fringing-") => {
                assert_eq!(crate::i18n::english(), !name.ends_with("-zh"));
                assert!(s.workspace() == AcLoss && !s.dirty());
                assert_eq!(s.ac.showing_fringing(), name != "fringing-point-zh");
                assert_eq!(s.ac.showing_point(), name == "fringing-point-zh");
                let o = s.ac.current(&s.doc).unwrap();
                assert_eq!(o.schema, "wl.ac-foil-results.v7");
                let data = o.fringing.as_ref().unwrap();
                assert!(
                    data.delta_eddy_w > 0. && data.gapped.primary_rms_a > data.closed.primary_rms_a
                );
                if name == "fringing-en" {
                    for (act, file) in [
                        (AcInput, "fringing-input.json"),
                        (AcResults, "fringing-results.json"),
                    ] {
                        fs::write(self.folder.join(file), s.ac_export(act).unwrap()).unwrap();
                    }
                }
                if name == "fringing-restored" {
                    assert_eq!(
                        s.ac_export(FringingCsv).unwrap(),
                        fs::read(self.folder.join("fringing-turns.csv")).unwrap()
                    );
                }
            }
            "local-stale" => {
                assert!(s.dirty() && s.doc.heat.unwrap().assembly.is_some_and(|a| !a.local_loss));
                for action in [
                    AcResults,
                    LocalLossCsv,
                    MaterialsCsv,
                    TransientCsv,
                    TimeTurnsCsv,
                ] {
                    assert!(s.ac_export(action).is_err());
                }
                let input: serde_json::Value =
                    serde_json::from_slice(&s.ac_export(AcInput).unwrap()).unwrap();
                assert!(input["core"].get("geometry").is_none());
            }
            "local-loss-en" | "local-flux-en" | "local-loss-zh" | "local-flux-zh"
            | "local-time-zh" | "local-heat-zh" | "local-compact-zh" | "local-compact-en"
            | "local-early-zh" | "local-restored" => {
                assert_eq!(crate::i18n::english(), !name.ends_with("-zh"));
                assert!(s.workspace() == AcLoss && !s.dirty());
                assert_eq!(
                    s.ac.showing_local_loss(),
                    !matches!(name, "local-heat-zh" | "local-time-zh")
                );
                assert_eq!(s.ac.time_view().0, name == "local-time-zh");
                assert_eq!(s.ac.showing_temperature(), name == "local-heat-zh");
                let o = s.ac.current(&s.doc).unwrap();
                assert_eq!(o.schema, "wl.ac-foil-results.v6");
                let a = o.heat.as_ref().unwrap().assembly.as_ref().unwrap();
                let local = a.local.as_ref().unwrap();
                assert!(local.min_mt >= 15. && local.max_mt <= 60. && a.core_w == local.total_w);
                assert!(o
                    .transient
                    .as_ref()
                    .unwrap()
                    .steps
                    .iter()
                    .all(|s| s.core_w == Some(a.core_w)));
                if name == "local-early-zh" {
                    assert!(s.ac.time_view().1.is_some_and(|i| i < 11));
                }
                if name == "local-loss-en" {
                    fs::write(
                        self.folder.join("local-input.json"),
                        s.ac_export(AcInput).unwrap(),
                    )
                    .unwrap();
                    fs::write(
                        self.folder.join("local-results.json"),
                        s.ac_export(AcResults).unwrap(),
                    )
                    .unwrap();
                }
                if matches!(name, "local-heat-zh" | "local-restored") {
                    for (action, file) in [
                        (LocalLossCsv, "local-loss.csv"),
                        (TransientCsv, "transient.csv"),
                    ] {
                        assert_eq!(
                            s.ac_export(action).unwrap(),
                            fs::read(self.folder.join(file)).unwrap()
                        );
                    }
                }
            }
            "assembly-stale" => {
                assert!(
                    s.dirty()
                        && s.doc.heat.is_some_and(|h| h.feedback
                            && h.transient.is_some()
                            && h.assembly.is_none())
                );
                for action in [AcResults, MaterialsCsv, TransientCsv, TimeTurnsCsv] {
                    assert!(s.ac_export(action).is_err());
                }
            }
            "assembly-en"
            | "assembly-zh"
            | "materials-en"
            | "materials-zh"
            | "frame-heat-zh"
            | "frame-replay-zh"
            | "assembly-compact-zh"
            | "materials-compact-en"
            | "assembly-restored" => {
                assert_eq!(crate::i18n::english(), !name.ends_with("-zh"));
                assert!(s.workspace() == AcLoss && !s.dirty());
                let (chart, selected, _) = s.ac.time_view();
                if name != "assembly-restored" {
                    assert_eq!(s.ac.showing_materials(), name.starts_with("materials"));
                    assert_eq!(s.ac.showing_temperature(), name.starts_with("frame-"));
                    assert_eq!(chart, name.starts_with("assembly-"));
                }
                let o = s.ac.current(&s.doc).unwrap();
                assert_eq!(o.schema, "wl.ac-foil-results.v5");
                let trace = o.transient.as_ref().unwrap();
                assert_eq!(trace.steps.len(), 12);
                let a = o.heat.as_ref().unwrap().assembly.as_ref().unwrap();
                assert!(
                    trace
                        .steps
                        .iter()
                        .all(|step| step.core_w == Some(a.core_w)
                            && step.window_to_core_w().is_some())
                );
                assert_eq!(
                    trace.steps.last().unwrap().core.unwrap().peak_c,
                    a.core.peak_c
                );
                if name == "assembly-en" {
                    assert!(selected.is_none());
                    fs::write(
                        self.folder.join("assembly-input.json"),
                        s.ac_export(AcInput).unwrap(),
                    )
                    .unwrap();
                    fs::write(
                        self.folder.join("assembly-results.json"),
                        s.ac_export(AcResults).unwrap(),
                    )
                    .unwrap();
                } else if name == "frame-replay-zh" {
                    assert!(selected.is_some_and(|i| i < 11));
                }
                if name.starts_with("frame-") || name == "assembly-restored" {
                    for (action, file) in [
                        (MaterialsCsv, "materials.csv"),
                        (TransientCsv, "transient.csv"),
                        (TimeTurnsCsv, "turn-transient.csv"),
                    ] {
                        assert_eq!(
                            s.ac_export(action).unwrap(),
                            fs::read(self.folder.join(file)).unwrap()
                        );
                    }
                }
            }
            "transient-live" => {
                assert!(s.workspace() == AcLoss);
            }
            "transient-stale" => {
                assert!(
                    s.dirty()
                        && s.doc
                            .heat
                            .is_some_and(|h| h.feedback && h.transient.is_none())
                );
                for action in [AcCsv, AcResults, TransientCsv, TimeTurnsCsv] {
                    assert!(s.ac_export(action).is_err());
                }
            }
            "transient-en"
            | "transient-zh"
            | "transient-final-zh"
            | "transient-replay-zh"
            | "transient-compact-zh"
            | "transient-compact-en"
            | "transient-restored" => {
                assert_eq!(crate::i18n::english(), !name.ends_with("-zh"));
                assert!(s.workspace() == AcLoss && !s.dirty());
                let (chart, selected, _) = s.ac.time_view();
                let is_map = matches!(name, "transient-final-zh" | "transient-replay-zh");
                assert_eq!(chart, !is_map);
                assert_eq!(s.ac.showing_temperature(), is_map);
                let out = s.ac.current(&s.doc).unwrap();
                let trace = out.transient.as_ref().unwrap();
                assert_eq!(trace.steps.len(), 12);
                assert_eq!(out.schema, "wl.ac-foil-results.v4");
                let last = trace.steps.last().unwrap();
                assert_eq!(last.temperature_c, out.heat.as_ref().unwrap().temperature_c);
                assert!(s.ac_export(HeatCsv).is_err() && s.ac_export(FeedbackCsv).is_err());
                let csv = s.ac_export(TransientCsv).unwrap();
                let turns = s.ac_export(TimeTurnsCsv).unwrap();
                if name == "transient-en" {
                    assert!(selected.is_none());
                    let loss = String::from_utf8(s.ac_export(AcCsv).unwrap()).unwrap();
                    assert!(
                        loss.lines()
                            .skip(1)
                            .all(|r| r.starts_with("wl.ac-loss.v6,simulation,")
                                && r.ends_with(",120"))
                    );
                    fs::write(
                        self.folder.join("transient-input.json"),
                        s.ac_export(AcInput).unwrap(),
                    )
                    .unwrap();
                    fs::write(
                        self.folder.join("transient-trace.json"),
                        serde_json::to_vec(trace).unwrap(),
                    )
                    .unwrap();
                } else if name != "transient-zh" {
                    assert_eq!(csv, fs::read(self.folder.join("transient.csv")).unwrap());
                    assert_eq!(
                        turns,
                        fs::read(self.folder.join("turn-transient.csv")).unwrap()
                    );
                    if name == "transient-replay-zh" {
                        assert!(selected.is_some_and(|i| i < 11));
                    }
                }
            }
            "turn-en"
            | "turn-zh"
            | "turn-convergence-en"
            | "turn-convergence-zh"
            | "turn-compact-zh"
            | "turn-compact-en"
            | "turn-restored" => {
                assert_eq!(crate::i18n::english(), !name.ends_with("-zh"));
                assert!(s.workspace() == AcLoss && !s.dirty());
                assert!(s.doc.heat.is_some_and(|h| h.feedback));
                assert!(s.doc.thermal.is_none() && s.doc.ac.dab && s.doc.ac.coupled);
                let temperature = matches!(name, "turn-en" | "turn-zh");
                assert_eq!(s.ac.showing_temperature(), temperature);
                assert_eq!(s.ac.showing_feedback(), !temperature);
                let out = s.ac.current(&s.doc).unwrap();
                let heat = out.heat.as_ref().unwrap();
                let report = out.feedback.as_ref().unwrap();
                let last = report.steps.last().unwrap();
                assert_eq!(out.schema, "wl.ac-foil-results.v3");
                assert!(out.conductivity_s_m.is_none() && out.coupled.is_some());
                assert_eq!(heat.turn_mean_c.len(), 30);
                assert_eq!(report.turn_temperature_c, last.turn_temperature_c);
                assert_eq!(heat.turn_mean_c, last.turn_mean_c);
                assert_eq!(heat.turn_loss_w, last.turn_loss_w);
                assert!(report.steps.len() > 1 && last.residual_k <= report.tolerance_k);
                assert!(last.field_change_k <= report.tolerance_k);
                let harmonics = String::from_utf8(s.ac_export(AcCsv).unwrap()).unwrap();
                let mut rows = harmonics.lines();
                let header = rows.next().unwrap();
                assert!(header.ends_with(",max_skin_mm,iterations"));
                for h in &out.harmonics {
                    let row = rows.next().unwrap();
                    assert!(row.starts_with("wl.ac-loss.v4,simulation,"));
                    assert_eq!(row.split(',').count(), header.split(',').count());
                    let mut tail = row.rsplit(',');
                    assert_eq!(
                        tail.next().unwrap().parse::<usize>().unwrap(),
                        report.steps.len()
                    );
                    let max_skin = h.turn_skin_mm.iter().copied().fold(0.0, f64::max);
                    assert_eq!(tail.next().unwrap().parse::<f64>().unwrap(), max_skin);
                }
                assert!(rows.next().is_none());
                let temperatures = s.ac_export(HeatCsv).unwrap();
                let iterations = s.ac_export(FeedbackCsv).unwrap();
                let input = self.folder.join("turn-input.json");
                let trace = self.folder.join("turn-report.json");
                if name == "turn-en" {
                    fs::write(input, s.ac_export(AcInput).unwrap()).unwrap();
                    fs::write(trace, serde_json::to_vec(report).unwrap()).unwrap();
                    for (bytes, schema, count) in [
                        (&temperatures, "wl.turn-temperatures.v2", 30),
                        (&iterations, "wl.turn-feedback.v1", 30 * report.steps.len()),
                    ] {
                        let mut rows = std::str::from_utf8(bytes).unwrap().lines().skip(1);
                        assert_eq!(rows.clone().count(), count);
                        assert!(rows.all(|row| row.starts_with(schema)));
                    }
                } else if matches!(
                    name,
                    "turn-compact-zh" | "turn-compact-en" | "turn-restored"
                ) {
                    assert_eq!(s.ac_export(AcInput).unwrap(), fs::read(input).unwrap());
                    assert_eq!(
                        serde_json::to_vec(report).unwrap(),
                        fs::read(trace).unwrap()
                    );
                    assert_eq!(
                        temperatures,
                        fs::read(self.folder.join("turn-temperatures.csv")).unwrap()
                    );
                    assert_eq!(
                        iterations,
                        fs::read(self.folder.join("turn-feedback.csv")).unwrap()
                    );
                }
            }
            "turn-live" => {
                assert!(s.workspace() == AcLoss && s.doc.heat.is_some_and(|h| h.feedback));
            }
            "turn-stale" => {
                assert!(s.dirty() && s.doc.heat.is_some_and(|h| !h.feedback));
                assert!(s.ac.current(&s.doc).is_none());
                for action in [HeatCsv, FeedbackCsv, AcCsv, AcResults] {
                    assert!(s.ac_export(action).is_err());
                }
            }
            "heat-en" | "heat-zh" | "heat-network" | "heat-mesh" | "heat-compact-en"
            | "heat-compact-zh" | "heat-restored" => {
                assert!(s.workspace() == AcLoss && s.doc.heat.is_some());
                assert_eq!(s.ac.showing_temperature(), name != "heat-network");
                assert_eq!(s.ac.showing_heat(), name == "heat-network");
                let table = s.ac_export(HeatCsv).unwrap();
                if name == "heat-en" {
                    let bytes = s.ac_export(AcInput).unwrap();
                    fs::write(self.folder.join("heat-input.json"), bytes).unwrap();
                    let out = s.ac.current(&s.doc).unwrap();
                    let field = out.heat.as_ref().unwrap();
                    assert!((field.source_w - out.loss_w).abs() < 1e-5);
                    assert_eq!(field.turn_mean_c.len(), 30);
                    assert!(field.peak_c >= field.copper_mean_c);
                    fs::write(
                        self.folder.join("heat-field.json"),
                        serde_json::to_vec(field).unwrap(),
                    )
                    .unwrap();
                } else if name != "heat-zh" {
                    assert_eq!(
                        table,
                        fs::read(self.folder.join("turn-temperatures.csv")).unwrap()
                    );
                }
            }
            "heat-stale" => {
                assert!(s.doc.heat.is_none() && s.ac_export(HeatCsv).is_err());
                assert!(s.ac_export(AcResults).is_err());
            }
            "thermal-en" | "thermal-zh" | "thermal-compact-en" | "thermal-compact-zh"
            | "thermal-field" | "thermal-dab" => {
                assert_eq!(crate::i18n::english(), name.ends_with("-en"));
                assert!(s.workspace() == AcLoss && s.doc.thermal.is_some() && s.doc.ac.coupled);
                assert_eq!(s.ac.showing_point(), name == "thermal-dab");
                assert_eq!(
                    s.ac.showing_heat(),
                    !matches!(name, "thermal-field" | "thermal-dab")
                );
                let steps = s.ac_export(ThermalCsv).unwrap();
                let loss = s.ac_export(AcCsv).unwrap();
                let path = self.folder.join("thermal-steps.csv");
                let field = self.folder.join("thermal-loss.csv");
                if name == "thermal-en" {
                    let project = serde_json::to_vec_pretty(&s.doc).unwrap();
                    assert_eq!(Project::parse(&project).unwrap().0, s.doc);
                    fs::write(self.folder.join("thermal-project.json"), project).unwrap();
                    fs::write(
                        self.folder.join("thermal-input.json"),
                        s.ac_export(AcInput).unwrap(),
                    )
                    .unwrap();
                    fs::write(path, steps).unwrap();
                    fs::write(field, loss).unwrap();
                    let output: serde_json::Value =
                        serde_json::from_slice(&s.ac_export(AcResults).unwrap()).unwrap();
                    assert_eq!(output["schema"], "wl.electrothermal-results.v1");
                    assert_eq!(output["ac"]["schema"], "wl.ac-foil-results.v2");
                    assert_eq!(output["winding_w"], output["ac"]["loss_w"]);
                    assert!(output["balance_w"].as_f64().unwrap().abs() < 0.002);
                } else {
                    assert_eq!(fs::read(path).unwrap(), steps);
                    assert_eq!(fs::read(field).unwrap(), loss);
                }
            }
            "thermal-off" => {
                assert!(s.doc.thermal.is_none() && s.ac_export(ThermalCsv).is_err());
                assert_eq!(
                    fs::read(self.folder.join("coupled-loss.csv")).unwrap(),
                    s.ac_export(AcCsv).unwrap()
                );
            }
            "foil-sweep-en"
            | "foil-sweep-zh"
            | "foil-sweep-compact-zh"
            | "foil-sweep-compact-en" => {
                assert_eq!(crate::i18n::english(), name.ends_with("-en"));
                assert!(s.doc.operating_view);
                let data = s.operating_export(OperatingCsv).unwrap();
                let file = self.folder.join("foil-sweep.csv");
                assert_eq!(std::str::from_utf8(&data).unwrap().lines().count(), 271);
                if name == "foil-sweep-en" {
                    fs::write(
                        self.folder.join("foil-sweep.json"),
                        s.operating_export(OperatingJson).unwrap(),
                    )
                    .unwrap();
                    fs::write(file, data).unwrap();
                } else {
                    assert_eq!(fs::read(file).unwrap(), data);
                }
            }
            "foil-applied" => {
                assert!(s.workspace() == AcLoss && !s.doc.operating_view);
                assert_eq!(s.doc.design.kw, 75.);
                let single: serde_json::Value =
                    serde_json::from_slice(&s.ac_export(AcResults).unwrap()).unwrap();
                let csv = fs::read_to_string(self.folder.join("foil-sweep.csv")).unwrap();
                let mut lines = csv.lines();
                let position = lines
                    .next()
                    .unwrap()
                    .split(',')
                    .position(|k| k == "foil_copper_w")
                    .unwrap();
                let row = lines
                    .find(|line| {
                        line.starts_with("wl.dab-sweep-results.v2,simulation,POWER,800,320,50,75,")
                    })
                    .unwrap();
                let loss = row
                    .split(',')
                    .nth(position)
                    .unwrap()
                    .parse::<f64>()
                    .unwrap();
                assert!((single["loss_w"].as_f64().unwrap() - loss).abs() < 1e-7);
            }
            "foil-reopened" | "foil-restored" => {
                assert!(s.workspace() == AcLoss && !s.doc.operating_view);
                assert_eq!(
                    fs::read(self.folder.join("coupled-loss.csv")).unwrap(),
                    s.ac_export(AcCsv).unwrap()
                );
            }
            "coupled-h7" => {
                let output: serde_json::Value =
                    serde_json::from_slice(&s.ac_export(AcResults).unwrap()).unwrap();
                assert_eq!(s.doc.ac.max_order, 7);
                assert_eq!(output["excitation_status"], "BAND_LIMITED");
                assert!(s
                    .ac_export(AcCsv)
                    .unwrap()
                    .ends_with(b",BAND_LIMITED,true\n"));
            }
            "coupled-en" | "coupled-zh" | "coupled-field" | "coupled-compact-zh"
            | "coupled-compact-en" => {
                assert_eq!(crate::i18n::english(), name.ends_with("-en"));
                assert!(s.workspace() == AcLoss && s.doc.ac.coupled && s.dirty());
                assert_eq!(s.ac.showing_point(), name != "coupled-field");
                let loss = s.ac_export(AcCsv).unwrap();
                assert!(loss.ends_with(b",BAND_PEAK_LIMIT,true\n"));
                let path = self.folder.join("coupled-loss.csv");
                if name == "coupled-en" {
                    let project = serde_json::to_vec_pretty(&s.doc).unwrap();
                    assert_eq!(Project::parse(&project).unwrap().0.ac, s.doc.ac);
                    fs::write(self.folder.join("coupled-project.json"), project).unwrap();
                    fs::write(
                        self.folder.join("coupled-input.json"),
                        s.ac_export(AcInput).unwrap(),
                    )
                    .unwrap();
                    fs::write(path, loss).unwrap();
                } else {
                    assert_eq!(fs::read(path).unwrap(), loss);
                }
            }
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
        // A full debug walkthrough can spend minutes rendering and encoding
        // screenshots on high-DPI displays. Bound each step independently.
        assert!(
            self.last_step.elapsed().as_secs() < 90,
            "walkthrough stalled with {} steps remaining, pending screenshot {:?}",
            self.steps.len(),
            self.pending,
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
                self.last_step = Instant::now();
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
        // Take one live frame when available without slowing a fast solver
        // down to force a particular timing or iteration count.
        if matches!(self.steps.front(), Some(Step::Capture("transient-en")))
            && self.studio.ac.time_view().2 >= 4
            && !self.folder.join("transient-live.png").exists()
        {
            assert!(self.studio.ac_export(TransientCsv).is_err());
            assert!(self.studio.ac_export(AcResults).is_err());
            self.pending = Some("transient-live");
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
            return;
        }
        if matches!(self.steps.front(), Some(Step::Capture("turn-en")))
            && self.studio.ac.trial_count() >= 2
            && !self.folder.join("turn-live.png").exists()
        {
            assert!(self.studio.ac_export(FeedbackCsv).is_err());
            assert!(self.studio.ac_export(AcResults).is_err());
            self.pending = Some("turn-live");
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
            return;
        }
        if !self.events.is_empty()
            || self
                .studio
                .browser
                .as_ref()
                .is_some_and(Browser::wizard_busy)
            || self
                .studio
                .targets
                .as_ref()
                .is_some_and(targets::Editor::busy)
            || self.studio.worker.is_some()
            || self.studio.circuit.running()
            || self.studio.ac.running()
            || self.studio.sst.running()
            || self.studio.sst.preview_busy()
            || self.studio.operating.running()
            || self.studio.operating.archive_busy()
        {
            return;
        }
        if self.wait > 0 {
            self.wait -= 1;
            return;
        }
        self.wait = 3;
        self.last_step = Instant::now();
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
    let steps = if matched.as_deref() == Some(std::path::Path::new("--sst-switches")) {
        switched_scenario()
    } else if matched.as_deref() == Some(std::path::Path::new("--sst")) {
        sst_scenario()
    } else if matched.as_deref() == Some(std::path::Path::new("--dab-wizard")) {
        wizard_scenario()
    } else if let Some(path) = matched {
        let (sample, _) = Project::read(&path).expect("valid walkthrough project");
        if sample.ac_mode && sample.fringing.is_some_and(|g| g.loaded) {
            fs::copy(path, folder.join("Loaded gap.wlproj")).unwrap();
            loaded_scenario()
        } else if sample.ac_mode && sample.fringing.is_some() {
            fs::copy(path, folder.join("Fringing.wlproj")).unwrap();
            fringing_scenario()
        } else if sample.ac_mode
            && sample
                .heat
                .and_then(|h| h.assembly)
                .is_some_and(|a| a.local_loss)
        {
            fs::copy(path, folder.join("Local loss.wlproj")).unwrap();
            local_loss_scenario()
        } else if sample.ac_mode && sample.heat.is_some_and(|h| h.assembly.is_some()) {
            fs::copy(path, folder.join("Assembly.wlproj")).unwrap();
            assembly_scenario()
        } else if sample.ac_mode && sample.heat.is_some_and(|h| h.transient.is_some()) {
            fs::copy(path, folder.join("Transient.wlproj")).unwrap();
            transient_scenario()
        } else if sample.ac_mode && sample.heat.is_some_and(|h| h.feedback) {
            fs::copy(path, folder.join("Turn-feedback.wlproj")).unwrap();
            turn_scenario()
        } else if sample.ac_mode && sample.heat.is_some() {
            fs::copy(path, folder.join("DAB-heat.wlproj")).unwrap();
            heat_scenario()
        } else {
            assert!(sample.operating_view);
            fs::copy(path, folder.join("交错绕组.wlproj")).unwrap();
            matched_scenario()
        }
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
                last_step: Instant::now(),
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
                            && !text.contains(".wldata")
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
