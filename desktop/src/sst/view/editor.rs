//! Parameter editor for the fixed topology of the single SST cell.
//! Moving a bridge leg changes the sheet geometry only. Both its switches
//! share an x coordinate, keeping the midpoint and DC rails connected.
mod drawing;
mod inspect;
#[cfg(test)]
mod tests;
mod timing;

use super::*;
use serde::{Deserialize, Serialize};

const BASE: [f32; 15] = [
    38., 106., 106., 187., 272., 360., 448., 533., 608., 608., 726., 855., 940., 1030., 1120.,
];
const TRAVEL: [i16; 15] = [6, 10, 10, 9, 9, 17, 9, 9, 15, 15, 25, 12, 9, 17, 9];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LayoutSettings {
    // Sheet units relative to each nominal position, independent of viewport.
    dx: [i16; 15],
    dy: [i16; 12],
}

impl LayoutSettings {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if self
            .dx
            .iter()
            .zip(TRAVEL)
            .any(|(&v, limit)| !(-limit..=limit).contains(&v))
            || self.dy.iter().any(|v| !(-10..=10).contains(v))
        {
            return Err(tr("SST 原理图元件位置超出可移动范围。"));
        }
        Ok(())
    }

    fn positions(&self) -> [f32; 15] {
        std::array::from_fn(|i| BASE[i] + self.dx[i] as f32)
    }

    fn shift(&mut self, part: Part, start: &Self, delta: Vec2) {
        let i = part.column();
        let snap = |v: f32, old: i16, limit: i16| {
            (old as f32 + (v / 2.).round() * 2.).clamp(-(limit as f32), limit as f32) as i16
        };
        self.dx[i] = snap(delta.x, start.dx[i], TRAVEL[i]);
        if let Part::Q(n) = part {
            self.dy[n] = snap(delta.y, start.dy[n], 10);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Part {
    Grid,
    L1,
    R1,
    Q(usize),
    C1,
    L2,
    R2,
    T1,
    C2,
    Load,
}

impl Part {
    fn column(self) -> usize {
        match self {
            Self::Grid => 0,
            Self::L1 => 1,
            Self::R1 => 2,
            Self::Q(n) => [3, 4, 6, 7, 11, 12][n / 2],
            Self::C1 => 5,
            Self::L2 => 8,
            Self::R2 => 9,
            Self::T1 => 10,
            Self::C2 => 13,
            Self::Load => 14,
        }
    }

    fn name(self) -> String {
        match self {
            Self::Grid => "V1".into(),
            Self::Load => "RL".into(),
            Self::Q(n) => format!("Q{}", n + 1),
            _ => format!("{self:?}"),
        }
    }

    fn title(self) -> String {
        let kind = match self {
            Self::Grid => "交流输入",
            Self::L1 => "输入电感",
            Self::R1 => "输入电阻",
            Self::C1 => "母线电容",
            Self::L2 => "总串联电感",
            Self::R2 => "总串联电阻",
            Self::T1 => "变压器",
            Self::C2 => "输出电容",
            Self::Load => "电阻负载",
            Self::Q(_) => "SiC MOSFET",
        };
        format!("{}    {}", self.name(), tr(kind))
    }

    fn all() -> impl Iterator<Item = Self> {
        use Part::*;
        [Grid, L1, R1]
            .into_iter()
            .chain((0..4).map(Q))
            .chain([C1])
            .chain((4..8).map(Q))
            .chain([L2, R2, T1])
            .chain((8..12).map(Q))
            .chain([C2, Load])
    }
}

enum Drag {
    Component(Part, LayoutSettings),
    Pan(Vec2),
}

pub(super) struct Editor {
    pub(crate) layout: LayoutSettings,
    pub(super) time_ms: Option<f64>,
    selected: Part,
    zoom: f32,
    pan: Vec2,
    drag: Option<Drag>,
    cursor: f32,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            layout: Default::default(),
            time_ms: None,
            selected: Part::Q(4),
            zoom: 1.,
            pan: Vec2::ZERO,
            drag: None,
            cursor: 0.25,
        }
    }
}

impl Editor {
    fn fit(&mut self) {
        self.zoom = 1.;
        self.pan = Vec2::ZERO;
        self.drag = None;
    }

    fn zoom_at(&mut self, factor: f32, offset: Vec2) {
        let next = (self.zoom * factor).clamp(1., 4.);
        self.pan = offset + (self.pan - offset) * (next / self.zoom);
        self.zoom = next;
    }

    fn toolbar(&mut self, ui: &mut Ui, r: Rect) {
        let mut bar = ui.new_child(
            UiBuilder::new()
                .max_rect(r.shrink2(vec2(12., 0.)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        bar.set_clip_rect(r);
        bar.colored_label(INK, tr("单模块功率级"));
        if r.width() > 860. {
            bar.colored_label(MUTED, tr("点选元件编辑参数，拖动调整位置"));
        }
        bar.with_layout(Layout::right_to_left(Align::Center), |u| {
            if u.add_enabled(
                self.layout != LayoutSettings::default(),
                Button::new(tr("还原布图")),
            )
            .clicked()
            {
                self.layout = LayoutSettings::default();
                self.fit();
            }
            if u.button(tr("适应窗口")).clicked() {
                self.fit();
            }
            if u.button("+").clicked() {
                self.zoom_at(1.25, Vec2::ZERO);
            }
            u.monospace(format!("{:.0}%", self.zoom * 100.));
            if u.button("−").clicked() {
                self.zoom_at(0.8, Vec2::ZERO);
            }
        });
    }
}

pub(super) fn show(
    ui: &mut Ui,
    area: Rect,
    state: &mut Editor,
    x: &mut Input,
    out: Option<&Output>,
    busy: bool,
) {
    let side = area.with_min_x(area.right() - (area.width() * 0.21).clamp(253., 305.));
    let sheet = area.with_max_x(side.left() - 1.);
    let bar = sheet.with_max_y(sheet.top() + 39.);
    state.toolbar(ui, bar);
    let mut canvas = sheet.with_min_y(bar.bottom());
    let mut gates = None;
    // Keep the sheet and all its hit targets in place when an edit
    // invalidates the last gate trace, or while the next run is busy.
    if x.switching.is_some() && canvas.height() >= 475. {
        let strip = canvas.with_min_y(canvas.bottom() - 126.);
        if let Some(out) = out.filter(|o| o.switching.is_some()) {
            gates = timing::show(ui, strip, state, x, out);
        } else {
            let p = ui.painter_at(strip);
            line(&p, strip.left_top(), strip.right_top(), BORDER);
            let note = if busy {
                "正在求解 SST"
            } else {
                "请先按 F5 求解当前 SST 工况。"
            };
            label(&p, strip.center(), Align2::CENTER_CENTER, note, 14., MUTED);
        }
        canvas = canvas.with_max_y(strip.top());
    }
    drawing::show(ui, canvas, state, x, gates);
    inspect::show(ui, side, state, x, out, busy);
    let p = ui.painter_at(area);
    line(&p, bar.left_bottom(), bar.right_bottom(), BORDER);
    line(&p, side.left_top(), side.left_bottom(), BORDER);
}
