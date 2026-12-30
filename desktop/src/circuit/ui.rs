use super::*;
use crate::overview::Template;
use crate::{
    theme::*,
    workbench::{band, input, row},
};
use wl_studio::circuit::Gate;

fn strip(ui: &mut Ui, r: Rect, right: bool) -> Ui {
    let layout = if right {
        Layout::right_to_left(Align::Center)
    } else {
        Layout::left_to_right(Align::Center)
    };
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(r.shrink2(vec2(10., 3.)))
            .layout(layout),
    );
    child.spacing_mut().item_spacing = vec2(6., 4.);
    child
}
fn hint(ui: &mut Ui, text: &str, color: Color32) {
    Frame::NONE
        .inner_margin(Margin::symmetric(13, 8))
        .show(ui, |ui| {
            ui.add(
                Label::new(
                    RichText::new(crate::i18n::tr(text))
                        .size(type_size(ui.painter(), 13.))
                        .color(color),
                )
                .wrap(),
            );
        });
}
fn section(ui: &Ui, r: Rect, icons: &Icons, name: &str, title: &str) {
    let p = ui.painter_at(r);
    p.rect_filled(r, 0, BG);
    icons.draw(&p, r.left_center() + vec2(20., 0.), name, 17., TEAL);
    label(
        &p,
        r.left_center() + vec2(37., 0.),
        Align2::LEFT_CENTER,
        title,
        14.,
        INK,
    );
    line(&p, r.left_bottom(), r.right_bottom(), BORDER);
}
fn rail(ui: &mut Ui, id: &'static str, rect: Rect, content: impl FnOnce(&mut Ui)) {
    // These panels coexist in the same parent. Scope both the scroll
    // offsets and the interactive children independently of screen size.
    let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
    child.set_clip_rect(rect);
    child.spacing_mut().item_spacing = Vec2::ZERO;
    ScrollArea::vertical().show(&mut child, content);
}
fn head(rect: Rect, height: f32) -> (Rect, Rect) {
    let cut = rect.top() + height;
    (
        Rect::from_min_max(rect.min, pos2(rect.right(), cut)),
        Rect::from_min_max(pos2(rect.left(), cut), rect.max),
    )
}

fn starter_templates(ui: &Ui, area: Rect, icons: &Icons) -> Option<Template> {
    let (bar, body) = head(area, 37.);
    section(ui, bar, icons, "layers", "从模板开始");
    let p = ui.painter_at(area);
    line(&p, bar.left_top(), bar.right_top(), BORDER);
    if bar.width() > 420. {
        label(
            &p,
            bar.right_center() - vec2(14., 0.),
            Align2::RIGHT_CENTER,
            "载入后自动仿真，可撤销",
            13.,
            MUTED,
        );
    }
    let gap = if body.height() < 175. { 7. } else { 12. };
    let size = vec2(
        (body.width() - 4. * gap) / 3.,
        (body.height() - 3. * gap) / 2.,
    );
    let mut picked = None;
    for (i, t) in Template::EXAMPLES.into_iter().enumerate() {
        let pos = body.min
            + vec2(
                gap + (size.x + gap) * (i % 3) as f32,
                gap + (size.y + gap) * (i / 3) as f32,
            );
        let card = Rect::from_min_size(pos, size);
        let hit = ui
            .interact(card, ui.id().with(("starter-template", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let accent = if hit.hovered() { TEAL } else { BLUE };
        p.rect_filled(card, 5, if hit.hovered() { MINT } else { BG });
        p.rect_stroke(
            card,
            5,
            (1., if hit.hovered() { TEAL } else { BORDER }),
            StrokeKind::Inside,
        );
        let (icon, description) = match t {
            Template::Dab => ("circuit-board", "单移相稳态"),
            Template::Buck => ("chevron-down", "降压开关瞬态"),
            Template::Boost => ("chevron-up", "升压开关瞬态"),
            Template::Inverter => ("activity", "互补 PWM 驱动"),
            Template::Llc => ("workflow", "隔离谐振变换"),
            Template::Rlc => ("sliders-horizontal", "串联阶跃响应"),
            Template::Blank | Template::Sst | Template::SstSwitches => unreachable!(),
        };
        let at = card.left_center() + vec2(23., 0.);
        icons.draw(&p, at, icon, 20., accent);
        label(
            &p,
            at + vec2(22., -10.),
            Align2::LEFT_CENTER,
            t.title(),
            15.,
            INK,
        );
        label(
            &p,
            at + vec2(22., 11.),
            Align2::LEFT_CENTER,
            description,
            13.,
            MUTED,
        );
        if size.x > 165. {
            icons.draw(
                &p,
                card.right_center() - vec2(17., 0.),
                "chevron-right",
                14.,
                accent,
            );
        }
        if hit.clicked() {
            picked = Some(t);
        }
    }
    picked
}

impl Studio {
    pub fn show_circuit(&mut self, ui: &mut Ui) {
        let area = ui.available_rect_before_wrap();
        let (toolbar, body) = head(area, 48.);
        let (body, footer) = head(body, body.height() - 29.);
        let prev = self.edit();
        let p = ui.painter_at(area);
        p.rect_filled(area, 0, WHITE);
        let mut action = None;
        let keys = self.browser.is_none()
            && self.search.is_none()
            && self.pending.is_none()
            && !self.help
            && !ui.ctx().wants_keyboard_input()
            && !Popup::is_any_open(ui.ctx());
        let c = &mut self.circuit;
        let doc = &mut self.doc;
        let empty = doc.circuit.parts.is_empty();
        if empty {
            c.expanded = false;
        }
        let compact = area.width() < 1140.;
        let mut library = !c.hide_library.unwrap_or(compact && !empty);
        if keys && ui.input(|i| i.key_pressed(Key::Escape)) {
            if c.canvas.busy() {
                c.canvas.cancel();
            } else if c.expanded {
                c.expanded = false;
            } else {
                action = Some(Overview);
            }
        }
        let mut template = None;
        let mut remove =
            keys && ui.input(|i| i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace));
        let mut left = strip(ui, toolbar, false);
        if left.button(crate::i18n::tr("‹   工程总览")).clicked() {
            action = Some(Overview);
        }
        left.separator();
        let templates = left.menu_button(crate::i18n::tr("电路模板     "), |ui| {
            ui.set_min_width(185.);
            for t in Template::EXAMPLES.into_iter().chain([Template::Blank]) {
                if ui.button(crate::i18n::tr(t.title())).clicked() {
                    template = Some(t);
                    ui.close();
                }
            }
            ui.separator();
            ui.label(
                RichText::new(crate::i18n::tr("替换当前电路，可撤销"))
                    .small()
                    .color(MUTED),
            );
        });
        self.icons.draw(
            &p,
            templates.response.rect.right_center() - vec2(13., 0.),
            "chevron-down",
            13.,
            INK,
        );
        if doc
            .circuit
            .parts
            .iter()
            .any(|p| p.kind == Kind::Transformer)
            && area.width() > 805.
        {
            left.separator();
            if left
                .button(crate::i18n::tr("绕组设计器"))
                .on_hover_text(crate::i18n::tr("编辑工程变压器绕组"))
                .clicked()
            {
                action = Some(Winding);
            }
        }
        if doc.circuit.is_dab()
            && left
                .button(crate::i18n::tr("工况扫描"))
                .on_hover_text(crate::i18n::tr("按当前原理图扫描电压、频率和功率或移相角"))
                .clicked()
        {
            action = Some(Operating);
        }
        // Pure passive circuits can use either the analytical series response
        // or the general network solver. Explicit switches require the latter.
        if !doc
            .circuit
            .parts
            .iter()
            .any(|p| p.kind.is_switch() || matches!(p.kind, Kind::Diode | Kind::Junction))
            && (!doc.circuit.is_dab() || doc.circuit.pwm.enabled)
        {
            left.separator();
            left.checkbox(&mut doc.circuit.pwm.enabled, crate::i18n::tr("MNA 瞬态"))
                .on_hover_text(crate::i18n::tr(
                    "勾选后按通用电路求解。取消勾选可自动识别串联 RLC 或 DAB 专用模块。",
                ));
        }
        let mut right = strip(ui, toolbar, true);
        if c.running() {
            if right
                .button(RichText::new(crate::i18n::tr("取消仿真")).color(WARN))
                .clicked()
            {
                c.cancel();
            }
        } else if right
            .add_enabled(
                !empty,
                Button::new(RichText::new(crate::i18n::tr("运行仿真    F5")).color(WHITE))
                    .min_size(vec2(111., 29.))
                    .fill(TEAL),
            )
            .on_disabled_hover_text(crate::i18n::tr("请先添加元件或选择模板"))
            .clicked()
        {
            action = Some(Run);
        }
        let ready = c.run.current(doc).is_some();
        let export = right.menu_button(crate::i18n::tr("导出     "), |ui| {
            for a in [
                CircuitInput,
                CircuitOutput,
                CircuitCsv,
                MeasurementCsv,
                SaveAs,
            ] {
                let enabled = match a {
                    CircuitInput => doc.circuit.check().is_ok(),
                    MeasurementCsv => ready && c.noise.ready(doc.measurement),
                    SaveAs => true,
                    _ => ready,
                };
                if ui
                    .add_enabled(enabled, Button::new(crate::i18n::tr(a.info().1)))
                    .clicked()
                {
                    action = Some(a);
                    ui.close();
                }
            }
        });
        self.icons.draw(
            &p,
            export.response.rect.right_center() - vec2(13., 0.),
            "chevron-down",
            13.,
            INK,
        );
        if right
            .add_enabled(!empty, Button::new(crate::i18n::tr("检查连线")))
            .on_disabled_hover_text(crate::i18n::tr("添加元件后可检查连线"))
            .clicked()
        {
            self.error.clear();
            match doc.circuit.check() {
                Ok(()) => c.notice("连线检查通过".into()),
                Err(e) => self.error = e,
            }
        }
        right.separator();
        if self.icons.tool(
            &mut right,
            "panel-right",
            "参数与仿真结果",
            !(c.hide_properties || c.expanded || compact && library),
        ) {
            c.hide_properties = !(c.hide_properties || c.expanded || compact && library);
            if compact && !c.hide_properties {
                library = false;
                c.hide_library = Some(true);
            }
            c.expanded = false;
        }
        if self.icons.tool(
            &mut right,
            "panel-bottom",
            if empty { "电路模板" } else { "示波器" },
            !c.hide_scope,
        ) {
            c.hide_scope = !c.hide_scope;
            c.expanded = false;
        }
        if self
            .icons
            .tool(&mut right, "panel-left", "元件库", library && !c.expanded)
        {
            library = !library || c.expanded;
            c.hide_library = Some(!library);
            c.expanded = false;
        }
        let gap = Rect::from_min_max(
            pos2(left.min_rect().right() + 14., toolbar.top() + 9.),
            pos2(right.min_rect().left() - 14., toolbar.bottom() - 9.),
        );
        if !empty && gap.width() > 130. {
            let mut text = doc.circuit_inputs();
            let mut color = MUTED;
            let mut bg = BG;
            if let Some(o) = c.current(doc).filter(|o| o.status == "PEAK_LIMIT") {
                text = format!(
                    "原边峰值 {:.2} A   ·   超限 {:.2} A",
                    o.peak_a,
                    o.peak_a - doc.design.limit
                );
                color = WARN;
                bg = rgb(0xffeee3);
            }
            let width =
                p.layout_no_wrap(
                    crate::i18n::tr(text.clone()),
                    FontId::proportional(type_size(&p, 13.5)),
                    color,
                )
                .size()
                .x + 24.;
            if width < gap.width() {
                let r = Rect::from_center_size(gap.center(), vec2(width, 27.));
                p.rect_filled(r, 4, bg);
                label(&p, r.center(), Align2::CENTER_CENTER, text, 13.5, color);
            }
        }
        if let Some(t) = template {
            self.use_template(t, ui.ctx());
            return;
        }
        line(&p, toolbar.left_bottom(), toolbar.right_bottom(), BORDER);
        let lib = library && !c.expanded;
        let props = !(c.hide_properties || c.expanded || compact && lib);
        let w = if lib {
            (body.width() * 0.145).clamp(165., 222.)
        } else {
            0.
        };
        let h = if props {
            (body.width() * 0.19).clamp(236., 300.)
        } else {
            0.
        };
        let center = Rect::from_min_max(body.min + vec2(w, 0.), body.max - vec2(h, 0.));
        if lib {
            let r = Rect::from_min_max(body.min, center.left_bottom());
            c.library(ui, r, &self.icons);
        }
        let mut scope_h = if c.expanded {
            center.height()
        } else if c.hide_scope {
            0.
        } else {
            (center.height() * c.split.unwrap_or(0.415))
                .clamp(166., (center.height() - 196.).max(166.))
        };
        if !c.expanded && !c.hide_scope {
            let y = center.bottom() - scope_h;
            let grip = Rect::from_center_size(pos2(center.center().x, y), vec2(center.width(), 8.));
            let hit = ui
                .interact(grip, ui.id().with("scope-split"), Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::ResizeVertical);
            if hit.dragged() {
                scope_h =
                    (scope_h - hit.drag_delta().y).clamp(166., (center.height() - 196.).max(166.));
                c.split = Some(scope_h / center.height());
            }
            if hit.double_clicked() {
                c.split = None;
            }
        }
        let (schematic, scope) = head(center, center.height() - scope_h);
        let mut probe_area = None;
        if !c.expanded {
            let (bar, plot) = head(schematic, 36.);
            let name = doc.circuit.title();
            section(ui, bar, &self.icons, "circuit-board", name);
            let mut tools = strip(ui, bar, true);
            if self.icons.tool(&mut tools, "focus", "适应画布", false) {
                c.canvas.fit();
            }
            tools.label(RichText::new(format!("{:.0}%", c.canvas.zoom * 100.)).color(MUTED));
            if self
                .icons
                .tool(&mut tools, "grid-3x3", "背景网格", c.canvas.grid)
            {
                c.canvas.grid = !c.canvas.grid;
            }
            tools.separator();
            if tools
                .add_enabled(!empty, Button::new(crate::i18n::tr("删除")))
                .on_hover_text(crate::i18n::tr("删除选中的元件或导线    Delete"))
                .clicked()
            {
                remove = true;
            }
            let rotate = tools
                .add_enabled(!empty, Button::new(crate::i18n::tr("旋转")))
                .on_hover_text(crate::i18n::tr("顺时针旋转选中元件 90°    R"))
                .clicked()
                || (!empty && keys && ui.input(|i| i.modifiers.is_none() && i.key_pressed(Key::R)));
            if rotate && !c.canvas.rotate(&mut doc.circuit) {
                c.notice("请先选择可旋转的元件".into());
            }
            if remove && c.canvas.delete(&mut doc.circuit) {
                if doc.circuit.parts.is_empty() {
                    c.hide_library = Some(false);
                }
                c.notice("已删除，可撤销".into());
            }
            probe_area = Some((
                plot,
                Rect::from_min_max(
                    bar.min + vec2(164., 1.),
                    pos2(tools.min_rect().left() - 8., bar.bottom() - 1.),
                ),
            ));
            let (message, inspect) = c.canvas.show(ui, plot, &mut doc.circuit, &doc.design);
            if let Some(msg) = message {
                c.notice(msg);
            }
            // In compact mode don't move the drawing and hide the library
            // after every drop. Clicking an existing part opens its editor.
            if compact && inspect {
                c.hide_library = Some(true);
                c.hide_properties = false;
            }
        }
        if props {
            let r = Rect::from_min_max(center.right_top(), body.max);
            let (bar, inner) = head(r, 36.);
            section(
                ui,
                bar,
                &self.icons,
                "sliders-horizontal",
                if doc.circuit.parts.is_empty() {
                    "绘图指南"
                } else {
                    "参数与结果"
                },
            );
            rail(ui, "circuit-inspector", inner, |ui| {
                c.inspector(ui, doc, &mut action)
            });
        }
        let mut sample = None;
        if c.hide_scope && !c.expanded || doc.circuit.parts.is_empty() {
            c.stream = None;
        }
        if !c.hide_scope || c.expanded {
            if doc.circuit.parts.is_empty() {
                template = starter_templates(ui, scope, &self.icons);
            } else {
                sample = c.show_scope(ui, scope, doc, &mut action, keys);
            }
        }
        if let Some((plot, info)) = probe_area {
            if let Some(row) = sample {
                c.canvas.probes(ui, plot, info, &doc.circuit, row);
            } else if info.width() > 154. {
                label(
                    &p,
                    info.left_center(),
                    Align2::LEFT_CENTER,
                    format!(
                        "{} 个元件    {} 条导线",
                        doc.circuit.parts.len(),
                        doc.circuit.wires.len()
                    ),
                    12.5,
                    MUTED,
                );
            }
        }
        if lib {
            line(&p, center.left_top(), center.left_bottom(), BORDER);
        }
        if props {
            line(&p, center.right_top(), center.right_bottom(), BORDER);
        }
        c.footer(ui, footer, doc, &self.icons, &self.error);
        self.record_edit(prev, ui.input(|i| i.pointer.primary_down()));
        if let Some(t) = template {
            self.use_template(t, ui.ctx());
        }
        if let Some(act) = action {
            self.dispatch(act, ui.ctx());
        }
    }
}

impl Panel {
    fn library(&mut self, ui: &mut Ui, r: Rect, icons: &Icons) {
        let (bar, inner) = head(r, 36.);
        section(ui, bar, icons, "layers", "元件库");
        rail(ui, "circuit-library", inner, |ui| {
            use Kind::*;
            for (name, group) in [
                ("电源与接线", &[Source, Junction][..]),
                ("功率器件", &[Mosfet, Igbt, Diode][..]),
                (
                    "无源元件",
                    &[Inductor, Resistor, Capacitor, Transformer][..],
                ),
                ("DAB 专用", &[Primary, Secondary, Sink][..]),
            ] {
                band(ui, name);
                for &kind in group {
                    let (r, hit) = ui.allocate_exact_size(
                        vec2(ui.available_width(), 35.),
                        Sense::click_and_drag(),
                    );
                    hit.dnd_set_drag_payload(kind);
                    let active = self.canvas.tool == Some(kind);
                    if hit.hovered() || active {
                        ui.painter().rect_filled(
                            r.shrink2(vec2(4., 1.)),
                            3,
                            if active { MINT } else { BG },
                        );
                    }
                    let at = r.left_center();
                    canvas::glyph(ui.painter(), at + vec2(31., 0.), kind);
                    let text = if kind == Transformer {
                        "工程变压器"
                    } else {
                        kind.name()
                    };
                    label(
                        ui.painter(),
                        at + vec2(60., 0.),
                        Align2::LEFT_CENTER,
                        text,
                        14.,
                        if active { TEAL } else { INK },
                    );
                    label(
                        ui.painter(),
                        r.right_center() - vec2(15., 0.),
                        Align2::RIGHT_CENTER,
                        kind.prefix(),
                        12.,
                        MUTED,
                    );
                    let tip = match kind {
                        Source => "电压源，DAB 使用工程输入电压",
                        Sink => "DAB 的恒压输出端",
                        Primary | Secondary => "理想全桥，50% 占空比，单移相控制",
                        Transformer => "直接使用本工程的绕组、匝比和窗口漏感",
                        Inductor | Resistor => {
                            "可在开关网络中连接，也可在 DAB 交流侧或 RLC 回路中串联"
                        }
                        Capacitor => "电容，初始电压为零",
                        Junction => "接线点可连接多条导线，拖到导线上可增加支路",
                        Mosfet => "MOSFET，带体二极管，可设置 PWM 和导通电阻",
                        Igbt => "IGBT，带反并联二极管，可设置 PWM 和导通电阻",
                        Diode => "二极管，可设置正向压降",
                    };
                    if hit
                        .on_hover_cursor(CursorIcon::Grab)
                        .on_hover_text(crate::i18n::tr(tip))
                        .clicked()
                    {
                        self.canvas.cancel();
                        if !active {
                            self.canvas.tool = Some(kind);
                        }
                    }
                }
            }
            hint(
                ui,
                "拖入元件，点击两个端口接线。用接线点创建分支，按 R 旋转元件。",
                MUTED,
            );
        });
    }

    fn inspector(&mut self, ui: &mut Ui, doc: &mut Project, action: &mut Option<Action>) {
        use Kind::*;
        let graph = &mut doc.circuit;
        if graph.parts.is_empty() {
            for (title, detail) in [
                (
                    "1    放置元件",
                    "从元件库拖入直流电源、开关和负载。点击元件修改参数，按 R 旋转。",
                ),
                (
                    "2    连接端口",
                    "依次点击两个橙色端口。将接线点拖到导线上可以引出支路。",
                ),
                (
                    "3    运行仿真",
                    "完成接线后点击「检查连线」，按 F5 运行。示波器会显示电流和电压波形。",
                ),
            ] {
                band(ui, title);
                hint(ui, detail, MUTED);
            }
            return;
        }
        let dab = graph.is_dab();
        let mna = graph.is_mna();
        let d = &mut doc.design;
        if let Some(part) = graph
            .parts
            .iter_mut()
            .find(|p| Some(p.id) == self.canvas.selected)
        {
            let heading = format!("{}    {}", part.label(), part.kind.name());
            band(ui, &heading);
            ui.push_id(part.id, |ui| {
                ui.set_width(ui.available_width());
                match part.kind {
                    Source if dab => input(ui, "输入电压", &mut d.vin, "V", 1.0..=1e6, 1.),
                    Source if mna => input(ui, "直流电压", &mut part.value, "V", -1e6..=1e6, 0.5),
                    Mosfet | Igbt => {
                        input(ui, "导通电阻", &mut part.value, "mΩ", 0.001..=1e9, 0.1);
                        let r = spot(ui, ui.available_width(), 32.);
                        let mut u = strip(ui, r, false);
                        u.label(crate::i18n::tr("驱动"));
                        u.selectable_value(&mut part.gate, Gate::High, crate::i18n::tr("正向 PWM"));
                        u.selectable_value(&mut part.gate, Gate::Low, crate::i18n::tr("互补"));
                        input(
                            ui,
                            "相位偏移",
                            &mut part.phase_deg,
                            "°",
                            -36000.0..=36000.,
                            1.,
                        );
                    }
                    Diode => input(ui, "正向压降", &mut part.value, "V", 0.0..=100., 0.01),
                    Junction => hint(ui, "连接到该点的导线属于同一电气节点。", MUTED),
                    Source => input(ui, "阶跃电压", &mut part.value, "V", 0.001..=1e6, 0.5),
                    Sink => input(ui, "输出电压", &mut d.vout, "V", 0.001..=1e6, 1.),
                    Inductor => input(
                        ui,
                        "电感",
                        &mut part.value,
                        "µH",
                        (if mna { 1e-6 } else { 0.0 })..=1e9,
                        0.01,
                    ),
                    Resistor => input(
                        ui,
                        "电阻",
                        &mut part.value,
                        "mΩ",
                        (if mna { 0.001 } else { 0.0 })..=1e9,
                        0.1,
                    ),
                    Capacitor => input(
                        ui,
                        "电容",
                        &mut part.value,
                        "µF",
                        (if mna { 1e-6 } else { 0.001 })..=1e9,
                        0.1,
                    ),
                    Transformer => {
                        row(ui, "绕组排列", &d.winding.sequence());
                        row(ui, "原边 / 副边", &format!("{} / {} 匝", d.np, d.ns));
                        let max = d.max_gap().max(0.);
                        input(ui, "层间距", &mut d.gap, "mm", 0.0..=max, 0.01);
                        let r = spot(ui, ui.available_width(), 38.);
                        let mut b = strip(ui, r, false);
                        if b.button(crate::i18n::tr("编辑绕组")).clicked() {
                            *action = Some(Winding);
                        }
                        if b.button(crate::i18n::tr("查看模型")).clicked() {
                            *action = Some(Model);
                        }
                    }
                    Primary | Secondary => {
                        row(ui, "占空比", "50 %");
                        row(ui, "开关模型", "理想开关");
                    }
                }
            });
        } else {
            band(ui, "元件属性");
            hint(
                ui,
                "选中元件编辑参数。拖入元件后，依次点击两个端口接线。",
                MUTED,
            );
        }
        if dab {
            band(ui, "DAB    单移相控制");
            let r = spot(ui, ui.available_width(), 40.);
            let mut u = strip(ui, r, false);
            u.selectable_value(&mut graph.manual_phase, false, crate::i18n::tr("目标功率"));
            u.selectable_value(&mut graph.manual_phase, true, crate::i18n::tr("指定移相角"));
            if graph.manual_phase {
                input(ui, "移相角", &mut graph.phase_deg, "°", -90.0..=90., 0.1);
            } else {
                input(ui, "目标功率", &mut d.kw, "kW", 0.001..=1e6, 0.1);
            }
            input(ui, "开关频率", &mut d.khz, "kHz", 0.001..=10000., 0.5);
            input(ui, "峰值限制", &mut d.limit, "A", 0.001..=1e6, 1.);
        } else if mna {
            let pwm = &mut graph.pwm;
            band(ui, "PWM 与瞬态仿真");
            input(
                ui,
                "开关频率",
                &mut pwm.frequency_khz,
                "kHz",
                0.001..=10000.,
                0.5,
            );
            input(ui, "占空比", &mut pwm.duty_pct, "%", 0.0..=100., 0.5);
            input(ui, "死区时间", &mut pwm.dead_ns, "ns", 0.0..=1e9, 1.);
            input(
                ui,
                "每周期步数",
                &mut pwm.steps_per_period,
                "步",
                40..=10000,
                1.,
            );
            input(
                ui,
                "仿真时长",
                &mut graph.duration_us,
                "µs",
                0.001..=1e9,
                1.,
            );
            let max_jitter = pwm.max_jitter_ns();
            input(
                ui,
                "周期抖动上限",
                &mut pwm.jitter_ns,
                "ns",
                0.0..=max_jitter,
                1.,
            );
            if pwm.jitter_ns > 0. {
                input(ui, "抖动种子", &mut pwm.jitter_seed, "", 0..=u32::MAX, 1.);
                hint(
                    ui,
                    "每周期偏差限制在设定值以内。各管共用时钟，死区保持固定。零表示关闭。",
                    MUTED,
                );
            }
            band(ui, "示波器通道");
            for (name, id) in [
                ("电流", &mut pwm.current),
                ("电压 1", &mut pwm.voltage1),
                ("电压 2", &mut pwm.voltage2),
            ] {
                let r = spot(ui, ui.available_width(), 31.);
                label(
                    ui.painter(),
                    r.left_center() + vec2(13., 0.),
                    Align2::LEFT_CENTER,
                    name,
                    13.5,
                    MUTED,
                );
                let mut u = strip(ui, r, true);
                let value = graph
                    .parts
                    .iter()
                    .find(|p| p.id == *id)
                    .map_or_else(|| "自动".to_owned(), |p| p.label());
                ComboBox::from_id_salt(("measure", name))
                    .selected_text(crate::i18n::tr(value))
                    .width(115.)
                    .show_ui(&mut u, |ui| {
                        ui.selectable_value(id, 0, crate::i18n::tr("自动"));
                        for p in graph.parts.iter().filter(|p| p.kind != Junction) {
                            ui.selectable_value(
                                id,
                                p.id,
                                crate::i18n::tr(format!("{}   {}", p.label(), p.kind.name())),
                            );
                        }
                    });
            }
            band(ui, "开关与母排寄生参数");
            input(ui, "开关 Coss", &mut pwm.coss_pf, "pF", 0.0..=1e6, 1.);
            input(ui, "母排电感", &mut pwm.bus_nh, "nH", 0.0..=1e6, 1.);
            input(ui, "母排电阻", &mut pwm.bus_mohm, "mΩ", 0.0..=1e6, 1.);
            row(ui, "最大步长", &format!("{:.3} ns", pwm.max_step_s() * 1e9));
            hint(
                ui,
                "零表示关闭。每只功率开关并联相同的固定电容，母排电感和电阻串联在首个直流源正端。",
                MUTED,
            );
        } else {
            band(ui, "阶跃响应");
            input(
                ui,
                "仿真时长",
                &mut graph.duration_us,
                "µs",
                0.001..=1e9,
                1.,
            );
            row(ui, "初始电流", "0 A");
            row(ui, "初始电容电压", "0 V");
        }
        band(
            ui,
            if self.stream.is_some() {
                "首段仿真    ·    原始波形"
            } else if doc.measurement.is_some() {
                "仿真结果    ·    原始波形"
            } else if mna {
                "全程测量"
            } else {
                "仿真结果"
            },
        );
        if let Some(o) = self.run.current(doc) {
            let (k, v) = if let Some(w) = o.pout_w {
                ("输出功率", format!("{:.3} kW", w * 0.001))
            } else {
                ("电流峰值", format!("{:.3} A", o.peak_a))
            };
            let r = spot(ui, ui.available_width(), 47.);
            label(
                ui.painter(),
                r.left_center() + vec2(13., 0.),
                Align2::LEFT_CENTER,
                k,
                14.,
                INK,
            );
            label(
                ui.painter(),
                r.right_center() - vec2(14., 0.),
                Align2::RIGHT_CENTER,
                v,
                20.,
                if o.status == "PEAK_LIMIT" { WARN } else { TEAL },
            );
            if dab {
                let margin = doc.design.limit - o.peak_a;
                let (desc, color, bg) = if margin < 0. {
                    ("原边峰值超限", WARN, rgb(0xffeee3))
                } else {
                    ("原边峰值裕量", TEAL, MINT)
                };
                let r = spot(ui, ui.available_width(), 32.).shrink2(vec2(10., 1.));
                ui.painter().rect_filled(r, 4, bg);
                label(
                    ui.painter(),
                    r.left_center() + vec2(7., 0.),
                    Align2::LEFT_CENTER,
                    desc,
                    13.5,
                    color,
                );
                label(
                    ui.painter(),
                    r.right_center() - vec2(7., 0.),
                    Align2::RIGHT_CENTER,
                    format!("{:.2} A", margin.abs()),
                    14.,
                    color,
                );
            }
            if dab && doc.circuit.manual_phase {
                if let Some(power) = o.pout_w {
                    if power >= 0. {
                        row(
                            ui,
                            &format!("相对 {} kW", doc.design.kw),
                            &format!("{:+.3} kW", power * 0.001 - doc.design.kw),
                        );
                    } else {
                        row(ui, "功率方向", "副边 → 原边");
                    }
                }
            } else if let Some(phase) = o.phase_deg {
                row(ui, "移相角", &format!("{phase:.3} °"));
            }
            if dab {
                row(ui, "电流峰值", &format!("{:.3} A", o.peak_a));
            }
            row(ui, "电流有效值", &format!("{:.3} A", o.rms_a));
            if let Some(l) = o.leakage_uh {
                row(ui, "FEM 漏感", &format!("{l:.4} µH"));
            }
            if mna && doc.circuit.parts.iter().any(|p| p.kind.is_switch()) {
                let khz = doc.circuit.pwm.frequency_khz;
                let probes = o.channels.as_ref().map(|ch| {
                    ch.each_ref()
                        .map(|s| s.split_whitespace().next().unwrap_or(""))
                });
                let [i, _, v] = probes.unwrap_or(["I", "V1", "V2"]);
                let jitter = doc.circuit.pwm.jitter_ns > 0.;
                if jitter {
                    band(ui, &format!("末段测量    ·    {:.3} µs", 1000. / khz));
                } else {
                    band(ui, &format!("末周期测量    ·    {:.3} µs", 1000. / khz));
                }
                if let Some(m) = super::period::measure(&o.trace, khz) {
                    row(
                        ui,
                        &format!("{i} 有效值"),
                        &format!("{:.3} A", m.current_rms_a),
                    );
                    row(
                        ui,
                        &format!("{v} 平均电压"),
                        &format!("{:.3} V", m.voltage_mean_v),
                    );
                    row(
                        ui,
                        &format!("{v} 电压峰峰值"),
                        &format!("{:.3} V", m.voltage_pp_v),
                    );
                    if let Some(previous) = super::period::previous(&o.trace, khz) {
                        let change = m.voltage_mean_v - previous.voltage_mean_v;
                        row(
                            ui,
                            if jitter {
                                "均压较上一段"
                            } else {
                                "均压较上周期"
                            },
                            &format!("{change:+.4} V"),
                        );
                    }
                    hint(
                        ui,
                        if jitter {
                            "抖动已启用，按标称周期长度积分。"
                        } else {
                            "按末周期波形积分，尚未判定稳态。"
                        },
                        MUTED,
                    );
                } else {
                    hint(ui, "仿真时长不足一个周期，请延长后复算。", MUTED);
                }
            }
            if let Some(n) = o.steps {
                row(ui, "全程积分步数", &n.to_string());
            }
            if !mna {
                row(ui, "总串联电感", &format!("{:.4} µH", o.series_uh));
                row(ui, "总串联电阻", &format!("{:.3} mΩ", o.resistance_mohm));
            }
            if let (Some(pin), Some(pout)) = (o.pin_w, o.pout_w) {
                row(
                    ui,
                    "串联电阻损耗",
                    &format!("{:.2} W", (pin - pout).max(0.)),
                );
            }
            if !dab {
                if let Some(last) = o.trace.last() {
                    row(
                        ui,
                        if mna {
                            "电压 2 末值"
                        } else {
                            "电容末端电压"
                        },
                        &format!("{:.3} V", last[3]),
                    );
                }
            }
            self.noise.inspector(ui, doc.measurement);
        } else {
            hint(ui, self.status(doc).0.as_str(), MUTED);
        }
        band(ui, "模型范围");
        if doc.uses_transformer() && doc.independent_dab() {
            hint(
                ui,
                if dab && doc.circuit.manual_phase {
                    "磁件页与铜损页使用目标功率参考工况，不包含指定移相角和外接阻抗。"
                } else if dab {
                    "交流铜损页的 DAB 谐波计入外接阻抗。磁件页参考波形仅使用漏感。"
                } else {
                    "工程变压器提供匝比与漏感。磁件页的 DAB 工况独立计算。"
                },
                BLUE,
            );
        }
        hint(
            ui,
            if mna {
                "按 PWM 边沿分步，采用分段线性开关模型。未建模非线性结电容、反向恢复和栅极驱动。"
            } else if dab {
                "理想双全桥，参数折算至原边。漏感由当前绕组的静磁场求得。未计入交流铜损、铁损和开关损耗。"
            } else {
                "单一串联回路，电容电压为所有串联电容的电压之和。有效值取所选仿真时段。"
            },
            MUTED,
        );
    }
}

impl Panel {
    fn status(&self, doc: &Project) -> (String, Color32) {
        let r = &self.run;
        let graph = &doc.circuit;
        if graph.parts.is_empty() {
            return ("等待添加元件，或从电路模板开始".into(), BLUE);
        }
        if r.submitted.is_none() && graph.wires.is_empty() {
            let prompt = if !graph.parts.iter().any(|p| p.kind == Kind::Source) {
                "添加直流电源后，点击两个橙色端口接线"
            } else if graph.parts.len() == 1 {
                "继续添加负载，点击两个橙色端口接线"
            } else {
                "依次点击两个橙色端口，或从一个端口拖到另一个端口"
            };
            return (prompt.into(), BLUE);
        }
        if let Err(e) = doc.circuit.check() {
            return (e, if r.submitted.is_none() { BLUE } else { WARN });
        }
        if r.submitted.is_none() {
            return ("连线检查通过，按 F5 运行仿真".into(), TEAL);
        }
        if !r.matches(doc) {
            return ("电路或工程参数已修改，按 F5 重新仿真".into(), BLUE);
        }
        if self.running() {
            return (format!("正在仿真    ·    {}", r.message), BLUE);
        }
        if let Some(o) = r.result.as_ref() {
            let col = if o.status == "PEAK_LIMIT" { WARN } else { TEAL };
            (
                format!(
                    "{}    ·    {:.2} ms    ·    {} 个采样点",
                    r.message,
                    r.time.as_secs_f64() * 1e3,
                    o.trace.len()
                ),
                col,
            )
        } else {
            (r.message.clone(), WARN)
        }
    }
    fn footer(&mut self, ui: &mut Ui, r: Rect, doc: &Project, icons: &Icons, error: &str) {
        let (mut text, mut color) = self.status(doc);
        if !error.is_empty() {
            text = error.to_string();
            color = WARN;
        } else if let Some(k) = self.canvas.tool {
            text = format!("单击画布放置{}    ·    Esc 退出", k.name());
            color = BLUE;
        } else if let Some((msg, at)) = &self.notice {
            if let Some(t) = Duration::from_secs(3).checked_sub(at.elapsed()) {
                text = msg.clone();
                ui.ctx().request_repaint_after(t);
            }
        }
        let p = ui.painter_at(r);
        let current_run = self.run.matches(doc);
        let highlight = current_run
            && self
                .run
                .finished
                .is_some_and(|at| at.elapsed() < Duration::from_millis(850));
        let bg = if color == WARN {
            rgb(0xfff2e7)
        } else if highlight {
            MINT
        } else {
            BAR
        };
        p.rect_filled(r, 0, bg);
        line(&p, r.left_top(), r.right_top(), BORDER);
        if highlight {
            ui.ctx().request_repaint_after(Duration::from_millis(60));
        }
        if self.running() {
            ui.ctx().request_repaint_after(Duration::from_millis(30));
            Spinner::new().color(TEAL).paint_at(
                ui,
                Rect::from_center_size(r.left_center() + vec2(17., 0.), Vec2::splat(15.)),
            );
        } else {
            icons.draw(
                &p,
                r.left_center() + vec2(17., 0.),
                if color == WARN {
                    "circle-alert"
                } else if color == BLUE {
                    "info"
                } else {
                    "circle-check"
                },
                16.,
                color,
            );
        }
        let shortened = Rect::from_min_max(r.min, r.max - vec2(190., 0.));
        let show_mode = current_run
            && !highlight
            && error.is_empty()
            && self.canvas.tool.is_none()
            && self
                .notice
                .as_ref()
                .is_none_or(|(_, t)| t.elapsed() >= Duration::from_secs(3));
        label(
            &p.with_clip_rect(shortened),
            r.left_center() + vec2(33., 0.),
            Align2::LEFT_CENTER,
            if self.stream.is_some() && show_mode {
                "连续仿真    ·    窗口 CSV 保存当前显示的样本，右栏统计和顶部导出保留首段结果"
                    .to_owned()
            } else if self.fft && show_mode {
                "频谱分析    ·    使用本次仿真的完整记录".to_owned()
            } else if current_run {
                format!("仿真 #{:03}    ·    {text}", self.run.number)
            } else {
                text.clone()
            },
            13.,
            color,
        );
        ui.interact(shortened, ui.id().with("circuit-state"), Sense::hover())
            .on_hover_text(crate::i18n::tr(text));
        label(
            &p,
            r.right_center() - vec2(15., 0.),
            Align2::RIGHT_CENTER,
            if doc.circuit.parts.is_empty() {
                "空白原理图"
            } else if doc.circuit.is_mna() {
                "MNA    ·    开关瞬态"
            } else if doc.circuit.is_dab() {
                "DAB    ·    单移相稳态"
            } else {
                "RLC    ·    零初值阶跃"
            },
            13.,
            MUTED,
        );
    }

    fn show_scope(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        doc: &mut Project,
        action: &mut Option<Action>,
        keys: bool,
    ) -> Option<[f64; 4]> {
        let (bar, rect) = head(area, 37.);
        let p = ui.painter_at(area);
        p.rect_filled(bar, 0, BG);
        line(&p, bar.left_top(), bar.right_top(), BORDER);
        line(&p, bar.left_bottom(), bar.right_bottom(), BORDER);
        if !self.expanded {
            p.rect_filled(
                Rect::from_center_size(bar.center_top() + vec2(0., 1.5), vec2(38., 3.)),
                1,
                MUTED.gamma_multiply(0.42),
            );
        }
        let mut tabs = strip(ui, bar, false);
        tabs.spacing_mut().item_spacing.x = 3.;
        tabs.spacing_mut().button_padding.x = 5.;
        let output = self.run.current(doc);
        if self
            .stream
            .as_ref()
            .is_some_and(|stream| output.is_none() || stream.settings != doc.measurement)
        {
            self.stream = None;
        }
        if let Some(o) = output {
            self.noise.sync(o, doc.measurement);
        }
        let single = !self.timeline && !self.fft && self.stream.is_none();
        if tabs
            .selectable_label(single, crate::i18n::tr("示波器"))
            .on_hover_text(crate::i18n::tr("回放本次仿真，支持缩放和双游标"))
            .clicked()
        {
            self.timeline = false;
            self.fft = false;
            self.stream = None;
        }
        if doc.circuit.is_mna()
            && tabs
                .add_enabled(
                    output.is_some(),
                    Button::selectable(self.stream.is_some(), crate::i18n::tr("连续")),
                )
                .on_hover_text(crate::i18n::tr(
                    "从启动开始连续求解，保留电路状态与采样时钟。离开本页停止采集。",
                ))
                .clicked()
            && self.stream.is_none()
        {
            self.timeline = false;
            self.fft = false;
            self.stream = Some(live::Live::start(doc, ui.ctx()));
        }
        if tabs
            .add_enabled(
                output.is_some(),
                Button::selectable(self.fft, crate::i18n::tr("频谱")),
            )
            .on_hover_text(crate::i18n::tr(
                "对本次仿真的完整记录做 FFT。离开连续模式会停止采集。",
            ))
            .clicked()
        {
            self.fft = true;
            self.timeline = false;
            self.stream = None;
        }
        if tabs
            .selectable_label(self.timeline, crate::i18n::tr("仿真过程"))
            .clicked()
        {
            self.timeline = true;
            self.fft = false;
            self.stream = None;
        }
        let compact = bar.width() < 830.;
        if output.is_some() && !self.timeline && doc.measurement.is_some() {
            if !compact {
                self.noise.modes(&mut tabs);
            }
        } else if bar.width() > 975. || (bar.width() > 665. && (output.is_none() || self.timeline))
        {
            let (status, color) = self.status(doc);
            let label_text = if output.is_some_and(|o| o.status == "PEAK_LIMIT") {
                format!(
                    "原边峰值超限   ·   {:.2} ms",
                    self.run.time.as_secs_f64() * 1e3
                )
            } else if self.run.result.is_some() && output.is_some() {
                format!(
                    "#{:03}   求解 {:.2} ms",
                    self.run.number,
                    self.run.time.as_secs_f64() * 1e3
                )
            } else if self.running() {
                status
            } else {
                "待仿真".into()
            };
            tabs.colored_label(color, crate::i18n::tr(label_text));
        }
        let mut right = strip(ui, bar, true);
        if right
            .button(crate::i18n::tr(if self.expanded {
                "还原"
            } else {
                "展开"
            }))
            .clicked()
        {
            self.expanded = !self.expanded;
        }
        if let (Some(stream), Some(o)) = (&mut self.stream, output) {
            if right
                .add_enabled(
                    stream.can_export(self.noise.signal(o).source),
                    Button::new(crate::i18n::tr("窗口 CSV")),
                )
                .on_hover_text(crate::i18n::tr(
                    "定格并导出当前窗口的已采样数据，使用绝对仿真时间",
                ))
                .clicked()
            {
                stream.paused = true;
                *action = Some(LiveCsv);
            }
        } else if !self.fft && bar.width() >= 580. {
            let paired = self.noise.ready(doc.measurement) && !self.timeline;
            let desc = if paired { "含噪 CSV" } else { "波形 CSV" };
            if right
                .add_enabled(output.is_some(), Button::new(crate::i18n::tr(desc)))
                .on_hover_text(crate::i18n::tr(if paired {
                    "导出同一时间轴上的干净采样、合成测量和参数。原始波形可从顶部导出。"
                } else {
                    "导出求解器原始波形"
                }))
                .clicked()
            {
                *action = Some(if paired { MeasurementCsv } else { CircuitCsv });
            }
        }
        if let Some(o) = output.filter(|_| !self.timeline) {
            if self
                .noise
                .menu(&mut right, o, &mut doc.measurement, compact)
            {
                self.playback.restart(true);
                self.scope = Default::default();
                self.spectrum.invalidate();
                if self.stream.is_some() {
                    self.stream = Some(live::Live::start(doc, ui.ctx()));
                }
            }
        }
        if self.timeline && self.run.matches(doc) && !self.run.stages.is_empty() {
            let run = &self.run;
            let elapsed = run.elapsed();
            let total = elapsed.as_secs_f32().max(1e-9);
            rail(ui, "circuit-progress", rect, |ui| {
                for (i, (name, at)) in run.stages.iter().enumerate() {
                    let end = run.stages.get(i + 1).map_or(elapsed, |(_, t)| *t);
                    let millis = (end - *at).as_secs_f64() * 1e3;
                    let r = spot(ui, ui.available_width(), 35.);
                    let p = ui.painter();
                    label(
                        p,
                        r.left_center() + vec2(18., 0.),
                        Align2::LEFT_CENTER,
                        format!("{:02}     {}", i + 1, name),
                        13.5,
                        INK,
                    );
                    let bg = Rect::from_min_max(
                        r.left_center() + vec2(168., -4.),
                        r.right_center() - vec2(120., -4.),
                    );
                    p.rect_filled(bg, 2, BAR);
                    let w = (bg.width() * (end - *at).as_secs_f32() / total).max(2.);
                    p.rect_filled(
                        Rect::from_min_size(bg.min, vec2(w, bg.height())),
                        2,
                        if i % 2 == 0 { TEAL } else { BLUE },
                    );
                    label(
                        p,
                        r.right_center() - vec2(16., 0.),
                        Align2::RIGHT_CENTER,
                        format!("{millis:.3} ms"),
                        13.,
                        MUTED,
                    );
                }
                let (status, color) = self.status(doc);
                hint(ui, &status, color);
            });
        } else if let Some(o) = output {
            let controls = Rect::from_min_max(
                pos2(tabs.min_rect().right() + 10., bar.top() + 4.),
                pos2(right.min_rect().left() - 8., bar.bottom() - 4.),
            );
            if self.fft {
                self.spectrum.show(ui, rect, self.noise.signal(o), action);
                return None;
            }
            if let Some(stream) = &mut self.stream {
                stream.controls(ui, controls, keys, self.noise.signal(o));
                return stream.view(ui, rect, o, self.noise.signal(o), &mut self.scope);
            }
            if self.playback.controls(ui, controls, keys) {
                self.scope.reset_view();
            }
            return self
                .scope
                .show(ui, rect, o, self.noise.signal(o), &mut self.playback);
        } else {
            let (msg, col) = self.status(doc);
            let mut child = ui.new_child(
                UiBuilder::new()
                    .max_rect(rect.shrink(20.))
                    .layout(Layout::centered_and_justified(Direction::TopDown)),
            );
            child.add(Label::new(RichText::new(crate::i18n::tr(msg)).color(col)).wrap());
        }
        None
    }
}

#[cfg(test)]
mod tests;
