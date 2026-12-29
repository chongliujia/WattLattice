//! Equivalent ferrite frame and dielectric material controls.
use super::{
    band, input, line_controls, material_plot, note, row, temperature::coefficient, Design, Output,
};
use crate::{i18n::tr, theme::*};
use eframe::egui::{vec2, Align2, Ui};
use std::fmt::Write;
use wl_studio::heat::{self, Assembly, AssemblySettings, CoreStats};

pub(super) const CONTACT: &str = "窗口与磁芯按理想接触处理，磁芯框四条外边与环境换热。";
const MODEL: &str = "N87 近室温铁损均匀分布在等体积磁芯框内。逐匝铜损随温度更新，未计端部传热。";

pub(super) fn controls(ui: &mut Ui, a: &mut AssemblySettings, d: &Design, transient: bool) {
    band(ui, "磁芯与绝缘参数");
    row(ui, "磁芯", &format!("{:?}", d.grade));
    if a.local_loss {
        row(ui, "内圆角半径", &format!("{} mm", d.geometry.radius_mm));
        row(ui, "磁芯壁厚", &format!("{} mm", d.geometry.wall_mm));
        row(ui, "磁芯网格步长", &format!("{} mm", d.geometry.mesh_mm));
        note(
            ui,
            "几何和网格取自磁件设计。气隙、环形或单元磁密越界时停止估算。",
            MUTED,
        );
    }
    row(ui, "有效截面积", &format!("{} mm²", d.area));
    row(ui, "磁芯质量", &format!("{} kg", d.mass));
    input(
        ui,
        "磁芯密度",
        &mut a.density_kg_m3,
        "kg/m³",
        1.0..=30000.,
        10.,
    );
    if transient {
        input(
            ui,
            "磁芯比热 J/(kg·K)",
            &mut a.specific_j_kgk,
            "",
            1.0..=10000.,
            1.,
        );
    }
    coefficient(ui, "磁芯", &mut a.core_w_mk, false, 0.05);
    coefficient(ui, "匝间绝缘", &mut a.turn_w_mk, false, 0.01);
    coefficient(ui, "层间绝缘", &mut a.layer_w_mk, false, 0.01);
    note(
        ui,
        "磁芯质量和有效截面积取自工程。仅支持 N87、10 至 200 kHz、15 至 60 mT。材料热参数为示例。",
        MUTED,
    );
}

pub(super) fn core_rows(ui: &mut Ui, c: &CoreStats, core_w: f64, transfer_w: f64, local: bool) {
    row(ui, "磁芯热点", &format!("{:.2} °C", c.peak_c));
    row(ui, "磁芯均温", &format!("{:.2} °C", c.mean_c));
    row(
        ui,
        if local {
            "铁损积分"
        } else {
            "N87 参考铁损"
        },
        &format!("{core_w:.3} W"),
    );
    row(ui, "窗口至磁芯", &format!("{transfer_w:+.2} W"));
}

fn volumes(f: &heat::Output, a: &Assembly, path_mm: f64) -> [f64; 5] {
    let mut volume = [0.; 5];
    let mut cells = a.region.iter();
    for y in f.y_mm.windows(2) {
        for x in f.x_mm.windows(2) {
            let id = *cells.next().unwrap() as usize;
            volume[id] += (x[1] - x[0]) * (y[1] - y[0]) * path_mm * 1e-3;
        }
    }
    volume
}

pub(super) fn summary(ui: &mut Ui, o: &Output) -> bool {
    let f = o.heat.as_deref().unwrap();
    let a = f.assembly.as_ref().unwrap();
    band(ui, "等效磁芯框");
    row(ui, "等效厚度", &format!("{:.3} mm", a.thickness_mm));
    row(ui, "峰值磁密", &format!("{:.2} mT", a.peak_mt));
    row(
        ui,
        if a.local.is_some() {
            "铁损积分"
        } else {
            "N87 参考铁损"
        },
        &format!("{:.3} W", a.core_w),
    );
    row(ui, "等效长度", &format!("{:.1} mm", o.path_mm));
    band(ui, "分区体积");
    for (i, v) in volumes(f, a, o.path_mm).into_iter().enumerate() {
        row(ui, material_plot::name(i as u8), &format!("{v:.3} cm³"));
    }
    let export = line_controls(ui).button(tr("材料 CSV")).clicked();
    note(ui, CONTACT, MUTED);
    note(ui, model(a), MUTED);
    export
}

pub(super) fn csv(o: &Output) -> Result<Vec<u8>, String> {
    let f = o.heat.as_deref().ok_or("请先计算二维温度场")?;
    let a = f.assembly.as_ref().ok_or("请先计算磁芯与绝缘")?;
    let mut data = String::from("schema,source,id,region,k_w_mk,capacity_j_m3k,volume_cm3\n");
    let names = ["filler", "copper", "turn", "layer", "core"];
    for (i, v) in volumes(f, a, o.path_mm).into_iter().enumerate() {
        let c = a
            .capacity_j_m3k
            .map(|values| values[i].to_string())
            .unwrap_or_default();
        writeln!(
            data,
            "wl.thermal-materials.v1,simulation,{i},{},{},{c},{v}",
            names[i], a.k_w_mk[i]
        )
        .unwrap();
    }
    Ok(data.into_bytes())
}

pub(super) fn model(a: &Assembly) -> &'static str {
    if a.local.is_some() {
        "按各三角形峰值磁密估算 N87 近室温比损耗。铁损随空间变化，在本次负载阶跃中保持不变。"
    } else {
        MODEL
    }
}

pub(super) fn local(o: &Output) -> Option<&heat::LocalLoss> {
    o.heat.as_ref()?.assembly.as_ref()?.local.as_deref()
}

pub(super) struct TemperatureSlice<'a> {
    pub values: &'a [f64],
    pub core: CoreStats,
    pub time_s: Option<f64>,
}

pub(super) fn temperatures(o: &Output, selected: Option<usize>) -> TemperatureSlice<'_> {
    if let Some(t) = &o.transient {
        let step = &t.steps[selected.unwrap_or(t.steps.len() - 1)];
        TemperatureSlice {
            values: &step.temperature_c,
            core: step.core.unwrap(),
            time_s: Some(step.time_s),
        }
    } else {
        let f = o.heat.as_ref().unwrap();
        TemperatureSlice {
            values: &f.temperature_c,
            core: f.assembly.as_ref().unwrap().core,
            time_s: None,
        }
    }
}

fn marker_temperature(ui: &mut Ui, title: &str, temperature: f64, diamond: bool) {
    let r = spot(ui, ui.available_width(), 30.);
    let p = ui.painter();
    let center = r.left_center() + vec2(19., 0.);
    if diamond {
        super::heat_plot::core_marker(p, center, 5.);
    } else {
        p.circle_stroke(center, 4.5, (1.6, WARN));
        p.circle_filled(center, 1.6, WARN);
    }
    label(
        p,
        center + vec2(13., 0.),
        Align2::LEFT_CENTER,
        title,
        13.,
        MUTED,
    );
    label(
        p,
        r.right_center() - vec2(15., 0.),
        Align2::RIGHT_CENTER,
        format!("{temperature:.2} °C"),
        14.,
        INK,
    );
}

pub(super) fn local_summary(ui: &mut Ui, o: &Output, selected: Option<usize>) -> bool {
    let f = o.heat.as_ref().unwrap();
    let a = f.assembly.as_ref().unwrap();
    let data = a.local.as_ref().unwrap();
    band(ui, "铁损分布");
    row(ui, "参考铁损", &format!("{:.4} W", data.reference_w));
    row(ui, "铁损积分", &format!("{:.4} W", a.core_w));
    row(
        ui,
        "相对参考值",
        &format!("{:+.2} %", 100. * (a.core_w / data.reference_w - 1.)),
    );
    row(ui, "平均磁密", &format!("{:.2} mT", a.peak_mt));
    row(ui, "最低局部磁密", &format!("{:.2} mT", data.min_mt));
    row(ui, "最高局部磁密", &format!("{:.2} mT", data.max_mt));
    let export = line_controls(ui).button(tr("局部铁损 CSV")).clicked();
    let slice = temperatures(o, selected);
    band(ui, "热框温度对照");
    if let Some(t) = slice.time_s {
        row(ui, "仿真时刻", &format!("{t:.3} s"));
    }
    let mut peak = (0, 0.);
    let n = f.x_mm.len() - 1;
    for (i, &region) in a.region.iter().enumerate() {
        if region == 4 && f.source_w_cm3[i] > peak.1 {
            peak = (i, f.source_w_cm3[i]);
        }
    }
    let (x, y) = (peak.0 % n, peak.0 / n);
    let source_temperature = super::heat_plot::temperature_at(
        slice.values,
        &f.x_mm,
        &f.y_mm,
        (f.x_mm[x] + f.x_mm[x + 1]) * 0.5,
        (f.y_mm[y] + f.y_mm[y + 1]) * 0.5,
    );
    marker_temperature(ui, "最强热源单元中心", source_temperature, false);
    marker_temperature(ui, "磁芯热点", slice.core.peak_c, true);
    band(ui, "磁场与热场");
    row(ui, "三角形数", &data.cells.len().to_string());
    row(ui, "迭代次数", &data.iterations.to_string());
    row(ui, "映射系数", &format!("{:.6}", data.scale));
    let integrated: f64 = a
        .region
        .iter()
        .enumerate()
        .filter(|(_, r)| **r == 4)
        .map(|(i, _)| {
            let (x, y) = (i % n, i / n);
            (f.x_mm[x + 1] - f.x_mm[x])
                * (f.y_mm[y + 1] - f.y_mm[y])
                * o.path_mm
                * 1e-3
                * f.source_w_cm3[i]
        })
        .sum();
    row(
        ui,
        "映射功率差",
        &format!("{:.2e} W", integrated - a.core_w),
    );
    note(ui, model(a), MUTED);
    note(
        ui,
        "参考铁损按均匀磁密计算。映射到等体积热框时，按重叠面积平均后整体校正，保持积分功率。",
        MUTED,
    );
    export
}

pub(super) fn local_csv(o: &Output) -> Result<Vec<u8>, String> {
    let data = local(o).ok_or("请先计算局部铁损")?;
    let mut text = String::from(
        "schema,source,triangle,n0,n1,n2,x_mm,y_mm,b_mt,specific_w_kg,mass_kg,loss_w\n",
    );
    for (i, c) in data.cells.iter().enumerate() {
        let [u, v, w] = c.ids;
        let [a, b, d] = c.ids.map(|j| data.points_mm[j]);
        let [x, y] = [0, 1].map(|j| (a[j] + b[j] + d[j]) / 3.);
        writeln!(
            text,
            "wl.local-core-loss.v1,simulation,{i},{u},{v},{w},{x},{y},{},{},{},{}",
            c.b_mt, c.specific_w_kg, c.mass_kg, c.loss_w
        )
        .unwrap();
    }
    Ok(text.into_bytes())
}
