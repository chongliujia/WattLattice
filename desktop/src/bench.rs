use crate::{plots::number, theme::*};
use eframe::egui::*;
use std::sync::{Arc, OnceLock};
use wl_studio::reference::{self, Matrix, Prototype};

type Benchmarks = Result<(Vec<Prototype>, Matrix), String>;
#[derive(Default)]
pub struct Bench {
    data: Arc<OnceLock<Benchmarks>>,
    started: bool,
    filter: usize,
}
impl Bench {
    pub fn load(&mut self, ctx: &Context) {
        if self.started {
            return;
        }
        self.started = true;
        let target = self.data.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = reference::matrix().and_then(|m| reference::prototypes().map(|r| (r, m)));
            let _ = target.set(result);
            ctx.request_repaint();
        });
    }
    pub fn ready(&self) -> bool {
        self.data.get().is_some()
    }
    pub fn csv(&self) -> Option<&str> {
        Some(&self.data.get()?.as_ref().ok()?.1.csv)
    }
    pub fn show(&mut self, ui: &mut Ui, area: Rect, matrix: bool) {
        self.load(ui.ctx());
        let mut body = ui.new_child(UiBuilder::new().max_rect(area.shrink2(vec2(12., 6.))));
        let ui = &mut body;
        ui.spacing_mut().item_spacing = vec2(4., 5.);
        let (refs, cases) = match self.data.get() {
            None => {
                ui.spinner();
                ui.label(crate::i18n::tr("正在复算文献样机和 DAB 工况…"));
                return;
            }
            Some(Err(e)) => {
                ui.colored_label(WARN, crate::i18n::tr(e));
                return;
            }
            Some(Ok(r)) => r,
        };
        if matrix {
            ui.horizontal(|ui| {
                for (j, (name, kind)) in [
                    ("全部", ""),
                    ("通过", "PASS"),
                    ("超限", "PEAK_LIMIT"),
                    ("未夹根", "NO_PHASE_BRACKET"),
                ]
                .iter()
                .enumerate()
                {
                    let n = cases
                        .cases
                        .iter()
                        .filter(|r| j == 0 || r.status == *kind)
                        .count();
                    ui.selectable_value(
                        &mut self.filter,
                        j,
                        crate::i18n::tr(format!("{name}  {n}")),
                    );
                }
            });
            ui.colored_label(
                MUTED,
                crate::i18n::tr("独立算例   ·   800 V 输入    2∶1    50 kHz    260 A 上限"),
            );
            ui.spacing_mut().item_spacing.y = 0.;
            ScrollArea::both()
                .id_salt(("dab", self.filter))
                .show(ui, |ui| {
                    ui.set_min_width(593.);
                    let cols = [0.015, 0.41, 0.54, 0.68, 0.81, 0.93];
                    let mut draw = |values: [&str; 6], head: bool, color: Color32| {
                        let r = spot(ui, ui.available_width(), 28.);
                        let p = ui.painter();
                        if head {
                            p.rect_filled(r, 0, BAR);
                        }
                        line(p, r.left_bottom(), r.right_bottom(), BAR);
                        for (i, x) in cols.iter().enumerate() {
                            label(
                                p,
                                r.lerp_inside(vec2(*x, 0.5)),
                                if i == 0 {
                                    Align2::LEFT_CENTER
                                } else {
                                    Align2::CENTER_CENTER
                                },
                                values[i],
                                13.,
                                if i == 5 { color } else { INK },
                            );
                        }
                    };
                    draw(
                        ["工况编号", "总电感 µH", "移相 °", "峰值 A", "RMS A", "状态"],
                        true,
                        INK,
                    );
                    for case in &cases.cases {
                        let (j, name, col) = match case.status {
                            "PASS" => (1, "通过", TEAL),
                            "PEAK_LIMIT" => (2, "超限", WARN),
                            _ => (3, "未夹根", MUTED),
                        };
                        if self.filter != 0 && self.filter != j {
                            continue;
                        }
                        let [ph, peak, rms] = case.metrics();
                        draw(
                            [
                                &case.id,
                                &format!("{:.2}", case.actual_uh),
                                &number(ph, 2),
                                &number(peak, 2),
                                &number(rms, 2),
                                name,
                            ],
                            false,
                            col,
                        );
                    }
                });
        } else {
            ScrollArea::both().id_salt("samples").show(ui,|ui|{
                ui.set_min_width(548.);
                ui.colored_label(MUTED,crate::i18n::tr("独立算例   ·   50 kW   1 kV / 3 kV   ·   高压侧短路，低压侧测量"));
                for r in refs{
                    let row=spot(ui,ui.available_width(),31.);
                    ui.painter().rect_filled(row,2,BG);
                    label(ui.painter(),row.left_center()+vec2(8.,0.),Align2::LEFT_CENTER,
                        format!("{}     2D FEM   {:.3} µH     文献实测   {:.2} µH     偏差   {:+.2}%",r.name,r.fem2d,r.measured,100.*(r.fem2d/r.measured-1.)),14.,TEAL);
                    ui.label(crate::i18n::tr(format!("文献 3D FEM    {:.2} µH       分段漏感 (µH/m)     本机计算 / 文献",r.fem3d)));
                    ui.horizontal(|ui|{
                        for ((fine,paper),txt) in r.sections.iter().zip(["窗口","侧段","端部"]){
                            ui.colored_label(if txt=="端部"{WARN}else{INK},format!("{}  {fine:.3} / {paper:.3}       ",crate::i18n::tr(txt)));
                        }
                    });
                    ui.add_space(5.);
                }
                ui.colored_label(WARN,crate::i18n::tr("端部偏差尚未解释。总漏感偏差仅适用于这两组样机。"));
                ui.colored_label(MUTED,"Eslamian et al.   ·   IEEE Access (2021)   ·   DOI 10.1109/ACCESS.2021.3080242");
            });
        }
    }
}
