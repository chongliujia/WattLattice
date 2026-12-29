//! Thermal time envelope controls, recorded heat maps and dataset exports.
use super::{band, heat_plot, input, line_controls, note, row};
use crate::{i18n::tr, theme::*};
use eframe::egui::*;
use std::{
    fmt::Write,
    time::{Duration, Instant},
};
use wl_studio::{
    ac::{Transient, TransientSettings},
    heat::Output,
};

pub(super) fn controls(
    ui: &mut Ui,
    time: &mut TransientSettings,
    dab: bool,
    assembly: Option<&mut wl_studio::heat::AssemblySettings>,
) {
    band(ui, "时间与负载");
    input(ui, "步长", &mut time.dt_s, "s", 0.001..=86400., 0.5);
    input(ui, "总步数", &mut time.steps, "", 1..=120, 0.2);
    time.initial_steps = time.initial_steps.min(time.steps - 1);
    input(
        ui,
        "初段步数",
        &mut time.initial_steps,
        "",
        0..=time.steps - 1,
        0.2,
    );
    if time.initial_steps > 0 {
        input(
            ui,
            if dab { "初段功率" } else { "初段电流" },
            &mut time.initial_load_pct,
            "%",
            1.0..=200.,
            1.,
        );
        row(
            ui,
            "切至 100%",
            &format!("{:.3} s", time.initial_steps as f64 * time.dt_s),
        );
    }
    row(
        ui,
        "总时长",
        &format!("{:.3} s", time.steps as f64 * time.dt_s),
    );
    band(ui, "体积热容    MJ/(m³·K)");
    let mut capacity = |key: &str, c: &mut f64| {
        let mut value = *c * 1e-6;
        let original = value;
        input(ui, key, &mut value, "", 0.001..=100., 0.01);
        if value != original {
            *c = value * 1e6;
        }
    };
    capacity("铜箔热容", &mut time.copper_j_m3k);
    if let Some(a) = assembly {
        capacity("窗口填充", &mut time.insulation_j_m3k);
        capacity("匝间绝缘", &mut a.turn_j_m3k);
        capacity("层间绝缘", &mut a.layer_j_m3k);
    } else {
        capacity("绝缘区热容", &mut time.insulation_j_m3k);
    }
    note(
        ui,
        "初段步数设为 0 可从环境温度直接加载至 100%。每步重算电磁场，示例热容未经标定。",
        MUTED,
    );
}

pub(super) fn summary(
    ui: &mut Ui,
    trace: &Transient,
    selected: Option<usize>,
    field: &Output,
) -> (bool, bool) {
    let index = selected.unwrap_or(trace.steps.len() - 1);
    let step = &trace.steps[index];
    band(ui, "所选时间步");
    row(ui, "仿真时刻", &format!("{:.3} s", step.time_s));
    row(ui, "负载比例", &format!("{:.1} %", step.load_pct));
    let p = field.primary[step.peak_turn];
    let n = field.primary[..=step.peak_turn]
        .iter()
        .filter(|&&v| v == p)
        .count();
    row(
        ui,
        "铜箔热点",
        &format!("{}{}   {:.2} °C", if p { "P" } else { "S" }, n, step.peak_c),
    );
    row(ui, "铜区平均温度", &format!("{:.2} °C", step.copper_mean_c));
    if let (Some(core), Some(w), Some(q)) = (step.core, step.core_w, step.window_to_core_w()) {
        super::assembly::core_rows(
            ui,
            &core,
            w,
            q,
            field.assembly.as_ref().is_some_and(|a| a.local.is_some()),
        );
    }
    row(ui, "原边有效值", &format!("{:.2} A", step.rms_a));
    if let Some(peak) = step.peak_a {
        row(ui, "带限峰值", &format!("{peak:.2} A"));
    }
    let mut buttons = line_controls(ui);
    let history = buttons.button(tr("瞬态 CSV")).clicked();
    let turns = buttons.button(tr("逐匝时序 CSV")).clicked();
    band(ui, "瞬态能量平衡");
    row(ui, "窗口铜损", &format!("{:.2} W", step.loss_w));
    row(ui, "边界散热", &format!("{:.2} W", step.outward_w));
    row(ui, "储热功率", &format!("{:+.2} W", step.storage_w));
    row(
        ui,
        "相对环境储能",
        &format!("{:.3} kJ", step.stored_j * 1e-3),
    );
    row(ui, "热平衡残差", &format!("{:.2e} W", step.balance_w));
    if let Some(core) = step.core {
        row(
            ui,
            "磁芯储热功率",
            &format!("{:+.2} W", core.storage_w.unwrap()),
        );
        row(
            ui,
            "磁芯储能",
            &format!("{:.3} kJ", core.stored_j.unwrap() * 1e-3),
        );
    }
    band(ui, "步内收敛");
    row(ui, "迭代次数", &step.iterations.to_string());
    row(ui, "最大匝温残差", &format!("{:.2e} K", step.residual_k));
    row(
        ui,
        "最大节点变化",
        &format!("{:.2e} K", step.field_change_k),
    );
    note(
        ui,
        if step.core.is_some() {
            "温度场可逐步回放。窗口至磁芯的净热流为正时，热量流入磁芯。电磁场、工作点和损耗 CSV 仅对应末步。"
        } else {
            "温度场可回放各步。电磁场、工作点和损耗 CSV 仅对应末步。未计铁损及端部传热。"
        },
        MUTED,
    );
    (history, turns)
}

#[derive(Default)]
pub(super) struct Replay {
    pub selected: Option<usize>,
    pub playing: Option<Instant>,
    cache: Option<(usize, Output)>,
    limits: Option<[f64; 2]>,
}

impl Replay {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        trace: &Transient,
        field: &Output,
        mesh: bool,
    ) {
        let last = trace.steps.len() - 1;
        let mut index = self.selected.unwrap_or(last);
        let bar = area.with_max_y(area.top() + 39.);
        let mut controls = ui.new_child(
            UiBuilder::new()
                .max_rect(bar.shrink2(vec2(13., 4.)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        if controls
            .add_enabled(
                last > 0,
                Button::new(tr(if self.playing.is_some() {
                    "暂停回放"
                } else {
                    "回放热场"
                })),
            )
            .clicked()
        {
            if self.playing.is_some() {
                self.playing = None;
            } else {
                if index == last {
                    index = 0;
                }
                self.playing = Some(Instant::now());
            }
        }
        if let Some(start) = self.playing {
            let interval = Duration::from_millis(500);
            if start.elapsed() >= interval {
                index = (index + 1).min(last);
                self.playing = (index < last).then(Instant::now);
            }
            ui.ctx()
                .request_repaint_after(interval.saturating_sub(start.elapsed()));
        }
        let w = (controls.available_width() - 235.).clamp(78., 520.);
        controls.spacing_mut().slider_width = w;
        if controls
            .add(Slider::new(&mut index, 0..=last).show_value(false))
            .changed()
        {
            self.playing = None;
        }
        let step = &trace.steps[index];
        controls.colored_label(
            INK,
            format!(
                "{:.3} s   ·   {:.1}%   ·   {} / {}",
                step.time_s,
                step.load_pct,
                index + 1,
                last + 1
            ),
        );
        let next = (index != last).then_some(index);
        if self.selected != next {
            self.selected = next;
            // The summary rail has already been drawn this frame.
            ui.ctx().request_repaint();
        }
        // One scale for the entire movie, so the same colour means the
        // same temperature even across a step down in load.
        let limits = *self.limits.get_or_insert_with(|| {
            trace
                .steps
                .iter()
                .flat_map(|s| s.temperature_c.iter())
                .fold([field.ambient_c, field.ambient_c], |[lo, hi], &v| {
                    [lo.min(v), hi.max(v)]
                })
        });
        let data = if index == last {
            field
        } else {
            if self.cache.as_ref().is_none_or(|(i, _)| *i != index) {
                self.cache = Some((
                    index,
                    Output {
                        settings: field.settings,
                        ambient_c: field.ambient_c,
                        x_mm: field.x_mm.clone(),
                        y_mm: field.y_mm.clone(),
                        temperature_c: step.temperature_c.clone(),
                        source_w_cm3: step.source_w_cm3.clone(),
                        turn: field.turn.clone(),
                        primary: field.primary.clone(),
                        turn_mean_c: step.turn_mean_c.clone(),
                        turn_peak_c: step.turn_peak_c.clone(),
                        turn_loss_w: step.turn_loss_w.clone(),
                        peak_c: step.peak_c,
                        peak_x_mm: step.peak_x_mm,
                        peak_y_mm: step.peak_y_mm,
                        peak_turn: step.peak_turn,
                        copper_mean_c: step.copper_mean_c,
                        assembly: field.assembly.clone().map(|mut a| {
                            a.core = step.core.unwrap();
                            a
                        }),
                        source_w: step.source_w(),
                        outward_w: step.edge_w,
                        storage_w: Some(step.storage_w),
                        stored_j: Some(step.stored_j),
                        balance_w: step.balance_w,
                    },
                ));
            }
            &self.cache.as_ref().unwrap().1
        };
        heat_plot::show_scaled(ui, area.with_min_y(bar.bottom()), data, mesh, Some(limits));
    }
}

pub(super) fn csv(trace: &Transient) -> Vec<u8> {
    let mut data=String::from("schema,source,step,time_s,load_pct,iterations,peak_turn,peak_c,copper_mean_c,loss_w,dc_w,outward_w,storage_w,stored_j,balance_w,rms_a,phase_deg,peak_a,residual_k,field_change_k");
    let version = if trace.steps.first().is_some_and(|s| s.core.is_some()) {
        data.push_str(",core_w,total_source_w,core_mean_c,core_peak_c,core_stored_j,core_storage_w,window_to_core_w");
        2
    } else {
        1
    };
    data.push('\n');
    for (i, s) in trace.steps.iter().enumerate() {
        let phase = s.phase_deg.map(|p| p.to_string()).unwrap_or_default();
        let peak = s.peak_a.map(|p| p.to_string()).unwrap_or_default();
        write!(&mut data,"wl.thermal-transient.v{version},simulation,{},{},{},{},{},{},{},{},{},{},{},{},{},{},{phase},{peak},{},{}",i+1,s.time_s,s.load_pct,s.iterations,s.peak_turn+1,s.peak_c,s.copper_mean_c,s.loss_w,s.dc_w,s.outward_w,s.storage_w,s.stored_j,s.balance_w,s.rms_a,s.residual_k,s.field_change_k).unwrap();
        if let Some(c) = s.core {
            write!(
                &mut data,
                ",{},{},{},{},{},{},{}",
                s.core_w.unwrap(),
                s.source_w(),
                c.mean_c,
                c.peak_c,
                c.stored_j.unwrap(),
                c.storage_w.unwrap(),
                s.window_to_core_w().unwrap()
            )
            .unwrap();
        }
        data.push('\n');
    }
    data.into_bytes()
}

pub(super) fn turns(trace: &Transient, field: &Output) -> Vec<u8> {
    let mut data=String::from("schema,source,step,time_s,load_pct,turn,winding,winding_turn,ac_temperature_c,conductivity_s_m,mean_c,peak_c,loss_w\n");
    for (i, s) in trace.steps.iter().enumerate() {
        let mut indices = [0, 0];
        for (id, &p) in field.primary.iter().enumerate() {
            let winding = if p { "primary" } else { "secondary" };
            indices[p as usize] += 1;
            let t = s.turn_temperature_c[id];
            writeln!(
                &mut data,
                "wl.turn-transient.v1,simulation,{},{},{},{},{winding},{},{t},{},{},{},{}",
                i + 1,
                s.time_s,
                s.load_pct,
                id + 1,
                indices[p as usize],
                wl_studio::ac::conductivity(t),
                s.turn_mean_c[id],
                s.turn_peak_c[id],
                s.turn_loss_w[id]
            )
            .unwrap();
        }
    }
    data.into_bytes()
}
