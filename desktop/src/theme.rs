use eframe::egui::*;

pub const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}
pub const WHITE: Color32 = Color32::WHITE;
pub const INK: Color32 = rgb(0x193348);
pub const MUTED: Color32 = rgb(0x526b80);
pub const TEAL: Color32 = rgb(0x007f70);
pub const MINT: Color32 = rgb(0xdaf2ec);
pub const BLUE: Color32 = rgb(0x356b96);
pub const COPPER: Color32 = rgb(0xbb571e);
pub const GOLD: Color32 = rgb(0xec972f);
pub const BORDER: Color32 = rgb(0xcddae4);
pub const BAR: Color32 = rgb(0xeaf0f5);
pub const BG: Color32 = rgb(0xf5f8fa);
pub const WARN: Color32 = rgb(0xb44926);
pub const NAVY: Color32 = rgb(0x163743);

pub const DEFAULT_FONT: u8 = 13;

// Keep pointer targets and viewport dimensions stable at the smaller settings.
fn scale(base: f32, size: f32) -> f32 {
    (size * base / 14.).max(11.)
}
pub fn type_size(p: &Painter, size: f32) -> f32 {
    scale(p.ctx().style().text_styles[&TextStyle::Body].size, size)
}
pub fn typography(ctx: &Context, px: u8) {
    let body = f32::from(px.min(14));
    let zoom = f32::from(px) / body;
    if (ctx.zoom_factor() - zoom).abs() > 0.001 {
        ctx.set_zoom_factor(zoom);
    }
    if ctx.style().text_styles[&TextStyle::Body].size != body {
        ctx.style_mut(|style| {
            for (kind, original) in [
                (TextStyle::Body, 14.),
                (TextStyle::Button, 14.),
                (TextStyle::Monospace, 13.5),
                (TextStyle::Heading, 20.),
                (TextStyle::Small, 11.),
            ] {
                if let Some(font) = style.text_styles.get_mut(&kind) {
                    font.size = scale(body, original);
                }
            }
        });
    }
}

pub fn label(p: &Painter, at: Pos2, align: Align2, text: impl ToString, size: f32, color: Color32) {
    plain_label(p, at, align, crate::i18n::tr(text), size, color);
}

pub fn plain_label(
    p: &Painter,
    at: Pos2,
    align: Align2,
    text: impl ToString,
    size: f32,
    color: Color32,
) {
    p.text(
        at,
        align,
        text,
        FontId::proportional(type_size(p, size)),
        color,
    );
}
pub fn inside(p: &Painter, r: Rect, color: Color32) {
    p.rect_stroke(r, 0, (1., color), StrokeKind::Inside);
}
pub fn line(p: &Painter, a: Pos2, b: Pos2, c: Color32) {
    p.line_segment([a, b], (1., c));
}
pub fn spot(ui: &mut Ui, w: f32, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(w, h), Sense::hover()).0
}
pub fn frame(bg: Color32) -> Frame {
    Frame::NONE.fill(bg).stroke((1., BORDER))
}
pub fn icon_data() -> IconData {
    let data = image::load_from_memory(include_bytes!("../assets/brand.png"))
        .unwrap()
        .into_rgba8();
    IconData {
        width: data.width(),
        height: data.height(),
        rgba: data.into_raw(),
    }
}
pub struct Icons(TextureHandle);
impl Icons {
    pub fn new(ctx: &Context) -> Self {
        let data = image::load_from_memory(include_bytes!("../assets/icons.png"))
            .unwrap()
            .into_rgba8();
        let atlas = ColorImage::from_rgba_unmultiplied(
            [data.width() as usize, data.height() as usize],
            data.as_raw(),
        );
        Self(ctx.load_texture("Lucide", atlas, TextureOptions::LINEAR))
    }
    pub fn draw(&self, p: &Painter, at: Pos2, name: &str, size: f32, color: Color32) {
        let Some(i) = include_str!("../assets/icons.txt")
            .split_whitespace()
            .position(|s| s == name)
        else {
            return;
        };
        let uv = Rect::from_min_size(
            pos2((i % 10) as f32 / 10., (i / 10) as f32 / 7.),
            vec2(0.1, 1. / 7.),
        );
        p.image(
            self.0.id(),
            Rect::from_center_size(at, Vec2::splat(size)),
            uv,
            color,
        );
    }
    pub fn tool(&self, ui: &mut Ui, name: &str, hint: &str, active: bool) -> bool {
        let (r, re) = ui.allocate_exact_size(vec2(27., 26.), Sense::click());
        if re.hovered() || active {
            ui.painter().rect_filled(r, 4, MINT);
        }
        self.draw(
            ui.painter(),
            r.center(),
            name,
            16.,
            if active { TEAL } else { MUTED },
        );
        re.on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(crate::i18n::tr(hint))
            .clicked()
    }
}
pub fn setup(ctx: &Context) {
    ctx.set_theme(Theme::Light);
    let mut fonts = FontDefinitions::default();
    let mut font = FontData::from_static(include_bytes!("../assets/WattSansSC.ttf"));
    font.tweak.scale = 1.02;
    fonts.font_data.insert("zh".into(), font.into());
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts.families.get_mut(&family).unwrap().push("zh".into());
    }
    ctx.set_fonts(fonts);
    let mut style = Style {
        visuals: Visuals::light(),
        ..Style::default()
    };
    style.visuals.override_text_color = Some(INK);
    style.visuals.panel_fill = WHITE;
    style.visuals.window_fill = WHITE;
    style.visuals.extreme_bg_color = WHITE;
    style.visuals.selection.bg_fill = rgb(0xb2e2d9);
    style.visuals.widgets.inactive.weak_bg_fill = BG;
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1., BORDER);
    style.visuals.widgets.hovered.weak_bg_fill = MINT;
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1., TEAL);
    style.visuals.widgets.active.bg_stroke = Stroke::new(1., TEAL);
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1., BORDER);
    style.spacing.item_spacing = vec2(5., 4.);
    style.spacing.interact_size.y = 25.;
    style.spacing.button_padding = vec2(8., 4.);
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(14.));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(14.));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(13.5));
    ctx.set_style(style);
    typography(ctx, DEFAULT_FONT);
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
}
