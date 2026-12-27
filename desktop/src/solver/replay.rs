//! The playback clock only advances through observed mesh and accepted field events.
//! All frames in a run share a single topology and a common colour scale.
use super::*;
use crate::plots::flux_color;
use serde::Serialize;
use wl_studio::{core_fem::FrameMesh, winding::Side, Outcome};

#[derive(Default, Serialize)]
pub(super) struct Recording {
    windows: Vec<WindowMesh>,
    window_ms: Vec<f64>,
    topology: Option<FrameMesh>,
    fields: Vec<FieldFrame>,
    field_ms: Vec<f64>,
    pub metrics: Option<Metrics>,
    #[serde(skip)]
    peak: f32,
    #[serde(skip)]
    delta: f32,
}

#[derive(Serialize)]
pub(super) struct Metrics {
    pub leakage_uh: f64,
    pub coarse_uh: f64,
    pub peak_a: Option<f64>,
    pub status: &'static str,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    Window(usize),
    Core,
    Field(usize),
}

impl Recording {
    pub fn add_mesh(&mut self, mesh: WindowMesh, at: Duration) {
        self.window_ms.push(at.as_secs_f64() * 1000.);
        self.windows.push(mesh);
    }
    pub fn add_field(&mut self, mut frame: FieldFrame, at: Duration) {
        if let Some(topology) = frame.mesh.take() {
            self.topology = Some(topology);
        }
        if let Some(mesh) = &self.topology {
            for (i, &b) in frame.magnitude_mt.iter().enumerate() {
                if !mesh.air[i] {
                    self.peak = self.peak.max(b);
                    if let Some(initial) = self.fields.first() {
                        self.delta = self.delta.max((b - initial.magnitude_mt[i]).abs());
                    }
                }
            }
        }
        self.field_ms.push(at.as_secs_f64() * 1000.);
        self.fields.push(frame);
    }
    pub fn set_metrics(&mut self, fem: &Outcome) {
        self.metrics = Some(Metrics {
            leakage_uh: fem.leakage_uh,
            coarse_uh: fem.coarse_uh,
            peak_a: fem.peak_a,
            status: fem.status,
        });
    }
    pub fn bytes(&self) -> usize {
        let axes = self
            .windows
            .iter()
            .map(|m| (m.x_mm.len() + m.y_mm.len()) * 8)
            .sum::<usize>();
        let topology = self.topology.as_ref().map_or(0, |t| {
            t.points_mm.len() * 16 + t.cells.len() * std::mem::size_of::<[usize; 3]>() + t.air.len()
        });
        axes + topology
            + self
                .fields
                .iter()
                .map(|f| f.magnitude_mt.len() * 4)
                .sum::<usize>()
    }
    pub fn len(&self) -> usize {
        self.windows.len() + usize::from(self.topology.is_some()) + self.fields.len()
    }
    pub fn tolerance(&self) -> Option<f64> {
        self.fields.first().map(|f| f.tolerance_a)
    }
    fn page(&self, index: usize) -> Option<Page> {
        if index >= self.len() {
            None
        } else if index < self.windows.len() {
            Some(Page::Window(index))
        } else if index == self.windows.len() {
            Some(Page::Core)
        } else {
            Some(Page::Field(index - self.windows.len() - 1))
        }
    }
    fn caption(&self, index: usize) -> String {
        match self.page(index) {
            Some(Page::Window(i)) => if self.windows[i].fine {
                "窗口细网格"
            } else {
                "窗口粗网格"
            }
            .to_owned(),
            Some(Page::Core) => "磁芯网格".into(),
            Some(Page::Field(0)) => "磁场初值".into(),
            Some(Page::Field(i)) => format!("Newton  {i}"),
            None => "等待网格".into(),
        }
    }
}

pub(super) struct Player {
    pub index: usize,
    next: Option<Instant>,
    speed: f32,
    wire: bool,
    pub change: bool,
    zoom: f32,
    pan: Vec2,
    follow: bool,
}
impl Default for Player {
    fn default() -> Self {
        Self {
            index: 0,
            next: None,
            speed: 1.,
            wire: false,
            change: false,
            zoom: 1.,
            pan: Vec2::ZERO,
            follow: true,
        }
    }
}

impl Player {
    pub fn select(&mut self, index: usize) {
        self.next = None;
        self.follow = false;
        self.index = index;
    }
    pub fn field_index(&self, data: &Recording) -> Option<usize> {
        if let Some(Page::Field(i)) = data.page(self.index) {
            Some(i)
        } else {
            None
        }
    }
    pub fn select_field(&mut self, data: &Recording, step: usize) {
        if step < data.fields.len() {
            self.select(data.windows.len() + 1 + step);
        }
    }
    pub fn watch(&mut self, data: &Recording, play: bool) {
        *self = Self::default();
        if play && data.len() > 1 {
            self.toggle(data.len());
        } else {
            self.index = data.len().saturating_sub(1);
        }
    }
    fn interval(&self) -> Duration {
        Duration::from_secs_f32(0.84 / self.speed)
    }
    fn toggle(&mut self, n: usize) {
        if self.next.take().is_none() && n > 1 {
            if self.index + 1 >= n {
                self.index = 0;
            }
            self.follow = false;
            self.next = Some(Instant::now() + self.interval());
        }
    }
    pub fn advance(&mut self, ctx: &Context, data: &Recording, keyboard: bool) {
        let n = data.len();
        if n == 0 {
            return;
        }
        if self.follow {
            self.index = n - 1;
        }
        self.index = self.index.min(n - 1);
        if keyboard {
            if ctx.input(|i| i.key_pressed(Key::Space)) {
                self.toggle(n);
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowLeft)) {
                self.select(self.index.saturating_sub(1));
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowRight)) {
                self.select((self.index + 1).min(n - 1));
            }
        }
        if let Some(at) = self.next {
            let now = Instant::now();
            if at <= now {
                self.index = (self.index + 1).min(n - 1);
                self.next = (self.index + 1 < n).then(|| now + self.interval());
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(at - now);
            }
        }
    }
    fn controls(&mut self, ui: &mut Ui, area: Rect, data: &Recording, icons: &Icons) {
        let n = data.len();
        let p = ui.painter_at(area);
        p.rect_filled(area, 0, WHITE);
        line(&p, area.left_top(), area.right_top(), BORDER);
        let wide = area.width() > 580.;
        let a = area.shrink2(vec2(16., 10.));
        let y = a.top() + 15.;
        let start = pos2(a.left() + 21., y);
        let play = Rect::from_center_size(start, vec2(42., 28.));
        let hit = ui
            .interact(play, ui.id().with("replay-play"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(crate::i18n::tr("播放或暂停回放    空格"));
        if hit.clicked() {
            self.toggle(n);
            ui.ctx().request_repaint();
        }
        p.rect_filled(play, 4, if hit.hovered() { rgb(0x006459) } else { TEAL });
        if self.next.is_some() {
            for x in [-3., 3.] {
                p.rect_filled(
                    Rect::from_center_size(start + vec2(x, 0.), vec2(3., 12.)),
                    1,
                    WHITE,
                );
            }
        } else {
            icons.draw(&p, start, "play", 17., WHITE);
        }
        for (i, (icon, hint)) in [
            ("chevron-left", "上一帧    ←"),
            ("chevron-right", "下一帧    →"),
        ]
        .into_iter()
        .enumerate()
        {
            let center = start + vec2(40. + 30. * i as f32, 0.);
            let rect = Rect::from_center_size(center, vec2(26., 26.));
            let hit = ui
                .interact(rect, ui.id().with(("step", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(crate::i18n::tr(hint));
            if hit.hovered() {
                p.rect_filled(rect, 4, MINT);
            }
            icons.draw(&p, center, icon, 17., INK);
            if hit.clicked() {
                self.select(if i == 0 {
                    self.index.saturating_sub(1)
                } else {
                    (self.index + 1).min(n - 1)
                });
            }
        }
        label(
            &p,
            pos2(a.left() + 116., y),
            Align2::LEFT_CENTER,
            format!("{} / {}    {}", self.index + 1, n, data.caption(self.index)),
            14.,
            INK,
        );
        let mut speed = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_min_size(
                    pos2(a.right() - 180., y - 15.),
                    vec2(180., 30.),
                ))
                .layout(Layout::right_to_left(Align::Center)),
        );
        for value in [2., 1., 0.5] {
            if speed
                .selectable_label(self.speed == value, format!("{value}×"))
                .on_hover_text(crate::i18n::tr("回放速度，不改变求解耗时"))
                .clicked()
            {
                self.speed = value;
            }
        }
        if wide {
            speed.label(RichText::new(crate::i18n::tr("回放速度")).color(MUTED));
        }
        let track = Rect::from_min_max(a.min + vec2(16., 39.), a.max - vec2(16., 21.));
        let at = |i: usize| {
            pos2(
                lerp(track.x_range(), i as f32 / (n - 1).max(1) as f32),
                track.center().y,
            )
        };
        let scrub = ui
            .interact(
                track.expand2(vec2(10., 5.)),
                ui.id().with("seek"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if let Some(pt) = scrub.interact_pointer_pos() {
            let i = remap_clamp(pt.x, track.x_range(), 0.0..=(n - 1) as f32).round() as usize;
            self.select(i);
        }
        p.line_segment([at(0), at(n - 1)], (3., BORDER));
        p.line_segment([at(0), at(self.index)], (3., TEAL));
        for i in 0..n {
            let pt = at(i);
            let selected = i == self.index;
            let c = if i <= self.index { TEAL } else { rgb(0xa9bdca) };
            p.circle_filled(pt, if selected { 6. } else { 4. }, c);
            if selected {
                p.circle_filled(pt, 2.6, WHITE);
            }
            let first_field = data.windows.len() + 1;
            let text = match data.page(i) {
                Some(Page::Window(0)) => "粗网格".to_owned(),
                Some(Page::Window(_)) => "细网格".to_owned(),
                Some(Page::Core) => "磁芯".to_owned(),
                Some(Page::Field(0)) => "初值".to_owned(),
                Some(Page::Field(k)) => format!("{k}"),
                None => String::new(),
            };
            let spacing = track.width() / (n - 1).max(1) as f32;
            if spacing > 48.
                || (i >= first_field && spacing > 28. && i != first_field)
                || (spacing <= 28. && selected)
            {
                label(
                    &p,
                    pt + vec2(0., 18.),
                    Align2::CENTER_CENTER,
                    text,
                    12.,
                    if selected { TEAL } else { MUTED },
                );
            }
        }
    }
    pub fn draw(&mut self, ui: &mut Ui, area: Rect, report: &Report, icons: &Icons) {
        let data = &report.recording;
        let bar = Rect::from_min_size(area.min, vec2(area.width(), 46.));
        let p = ui.painter_at(area);
        p.rect_filled(area, 0, rgb(0xf7fafc));
        p.rect_filled(bar, 0, WHITE);
        line(&p, bar.left_bottom(), bar.right_bottom(), BORDER);
        let mut tools = ui.new_child(
            UiBuilder::new()
                .max_rect(bar.shrink2(vec2(10., 6.)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        tools.spacing_mut().item_spacing.x = 4.;
        for (i, name) in ["粗网格", "细网格", "磁芯网格", "磁场迭代"]
            .into_iter()
            .enumerate()
        {
            let active = if i == 3 {
                self.index >= 3
            } else {
                self.index == i
            };
            if tools
                .add_enabled(
                    i < data.len(),
                    Button::selectable(active && i < data.len(), crate::i18n::tr(name)),
                )
                .clicked()
            {
                self.select(if i == 3 { data.len() - 1 } else { i });
                self.reset_camera();
            }
        }
        let mut toggles = ui.new_child(
            UiBuilder::new()
                .max_rect(bar.shrink2(vec2(9., 5.)))
                .layout(Layout::right_to_left(Align::Center)),
        );
        toggles.spacing_mut().item_spacing.x = 3.;
        if icons.tool(&mut toggles, "focus", "适应窗口，或双击画布", false) {
            self.reset_camera();
        }
        if area.width() > 570. {
            if icons.tool(&mut toggles, "zoom-in", "放大", false) {
                self.zoom_by(1.25, Vec2::ZERO);
            }
            if icons.tool(&mut toggles, "zoom-out", "缩小", false) {
                self.zoom_by(0.8, Vec2::ZERO);
            }
        }
        let Some(_) = data.page(self.index) else {
            let message = if report.state == State::Running {
                "等待求解器生成网格"
            } else {
                "没有可回放的网格"
            };
            crate::plots::empty(&p, area, message);
            return;
        };
        let bottom = Rect::from_min_max(area.left_bottom() - vec2(0., 96.), area.max);
        self.controls(ui, bottom, data, icons);
        let canvas = Rect::from_min_max(bar.left_bottom(), bottom.right_top());
        let field = self.field_index(data);
        if field.is_some() {
            toggles.checkbox(&mut self.wire, crate::i18n::tr("网格"));
            toggles
                .checkbox(&mut self.change, crate::i18n::tr("相对初值"))
                .on_hover_text(crate::i18n::tr(
                    "显示各单元的 |B| 相对初值的变化量，单位 mT",
                ));
        }
        let surface = canvas.shrink2(vec2(12., 39.));
        let response = ui
            .interact(
                surface,
                ui.id().with("field-camera"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::Grab);
        if response.double_clicked() {
            self.reset_camera();
        }
        if response.dragged() {
            self.pan += response.drag_delta();
        }
        let hover = response.hover_pos();
        if let Some(pt) = hover {
            let dy = ui.input(|x| x.smooth_scroll_delta.y);
            if dy != 0. {
                self.zoom_by((dy * 0.005).exp(), pt - surface.center());
            }
        }
        let max_shift = surface.size() * (self.zoom - 1.) * 0.5;
        self.pan = self.pan.clamp(-max_shift, max_shift);
        let p = ui.painter_at(surface);
        let (title, caption) = match data.page(self.index).unwrap() {
            Page::Window(i) => self.window(&p, surface, report, i, hover),
            Page::Core | Page::Field(_) => self.core(&p, surface, data, field, hover),
        };
        let p = ui.painter_at(canvas);
        label(
            &p,
            canvas.center_top() + vec2(0., 20.),
            Align2::CENTER_CENTER,
            title,
            13.5,
            INK,
        );
        label(
            &p,
            canvas.center_bottom() - vec2(0., 19.),
            Align2::CENTER_CENTER,
            caption,
            12.5,
            MUTED,
        );
    }
    fn reset_camera(&mut self) {
        self.zoom = 1.;
        self.pan = Vec2::ZERO;
    }
    fn zoom_by(&mut self, factor: f32, offset: Vec2) {
        let z = (self.zoom * factor).clamp(1., 16.);
        self.pan = (self.pan - offset) * (z / self.zoom) + offset;
        self.zoom = z;
    }
    fn fit(&self, area: Rect, size: Vec2) -> Rect {
        let s = (area.width() / size.x).min(area.height() / size.y);
        let extent = size * (self.zoom * s);
        let limit = (extent - area.size()).max(Vec2::ZERO) * 0.5;
        Rect::from_center_size(area.center() + self.pan.clamp(-limit, limit), extent)
    }

    fn window(
        &self,
        p: &Painter,
        area: Rect,
        report: &Report,
        index: usize,
        hover: Option<Pos2>,
    ) -> (String, String) {
        let data = &report.recording;
        let d = report.inputs.1;
        let grid = &data.windows[index];
        let wh = vec2(d.height as f32, d.width as f32);
        let mut viewport = area.shrink2(vec2(20., 8.));
        let compare = self.zoom == 1.
            && data.windows.len() == 2
            && viewport.height() > 300.
            && self.fit(viewport, wh).height() < viewport.height() * 0.63;
        let inset_height = (viewport.height() * 0.33).min(169.);
        if compare {
            viewport.max.y -= inset_height + 51.;
        }
        let frame = self.fit(viewport, wh);
        let caption = Self::window_grid(p, frame, grid, d, hover);
        if compare {
            let width = (viewport.width() - 20.) * 0.5;
            let size = vec2(width, inset_height);
            let k = frame.width() / wh.x;
            let focus = hover.filter(|pt| frame.contains(*pt)).unwrap_or_else(|| {
                let edge = d.layers()[0].1;
                frame.min
                    + vec2(
                        (d.stack().start(d.height) as f32 + 2.) * k,
                        (edge.offset + edge.thickness + d.gap * 0.5) as f32 * k,
                    )
            });
            let factor = (width / (k * d.mesh as f32 * 24.))
                .clamp(2.5, 12.)
                .max(size.y / (frame.height() * 0.98));
            let half = size / (2. * factor);
            let center = focus.clamp(frame.min + half, frame.max - half);
            let target = Rect::from_center_size(center, 2. * half);
            p.rect_stroke(target.expand(1.), 0, (3., WHITE), StrokeKind::Outside);
            p.rect_stroke(target, 0, (2., TEAL), StrokeKind::Outside);
            let caption_y = viewport.bottom() + 12.;
            let text = if let Some(m) = &data.metrics {
                format!("局部对照   ×{factor:.1}     ·     漏感变化  {:+.3}%     ·     移动光标选择区域",100.*(m.leakage_uh-m.coarse_uh)/m.coarse_uh)
            } else {
                format!("局部对照   ×{factor:.1}     ·     移动光标选择区域")
            };
            label(
                p,
                pos2(viewport.center().x, caption_y),
                Align2::CENTER_CENTER,
                text,
                12.5,
                BLUE,
            );
            for (i, m) in data.windows.iter().enumerate() {
                let tl = pos2(
                    viewport.left() + i as f32 * (width + 20.),
                    area.bottom() - 8. - inset_height,
                );
                let inset = Rect::from_min_size(tl, size);
                let enlarged = Rect::from_min_size(
                    tl + (frame.min - target.min) * factor,
                    frame.size() * factor,
                );
                Self::window_grid(&p.with_clip_rect(inset), enlarged, m, d, None);
                inside(p, inset, if i == index { TEAL } else { MUTED });
                let value = data
                    .metrics
                    .as_ref()
                    .map(|r| {
                        format!(
                            "    ·    {:.4} µH",
                            if m.fine { r.leakage_uh } else { r.coarse_uh }
                        )
                    })
                    .unwrap_or_default();
                let name = if m.fine { "细网格" } else { "粗网格" };
                let step = d.mesh * if m.fine { 1. } else { 2. };
                label(
                    p,
                    inset.center_top() - vec2(0., 13.),
                    Align2::CENTER_CENTER,
                    format!("{name}    {step} mm{value}"),
                    13.,
                    if index == i { TEAL } else { INK },
                );
            }
        }
        let count = (grid.x_mm.len() - 1) * (grid.y_mm.len() - 1) * 2;
        let title = format!(
            "{}    ·    {} 节点    ·    {count} 三角形    ·    步长 {} mm",
            if grid.fine { "细网格" } else { "粗网格" },
            grid.x_mm.len() * grid.y_mm.len(),
            d.mesh * if grid.fine { 1. } else { 2. }
        );
        (title, caption)
    }
    fn window_grid(
        p: &Painter,
        frame: Rect,
        grid: &WindowMesh,
        d: Design,
        hover: Option<Pos2>,
    ) -> String {
        let area = p.clip_rect();
        let k = frame.width() / d.height as f32;
        let origin = frame.min;
        p.rect_filled(frame, 0, rgb(0xe6eff7));
        let mut caption = format!(
            "窗口  {:.1} × {:.1} mm     ·     {}     ·     层间距  {:.2} mm",
            d.height,
            d.width,
            d.winding.sequence(),
            d.gap
        );
        let mut probe = None;
        for (side, layer) in d.layers() {
            let bounds = Rect::from_min_size(
                origin + vec2(d.stack().start(d.height) as f32, layer.offset as f32) * k,
                vec2(d.coil as f32, layer.thickness as f32) * k,
            );
            let (fill, color, name) = if side == Side::Primary {
                (rgb(0xf3c99d), COPPER, "原边")
            } else {
                (rgb(0xa8dfd9), TEAL, "副边")
            };
            p.rect_filled(bounds, 0, fill);
            inside(p, bounds, color);
            if hover.is_some_and(|v| bounds.contains(v)) {
                probe = Some(format!(
                    "{name}   {} 匝    ·    厚度 {:.3} mm",
                    layer.turns, layer.thickness
                ));
            }
        }
        // y runs horizontally, x down. Each cell uses the actual (i,j) -> (i+1,j+1) diagonal.
        let x: Vec<_> = grid.y_mm.iter().map(|&y| origin.x + y as f32 * k).collect();
        let y: Vec<_> = grid.x_mm.iter().map(|&x| origin.y + x as f32 * k).collect();
        let stroke = Stroke::new(0.65, Color32::from_rgba_unmultiplied(23, 55, 76, 135));
        let mut edges = Vec::new();
        for &xx in &x {
            edges.push(Shape::line_segment(
                [pos2(xx, frame.top()), pos2(xx, frame.bottom())],
                stroke,
            ));
        }
        for &yy in &y {
            edges.push(Shape::line_segment(
                [pos2(frame.left(), yy), pos2(frame.right(), yy)],
                stroke,
            ));
        }
        for u in x
            .windows(2)
            .filter(|u| u[1] >= area.left() && u[0] <= area.right() && u[1] - u[0] > 1.4)
        {
            for v in y
                .windows(2)
                .filter(|v| v[1] >= area.top() && v[0] <= area.bottom() && v[1] - v[0] > 1.4)
            {
                edges.push(Shape::line_segment(
                    [pos2(u[0], v[0]), pos2(u[1], v[1])],
                    stroke,
                ));
            }
        }
        p.extend(edges);
        inside(p, frame, BLUE);
        if let Some(pt) = hover.filter(|pt| frame.contains(*pt)) {
            let j = x.partition_point(|&v| v < pt.x).clamp(1, x.len() - 1);
            let i = y.partition_point(|&v| v < pt.y).clamp(1, y.len() - 1);
            let r = Rect::from_min_max(pos2(x[j - 1], y[i - 1]), pos2(x[j], y[i]));
            inside(p, r, TEAL);
            caption = format!(
                "{}    ·    {:.3} × {:.3} mm",
                probe.as_deref().unwrap_or("窗口单元"),
                grid.y_mm[j] - grid.y_mm[j - 1],
                grid.x_mm[i] - grid.x_mm[i - 1]
            );
        }
        caption
    }

    fn core(
        &self,
        p: &Painter,
        area: Rect,
        data: &Recording,
        step: Option<usize>,
        hover: Option<Pos2>,
    ) -> (String, String) {
        let geo = data.topology.as_ref().unwrap();
        let field = step.map(|i| &data.fields[i]);
        let bounds = geo.points_mm.iter().fold(Rect::NOTHING, |mut b, &[x, y]| {
            b.extend_with(pos2(y as f32, -(x as f32)));
            b
        });
        let mut surface = area.shrink2(vec2(13., 12.));
        if field.is_some() {
            surface.max.y -= 38.;
        }
        let fit = self.fit(surface, bounds.size());
        let scale = fit.width() / bounds.width();
        let points: Vec<_> = geo
            .points_mm
            .iter()
            .map(|&[x, y]| fit.center() + (pos2(y as f32, -(x as f32)) - bounds.center()) * scale)
            .collect();
        let mut mesh = Mesh::default();
        let mut lines = Vec::new();
        let mut probe = None;
        let mut peak = 0f32;
        let maximum = if self.change { data.delta } else { data.peak };
        let color = |v: f32| {
            if self.change {
                let t = v / maximum.max(1e-12);
                crate::model::blend(
                    rgb(0xf5f7f8),
                    if t < 0. { rgb(0x245fbe) } else { rgb(0xc03c15) },
                    t.abs().min(1.),
                )
            } else {
                flux_color(v / maximum.max(1e-12))
            }
        };
        let wire = field.is_none() || self.wire;
        let stroke = Stroke::new(
            0.65,
            Color32::from_rgba_unmultiplied(20, 54, 79, if field.is_none() { 170 } else { 100 }),
        );
        for (i, cell) in geo.cells.iter().enumerate() {
            let tri = cell.map(|idx| points[idx]);
            let value = field.map_or(0., |f| f.magnitude_mt[i]);
            let change = value - data.fields[0].magnitude_mt[i];
            if !geo.air[i] {
                peak = peak.max(value);
            }
            if !Rect::from_points(&tri).intersects(surface) {
                continue;
            }
            let c = if geo.air[i] {
                rgb(0xd2dce5)
            } else if field.is_none() {
                rgb(0xc8e7ec)
            } else {
                color(if self.change { change } else { value })
            };
            let base = mesh.vertices.len() as u32;
            for pt in tri {
                mesh.colored_vertex(pt, c);
            }
            mesh.add_triangle(base, base + 1, base + 2);
            if wire {
                lines.push(Shape::closed_line(tri.to_vec(), stroke));
            }
            if let Some(pt) = hover.filter(|v| surface.contains(*v)) {
                let side = |j: usize| {
                    let a = tri[j];
                    let b = tri[(j + 1) % 3];
                    (b.x - a.x) * (pt.y - a.y) - (b.y - a.y) * (pt.x - a.x)
                };
                if (0..3).all(|j| side(j) >= 0.) || (0..3).all(|j| side(j) <= 0.) {
                    let region = if geo.air[i] { "气隙" } else { "磁芯" };
                    let mut text = format!("{region}  #{i}");
                    if field.is_some() {
                        text.push_str(&format!(
                            "    ·    {value:.4} mT    ·    相对初值 {change:+.4} mT"
                        ));
                    }
                    probe = Some((tri, text));
                }
            }
        }
        let clip = p.with_clip_rect(surface);
        clip.add(Shape::mesh(mesh));
        clip.extend(lines);
        let caption = if let Some((tri, text)) = probe {
            clip.add(Shape::closed_line(
                tri.to_vec(),
                Stroke::new(1.5, if wire { TEAL } else { WHITE }),
            ));
            text
        } else if field.is_some() {
            format!(
                "{} 三角形    ·    峰值 {peak:.3} mT    ·    各步共用色标",
                geo.cells.len()
            )
        } else {
            "三角形单元    ·    悬停查看编号    ·    滚轮缩放".into()
        };
        let title = if let Some(f) = field {
            let c = area.center_bottom() - vec2(0., 22.);
            let bar = Rect::from_center_size(c, vec2((area.width() - 90.).min(425.), 9.));
            for i in 0..160 {
                let t = i as f32 / 160.;
                let v = if self.change {
                    (2. * t - 1.) * maximum
                } else {
                    t * maximum
                };
                p.rect_filled(
                    Rect::from_min_size(
                        bar.lerp_inside(vec2(t, 0.)),
                        vec2(bar.width() / 160. + 0.5, bar.height()),
                    ),
                    0,
                    color(v),
                );
            }
            for i in 0..=4 {
                let t = i as f32 / 4.;
                let v = if self.change {
                    (2. * t - 1.) * maximum
                } else {
                    t * maximum
                };
                label(
                    p,
                    bar.lerp_inside(vec2(t, 1.)) + vec2(0., 10.),
                    Align2::CENTER_CENTER,
                    format!("{v:.2}"),
                    12.,
                    MUTED,
                );
            }
            format!(
                "{}  (mT)    ·    Newton  {}    ·    残差  {:.2e} A",
                if self.change { "|B| − |B₀|" } else { "|B|" },
                f.step,
                f.residual_a
            )
        } else {
            format!(
                "磁芯网格    ·    {} 节点    ·    {} 三角形",
                geo.points_mm.len(),
                geo.cells.len()
            )
        };
        (title, caption)
    }
}
