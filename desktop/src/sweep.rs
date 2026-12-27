//! Run one full FEM + circuit simulation per gap and retain only scalar results.
use crate::{design::Design, files::Action, plots::number, theme::*, Studio};
use eframe::egui::*;
use std::sync::mpsc;
use wl_studio::adaptive::{self, Load, Proposal};

#[derive(Debug)]
struct Sample {
    gap: f64,
    leakage: f64,
    phase: Option<f64>,
    peak: Option<f64>,
    rms: Option<f64>,
    power: Option<f64>,
    p90: Option<f64>,
    elements: usize,
    status: &'static str,
    peak_mt: f64,
    core_loss: Option<f64>,
    model: &'static str,
    suggestion: Option<Proposal>,
}
impl Sample {
    fn compute(d: Design) -> Result<Self, String> {
        let r = d.solve()?;
        Ok(Self {
            gap: d.gap,
            leakage: r.fem.leakage_uh,
            phase: r.fem.phase_deg,
            peak: r.fem.peak_a,
            rms: r.fem.rms_a,
            power: r.fem.pout_w,
            p90: r.fem.p90_w,
            elements: r.fem.field.len() * 2,
            status: r.fem.status,
            peak_mt: r.core.peak_mt,
            core_loss: r.core.loss_w,
            model: r.core.status,
            suggestion: None,
        })
    }
}

pub const EXAMPLE: &str = "0.5, 1, 1.5, 2, 3, 4, 5";
// Offer replacement points when a new winding has less available room.
// Do not silently modify previously saved scan inputs.
fn suggestion(d: Design) -> Option<String> {
    let available = (100. * d.max_gap()).floor() as usize;
    if available < 2 {
        return None;
    }
    let count = 7.min(available);
    let gaps = (1..=count)
        .map(|i| {
            let ticks = (available * i / (count + 1)).max(i);
            (ticks as f64 / 100.).to_string()
        })
        .collect::<Vec<_>>()
        .join(", ");
    parse(&gaps, d).is_ok().then_some(gaps)
}
pub fn parse(text: &str, d: Design) -> Result<Vec<f64>, String> {
    let mut values = vec![];
    for s in text
        .split([',', '，', ' ', '\n', '\t'])
        .filter(|s| !s.is_empty())
    {
        let gap = s.parse::<f64>().map_err(|_| "输入以逗号分隔的间距数值")?;
        if !gap.is_finite() {
            return Err("间距必须是有限值".into());
        }
        Design { gap, ..d }.check()?;
        if !values.contains(&gap) {
            values.push(gap);
        }
        if values.len() > 64 {
            return Err("单次最多计算 64 个间距".into());
        }
    }
    if values.is_empty() {
        return Err("请输入扫描间距".into());
    }
    Ok(values)
}
#[derive(Default)]
pub struct Sweep {
    base: Option<Design>,
    gaps: Vec<f64>,
    rows: Vec<Sample>,
    additional: usize,
    rx: Option<mpsc::Receiver<Result<Sample, String>>>,
    error: String,
}
impl Sweep {
    fn expected(&self) -> usize {
        self.gaps.len() + self.additional
    }
    fn abort(&mut self, message: String) {
        self.rx = None;
        self.additional = self.rows.len().saturating_sub(self.gaps.len());
        self.error = message;
    }
    pub fn refine(&mut self, d: Design, text: &str, ctx: &Context) {
        if self.running() || !self.complete(d, text) {
            return;
        }
        if self.rows.len() < 2 || self.rows.len() >= 64 {
            self.error = "需要至少两个初始间距，合计不超过 64 个方案".into();
            return;
        }
        let mut data: Vec<_> = self.rows.iter().map(|r| (r.gap, r.leakage)).collect();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.error.clear();
        let start = self.additional;
        self.additional += (64 - self.rows.len()).min(6);
        let end = self.additional;
        let load = Load {
            vin_v: d.vin,
            vout_v: d.vout,
            turns_ratio: d.np as f64 / d.ns as f64,
            frequency_hz: d.khz * 1000.,
            target_w: d.kw * 1000.,
            limit_a: d.limit,
        };
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for round in start..end {
                let row = adaptive::propose(&data, load, round).and_then(|proposal| {
                    let mut r = Sample::compute(Design {
                        gap: proposal.gap_mm,
                        ..d
                    })?;
                    data.push((r.gap, r.leakage));
                    r.suggestion = Some(proposal);
                    Ok(r)
                });
                let failed = row.is_err();
                if tx.send(row).is_err() {
                    break;
                }
                ctx.request_repaint();
                if failed {
                    break;
                }
            }
        });
    }
    pub fn running(&self) -> bool {
        self.rx.is_some()
    }
    fn matches(&self, d: Design, text: &str) -> bool {
        self.base
            .is_some_and(|base| Design { gap: d.gap, ..base } == d)
            && parse(text, d).is_ok_and(|v| v == self.gaps)
    }
    pub fn complete(&self, d: Design, text: &str) -> bool {
        self.matches(d, text) && !self.rows.is_empty() && self.rows.len() == self.expected()
    }
    pub fn start(&mut self, d: Design, text: &str, ctx: &Context) {
        if self.running() {
            return;
        }
        let gaps = match parse(text, d) {
            Ok(g) => g,
            Err(e) => {
                self.error = e;
                return;
            }
        };
        let (tx, rx) = mpsc::channel();
        *self = Self {
            base: Some(d),
            gaps: gaps.clone(),
            rx: Some(rx),
            ..Self::default()
        };
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for gap in gaps {
                let row = Sample::compute(Design { gap, ..d });
                let failed = row.is_err();
                if tx.send(row).is_err() {
                    break;
                }
                ctx.request_repaint();
                if failed {
                    break;
                }
            }
        });
    }
    pub fn poll(&mut self) {
        if let Some(rx) = &self.rx {
            loop {
                match rx.try_recv() {
                    Ok(Ok(sample)) => {
                        self.rows.push(sample);
                        if self.rows.len() == self.expected() {
                            self.rx = None;
                            break;
                        }
                    }
                    Ok(Err(msg)) => {
                        self.abort(msg);
                        break;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.abort("扫描线程中断".into());
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                }
            }
        }
    }
    fn best(&self) -> Option<&Sample> {
        self.rows
            .iter()
            .filter(|r| r.status == "PASS" && r.rms.is_some())
            .min_by(|a, b| a.rms.unwrap().total_cmp(&b.rms.unwrap()))
    }
    pub fn csv(&self, d: Design, text: &str) -> Result<String, String> {
        if !self.complete(d, text) {
            return Err("请先完成当前参数扫描".into());
        }
        let mut csv=String::from("schema,source,engine_version,width_mm,height_mm,path_mm,edge_mm,np,ns,tp_mm,ts_mm,coil_mm,gap_mm,mesh_mm,vin_v,vout_v,frequency_hz,target_w,peak_limit_a,triangles,leakage_uh,phase_deg,peak_a,rms_a,pout_w,p90_w,status,material,area_mm2,mass_kg,peak_mt,core_loss_w,core_status,layer_order,primary_conductor,secondary_conductor,layer_turns");
        let opt = |v: Option<f64>| v.map(|x| x.to_string()).unwrap_or_default();
        let turns = d
            .layers()
            .iter()
            .map(|(_, l)| l.turns.to_string())
            .collect::<Vec<_>>()
            .join("|");
        let layout = format!(
            ",{},{:?},{:?},{}",
            d.winding.sequence(),
            d.winding.primary,
            d.winding.secondary,
            turns
        );
        if self.additional > 0 {
            csv.push_str(",selection,prior_leakage_uh,iteration");
        }
        csv.push('\n');
        for (index, r) in self.rows.iter().enumerate() {
            csv.push_str(
                &[
                    "wl.gap.v2".to_owned(),
                    "simulation".into(),
                    env!("CARGO_PKG_VERSION").into(),
                    d.width.to_string(),
                    d.height.to_string(),
                    d.length.to_string(),
                    d.edge.to_string(),
                    d.np.to_string(),
                    d.ns.to_string(),
                    d.tp.to_string(),
                    d.ts.to_string(),
                    d.coil.to_string(),
                    r.gap.to_string(),
                    d.mesh.to_string(),
                    d.vin.to_string(),
                    d.vout.to_string(),
                    (1000. * d.khz).to_string(),
                    (1000. * d.kw).to_string(),
                    d.limit.to_string(),
                    r.elements.to_string(),
                    r.leakage.to_string(),
                    opt(r.phase),
                    opt(r.peak),
                    opt(r.rms),
                    opt(r.power),
                    opt(r.p90),
                    r.status.into(),
                    format!("{:?}", d.grade),
                    d.area.to_string(),
                    d.mass.to_string(),
                    r.peak_mt.to_string(),
                    opt(r.core_loss),
                    r.model.into(),
                ]
                .join(","),
            );
            csv.push_str(&layout);
            if self.additional > 0 {
                if let Some(s) = r.suggestion {
                    let method = if s.explore { "explore" } else { "min_rms" };
                    csv.push_str(&format!(
                        ",{method},{},{}",
                        s.leakage_uh,
                        index + 1 - self.gaps.len()
                    ));
                } else {
                    csv.push_str(",seed,,0");
                }
            }
            csv.push('\n');
        }
        Ok(csv)
    }
}
impl Studio {
    pub fn scan_view(&mut self, ui: &mut Ui, area: Rect) {
        let mut body = ui.new_child(UiBuilder::new().max_rect(area.shrink2(vec2(15., 6.))));
        body.spacing_mut().item_spacing = vec2(5., 6.);
        let d = self.doc.design;
        let mut use_gap = None;
        body.horizontal(|ui| {
            ui.label(crate::i18n::tr("间距 (mm)"));
            ui.add_enabled(
                !self.scan.running(),
                TextEdit::singleline(&mut self.doc.gaps)
                    .desired_width((ui.available_width() - 179.).max(80.))
                    .char_limit(480),
            );
            if self.scan.running() {
                if ui.button(crate::i18n::tr("停止")).clicked() {
                    self.scan.abort("扫描已停止".into());
                }
            } else {
                if ui.button(crate::i18n::tr("开始扫描")).clicked() {
                    self.scan.start(d, &self.doc.gaps, ui.ctx());
                }
                let enabled = self.scan.complete(d, &self.doc.gaps)
                    && self.scan.rows.len() >= 2
                    && self.scan.rows.len() < 64;
                let btn =
                    Button::new(RichText::new(crate::i18n::tr("智能迭代")).color(WHITE)).fill(TEAL);
                if ui
                    .add_enabled(enabled, btn)
                    .on_disabled_hover_text(crate::i18n::tr(
                        "先扫描至少两个间距，合计上限 64 个方案",
                    ))
                    .on_hover_text(crate::i18n::tr(
                        "在输入范围内按漏感高斯过程模型选点，追加最多 6 次 FEM 与 DAB 复算",
                    ))
                    .clicked()
                {
                    self.scan.refine(d, &self.doc.gaps, ui.ctx());
                }
            }
        });
        if self.scan.running() {
            body.add(
                ProgressBar::new(self.scan.rows.len() as f32 / self.scan.expected() as f32).text(
                    crate::i18n::tr(format!(
                        "正在计算   {} / {}",
                        self.scan.rows.len(),
                        self.scan.expected()
                    )),
                ),
            );
        }
        if !self.scan.running() && parse(&self.doc.gaps, d).is_err() {
            if let Some(gaps) = suggestion(d) {
                body.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        WARN,
                        crate::i18n::tr(format!(
                            "请检查扫描值    ·    {} 层间距上限 {:.3} mm",
                            d.winding.count,
                            d.max_gap()
                        )),
                    );
                    if ui
                        .button(crate::i18n::tr("填入可用间距"))
                        .on_hover_text(crate::i18n::tr(&gaps))
                        .clicked()
                    {
                        self.doc.gaps = gaps;
                        self.scan.error.clear();
                    }
                });
                return;
            }
        }
        if !self.scan.error.is_empty() {
            body.colored_label(WARN, crate::i18n::tr(&self.scan.error));
        }
        if !self.scan.matches(d, &self.doc.gaps) {
            body.colored_label(
                MUTED,
                crate::i18n::tr("点击开始扫描，按当前几何与 DAB 工况重新求解。"),
            );
            return;
        }
        if self.scan.additional > 0 {
            let done = self.scan.rows.len().saturating_sub(self.scan.gaps.len());
            let text = if area.width() > 530. {
                format!(
                    "本地高斯过程   ·   * 标记 {done} 个复算候选   ·   在峰值约束内降低电流有效值"
                )
            } else {
                format!("本地高斯过程    ·    * 标记 {done} 个复算候选")
            };
            body.label(
                RichText::new(crate::i18n::tr(text))
                    .color(BLUE)
                    .size(type_size(body.painter(), 13.)),
            );
        }
        let best = self.scan.best();
        let compact = area.width() < 565.;
        if self.scan.complete(d, &self.doc.gaps) {
            if let Some(r) = best {
                body.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        TEAL,
                        crate::i18n::tr(format!(
                            "候选    {} mm    ·    最小 RMS    {} A",
                            r.gap,
                            number(r.rms, 2),
                        )),
                    );
                    if let Some(peak) = r.peak {
                        ui.colored_label(
                            MUTED,
                            crate::i18n::tr(format!("  ·    峰值裕量 {:.3} A   ", d.limit - peak)),
                        );
                    }
                    if ui.button(crate::i18n::tr("应用")).clicked() {
                        use_gap = Some(r.gap);
                    }
                });
            } else {
                body.colored_label(
                    WARN,
                    crate::i18n::tr("当前扫描范围内没有符合峰值约束的工作点"),
                );
            }
        }
        let cols = if compact {
            vec![0.11, 0.32, 0.54, 0.76, 0.925]
        } else {
            vec![0.08, 0.25, 0.41, 0.57, 0.75, 0.91]
        };
        let cells = |ui: &mut Ui, data: [String; 6], head: bool, active: bool, color: Color32| {
            let (r, re) = ui.allocate_exact_size(
                vec2(ui.available_width(), 29.),
                if head { Sense::hover() } else { Sense::click() },
            );
            let p = ui.painter();
            if head || active || re.hovered() {
                p.rect_filled(r, 2, if head { BAR } else { MINT });
            }
            line(p, r.left_bottom(), r.right_bottom(), BAR);
            for (x, col) in cols.iter().zip((0..6).filter(|j| !compact || *j != 2)) {
                label(
                    p,
                    r.lerp_inside(vec2(*x, 0.5)),
                    Align2::CENTER_CENTER,
                    &data[col],
                    if compact { 12. } else { 13. },
                    if col == 5 { color } else { INK },
                );
            }
            re
        };
        body.spacing_mut().item_spacing.y = 0.;
        cells(
            &mut body,
            ["间距 mm", "漏感 µH", "移相 °", "峰值 A", "RMS A", "状态"].map(String::from),
            true,
            false,
            INK,
        );
        ScrollArea::vertical()
            .id_salt("candidates")
            .show(&mut body, |ui| {
                let rows: Vec<_> = self.scan.rows.iter().collect();
                let mut order = rows;
                if self.scan.additional > 0 {
                    order.sort_by(|a, b| {
                        (a.status != "PASS")
                            .cmp(&(b.status != "PASS"))
                            .then_with(|| {
                                a.rms
                                    .unwrap_or(f64::INFINITY)
                                    .total_cmp(&b.rms.unwrap_or(f64::INFINITY))
                            })
                    });
                }
                for r in order {
                    let (s, c) = match r.status {
                        "PASS" => ("通过", TEAL),
                        "PEAK_LIMIT" => ("超限", WARN),
                        _ => ("未夹根", MUTED),
                    };
                    if cells(
                        ui,
                        [
                            if r.suggestion.is_some() {
                                format!("{} *", r.gap)
                            } else {
                                r.gap.to_string()
                            },
                            format!("{:.3}", r.leakage),
                            number(r.phase, 2),
                            number(r.peak, 2),
                            number(r.rms, 2),
                            s.into(),
                        ],
                        false,
                        r.gap == d.gap,
                        c,
                    )
                    .on_hover_text(crate::i18n::tr(if let Some(s) = r.suggestion {
                        format!(
                            "迭代候选   ·   预测漏感 {:.4} µH，表中为复算值。点击应用。",
                            s.leakage_uh
                        )
                    } else {
                        "应用此间距并重新计算，保留基准 A".to_owned()
                    }))
                    .clicked()
                    {
                        use_gap = Some(r.gap);
                    }
                }
            });
        if let Some(gap) = use_gap {
            if self.worker.is_none() {
                self.doc.design.gap = gap;
                self.changed(d, false);
                self.perform(Action::Run, ui.ctx());
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multilayer_scan_preserves_layout_and_respects_gap_limit() {
        use wl_studio::winding::{
            Conductor,
            Side::{Primary as P, Secondary as S},
        };
        let mut d = Design::default();
        d.winding.set_sequence(&[P, S, P, S]);
        d.winding.secondary = Conductor::Litz;
        assert!(parse(EXAMPLE, d).is_err());
        let suggested = parse(&suggestion(d).unwrap(), d).unwrap();
        assert_eq!(suggested.len(), 7);
        assert!(suggested.last().unwrap() < &d.max_gap());
        let scan = Sweep {
            base: Some(d),
            gaps: vec![d.gap],
            rows: vec![Sample::compute(d).unwrap()],
            ..Sweep::default()
        };
        assert!(scan
            .csv(d, "1.5")
            .unwrap()
            .ends_with(",P-S-P-S,Foil,Litz,10|5|10|5\n"));
        assert!(scan.csv(Design::default(), "1.5").is_err());
    }
    #[test]
    fn gap_scan_retains_failures_and_omits_missing_values() {
        let d = Design::default();
        let gaps = parse(EXAMPLE, d).unwrap();
        let rows = gaps
            .iter()
            .map(|&gap| Sample::compute(Design { gap, ..d }).unwrap())
            .collect();
        let s = Sweep {
            base: Some(d),
            rows,
            gaps,
            ..Sweep::default()
        };
        assert_eq!(s.rows.iter().filter(|r| r.status == "PASS").count(), 4);
        assert_eq!(
            s.rows.iter().filter(|r| r.status == "PEAK_LIMIT").count(),
            2
        );
        let data = s.csv(d, EXAMPLE).unwrap();
        assert_eq!(data.lines().count(), 8);
        assert!(data.lines().all(|line| line.split(',').count() == 37));
        assert!(data
            .lines()
            .skip(1)
            .all(|line| line.ends_with(",P-S,Foil,Foil,20|10")));
        let last = data.lines().last().unwrap().split(',').collect::<Vec<_>>();
        assert_eq!(last[26], "NO_PHASE_BRACKET");
        assert_eq!(&last[21..25], &["", "", "", ""]);
        assert!(s.csv(Design { kw: 101., ..d }, EXAMPLE).is_err());
        assert!(s.csv(d, "0.5,1").is_err());
        assert!(parse("NaN", d).is_err());
        assert!(parse("20", d).is_err());
        assert_eq!(parse("1.5， 1.5 2", d).unwrap(), vec![1.5, 2.]);
    }
}
