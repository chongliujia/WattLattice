//! Synthetic instrument acquisition is kept separate from the electrical solve.
//! The cache is scoped to one simulation and one exact set of settings.
use crate::{
    theme::*,
    workbench::{band, input, row},
};
use eframe::egui::*;
use wl_studio::circuit::{
    measurement::{Record, Settings},
    Output,
};
use wl_studio::spectrum::Source;

#[derive(Default, Clone, Copy, PartialEq)]
enum Mode {
    Raw,
    #[default]
    Measured,
    Residual,
}

pub(super) struct Signal<'a> {
    pub trace: &'a [[f64; 4]],
    pub peak: f64,
    pub rms: f64,
    pub name: &'static str,
    pub source: Source,
    pub channels: [&'a str; 3],
}

struct Acquisition {
    data: Record,
    residual: Vec<[f64; 4]>,
    residual_peak: f64,
    residual_rms: f64,
}

impl Acquisition {
    fn new(data: Record) -> Self {
        let mut sum = 0.;
        let mut peak = 0_f64;
        let residual: Vec<_> = data
            .trace
            .iter()
            .zip(&data.clean)
            .map(|(y, x)| {
                let di = y[1] - x[1];
                peak = peak.max(di.abs());
                sum += di * di;
                [y[0], di, y[2] - x[2], y[3] - x[3]]
            })
            .collect();
        let rms = (sum / residual.len() as f64).sqrt();
        Self {
            data,
            residual,
            residual_peak: peak,
            residual_rms: rms,
        }
    }
}

#[derive(Default)]
pub(super) struct Noise {
    draft: Settings,
    mode: Mode,
    cache: Option<(Settings, Result<Acquisition, String>)>,
    error: String,
}

impl Noise {
    pub fn invalidate(&mut self) {
        self.cache = None;
        self.error.clear();
    }

    pub fn sync(&mut self, out: &Output, settings: Option<Settings>) {
        if let Some(s) = settings {
            if !self.cache.as_ref().is_some_and(|(old, _)| *old == s) {
                self.cache = Some((s, s.measure(out).map(Acquisition::new)));
                self.mode = Mode::Measured;
            }
        } else if self.cache.is_some() {
            self.invalidate();
        }
    }
    fn acquisition(&self, settings: Option<Settings>) -> Option<&Acquisition> {
        self.cache
            .as_ref()
            .filter(|(s, _)| Some(*s) == settings)?
            .1
            .as_ref()
            .ok()
    }
    pub fn ready(&self, settings: Option<Settings>) -> bool {
        self.acquisition(settings).is_some()
    }
    pub fn csv(&self, settings: Option<Settings>) -> Result<Vec<u8>, String> {
        Ok(self
            .acquisition(settings)
            .ok_or("请先应用有效的示波器噪声设置")?
            .data
            .csv())
    }
    pub fn signal<'a>(&'a self, out: &'a Output) -> Signal<'a> {
        let channels = if let Some(ch) = &out.channels {
            ch.each_ref().map(|s| s.as_str())
        } else if out.mode == "DAB" {
            ["原边电流", "原边桥电压", "副边桥电压折算至原边"]
        } else {
            ["串联电流", "电源电压", "电容组电压"]
        };
        match (&self.cache, self.mode) {
            (Some((_, Ok(a))), Mode::Measured) => Signal {
                trace: &a.data.trace,
                peak: a.data.peak_a,
                rms: a.data.rms_a,
                name: "含噪",
                source: Source::Synthetic,
                channels,
            },
            (Some((_, Ok(a))), Mode::Residual) => Signal {
                trace: &a.residual,
                peak: a.residual_peak,
                rms: a.residual_rms,
                name: "噪声",
                source: Source::Residual,
                channels,
            },
            _ => Signal {
                trace: &out.trace,
                peak: out.peak_a,
                rms: out.rms_a,
                name: "全程",
                source: Source::Simulation,
                channels,
            },
        }
    }

    pub fn modes(&mut self, ui: &mut Ui) {
        if let Some((_, Ok(_))) = self.cache {
            ui.separator();
            ui.selectable_value(&mut self.mode, Mode::Raw, crate::i18n::tr("原始"))
                .on_hover_text(crate::i18n::tr("求解器原始波形"));
            ui.selectable_value(&mut self.mode, Mode::Measured, crate::i18n::tr("含噪"))
                .on_hover_text(crate::i18n::tr("均匀采样后的合成测量值"));
            ui.selectable_value(&mut self.mode, Mode::Residual, crate::i18n::tr("噪声分量"))
                .on_hover_text(crate::i18n::tr("含噪值减去同一时刻的干净采样值"));
        }
    }

    // Returns true if the user committed a measurement or returned to raw data.
    pub fn menu(
        &mut self,
        ui: &mut Ui,
        out: &Output,
        settings: &mut Option<Settings>,
        compact: bool,
    ) -> bool {
        self.sync(out, *settings);
        let bad = matches!(self.cache, Some((_, Err(_))));
        let title = match (bad, compact, self.mode, settings.is_some()) {
            (true, _, _, _) => "噪声无效",
            (_, true, Mode::Measured, true) => "含噪",
            (_, true, Mode::Residual, true) => "噪声分量",
            (_, true, Mode::Raw, true) => "原始",
            _ => "噪声设置",
        };
        let color = if bad {
            WARN
        } else if settings.is_some() {
            TEAL
        } else {
            INK
        };
        let button = ui
            .button(RichText::new(crate::i18n::tr(title)).color(color))
            .on_hover_text(crate::i18n::tr(
                "设置示波器底噪与开关沿振铃，仅影响显示和含噪 CSV",
            ));
        if button.clicked() {
            self.error.clear();
            self.draft = settings.unwrap_or_default();
        }
        Popup::from_toggle_button_response(&button)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .layout(Layout::top_down(Align::Min))
            .width(304.)
            .show(|ui| {
                ScrollArea::vertical()
                    .max_height(ui.ctx().screen_rect().height() - 52.)
                    .show(ui, |ui| self.editor(ui, out, settings, compact))
                    .inner
            })
            .is_some_and(|r| r.inner)
    }
    fn editor(
        &mut self,
        ui: &mut Ui,
        out: &Output,
        settings: &mut Option<Settings>,
        compact: bool,
    ) -> bool {
        let mut changed = false;
        ui.set_width(304.);
        ui.spacing_mut().item_spacing = vec2(5., 3.);
        ui.horizontal(|ui| {
            ui.strong(crate::i18n::tr("合成测量"));
            ui.colored_label(MUTED, crate::i18n::tr("仅影响示波器和含噪导出"));
        });
        if compact && settings.is_some() {
            ui.horizontal(|ui| self.modes(ui));
        }
        if let Some((_, Err(e))) = &self.cache {
            ui.add(
                Label::new(
                    RichText::new(crate::i18n::tr(format!("当前显示原始波形。{e}"))).color(WARN),
                )
                .wrap(),
            );
        }
        ui.separator();
        let s = &mut self.draft;
        input(ui, "采样率", &mut s.sample_mhz, "MS/s", 0.001..=1000., 0.1);
        input(ui, "电流底噪 RMS", &mut s.current_ma, "mA", 0.0..=1e6, 1.);
        input(ui, "电压底噪 RMS", &mut s.voltage_mv, "mV", 0.0..=1e6, 1.);
        ui.separator();
        input(ui, "电压振铃系数", &mut s.ringing_pct, "%", 0.0..=100., 0.1);
        input(
            ui,
            "振铃频率",
            &mut s.ringing_mhz,
            "MHz",
            0.001..=500.,
            0.01,
        );
        input(ui, "衰减时间常数", &mut s.decay_ns, "ns", 0.001..=1e7, 1.);
        input(ui, "随机种子", &mut s.seed, "", 0..=u32::MAX, 1.);
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("换一组种子")).clicked() {
                s.seed = s.seed.wrapping_add(1);
            }
            if ui.button(crate::i18n::tr("示例参数")).clicked() {
                *s = Settings::default();
            }
        });
        let note="独立高斯底噪。电压振铃按开关沿跳变量的百分比叠加，设为 0 可关闭。参数为示例，未做硬件标定。";
        ui.add(Label::new(RichText::new(crate::i18n::tr(note)).size(12.).color(MUTED)).wrap());
        if !self.error.is_empty() {
            ui.add(Label::new(RichText::new(crate::i18n::tr(&self.error)).color(WARN)).wrap());
        }
        ui.separator();
        ui.horizontal(|ui| {
            if ui
                .add(
                    Button::new(RichText::new(crate::i18n::tr("应用并回放")).color(WHITE))
                        .fill(TEAL),
                )
                .clicked()
            {
                match self.draft.measure(out) {
                    Ok(data) => {
                        *settings = Some(self.draft);
                        self.cache = Some((self.draft, Ok(Acquisition::new(data))));
                        self.mode = Mode::Measured;
                        changed = true;
                        ui.close();
                    }
                    Err(e) => self.error = e,
                }
            }
            if ui
                .add_enabled(settings.is_some(), Button::new(crate::i18n::tr("关闭噪声")))
                .clicked()
            {
                *settings = None;
                self.invalidate();
                changed = true;
                ui.close();
            }
            if ui.button(crate::i18n::tr("取消")).clicked() {
                ui.close();
            }
        });
        changed
    }
    pub fn inspector(&self, ui: &mut Ui, settings: Option<Settings>) {
        let Some(a) = self.acquisition(settings) else {
            return;
        };
        let d = &a.data;
        band(ui, "合成测量    ·    含噪采样");
        row(ui, "采样率", &format!("{} MS/s", d.settings.sample_mhz));
        row(ui, "采样点数", &d.trace.len().to_string());
        row(ui, "电压跳变时刻", &d.event_count.to_string());
        row(ui, "电流峰值", &format!("{:.3} A", d.peak_a));
        row(ui, "电流有效值", &format!("{:.3} A", d.rms_a));
        row(
            ui,
            "电流底噪 RMS",
            &format!("{:.3} mA", a.residual_rms * 1e3),
        );
    }
}
