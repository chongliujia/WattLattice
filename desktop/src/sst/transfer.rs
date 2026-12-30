use super::*;
use crate::{preview::Check, theme::*};
use wl_studio::circuit::sweep;

#[derive(Clone, Copy)]
pub(super) struct Values {
    ratio: f64,
    leakage: f64,
    series: f64,
    resistance: f64,
}
pub(super) type Preview = Check<(), Values>;

fn compute(req: sweep::Input, active: &dyn Fn() -> bool) -> Result<Values, String> {
    let point = req.solve(|_, _| active())?;
    Ok(Values {
        ratio: point.ratio,
        leakage: point.leakage_uh,
        series: point.series_uh,
        resistance: point.resistance_mohm,
    })
}

impl Studio {
    pub(in crate::sst) fn sst_transfer_dialog(&mut self, ctx: &Context) {
        let Some(check) = self.sst.transfer.as_mut() else {
            return;
        };
        check.update(ctx, (), false, || {
            let request = crate::targets::point(&self.doc);
            move |active| compute(request, active)
        });
        let mut apply = None;
        let modal = Modal::new(Id::new("sst-transfer")).show(ctx, |ui| {
            ui.set_width(512.);
            ui.spacing_mut().item_spacing = vec2(10., 10.);
            ui.heading(tr("从电路与磁件导入 T1"));
            ui.label(tr("复制电路的原边折算参数。修改绕组后，请重新导入。"));
            ui.separator();
            let mut proposal = None;
            match check.result(()) {
                Some(Ok(t)) => {
                    let mut input = self.doc.sst.clone().unwrap_or_default();
                    egui_grid(ui, t, &input);
                    ui.colored_label(
                        MUTED,
                        tr("总电感已计入窗口漏感和外接电感。电阻仅取自原理图。"),
                    );
                    input.ratio = t.ratio;
                    input.series_uh = t.series;
                    input.series_mohm = t.resistance;
                    match input.validate() {
                        Ok(()) => proposal = Some(input),
                        Err(e) => {
                            ui.colored_label(WARN, view::diagnostic(&e));
                        }
                    }
                }
                Some(Err(e)) => {
                    ui.colored_label(WARN, tr(e));
                }
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr("正在计算 T1 窗口漏感…"));
                    });
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        proposal.is_some(),
                        Button::new(RichText::new(tr("采用并仿真")).color(WHITE)).fill(TEAL),
                    )
                    .clicked()
                {
                    apply = proposal;
                    ui.close();
                }
                if ui.button(tr("取消")).clicked() {
                    ui.close();
                }
            });
        });
        if modal.should_close() {
            self.sst.transfer = None;
        }
        if let Some(input) = apply {
            let prev = self.edit();
            self.doc.sst = Some(input.clone());
            self.record_edit(prev, false);
            self.sst.transfer = None;
            self.sst.start(ctx, input);
        }
    }

    pub(crate) fn import_sst(&mut self, ctx: &Context) {
        if self.sst.running() || !self.doc.sst_mode {
            return;
        }
        self.sst.error.clear();
        if !self.doc.circuit.is_dab() {
            self.sst.error = "当前工程没有 DAB 原理图。可直接输入 SST 的变比和串联参数。".into();
            return;
        }
        self.sst.transfer = Some(Preview::default());
        ctx.request_repaint();
    }
}
fn egui_grid(ui: &mut Ui, t: &Values, current: &Input) {
    eframe::egui::Grid::new("series-values")
        .num_columns(3)
        .min_col_width(137.)
        .striped(true)
        .show(ui, |ui| {
            ui.label("");
            ui.strong(tr("SST 当前值"));
            ui.strong(tr("工程 T1"));
            ui.end_row();
            for (label, existing, proposed) in [
                ("绕组匝比 Np/Ns", Some(current.ratio), t.ratio),
                ("T1 窗口漏感 (µH)", None, t.leakage),
                ("外接电感 (µH)", None, t.series - t.leakage),
                ("原边总电感 (µH)", Some(current.series_uh), t.series),
                ("原边串联电阻 (mΩ)", Some(current.series_mohm), t.resistance),
            ] {
                ui.label(tr(label));
                ui.label(existing.map_or_else(|| "—".to_owned(), |v| format!("{v:.4}")));
                ui.colored_label(TEAL, format!("{proposed:.4}"));
                ui.end_row();
            }
        });
}
