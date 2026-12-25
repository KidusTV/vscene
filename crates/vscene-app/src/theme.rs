//! Colors, fonts and the small set of widgets the editor is built from.

use std::sync::Arc;

use egui::{
    pos2, vec2, Align2, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Galley,
    Margin, Pos2, Rect, Response, Sense, Shadow, Stroke, StrokeKind, TextStyle, TextWrapMode, Theme, Ui, Vec2,
    WidgetInfo, WidgetText, WidgetType,
};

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
const SHEET: Color32 = Color32::from_rgb(21, 22, 29);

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
        s.item_spacing = vec2(8.0, 7.0);
        s.button_padding = vec2(12.0, 6.0);
        s.interact_size = vec2(40.0, 32.0);
        s.combo_width = 60.0;
        s.icon_width = 18.0;
        s.menu_margin = Margin::same(8);
        s.window_margin = Margin::same(24);
        s.scroll = ScrollStyle {
            bar_width: 6.0,
            floating_width: 4.0,
            floating_allocated_width: 8.0,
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

/// The floating surface for lists and properties.
pub fn card() -> Frame {
    Frame::new()
        .fill(Color32::from_rgba_premultiplied(9, 10, 14, 200))
        .stroke(Stroke::new(1.0_f32, glass(20)))
        .corner_radius(18)
        .inner_margin(Margin::symmetric(16, 16))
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
    let sense = if ui.is_enabled() { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(size, sense);
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name));
    paint_icon_button(ui, &r, icon, rect, fill);
    r.on_hover_text(name)
}

pub fn paint_icon_button(ui: &Ui, r: &Response, icon: Icon, rect: Rect, fill: u8) {
    let hot = ui.ctx().animate_bool(r.id.with("hot"), r.hovered() && ui.is_enabled());
    ui.painter().rect_filled(rect, 10.0, glass(fill + (hot * 24.0) as u8));
    icons::paint(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(17.0)), icon, TEXT);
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

/// The one prominent button: symbol, label and an optional hotkey.
pub fn pill(ui: &mut Ui, icon: Icon, label: &str, hotkey: &str, fill: Color32, text: Color32) -> Response {
    let label_text = line(ui, label, semibold(15.0), f32::INFINITY);
    let key_text = line(ui, hotkey, FontId::proportional(13.0), f32::INFINITY);
    let key_width = if hotkey.is_empty() { 0.0 } else { key_text.size().x + 10.0 };
    let size = vec2(20.0 + 14.0 + 10.0 + label_text.size().x + key_width + 20.0, 42.0);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    let hot = ui.ctx().animate_bool(r.id, r.hovered());
    ui.painter().rect_filled(rect, 21.0, fill.gamma_multiply(1.0 - 0.14 * hot));
    let mut x = rect.left() + 20.0;
    icons::paint(ui.painter(), Rect::from_center_size(pos2(x + 7.0, rect.center().y), Vec2::splat(14.0)), icon, text);
    x += 24.0;
    let width = label_text.size().x;
    place(ui, pos2(x, rect.center().y), Align2::LEFT_CENTER, label_text, text);
    if !hotkey.is_empty() {
        let soft = text.gamma_multiply(0.72);
        place(ui, pos2(x + width + 10.0, rect.center().y), Align2::LEFT_CENTER, key_text, soft);
    }
    focus_ring(ui, &r, 21.0);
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

pub fn labeled_icon(ui: &mut Ui, icon: Icon, text: &str) -> Response {
    let galley = line(ui, text, FontId::proportional(15.0), f32::INFINITY);
    let (rect, r) = ui.allocate_exact_size(vec2(galley.size().x + 48.0, 38.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), text));
    let hot = ui.ctx().animate_bool(r.id.with("hot"), r.hovered());
    ui.painter().rect_filled(rect, 12.0, glass((hot * 26.0) as u8));
    let at = Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), Vec2::splat(17.0));
    icons::paint(ui.painter(), at, icon, TEXT);
    place(ui, pos2(rect.left() + 36.0, rect.center().y), Align2::LEFT_CENTER, galley, TEXT);
    focus_ring(ui, &r, 12.0);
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
