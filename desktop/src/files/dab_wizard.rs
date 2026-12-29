//! New-project DAB inputs stay local until the file is created. Preview the
//! same magnetostatic leakage model as Circuits, not the AC loss model.
use super::dab_plan::{Preset, Preview, Specs};
use crate::{design::Project, i18n::tr, theme::*};
use eframe::egui::*;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
        Arc,
    },
    time::{Duration, Instant},
};

const FIELDS: [(&str, &str); 8] = [
    ("输入电压", "V"),
    ("输出电压", "V"),
    ("目标功率", "kW"),
    ("开关频率", "kHz"),
    ("原边匝数", ""),
    ("副边匝数", ""),
    ("原边峰值上限", "A"),
    ("外接电感", "µH"),
];

struct Draft {
    preset: Preset,
    values: [String; 8],
    previous_ns: Option<String>,
}

impl Draft {
    fn new(preset: Preset) -> Self {
        let s = Specs::preset(preset);
        Self {
            preset,
            values: [
                s.vin,
                s.vout,
                s.kw,
                s.khz,
                s.np.into(),
                s.ns.into(),
                s.limit,
                s.external_uh,
            ]
            .map(|v| v.to_string()),
            previous_ns: None,
        }
    }

    // Text fields preserve partially typed decimals and never replace
    // invalid input with an old value or a clamped value.
    fn specs(&self) -> Result<Specs, usize> {
        let number = |i: usize| {
            self.values[i]
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite() && if i == 7 { *x >= 0. } else { *x > 0. })
                .ok_or(i)
        };
        let count = |i: usize| {
            self.values[i]
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|&v| v > 0)
                .ok_or(i)
        };
        Ok(Specs {
            preset: self.preset,
            vin: number(0)?,
            vout: number(1)?,
            kw: number(2)?,
            khz: number(3)?,
            np: count(4)?,
            ns: count(5)?,
            limit: number(6)?,
            external_uh: number(7)?,
        })
    }
}

struct Worker {
    cancel: Arc<AtomicBool>,
    result: Receiver<Result<Preview, String>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

enum Stage {
    Waiting(Instant),
    Running(Worker),
    Done(Result<Preview, String>),
}

impl Stage {
    fn start(ctx: &Context, specs: Specs) -> Self {
        let (tx, result) = mpsc::channel();
        let ctx = ctx.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        std::thread::spawn(move || {
            let output = specs.preview(|| !flag.load(Ordering::Relaxed));
            if tx.send(output).is_ok() {
                ctx.request_repaint();
            }
        });
        Self::Running(Worker { cancel, result })
    }
}

pub(super) struct Wizard {
    drafts: [Draft; 2],
    current: usize,
    // Replacing this pair drops the old receiver and cancels its FEM job.
    check: Option<(Specs, Stage)>,
}

impl Default for Wizard {
    fn default() -> Self {
        Self {
            drafts: [Preset::Standard, Preset::Interleaved].map(Draft::new),
            current: 0,
            check: None,
        }
    }
}
impl Wizard {
    pub(super) fn pause(&mut self) {
        if self.busy() {
            self.check = None;
        }
    }

    pub(super) fn busy(&self) -> bool {
        matches!(self.check, Some((_, Stage::Waiting(_) | Stage::Running(_))))
    }

    fn checked(&self) -> Option<(Specs, &Preview)> {
        match &self.check {
            Some((s, Stage::Done(Ok(result)))) if Ok(*s) == self.drafts[self.current].specs() => {
                Some((*s, result))
            }
            _ => None,
        }
    }

    pub(super) fn needs_review(&self) -> bool {
        self.checked()
            .is_some_and(|(s, p)| p.peak_a.is_none_or(|a| a > s.limit))
    }

    pub(super) fn project(&self, font: u8) -> Result<Project, String> {
        let (specs, _) = self.checked().ok_or("请先完成工作点预览")?;
        specs.project(font)
    }

    fn update(&mut self, ctx: &Context, specs: Specs, editing: bool) {
        if self.check.as_ref().is_none_or(|(old, _)| *old != specs) {
            let delay = if editing {
                Duration::from_millis(160)
            } else {
                Duration::ZERO
            };
            self.check = Some((specs, Stage::Waiting(Instant::now() + delay)));
        }
        let (_, state) = self.check.as_mut().unwrap();
        match state {
            Stage::Waiting(t) => {
                if let Some(delay) = t.checked_duration_since(Instant::now()) {
                    ctx.request_repaint_after(delay);
                } else {
                    *state = Stage::start(ctx, specs);
                }
            }
            Stage::Running(worker) => match worker.result.try_recv() {
                Ok(result) => *state = Stage::Done(result),
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(50))
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    *state = Stage::Done(Err("工作点预览意外中断".into()))
                }
            },
            Stage::Done(_) => {}
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui) -> bool {
        let area = spot(ui, ui.available_width(), 296.);
        let left = area.with_max_x(area.left() + area.width() * 0.55 - 8.);
        let right = area.with_min_x(left.right() + 20.);
        let mut options = ui.new_child(
            UiBuilder::new()
                .max_rect(left.with_max_y(left.top() + 31.))
                .layout(Layout::left_to_right(Align::Center)),
        );
        options.spacing_mut().item_spacing.x = 7.;
        options.colored_label(MUTED, tr("起始方案"));
        for (i, name) in ["100 kW · P–S", "15 kW · P–S–P"].iter().enumerate() {
            options.selectable_value(&mut self.current, i, *name);
        }
        let draft = &mut self.drafts[self.current];
        let invalid = draft.specs().err();
        let mut editing = false;
        let mut reset = false;
        let width = (left.width() - 16.) / 2.;
        for (i, (name, unit)) in FIELDS.iter().enumerate() {
            let pos = left.min + vec2((i % 2) as f32 * (width + 16.), 37. + (i / 2) as f32 * 59.);
            let input = Rect::from_min_size(pos + vec2(0., 20.), vec2(width, 29.));
            let color = if invalid == Some(i) { WARN } else { MUTED };
            label(ui.painter(), pos, Align2::LEFT_TOP, *name, 13.5, color);
            let unit_width = if unit.is_empty() { 0. } else { 32. };
            let edit = input.with_max_x(input.right() - unit_width);
            let response = ui.put(
                edit,
                TextEdit::singleline(&mut draft.values[i])
                    .id(ui.id().with(("wizard-field", self.current, i)))
                    .desired_width(edit.width() - 14.)
                    .margin(Margin::symmetric(7, 6)),
            );
            if response.changed() {
                editing = true;
                draft.previous_ns = None;
            }
            if invalid == Some(i) {
                ui.painter()
                    .rect_stroke(response.rect, 3, (1., WARN), StrokeKind::Inside);
            }
            if !unit.is_empty() {
                label(
                    ui.painter(),
                    edit.right_center() + vec2(7., 0.),
                    Align2::LEFT_CENTER,
                    *unit,
                    13.,
                    MUTED,
                );
            }
        }
        let caption = if self.current == 0 {
            "双层绕组 · 无气隙"
        } else {
            "交错绕组 · 1 mm 气隙"
        };
        label(
            ui.painter(),
            left.left_bottom() - vec2(0., 13.),
            Align2::LEFT_CENTER,
            caption,
            13.,
            BLUE,
        );
        let specs = draft.specs();
        if let Ok(s) = specs {
            self.update(ui.ctx(), s, editing);
        } else {
            self.check = None;
        }
        let p = ui.painter_at(right);
        p.rect_filled(right, 6, BG);
        p.rect_stroke(right, 6, (1., BORDER), StrokeKind::Inside);
        let inner = right.shrink2(vec2(14., 10.));
        label(
            &p,
            inner.min + vec2(0., 11.),
            Align2::LEFT_CENTER,
            "工作点预览",
            15.,
            INK,
        );
        let draft = &mut self.drafts[self.current];
        match &self.check {
            Some((s, Stage::Done(Ok(result)))) => {
                reset = summary(ui, &p, inner, *s, result, draft);
            }
            Some((_, Stage::Done(Err(error)))) => message(ui, inner, error),
            None => {
                let i = specs.unwrap_err();
                let hint = match i {
                    4 | 5 => "请输入正整数匝数",
                    7 => "请输入非负电感值",
                    _ => "请输入大于零的数值",
                };
                message(ui, inner, &format!("{}  ·  {}", tr(FIELDS[i].0), tr(hint)));
            }
            _ => {
                Spinner::new().color(TEAL).paint_at(
                    ui,
                    Rect::from_center_size(inner.center() - vec2(0., 13.), Vec2::splat(22.)),
                );
                label(
                    &p,
                    inner.center() + vec2(0., 17.),
                    Align2::CENTER_CENTER,
                    "正在计算漏感与移相角",
                    13.5,
                    MUTED,
                );
            }
        }
        if reset {
            self.update(ui.ctx(), self.drafts[self.current].specs().unwrap(), false);
        }
        self.checked().is_some()
    }
}

fn message(ui: &mut Ui, r: Rect, error: &str) {
    let mut child = ui.new_child(UiBuilder::new().max_rect(r.with_min_y(r.top() + 42.)));
    child.colored_label(WARN, tr(error));
}

fn summary(ui: &mut Ui, p: &Painter, r: Rect, s: Specs, v: &Preview, draft: &mut Draft) -> bool {
    let (status, color) = match v.peak_a {
        None => ("功率不可达", WARN),
        Some(a) if a > s.limit => ("峰值超限", WARN),
        Some(_) => ("峰值未超限", TEAL),
    };
    label(
        p,
        r.right_top() + vec2(0., 11.),
        Align2::RIGHT_CENTER,
        status,
        13.,
        color,
    );
    let pair = |y: f32, key: &str, val: String, ink: Color32| {
        label(p, r.min + vec2(0., y), Align2::LEFT_CENTER, key, 13., MUTED);
        label(
            p,
            r.right_top() + vec2(0., y),
            Align2::RIGHT_CENTER,
            val,
            14.,
            ink,
        );
    };
    let rule = |y| line(p, r.min + vec2(0., y), r.right_top() + vec2(0., y), BORDER);
    rule(29.);
    pair(45., "FEM 漏感", format!("{:.3} µH", v.leakage_uh), INK);
    pair(68., "总串联电感", format!("{:.3} µH", v.series_uh), INK);
    if let (Some(phase), Some(rms), Some(peak)) = (v.phase_deg, v.rms_a, v.peak_a) {
        pair(91., "移相角", format!("{phase:.2}°"), INK);
        pair(114., "原边有效值", format!("{rms:.2} A"), INK);
        pair(137., "原边峰值", format!("{peak:.2} A"), color);
        pair(160., "峰值裕量", format!("{:+.2} A", s.limit - peak), color);
    } else {
        pair(91., "90° 时的输出功率", format!("{:.3} kW", v.p90_kw), WARN);
        message(
            ui,
            r.with_min_y(r.top() + 70.),
            "请降低目标功率或减小串联电感。",
        );
    }
    let in_range = wl_materials::n87_specific_w_kg(s.khz * 1000., v.peak_mt).is_some();
    let core = if in_range {
        "方波峰值磁密"
    } else {
        "超出 N87 铁损拟合范围"
    };
    pair(
        183.,
        core,
        format!("{:.2} mT", v.peak_mt),
        if in_range { INK } else { WARN },
    );
    ui.interact(
        r.with_min_y(r.top() + 171.).with_max_y(r.top() + 195.),
        ui.id().with("n87-guide"),
        Sense::hover(),
    )
    .on_hover_text(tr(
        "按理想方波估算峰值磁密。N87 铁损拟合仅限 10–200 kHz、15–60 mT，超出范围时不估算铁损。",
    ));
    rule(200.);
    let mut child = ui.new_child(UiBuilder::new().max_rect(r.with_min_y(r.top() + 207.)));
    child.spacing_mut().item_spacing.y = 3.;
    if let Some(old) = draft.previous_ns.as_ref() {
        child.colored_label(INK, format!("{}   {}", tr("当前副边匝数"), s.ns));
        if child
            .button(format!("{}   {old}", tr("恢复副边匝数")))
            .clicked()
        {
            draft.values[5] = draft.previous_ns.take().unwrap();
            return true;
        }
    } else if let Some(a) = v.alternative.as_ref() {
        child.colored_label(INK, format!("{}  {} → {}", tr("建议副边匝数"), s.ns, a.ns));
        let start = v.rms_a.map_or_else(String::new, |a| format!("{a:.2} → "));
        child.colored_label(
            TEAL,
            format!("{}   {start}{:.2} A", tr("原边有效值"), a.rms_a),
        );
        if child
            .button(tr("采用建议匝数"))
            .on_hover_text(format!("{}   {:.2} A\n{}", tr("原边峰值"), a.peak_a,
                tr("在相同目标功率下，复算相邻匝数及按电压比匹配的整数匝数。仅列出符合峰值限制的建议。")))
            .clicked()
        {
            draft.previous_ns = Some(std::mem::replace(&mut draft.values[5], a.ns.to_string()));
            return true;
        }
    } else if v.peak_a.is_some_and(|a| a > s.limit) {
        child.colored_label(WARN, tr("请降低目标功率，或调整匝比后复核峰值。"));
    } else if v.peak_a.is_some() {
        child.colored_label(
            MUTED,
            tr("已复算附近的副边匝数，未找到峰值合规且能将原边有效值降低至少 1% 的方案。"),
        );
    } else {
        child.colored_label(
            MUTED,
            tr("在当前匝比和频率下，移相 0° 至 90° 仍无法达到目标功率。"),
        );
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfinished_inputs_and_stale_predictions_cannot_start_a_project() {
        let mut w = Wizard::default();
        let original = w.drafts[0].specs().unwrap();
        w.check = Some((
            original,
            Stage::Done(Ok(original.preview(|| true).unwrap())),
        ));
        assert_eq!(w.project(13).unwrap().design.kw, 100.);
        for (i, input) in [
            (0, ""),
            (1, "-2"),
            (2, "NaN"),
            (3, "inf"),
            (4, "1.5"),
            (5, "0"),
            (6, "2e"),
            (7, "-1"),
        ] {
            let prev = std::mem::replace(&mut w.drafts[0].values[i], input.into());
            assert_eq!(w.drafts[0].specs().unwrap_err(), i);
            assert!(w.project(13).is_err());
            w.drafts[0].values[i] = prev;
        }
        w.drafts[0].values[2] = "80".into();
        assert!(w.project(13).is_err());
        let ctx = Context::default();
        w.update(&ctx, w.drafts[0].specs().unwrap(), true);
        assert!(w.busy());
        assert!(w.project(13).is_err());
        w.current = 1;
        let interleaved = w.drafts[1].specs().unwrap();
        w.update(&ctx, interleaved, false);
        let start = Instant::now();
        while w.busy() {
            assert!(start.elapsed() < Duration::from_secs(15));
            w.update(&ctx, interleaved, false);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(w.project(16).unwrap().design.kw, 15.);
        w.current = 0;
        assert_eq!(w.drafts[0].specs().unwrap().kw, 80.);
        assert!(w.project(16).is_err());
    }
}
