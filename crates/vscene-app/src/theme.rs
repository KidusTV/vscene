//! Colors shared by the panels and the canvas.

use egui::{Color32, Context, Stroke, Theme};

/// Selection frames, guides and keyboard focus.
pub const ACCENT: Color32 = Color32::from_rgb(110, 150, 255);
/// Darker than [`ACCENT`], so white text on it stays readable.
pub const SELECTED: Color32 = Color32::from_rgb(40, 66, 158);
pub const WARNING: Color32 = Color32::from_rgb(240, 180, 80);
pub const ON_WARNING: Color32 = Color32::from_rgb(36, 24, 0);
/// Hints and other less important text. egui's own weak color is too dark to read.
pub const SECONDARY: Color32 = Color32::from_gray(165);

pub fn apply(ctx: &Context) {
    ctx.set_theme(Theme::Dark);
    ctx.style_mut_of(Theme::Dark, |style| {
        let v = &mut style.visuals;
        v.widgets.noninteractive.fg_stroke.color = Color32::from_gray(190);
        v.widgets.inactive.fg_stroke.color = Color32::from_gray(215);
        v.selection.bg_fill = SELECTED;
        v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    });
}
