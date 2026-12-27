//! Display clock for a completed simulation. No solver step depends on frame time.
use crate::theme::*;
use eframe::egui::*;

const SECONDS: f64 = 5.;
const SPEEDS: [f64; 4] = [1., 2., 0.25, 0.5];

#[derive(Default, Debug, Clone, Copy, PartialEq)]
enum State {
    #[default]
    Full,
    Running,
    Held,
}

#[derive(Default)]
pub(super) struct Playback {
    state: State,
    progress: f64,
    last: Option<f64>,
    speed: usize,
    looping: bool,
}

impl Playback {
    pub fn restart(&mut self, play: bool) {
        self.progress = 0.;
        self.state = if play { State::Running } else { State::Full };
        self.last = None;
    }

    pub fn running(&self) -> bool {
        self.state == State::Running
    }

    pub fn fraction(&self) -> Option<f64> {
        (self.state != State::Full).then_some(self.progress)
    }

    pub fn seek(&mut self, fraction: f64) {
        self.progress = fraction.clamp(0., 1.);
        self.last = None;
        self.state = State::Held;
    }

    fn toggle(&mut self) {
        self.last = None;
        self.state = match self.state {
            State::Full => {
                self.progress = 0.;
                State::Running
            }
            State::Held if self.progress >= 1. => {
                self.progress = 0.;
                State::Running
            }
            State::Held => State::Running,
            State::Running => State::Held,
        };
    }

    fn advance(&mut self, now: f64) {
        if !self.running() {
            return;
        }
        // Do not fast-forward through a hidden scope or a suspended desktop.
        let previous = self.last.replace(now).unwrap_or(now);
        self.progress += (now - previous).clamp(0., 0.1) * SPEEDS[self.speed] / SECONDS;
        if self.progress >= 1. {
            if self.looping {
                self.progress = self.progress.fract();
            } else {
                self.restart(false);
            }
        }
    }

    /// Only invoked with valid results and a visible scope.
    pub fn controls(&mut self, ui: &mut Ui, rect: Rect, keys: bool) -> bool {
        let mut reset_view = false;
        self.advance(ui.input(|i| i.time));
        let mut controls = ui.new_child(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        controls.set_clip_rect(rect);
        controls.spacing_mut().item_spacing.x = 5.;
        let text = match self.state {
            State::Running => "暂停",
            State::Held if self.progress < 1. => "继续",
            _ => "重播",
        };
        let play = controls
            .add(
                Button::new(RichText::new(crate::i18n::tr(text)).color(WHITE))
                    .fill(TEAL)
                    .min_size(vec2(46., 24.)),
            )
            .on_hover_text(crate::i18n::tr(
                "空格键切换播放和暂停。回放整段仿真记录，1× 用时约 5 秒。",
            ));
        if play.clicked() || (keys && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space)))
        {
            self.toggle();
        }
        if rect.width() > 102.
            && controls
                .add_enabled(
                    self.fraction().is_some(),
                    Button::new(crate::i18n::tr("全览")),
                )
                .on_hover_text(crate::i18n::tr("立即查看完整波形，保留所有采样点"))
                .clicked()
        {
            self.restart(false);
            reset_view = true;
        }
        if rect.width() > 155.
            && controls
                .selectable_label(self.looping, crate::i18n::tr("循环"))
                .on_hover_text(crate::i18n::tr("从头反复回放本次记录，不追加仿真时长"))
                .clicked()
        {
            self.looping = !self.looping;
            if self.state == State::Full && self.looping {
                self.toggle();
            }
        }
        if rect.width() > 216.
            && controls
                .add(
                    Button::new(crate::i18n::tr(format!("{}×", SPEEDS[self.speed])))
                        .min_size(vec2(48., 24.)),
                )
                .on_hover_text(crate::i18n::tr("切换回放速度   0.25× / 0.5× / 1× / 2×"))
                .clicked()
        {
            self.speed = (self.speed + 1) % SPEEDS.len();
        }
        let w = controls.available_width();
        if w > 100. {
            let mode = if self.running() {
                "回放"
            } else if self.fraction().is_some() {
                "定格"
            } else {
                "全程"
            };
            controls.colored_label(
                if self.running() { TEAL } else { MUTED },
                crate::i18n::tr(mode),
            );
            let (track, response) = controls.allocate_exact_size(
                vec2(controls.available_width(), 24.),
                Sense::click_and_drag(),
            );
            let response = response
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(crate::i18n::tr("拖动定位仿真时刻，暂停检查波形与原理图"));
            let rail = track.shrink2(vec2(6., 10.));
            if response.clicked() || response.dragged() {
                if let Some(pos) = response.interact_pointer_pos() {
                    self.seek(((pos.x - rail.left()) / rail.width()) as f64);
                }
            }
            let p = controls.painter();
            p.rect_filled(rail, 2, BORDER);
            let x = rail.left() + rail.width() * self.fraction().unwrap_or(1.) as f32;
            p.rect_filled(
                Rect::from_min_max(rail.min, pos2(x, rail.bottom())),
                2,
                if self.fraction().is_some() {
                    TEAL
                } else {
                    rgb(0x98bac1)
                },
            );
            if self.fraction().is_some() || response.hovered() {
                p.circle(pos2(x, rail.center().y), 5., WHITE, (2., TEAL));
            }
        }
        if self.running() {
            ui.ctx().request_repaint();
        }
        reset_view
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_seek_pause_loop_and_finish_have_distinct_states() {
        let mut clock = Playback::default();
        assert_eq!(clock.fraction(), None);
        clock.restart(true);
        for i in 0..=50 {
            clock.advance(i as f64 / 20.);
        }
        assert!((clock.fraction().unwrap() - 0.5).abs() < 1e-10);
        clock.toggle();
        let paused = clock.fraction();
        clock.advance(100.);
        assert_eq!(clock.fraction(), paused);
        clock.seek(-0.5);
        assert_eq!(clock.fraction(), Some(0.));
        clock.seek(0.99);
        clock.toggle();
        clock.advance(101.);
        clock.advance(101.1);
        assert_eq!(clock.fraction(), None);
        clock.looping = true;
        clock.seek(0.99);
        clock.toggle();
        clock.advance(106.);
        clock.advance(106.1);
        assert!((clock.fraction().unwrap() - 0.01).abs() < 1e-9);
        clock.restart(true);
        assert_eq!(clock.fraction(), Some(0.));
        clock.advance(300.);
        assert_eq!(clock.fraction(), Some(0.));
    }
}
