//! Inputs shared by the panels of the editor.

use egui::{
    popup_above_or_below_widget, vec2, AboveOrBelow, Align, Button, ComboBox, Layout, PopupCloseBehavior, Rect,
    Response, RichText, ScrollArea, TextEdit, Ui, Vec2,
};
use vscene_core::parse_color;

use crate::icons::{self, Icon};
use crate::theme::{self, DANGER, SECONDARY};

/// A text field that only applies its value once the user is done, so half-typed values never
/// reach the engine.
pub fn text_field(ui: &mut Ui, salt: &str, value: &mut String, hint: &str) {
    let id = ui.id().with(salt);
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| value.clone());
    let r = ui.add(edit(&mut text, hint).desired_width(ui.available_width()));
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
        return;
    }
    ui.data_mut(|d| d.remove::<String>(id));
    if r.lost_focus() && *value != text {
        *value = text;
    }
}

pub fn edit<'a>(text: &'a mut String, hint: &str) -> TextEdit<'a> {
    TextEdit::singleline(text).hint_text(RichText::new(hint).color(SECONDARY)).margin(vec2(10.0, 7.0))
}

pub fn color_field(ui: &mut Ui, value: &mut String) {
    let c = parse_color(value).unwrap_or([1.0; 4]);
    let mut c = c.map(|v| (v * 255.0).round() as u8);
    if ui.color_edit_button_srgba_unmultiplied(&mut c).changed() {
        *value = format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
        if c[3] != 255 {
            value.push_str(&format!("{:02X}", c[3]));
        }
    }
}

pub fn combo(salt: &str) -> ComboBox {
    ComboBox::from_id_salt(salt).icon(|ui, rect, visuals, _, _| {
        let area = Rect::from_center_size(rect.center(), Vec2::splat(14.0));
        icons::paint(ui.painter(), area, Icon::Down, visuals.fg_stroke.color);
    })
}

pub fn choice<T: PartialEq + Copy>(ui: &mut Ui, salt: &str, value: &mut T, options: &[(T, &str)]) {
    let current = options.iter().find(|o| o.0 == *value).map_or("", |o| o.1);
    combo(salt).selected_text(current).show_ui(ui, |ui| {
        for (v, label) in options {
            ui.selectable_value(value, *v, *label);
        }
    });
}

/// A label with its input next to it. All inputs of a panel start at the same position.
pub fn row(ui: &mut Ui, label: &str, label_width: f32, input: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let left = ui.cursor().left();
        ui.colored_label(SECONDARY, label);
        ui.add_space((left + label_width - ui.cursor().left()).max(0.0));
        input(ui);
    });
}

/// A label on the left and a small input at the right edge.
pub fn setting(ui: &mut Ui, label: &str, input: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), input);
    });
}

pub fn toggle(ui: &mut Ui, label: &str, on: &mut bool) {
    setting(ui, label, |ui| {
        theme::switch(ui, on, label);
    });
}

/// Opens a menu when `button` is clicked. A click on an entry closes it.
pub fn menu(ui: &Ui, button: &Response, side: AboveOrBelow, width: f32, content: impl FnOnce(&mut Ui)) {
    let id = button.id.with("menu");
    if button.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    popup_above_or_below_widget(ui, id, button, side, PopupCloseBehavior::CloseOnClick, |ui| {
        ui.set_min_width(width);
        ui.set_max_height(380.0);
        ScrollArea::vertical().max_height(380.0).show(ui, content);
    });
}

/// Asks once more in place, because the action cannot be undone.
pub fn confirmed(ui: &mut Ui, label: &str, question: &str) -> bool {
    let id = ui.id().with(label);
    let now = ui.ctx().cumulative_pass_nr();
    // Forgotten as soon as the button was out of sight.
    let asked = ui.data(|d| d.get_temp::<u64>(id)).is_some_and(|seen| now <= seen + 1);
    let text = if asked { question } else { label };
    let clicked = ui.add(Button::new(RichText::new(text).color(DANGER))).clicked();
    ui.data_mut(|d| match asked != clicked {
        true => d.insert_temp(id, now),
        false => d.remove::<u64>(id),
    });
    asked && clicked
}
