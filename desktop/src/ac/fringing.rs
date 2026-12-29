//! Air-gap experiments that share the winding stack and core dimensions.
use super::{band, input, line_controls, note, row, Design, Output};
use crate::{i18n::tr, theme::*};
use eframe::egui::{Checkbox, Ui};
use serde::{Deserialize, Serialize};
use std::fmt::Write;
use wl_studio::ac::fringing::{Report, Spec, NEED_FIXED};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GapSettings {
    pub mu_r: f64,
    pub padding_mm: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub loaded: bool,
}

impl Default for GapSettings {
    fn default() -> Self {
        Self {
            mu_r: 2200.,
            padding_mm: 40.,
            loaded: true,
        }
    }
}

impl GapSettings {
    pub(super) fn spec(self, d: &Design) -> Result<Spec, String> {
        if d.geometry.toroid {
            return Err("请先在磁件设计中切换到矩形磁芯".into());
        }
        let spec = Spec {
            wall_mm: d.geometry.wall_mm,
            gap_mm: d.geometry.gap_mm,
            area_mm2: d.area,
            mu_r: self.mu_r,
            padding_mm: self.padding_mm,
            loaded: self.loaded,
        };
        spec.check(d.height)?;
        Ok(spec)
    }
}

pub(super) fn controls(
    ui: &mut Ui,
    d: &mut Design,
    settings: &mut Option<GapSettings>,
    last: &mut GapSettings,
    fixed: bool,
    coupled: &mut bool,
) {
    let mut enabled = settings.is_some();
    if line_controls(ui)
        .add_enabled(fixed, Checkbox::new(&mut enabled, tr("对比磁芯气隙")))
        .on_hover_text(tr(
            "选择等功率带载或等磁密空载，对照同一绕组有无气隙的损耗。",
        ))
        .on_disabled_hover_text(tr(NEED_FIXED))
        .changed()
    {
        *settings = enabled.then_some(*last);
    }
    if let Some(s) = settings {
        let mut modes = line_controls(ui);
        modes.selectable_value(&mut s.loaded, true, tr("带载 DAB"));
        modes.selectable_value(&mut s.loaded, false, tr("空载"));
        if s.loaded {
            *coupled = true;
        }
        band(ui, "矩形磁芯与外部空气");
        if !d.geometry.toroid {
            input(
                ui,
                "磁芯气隙",
                &mut d.geometry.gap_mm,
                "mm",
                0.0..=1000.,
                0.01,
            );
            if d.geometry.gap_mm == 0.
                && d.height > 1.
                && line_controls(ui)
                    .button(tr("将磁芯气隙设为 1 mm"))
                    .clicked()
            {
                d.geometry.gap_mm = 1.;
            }
            input(
                ui,
                "磁芯壁厚",
                &mut d.geometry.wall_mm,
                "mm",
                0.1..=5000.,
                0.1,
            );
            if s.loaded {
                input(ui, "等效直段", &mut d.length, "mm", 0.001..=1e6, 1.);
                row(
                    ui,
                    "模型截面积",
                    &format!("{:.1} mm²", d.length * d.geometry.wall_mm),
                );
            } else {
                input(ui, "有效截面积", &mut d.area, "mm²", 1.0..=1e6, 10.);
            }
            input(ui, "相对磁导率", &mut s.mu_r, "", 1.0..=1e5, 10.);
            input(ui, "空气域外扩", &mut s.padding_mm, "mm", 0.1..=1e4, 1.);
        }
        if let Err(e) = s.spec(d) {
            note(ui, &e, WARN);
        } else {
            note(
                ui,
                "与磁件页共用尺寸。采用直角近似和常数 μr，不读取材料曲线。",
                MUTED,
            );
        }
        *last = *s;
    }
}

pub(super) fn stage(res: usize, fine: usize) -> &'static str {
    if res == fine {
        "气隙与无气隙对照    ·    细网格"
    } else {
        "气隙与无气隙对照    ·    粗网格"
    }
}

pub(super) fn sensitive(r: &Report) -> bool {
    (r.coarse_delta_eddy_w - r.delta_eddy_w).abs() > 0.03 * r.delta_eddy_w.abs()
}

pub(super) fn summary(ui: &mut Ui, r: &Report, closed: bool) {
    band(ui, "空载涡流对照");
    row(ui, "涡流增量", &format!("{:+.5} W", r.delta_eddy_w));
    row(ui, "无气隙", &format!("{:.5} W", r.closed.eddy_w));
    row(ui, "有气隙", &format!("{:.5} W", r.gapped.eddy_w));
    let active = if closed { &r.closed } else { &r.gapped };
    band(
        ui,
        if closed {
            "无气隙时的绕组"
        } else {
            "有气隙时的绕组"
        },
    );
    for (primary, label) in [(true, "原边涡流损耗"), (false, "副边涡流损耗")] {
        let watts: f64 = r
            .turns
            .iter()
            .filter(|t| t.primary == primary)
            .map(|t| {
                if closed {
                    t.closed_eddy_w
                } else {
                    t.gapped_eddy_w
                }
            })
            .sum();
        row(ui, label, &format!("{watts:.5} W"));
    }
    row(ui, "均匀电流铜损", &format!("{:.5} W", active.dc_w));
    row(ui, "空载总铜损", &format!("{:.5} W", active.loss_w));
    band(ui, "对照精度");
    row(
        ui,
        "粗网格增量",
        &format!("{:+.5} W", r.coarse_delta_eddy_w),
    );
    row(ui, "细网格单元数", &r.gapped.cells.len().to_string());
    row(
        ui,
        "功率平衡误差",
        &format!("{:.2e}", r.gapped.balance_error.max(r.closed.balance_error)),
    );
    row(
        ui,
        "逐匝电流误差",
        &format!("{:.2e}", r.gapped.current_error.max(r.closed.current_error)),
    );
    if sensitive(r) {
        note(ui, "粗细网格的涡流增量相差超过 3%，请加密网格复核。", WARN);
    }
    note(
        ui,
        "增量包含励磁电流变化。副边开路时，每匝净电流为零，箔内仍可产生涡流。",
        MUTED,
    );
}

pub(super) fn csv(o: &Output) -> Result<Vec<u8>, String> {
    let data = o.fringing.as_ref().ok_or("请先求解气隙空载对照")?;
    let mut text = String::from(
        "schema,source,turn,primary,clearance_mm,closed_eddy_w,gapped_eddy_w,delta_eddy_w\n",
    );
    for (i, t) in data.turns.iter().enumerate() {
        writeln!(
            text,
            "wl.fringing-turns.v1,simulation,{},{},{},{},{},{}",
            i + 1,
            t.primary,
            t.clearance_mm,
            t.closed_eddy_w,
            t.gapped_eddy_w,
            t.delta_eddy_w
        )
        .unwrap();
    }
    Ok(text.into_bytes())
}
