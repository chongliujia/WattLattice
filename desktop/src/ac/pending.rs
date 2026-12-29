//! Show the inputs for the next solve without drawing obsolete field data.
use super::{Action, Excitation, Snapshot};
use crate::{i18n::tr, theme::*};
use eframe::egui::*;

impl Snapshot {
    pub(super) fn target_label(self) -> &'static str {
        if self.fringing.is_some_and(|g| !g.loaded) {
            "窗口目标"
        } else {
            "目标功率"
        }
    }

    fn rows(self) -> Vec<(&'static str, String)> {
        let d = self.design;
        let ac = self.ac;
        let mode = match self.fringing {
            Some(g) if g.loaded => "带载气隙对照",
            Some(_) => "空载气隙对照",
            None if !ac.dab => "正弦稳态",
            None if ac.coupled => "耦合 DAB",
            None => "DAB",
        };
        let mut rows = vec![
            ("求解模式", tr(mode)),
            ("基波频率", format!("{} kHz", d.khz)),
        ];
        if ac.dab {
            rows.push(("目标功率", format!("{} kW", d.kw)));
            rows.push(("最高阶", format!("H{}", ac.max_order)));
            rows.push(("两侧电压", format!("{} / {} V", d.vin, d.vout)));
        } else {
            rows.push(("原边有效值", format!("{} A", ac.sine_rms_a)));
        }
        if let Some(g) = self.fringing {
            rows.extend([
                ("磁芯气隙", format!("{} mm", d.geometry.gap_mm)),
                ("磁芯壁厚", format!("{} mm", d.geometry.wall_mm)),
                ("相对磁导率", g.mu_r.to_string()),
                ("空气域外扩", format!("{} mm", g.padding_mm)),
            ]);
            if !g.loaded {
                rows.push(("有效截面积", format!("{} mm²", d.area)));
            }
        }
        let state = |x| tr(if x { "已开启" } else { "未开启" });
        rows.extend([
            ("等效直段", format!("{} mm", d.length)),
            ("铜温", format!("{} °C", ac.temperature_c)),
            ("铜厚占比", format!("{} %", (ac.fill * 1e5).round() / 1e3)),
            ("网格", format!("{} / δ", ac.resolution)),
            ("排列", d.winding.sequence()),
            ("原边匝数", d.np.to_string()),
            ("副边匝数", d.ns.to_string()),
            ("双节点热网络", state(self.thermal.is_some())),
            ("二维导热", state(self.heat.is_some())),
        ]);
        if let Excitation::Circuit {
            external_uh,
            resistance_mohm,
        } = self.excitation
        {
            rows.extend([
                ("外接电感", format!("{external_uh} µH")),
                ("外接电阻", format!("{resistance_mohm} mΩ")),
            ]);
        }
        if let Some(network) = self.thermal {
            rows.extend([
                ("环境温度", format!("{} °C", network.ambient_c)),
                (
                    "绕组至环境",
                    format!("{} mK/W", network.winding_ambient_mk_w),
                ),
                ("磁芯至环境", format!("{} mK/W", network.core_ambient_mk_w)),
                ("绕组与磁芯", format!("{} mK/W", network.winding_core_mk_w)),
            ]);
        }
        if let Some(heat) = self.heat {
            if self.thermal.is_none() {
                rows.push(("环境温度", format!("{} °C", heat.ambient_c)));
            }
            rows.extend([
                ("逐匝铜温反馈", state(heat.feedback)),
                ("时间积分", state(heat.transient.is_some())),
                ("磁芯导热", state(heat.assembly.is_some())),
                (
                    "铜导热系数",
                    format!("{} W/(m·K)", heat.settings.copper_w_mk),
                ),
                (
                    "绝缘导热系数",
                    format!("{} W/(m·K)", heat.settings.insulation_w_mk),
                ),
                (
                    "边界换热系数",
                    format!("{} W/(m²·K)", heat.settings.h_w_m2k),
                ),
            ]);
            if let Some(time) = heat.transient {
                rows.extend([
                    ("步长", format!("{} s", time.dt_s)),
                    ("总步数", time.steps.to_string()),
                    (
                        if ac.dab {
                            "初段功率"
                        } else {
                            "初段电流"
                        },
                        format!("{} %", time.initial_load_pct),
                    ),
                ]);
            }
        }
        rows
    }
}

pub(super) fn show(
    ui: &mut Ui,
    area: Rect,
    previous: Option<Snapshot>,
    now: Snapshot,
    undo: bool,
) -> Option<Action> {
    let old = previous.map(Snapshot::rows).unwrap_or_default();
    let mut rows: Vec<_> = now
        .rows()
        .into_iter()
        .map(|(k, v)| {
            let prev = old
                .iter()
                .find(|(key, _)| *key == k)
                .map(|(_, value)| value.as_str());
            let title = if k == "目标功率" {
                now.target_label()
            } else {
                k
            };
            (title, prev, v)
        })
        .collect();
    // Put changes first. Keep a few unchanged rows for operating-point context.
    rows.sort_by_key(|(_, a, b)| *a == Some(b.as_str()));
    let changed = rows
        .iter()
        .take_while(|(_, a, b)| *a != Some(b.as_str()))
        .count();
    rows.truncate(changed.max(4));
    let p = ui.painter_at(area);
    p.rect_filled(area, 0, BG);
    let bounds = Rect::from_center_size(
        area.center(),
        vec2(
            (area.width() - 36.).min(494.),
            (152. + rows.len() as f32 * 32.).min(area.height() - 16.),
        ),
    );
    p.rect_filled(bounds, 5, WHITE);
    p.rect_stroke(bounds, 5, (1., BORDER), StrokeKind::Inside);
    let inner = bounds.shrink2(vec2(19., 12.));
    let at = inner.min;
    label(
        &p,
        at + vec2(0., 14.),
        Align2::LEFT_CENTER,
        if changed > 0 {
            "核对修改"
        } else {
            "核对求解参数"
        },
        18.,
        INK,
    );
    let h = inner.with_min_y(at.y + 34.).with_max_y(at.y + 64.);
    let draw = |p: &Painter, r: Rect, key: &str, prev: &str, next: &str, ink: Color32| {
        let x = r.left() + r.width() * 0.64;
        label(
            p,
            r.left_center() + vec2(8., 0.),
            Align2::LEFT_CENTER,
            key,
            13.,
            MUTED,
        );
        label(
            p,
            pos2(x, r.center().y),
            Align2::RIGHT_CENTER,
            prev,
            13.,
            MUTED,
        );
        label(
            p,
            r.right_center() - vec2(8., 0.),
            Align2::RIGHT_CENTER,
            next,
            13.,
            ink,
        );
    };
    p.rect_filled(h, 0, BAR);
    draw(&p, h, "参数", "上次求解", "下次求解", INK);
    let mut grid = ui.new_child(
        UiBuilder::new().max_rect(
            inner
                .with_min_y(h.bottom())
                .with_max_y(inner.bottom() - 51.),
        ),
    );
    grid.spacing_mut().item_spacing.y = 0.;
    ScrollArea::vertical()
        .id_salt("ac-review")
        .show(&mut grid, |ui| {
            for (key, prev, next) in rows {
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
                let changed = prev != Some(next.as_str());
                if changed {
                    ui.painter().rect_filled(r, 0, MINT);
                }
                draw(
                    ui.painter(),
                    r,
                    key,
                    prev.unwrap_or("—"),
                    &next,
                    if changed { TEAL } else { INK },
                );
                line(ui.painter(), r.left_bottom(), r.right_bottom(), BORDER);
            }
        });
    let mut bar = ui.new_child(
        UiBuilder::new()
            .max_rect(inner.with_min_y(inner.bottom() - 39.))
            .layout(Layout::right_to_left(Align::Center)),
    );
    bar.spacing_mut().item_spacing.x = 10.;
    let run = Button::new(RichText::new(tr("重新求解")).color(WHITE))
        .fill(TEAL)
        .min_size(vec2(108., 30.));
    if bar.add(run).clicked() {
        return Some(Action::Run);
    }
    if undo
        && bar
            .add(Button::new(tr("撤销修改")).min_size(vec2(88., 30.)))
            .clicked()
    {
        return Some(Action::Undo);
    }
    None
}
