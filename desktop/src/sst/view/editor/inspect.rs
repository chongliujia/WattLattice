use super::*;
use crate::workbench::row;
use Part::*;

fn note(ui: &mut Ui, text: &str) {
    Frame::NONE
        .inner_margin(Margin::symmetric(13, 9))
        .show(ui, |ui| {
            ui.add(Label::new(RichText::new(tr(text)).color(MUTED)).wrap());
        });
}

fn device(ui: &mut Ui, x: &mut Input, out: Option<&Output>, n: usize) {
    band(ui, "桥臂参数");
    row(
        ui,
        "功率级",
        match n {
            0..=3 => "整流桥",
            4..=7 => "DAB · MV",
            _ => "DAB · LV",
        },
    );
    row(ui, "互补管", &format!("Q{}", (n ^ 1) + 1));
    if n < 4 {
        field(ui, "整流桥 PWM", &mut x.afe_khz, "kHz", 2.0..=40., 0.1);
    } else {
        field(ui, "DAB SPS", &mut x.dab_khz, "kHz", 20.0..=250., 0.5);
    }
    if let Some(sw) = x.switching.as_mut() {
        field(ui, "导通电阻", &mut sw.ron_mohm[n], "mΩ", 0.0..=500., 0.1);
        band(ui, "十二管共用参数");
        let limit = (200_000. / x.afe_khz.max(x.dab_khz)).min(2000.);
        field(ui, "死区时间", &mut sw.dead_ns, "ns", 0.0..=limit, 1.);
        field(ui, "正向压降", &mut sw.diode_v, "V", 0.0..=10., 0.05);
        if let Some(report) = out.and_then(|o| o.switching.as_ref()) {
            let dev = &report.devices[n];
            band(ui, "器件应力 · 全程");
            row(ui, "漏极峰值电流", &format!("{:.2} A", dev.peak_a));
            row(ui, "漏极有效值电流", &format!("{:.2} A", dev.rms_a));
            row(ui, "最大阻断电压", &format!("{:.1} V", dev.blocking_v));
            row(ui, "沟道耗能", &format!("{:.4} J", dev.conduction_j));
            row(ui, "二极管耗能", &format!("{:.4} J", dev.diode_j));
        }
        note(
            ui,
            "导通电阻仅作用于选中的器件。开关频率由同一变换级的桥臂共用。",
        );
    } else {
        note(
            ui,
            "周期平均模型使用理想开关。切换至十二管模式可分别设置各管导通电阻。",
        );
        Frame::NONE
            .inner_margin(Margin::symmetric(13, 6))
            .show(ui, |ui| {
                if ui.button(tr("启用 SiC 模型")).clicked() {
                    x.switching.get_or_insert_default();
                }
            });
    }
}

fn parameters(ui: &mut Ui, x: &mut Input, out: Option<&Output>, part: Part) {
    match part {
        Q(n) => device(ui, x, out, n),
        Grid | L1 | R1 => {
            band(ui, "电网与整流桥");
            field(ui, "有效值电压", &mut x.grid_rms_v, "V", 100.0..=3500., 2.);
            field(ui, "电网频率", &mut x.grid_hz, "Hz", 40.0..=70., 0.1);
            field(ui, "输入电感", &mut x.grid_l_mh, "mH", 0.1..=50., 0.01);
            field(ui, "输入电阻", &mut x.grid_r_ohm, "Ω", 0.0..=5., 0.001);
            field(ui, "整流桥 PWM", &mut x.afe_khz, "kHz", 2.0..=40., 0.1);
            if let Some(o) = out {
                band(ui, "末工频周期");
                row(ui, "网侧有效值", &format!("{:.2} A", o.summary.grid_rms_a));
                row(ui, "功率因数", &format!("{:.4}", o.summary.power_factor));
            }
        }
        C1 => {
            band(ui, "中压直流母线");
            field(ui, "母线设定值", &mut x.link_ref_v, "V", 100.0..=5000., 2.);
            field(ui, "母线电容", &mut x.link_uf, "µF", 10.0..=5000., 1.);
            if let Some(o) = out {
                band(ui, "末工频周期");
                row(ui, "母线均值", &format!("{:.2} V", o.summary.link_mean_v));
                row(
                    ui,
                    "母线峰峰值",
                    &format!("{:.2} V", o.summary.link_max_v - o.summary.link_min_v),
                );
            }
        }
        T1 | R2 | L2 => {
            band(ui, "隔离变压器");
            field(ui, "原副边匝比", &mut x.ratio, "", 0.1..=10., 0.005);
            field(ui, "总串联电感", &mut x.series_uh, "µH", 1.0..=1000., 0.1);
            field(ui, "总串联电阻", &mut x.series_mohm, "mΩ", 0.0..=5000., 0.5);
            field(ui, "DAB SPS", &mut x.dab_khz, "kHz", 20.0..=250., 0.5);
            note(
                ui,
                "L2、R2 为折算到原边的串联总值。修改绕组后可点「导入 T1」更新。",
            );
            if let Some(o) = out {
                band(ui, "末工频周期");
                row(ui, "T1 峰值", &format!("{:.2} A", o.summary.dab_peak_a));
                row(ui, "DAB", &format!("{:.2} kW", o.summary.dab_kw));
            }
        }
        C2 | Load => {
            band(ui, "低压输出");
            field(
                ui,
                "输出设定值",
                &mut x.output_ref_v,
                "V",
                100.0..=5000.,
                2.,
            );
            field(ui, "输出电容", &mut x.output_uf, "µF", 10.0..=5000., 1.);
            band(ui, "负载阶跃");
            field(ui, "初始负载", &mut x.load_kw, "kW", 0.0..=150., 0.25);
            field(ui, "阶跃后负载", &mut x.step_kw, "kW", 0.0..=150., 0.25);
            field(ui, "阶跃时刻", &mut x.step_ms, "ms", 0.0..=500., 0.5);
            let r = |kw| {
                if kw == 0. {
                    "∞".into()
                } else {
                    format!("{:.2}", x.output_ref_v.powi(2) / (1000. * kw))
                }
            };
            row(
                ui,
                "负载电阻",
                &format!("{} → {} Ω", r(x.load_kw), r(x.step_kw)),
            );
            if let Some(o) = out {
                band(ui, "末工频周期");
                row(ui, "输出均值", &format!("{:.2} V", o.summary.output_mean_v));
                row(ui, "平均负载", &format!("{:.2} kW", o.summary.load_kw));
            }
        }
    }
    band(ui, "仿真范围");
    field(ui, "仿真时长", &mut x.duration_ms, "ms", 1.0..=500., 1.);
}

pub(super) fn show(
    ui: &mut Ui,
    area: Rect,
    state: &mut Editor,
    x: &mut Input,
    out: Option<&Output>,
    busy: bool,
) {
    let mut panel = ui.new_child(
        UiBuilder::new()
            .max_rect(area)
            .id_salt("sst-device-inspection"),
    );
    panel.set_clip_rect(area);
    let mut selected = state.selected;
    Frame::NONE
        .inner_margin(Margin::symmetric(10, 8))
        .show(&mut panel, |u| {
            ComboBox::from_id_salt("part")
                .selected_text(RichText::new(selected.title()).color(INK).strong())
                .width(u.available_width())
                .show_ui(u, |u| {
                    for item in Part::all() {
                        u.selectable_value(&mut selected, item, item.title());
                    }
                });
        });
    if state.selected != selected {
        state.selected = selected;
        state.fit();
    }
    panel.spacing_mut().item_spacing = Vec2::ZERO;
    ScrollArea::vertical()
        .id_salt(("part-fields", selected))
        .show(&mut panel, |u| {
            u.push_id(selected, |u| {
                if busy {
                    u.disable();
                }
                parameters(u, x, out, selected);
            });
        });
}
