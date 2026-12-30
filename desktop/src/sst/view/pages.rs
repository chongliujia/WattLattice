use super::*;

#[derive(Default, PartialEq, Clone, Copy)]
pub(super) enum Page {
    #[default]
    Scope,
    Editor,
    Gates,
    Devices,
    Field,
}

impl State {
    pub(in crate::sst) fn set_layout(&mut self, saved: Option<&LayoutSettings>) {
        self.editor.layout = saved.cloned().unwrap_or_default();
    }
    pub(in crate::sst) fn layout(&self) -> Option<LayoutSettings> {
        let layout = &self.editor.layout;
        (*layout != LayoutSettings::default()).then(|| layout.clone())
    }
    #[cfg(feature = "walkthrough")]
    pub(in crate::sst) fn field_busy(&self) -> bool {
        self.page == Page::Field && self.magnetic.busy()
    }
    pub(in crate::sst) fn open_editor(&mut self) {
        self.page = Page::Editor;
    }
    pub(super) fn navigate(&mut self, ui: &mut Ui, strip: Rect, x: &mut Input, busy: bool) {
        let p = ui.painter_at(strip);
        p.rect_filled(strip, 0, BG);
        line(&p, strip.left_top(), strip.right_top(), BORDER);
        line(&p, strip.left_bottom(), strip.right_bottom(), BORDER);
        let mut bar = ui.new_child(
            UiBuilder::new()
                .max_rect(strip.shrink2(vec2(10., 2.)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        if strip.width() < 1030. {
            bar.spacing_mut().item_spacing.x = 4.;
            bar.spacing_mut().button_padding.x = 5.;
        }
        for (page, name) in [
            (Page::Editor, "功率原理图"),
            (Page::Scope, "系统波形"),
            (Page::Gates, "门极时序"),
            (Page::Devices, "SiC 器件"),
            (Page::Field, "T1 场分析"),
        ] {
            let enabled = x.switching.is_some() || !matches!(page, Page::Devices | Page::Gates);
            let button = Button::selectable(self.page == page, tr(name));
            if bar
                .add_enabled(enabled, button)
                .on_disabled_hover_text(tr("选择十二管模型后可查看。"))
                .clicked()
            {
                self.page = page;
            }
        }
        bar.with_layout(Layout::right_to_left(Align::Center), |b| {
            if busy {
                b.disable();
            }
            let switched = x.switching.is_some();
            if b.selectable_label(switched, tr("十二管开关级"))
                .on_hover_text(tr(
                    "随开关边沿更新 T1 电流和母线电压，计入导通电阻、死区和二极管续流。",
                ))
                .clicked()
                && !switched
            {
                x.switching = Some(self.cached.clone().unwrap_or_default());
            }
            if b.selectable_label(!switched, tr("周期平均"))
                .on_hover_text(tr("整流桥逐边沿求解，每个 DAB 周期使用局部周期稳态解。"))
                .clicked()
                && switched
            {
                self.cached = x.switching.take();
            }
            if strip.width() > 990. {
                b.colored_label(MUTED, tr("求解模型"));
            }
        });
        if x.switching.is_none() && matches!(self.page, Page::Gates | Page::Devices) {
            self.page = Page::Scope;
        }
    }

    pub(super) fn index(&self, input: &Input, out: &Output) -> usize {
        scope::index(&out.samples, self.cursor_ms.unwrap_or(input.step_ms)).max(1)
    }
    pub(super) fn select_cycle(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        input: &Input,
        out: &Output,
    ) -> usize {
        let mut row = ui.new_child(
            UiBuilder::new()
                .max_rect(rect.shrink2(vec2(12., 0.)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        let samples = &out.samples;
        let mut i = self.index(input, out);
        let last = samples.len() - 1;
        row.label(tr("观测周期"));
        row.spacing_mut().slider_width = (rect.width() - 620.).max(96.);
        row.add(Slider::new(&mut i, 1..=last).show_value(false));
        if row.small_button("‹").clicked() {
            i = i.saturating_sub(1).max(1)
        }
        if row.small_button("›").clicked() {
            i = (i + 1).min(last)
        }
        if row.button(tr("定位阶跃")).clicked() {
            i = scope::index(samples, input.step_ms).max(1);
        }
        if row.button(tr("定位峰值")).clicked() {
            i = (1..=last)
                .max_by(|&a, &b| samples[a].dab_peak_a.total_cmp(&samples[b].dab_peak_a))
                .unwrap();
        }
        self.cursor_ms = Some(samples[i].time_ms);
        row.colored_label(
            TEAL,
            format!(
                "#{}   {:.3} ms    ·    {:.2} A RMS",
                i, samples[i].time_ms, samples[i].dab_rms_a
            ),
        );
        i
    }
    pub(in crate::sst) fn field_csv(
        &self,
        doc: &crate::design::Project,
        input: &Input,
        out: &Output,
    ) -> Result<Vec<u8>, String> {
        self.magnetic.csv(doc, out, self.index(input, out))
    }

    pub(in crate::sst) fn detail_csv(
        &self,
        action: Action,
        x: &Input,
        out: &Output,
    ) -> Result<Vec<u8>, String> {
        match action {
            Action::SstEdges => gates::csv(x, out, self.index(x, out), self.window),
            Action::SstDevices => devices::csv(x, out),
            _ => Err("Invalid SST detail export".into()),
        }
    }
}
