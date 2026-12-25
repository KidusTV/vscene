//! Colors, fonts and the small set of widgets the editor is built from.

use std::sync::Arc;

use egui::{
    pos2, vec2, Align2, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Galley,
    Margin, Mesh, Pos2, Rect, Response, ScrollArea, Sense, Shadow, Shape, Stroke, StrokeKind, TextStyle, TextWrapMode,
    Theme, Ui, Vec2, WidgetInfo, WidgetText, WidgetType,
};

use egui::scroll_area::ScrollBarVisibility;
use egui::style::ScrollStyle;

use crate::icons::{self, Icon};

/// Also used for the title bar.
pub const GROUND: Color32 = Color32::from_rgb(12, 13, 18);
pub const TEXT: Color32 = Color32::from_rgb(243, 244, 248);
/// Labels and hints. Readable on every surface of the editor.
pub const SECONDARY: Color32 = Color32::from_rgb(179, 183, 198);
pub const LIVE: Color32 = Color32::from_rgb(95, 224, 160);
pub const PAUSED: Color32 = Color32::from_rgb(255, 184, 77);
pub const ON_PAUSED: Color32 = Color32::from_rgb(31, 19, 0);
pub const WARNING: Color32 = Color32::from_rgb(255, 200, 116);
pub const DANGER: Color32 = Color32::from_rgb(255, 157, 157);
/// The top of a drawn keyboard key.
pub const KEY: Color32 = Color32::from_rgb(46, 48, 59);
const SHEET: Color32 = Color32::from_rgb(21, 22, 29);

pub trait Hint {
    /// A short text while the pointer rests on it.
    fn hint(self, text: impl Into<egui::WidgetText>) -> Self;
}

impl Hint for Response {
    fn hint(self, text: impl Into<egui::WidgetText>) -> Self {
        self.on_hover_ui(|ui| {
            Frame::NONE.inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.set_max_width(260.0);
                ui.label(text);
            });
        })
    }
}

/// Distances around and between the parts of the window.
#[derive(Clone, Copy)]
pub struct Space {
    /// To the left and right edge.
    pub side: f32,
    /// To the top and bottom edge.
    pub edge: f32,
    pub gap: f32,
    pub bar: f32,
}

impl Space {
    pub fn new(screen: Rect) -> Self {
        match screen.width() < 1000.0 || screen.height() < 640.0 {
            true => Self { side: 16.0, edge: 8.0, gap: 12.0, bar: 50.0 },
            false => Self { side: 24.0, edge: 16.0, gap: 16.0, bar: 50.0 },
        }
    }

    /// Where everything below the top bar starts.
    pub fn below_bar(&self) -> f32 {
        self.edge + self.bar + self.gap
    }
}

/// White that lets this much of the ground through, for controls on any surface.
pub const fn glass(alpha: u8) -> Color32 {
    Color32::from_rgba_premultiplied(alpha, alpha, alpha, alpha)
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let fallbacks = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let faces: [(&str, FontFamily, &[u8]); 3] = [
        ("Geist", FontFamily::Proportional, include_bytes!("../fonts/Geist-Regular.ttf")),
        ("Geist Medium", FontFamily::Name("medium".into()), include_bytes!("../fonts/Geist-Medium.ttf")),
        ("Geist SemiBold", FontFamily::Name("semibold".into()), include_bytes!("../fonts/Geist-SemiBold.ttf")),
    ];
    for (name, family, data) in faces {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(data)));
        // egui's own fonts stay as fallback for symbols and other scripts.
        fonts.families.insert(family, std::iter::once(name.to_string()).chain(fallbacks.clone()).collect());
    }
    fonts
}

pub fn apply(ctx: &Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(Theme::Dark);
    ctx.style_mut_of(Theme::Dark, |style| {
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(13.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Heading, medium(22.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        let s = &mut style.spacing;
        s.item_spacing = vec2(8.0, 8.0);
        s.button_padding = vec2(12.0, 6.0);
        s.interact_size = vec2(40.0, 32.0);
        s.combo_width = 60.0;
        s.icon_width = 18.0;
        s.menu_margin = Margin::ZERO;
        s.window_margin = Margin::same(24);
        // The mouse wheel also moves the scenes, which only scroll sideways.
        style.always_scroll_the_only_direction = true;
        let s = &mut style.spacing;
        // Thin and quiet until the pointer comes close, and always on top of the content's margin.
        s.scroll = ScrollStyle {
            bar_width: 8.0,
            floating_width: 4.0,
            handle_min_length: 36.0,
            bar_inner_margin: 2.0,
            bar_outer_margin: 4.0,
            dormant_handle_opacity: 0.2,
            active_handle_opacity: 0.45,
            interact_handle_opacity: 0.85,
            active_background_opacity: 0.0,
            interact_background_opacity: 0.0,
            ..ScrollStyle::floating()
        };

        let v = &mut style.visuals;
        let round = CornerRadius::same(9);
        for (w, fill, text) in [
            (&mut v.widgets.noninteractive, 0, TEXT),
            (&mut v.widgets.inactive, 20, TEXT),
            (&mut v.widgets.hovered, 36, Color32::WHITE),
            (&mut v.widgets.active, 50, Color32::WHITE),
            (&mut v.widgets.open, 36, Color32::WHITE),
        ] {
            w.weak_bg_fill = glass(fill);
            w.bg_fill = glass(fill);
            w.bg_stroke = Stroke::NONE;
            w.fg_stroke = Stroke::new(1.3_f32, text);
            w.corner_radius = round;
            w.expansion = 0.0;
        }
        // Disabled widgets fade towards this color.
        v.widgets.noninteractive.weak_bg_fill = SHEET;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, glass(24));
        // Keyboard focus is drawn with the active style and must stay visible.
        v.widgets.active.bg_stroke = Stroke::new(1.5_f32, glass(150));
        v.selection.bg_fill = glass(48);
        v.selection.stroke = Stroke::new(1.5_f32, Color32::WHITE);
        v.extreme_bg_color = glass(20);
        v.slider_trailing_fill = true;
        v.window_fill = SHEET;
        v.panel_fill = GROUND;
        v.window_stroke = Stroke::new(1.0_f32, glass(32));
        v.window_corner_radius = CornerRadius::same(18);
        v.menu_corner_radius = CornerRadius::same(14);
        let shadow = Shadow { offset: [0, 14], blur: 44, spread: 0, color: Color32::from_black_alpha(150) };
        v.window_shadow = shadow;
        v.popup_shadow = shadow;
    });
}

/// The floating surface for lists and properties. Its content brings its own margin.
pub fn card() -> Frame {
    Frame::new()
        .fill(Color32::from_rgba_premultiplied(9, 10, 14, 200))
        .stroke(Stroke::new(1.0_f32, glass(20)))
        .corner_radius(18)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t.clamp(0.0, 1.0))
}

/// Scrolls inside of a rounded surface. The thumb runs in the margin next to the content, so
/// nothing moves when it appears, and content fades out where there is more to see.
pub fn scroll<R>(
    ui: &mut Ui,
    salt: &str,
    max_height: f32,
    margin: i8,
    radius: f32,
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    let start = ui.available_rect_before_wrap();
    let bar = Rect::from_min_size(start.min, vec2(start.width(), max_height)).shrink2(vec2(0.0, radius * 0.7));
    let overflow = ui.id().with((salt, "overflow"));
    // A thumb for a few pixels of empty margin would only be noise.
    let bar_visible = match ui.data(|d| d.get_temp::<f32>(overflow)).unwrap_or(0.0) > margin as f32 {
        true => ScrollBarVisibility::VisibleWhenNeeded,
        false => ScrollBarVisibility::AlwaysHidden,
    };
    let clip_margin = std::mem::replace(&mut ui.visuals_mut().clip_rect_margin, 0.0);
    let out = ScrollArea::vertical()
        .scroll_bar_visibility(bar_visible)
        .id_salt(salt)
        .max_height(max_height)
        .auto_shrink([false, true])
        .scroll_bar_rect(bar)
        .show(ui, |ui| Frame::new().inner_margin(Margin::same(margin)).show(ui, content).inner);
    ui.visuals_mut().clip_rect_margin = clip_margin;
    let hidden = out.content_size.y - out.inner_rect.height();
    ui.data_mut(|d| d.insert_temp(overflow, hidden));
    let above = (out.state.offset.y / 24.0).clamp(0.0, 1.0);
    let below = ((hidden - out.state.offset.y) / 24.0).clamp(0.0, 1.0);
    fade(ui, out.inner_rect, radius, above, true);
    fade(ui, out.inner_rect, radius, below, false);
    out.inner
}

fn fade(ui: &Ui, area: Rect, radius: f32, strength: f32, top: bool) {
    if strength <= 0.0 {
        return;
    }
    let mut mesh = Mesh::default();
    let dark = Color32::from_rgb(12, 13, 18).gamma_multiply(0.94 * strength);
    let steps = 8;
    let corner = (0..=steps).map(|k| radius * k as f32 / steps as f32);
    let columns = corner.clone().map(|x| (area.left() + x, x)).chain(corner.rev().map(|x| (area.right() - x, x)));
    for (k, (x, inset)) in columns.enumerate() {
        // Follows the round corner of the surface.
        let drop = radius - (radius * radius - (radius - inset).powi(2)).max(0.0).sqrt();
        let (y, end) = match top {
            true => (area.top() + drop, area.top() + 34.0),
            false => (area.bottom() - drop, area.bottom() - 34.0),
        };
        mesh.colored_vertex(pos2(x, y), dark);
        mesh.colored_vertex(pos2(x, end), Color32::TRANSPARENT);
        if k > 0 {
            let i = 2 * k as u32;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
    ui.painter().with_clip_rect(area).add(Shape::mesh(mesh));
}

/// One line of text that is cut off with an ellipsis at `width`.
pub fn line(ui: &Ui, text: &str, font: FontId, width: f32) -> Arc<Galley> {
    WidgetText::from(text).into_galley(ui, Some(TextWrapMode::Truncate), width, font)
}

pub fn place(ui: &Ui, at: Pos2, anchor: Align2, galley: Arc<Galley>, color: Color32) {
    let rect = anchor.anchor_size(at, galley.size());
    ui.painter().galley_with_override_text_color(rect.min, galley, color);
}

pub fn focus_ring(ui: &Ui, r: &Response, radius: f32) {
    if r.has_focus() {
        let stroke = Stroke::new(1.5_f32, Color32::WHITE);
        ui.painter().rect_stroke(r.rect.expand(2.0), radius + 2.0, stroke, StrokeKind::Outside);
    }
}

/// A square button with only a symbol. `name` is its tooltip and accessible name.
pub fn icon_button(ui: &mut Ui, icon: Icon, name: &str, size: Vec2, fill: u8) -> Response {
    colored_icon_button(ui, icon, name, size, fill, TEXT)
}

pub fn colored_icon_button(ui: &mut Ui, icon: Icon, name: &str, size: Vec2, fill: u8, color: Color32) -> Response {
    let sense = if ui.is_enabled() { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(size, sense);
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name));
    paint_icon_button(ui, &r, icon, rect, fill, color);
    r.hint(name)
}

pub fn paint_icon_button(ui: &Ui, r: &Response, icon: Icon, rect: Rect, fill: u8, color: Color32) {
    let hot = ui.ctx().animate_bool(r.id.with("hot"), r.hovered() && ui.is_enabled());
    ui.painter().rect_filled(rect, 10.0, glass(fill + (hot * 24.0) as u8));
    icons::paint(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(17.0)), icon, color);
    focus_ring(ui, r, 10.0);
}

/// Plain text that reacts like a button.
pub fn text_button(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let galley = line(ui, text, TextStyle::Button.resolve(ui.style()), f32::INFINITY);
    let (rect, r) = ui.allocate_exact_size(vec2(galley.size().x, 28.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), text));
    place(ui, rect.left_center(), Align2::LEFT_CENTER, galley, color);
    if r.hovered() {
        ui.painter().hline(rect.x_range(), rect.center().y + 10.0, Stroke::new(1.0_f32, color));
    }
    focus_ring(ui, &r, 4.0);
    r
}

pub fn switch(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(42.0, 25.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), *on, name));
    let t = ui.ctx().animate_bool(r.id, *on);
    let mix = |a: f32, b: f32| a + (b - a) * t;
    ui.painter().rect_filled(rect, 12.5, glass(mix(48.0, 255.0) as u8));
    let x = mix(rect.left() + 12.5, rect.right() - 12.5);
    let knob = if t > 0.5 { GROUND } else { Color32::WHITE };
    ui.painter().circle_filled(pos2(x, rect.center().y), 9.5, knob);
    focus_ring(ui, &r, 12.5);
    r
}

/// All options side by side, for choices with few and short names.
pub fn segments<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    ui.painter().rect_filled(rect, 10.0, glass(20));
    let inner = rect.shrink(3.0);
    let each = inner.width() / options.len() as f32;
    for (k, (option, name)) in options.iter().enumerate() {
        let cell = Rect::from_min_size(inner.min + vec2(each * k as f32, 0.0), vec2(each, inner.height()));
        let r = ui.interact(cell, ui.id().with((name, k)), Sense::click());
        let selected = *value == *option;
        r.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, ui.is_enabled(), selected, *name));
        if r.clicked() {
            *value = *option;
        }
        let (font, color) = match selected {
            true => (medium(13.0), GROUND),
            false => (FontId::proportional(13.0), TEXT),
        };
        let fill = if selected { TEXT } else { glass(if r.hovered() { 22 } else { 0 }) };
        ui.painter().rect_filled(cell, 8.0, fill);
        place(ui, cell.center(), Align2::CENTER_CENTER, line(ui, name, font, each), color);
        focus_ring(ui, &r, 8.0);
    }
}

/// Text with an arrow that opens a menu.
pub fn drop_button(ui: &mut Ui, text: &str, font: FontId, color: Color32, max_width: f32) -> Response {
    let galley = line(ui, text, font, max_width);
    let width = galley.size().x;
    let (rect, r) = ui.allocate_exact_size(vec2(width + 22.0, 34.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, ui.is_enabled(), text));
    let hot = ui.ctx().animate_bool(r.id.with("hot"), r.hovered());
    ui.painter().rect_filled(rect.expand2(vec2(8.0, 0.0)), 10.0, glass((hot * 26.0) as u8));
    place(ui, rect.left_center(), Align2::LEFT_CENTER, galley, color);
    let arrow = Rect::from_center_size(pos2(rect.right() - 7.0, rect.center().y + 1.0), Vec2::splat(14.0));
    icons::paint(ui.painter(), arrow, Icon::Down, color);
    focus_ring(ui, &r, 8.0);
    r
}

/// The recommended answer of a dialog.
pub fn primary(ui: &mut Ui, text: &str) -> Response {
    ui.add(egui::Button::new(egui::RichText::new(text).font(semibold(14.0)).color(GROUND)).fill(TEXT))
}

pub fn dialog(ctx: &Context) -> Frame {
    let style = ctx.style();
    Frame::window(&style).inner_margin(Margin::same(24))
}

/// For panels whose content scrolls and brings its own margin.
pub fn sheet(ctx: &Context) -> Frame {
    dialog(ctx).inner_margin(Margin::ZERO)
}
