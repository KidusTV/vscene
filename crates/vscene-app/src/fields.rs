//! Inputs shared by the panels of the editor.

use egui::text_edit::TextEditState;
use egui::{
    vec2, Align, Align2, Button, Context, Event, FontId, Id, Key, Layout, Modifiers, PointerButton, Rect, Response,
    RichText, Sense, TextEdit, Ui, Vec2, WidgetInfo, WidgetType,
};
use vscene_core::parse_color;

use crate::icons::{self, Icon};
use crate::menu;
use crate::theme::{self, glass, DANGER, SECONDARY, TEXT};

/// A text field that only applies its value once the user is done, so half-typed values never
/// reach the engine.
pub fn text_field(ui: &mut Ui, salt: &str, value: &mut String, hint: &str) {
    let id = ui.id().with(salt);
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| value.clone());
    let width = ui.available_width();
    let r = text_input(ui, id.with("input"), &mut text, |text| edit(text, hint).desired_width(width));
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

/// What the menu of a text field asked for. The field only understands keyboard events, so the
/// window sends them with the next frame.
#[derive(Clone, Copy, Default)]
enum Command {
    #[default]
    Cut,
    Copy,
    Paste,
    SelectAll,
}

/// Turns the last choice from the menu of a text field into input for the next frame.
pub fn pending_input(ctx: &Context, clipboard: impl FnOnce() -> Option<String>) -> Option<Event> {
    let command = ctx.data_mut(|d| d.remove_temp::<Command>(Id::new("text command")))?;
    Some(match command {
        Command::Cut => Event::Cut,
        Command::Copy => Event::Copy,
        Command::Paste => Event::Paste(clipboard()?),
        Command::SelectAll => Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND | Modifiers::CTRL,
        },
    })
}

/// A text field with a menu for the clipboard.
pub fn text_input<'a>(
    ui: &mut Ui,
    id: Id,
    text: &'a mut String,
    build: impl FnOnce(&'a mut String) -> TextEdit<'a>,
) -> Response {
    let before = TextEditState::load(ui.ctx(), id);
    let r = ui.add(build(text).id(id));
    if r.hovered() && ui.input(|i| i.pointer.button_pressed(PointerButton::Secondary)) {
        // Any press moves the cursor, but the menu is about the selection.
        if let Some(state) = before {
            state.store(ui.ctx(), id);
        }
    }
    menu::context(&r, |ui| {
        let range = TextEditState::load(ui.ctx(), id).and_then(|s| s.cursor.char_range());
        let some = range.is_some_and(|c| c.primary.index != c.secondary.index);
        let mut chosen = None;
        if menu::item_if(ui, some, Icon::Cut, "Cut", "Ctrl+X") {
            chosen = Some(Command::Cut);
        }
        if menu::item_if(ui, some, Icon::Copy, "Copy", "Ctrl+C") {
            chosen = Some(Command::Copy);
        }
        if menu::item(ui, Icon::Paste, "Paste", "Ctrl+V") {
            chosen = Some(Command::Paste);
        }
        menu::group(ui);
        if menu::item(ui, Icon::Edit, "Select all", "Ctrl+A") {
            chosen = Some(Command::SelectAll);
        }
        if let Some(c) = chosen {
            ui.data_mut(|d| d.insert_temp(Id::new("text command"), c));
            ui.memory_mut(|m| m.request_focus(id));
            ui.ctx().request_repaint();
        }
    });
    r
}

/// The menu of a number that can be dragged.
pub fn number_menu<T: Copy + PartialEq + std::fmt::Display>(r: &Response, value: &mut T, normal: Option<T>) {
    menu::context(r, |ui| {
        if menu::item(ui, Icon::Edit, "Type a value", "") {
            r.request_focus();
        }
        if let Some(normal) = normal {
            if menu::item_if(ui, *value != normal, Icon::Center, &format!("Reset to {normal}"), "") {
                *value = normal;
            }
        }
    });
}

pub fn color_field(ui: &mut Ui, value: &mut String) {
    let c = parse_color(value).unwrap_or([1.0; 4]);
    let mut c = c.map(|v| (v * 255.0).round() as u8);
    let r = ui.color_edit_button_srgba_unmultiplied(&mut c);
    let clipboard = Id::new("copied color");
    menu::context(&r, |ui| {
        if menu::item(ui, Icon::Copy, "Copy color", value) {
            ui.ctx().copy_text(value.clone());
            ui.data_mut(|d| d.insert_temp(clipboard, value.clone()));
        }
        let copied = ui.data(|d| d.get_temp::<String>(clipboard)).unwrap_or_default();
        if menu::item_if(ui, !copied.is_empty(), Icon::Paste, "Paste color", &copied) {
            *value = copied;
        }
    });
    if r.changed() {
        *value = format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
        if c[3] != 255 {
            value.push_str(&format!("{:02X}", c[3]));
        }
    }
}

/// A field that opens a list.
pub fn dropdown(ui: &mut Ui, text: &str, width: Option<f32>, content: impl FnOnce(&mut Ui)) {
    let max = width.unwrap_or(ui.available_width()) - 42.0;
    let label = theme::line(ui, text, FontId::proportional(14.0), max.max(20.0));
    let size = vec2(width.unwrap_or(label.size().x + 42.0), 32.0);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, ui.is_enabled(), text));
    let hot = ui.ctx().animate_bool(r.id.with("hot"), r.hovered());
    ui.painter().rect_filled(rect, 9.0, glass(20 + (hot * 16.0) as u8));
    theme::place(ui, rect.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, label, TEXT);
    let arrow = Rect::from_center_size(rect.right_center() - vec2(16.0, 0.0), Vec2::splat(14.0));
    icons::paint(ui.painter(), arrow, Icon::Down, TEXT);
    theme::focus_ring(ui, &r, 9.0);
    menu::below(ui, &r, rect.width().max(150.0), content);
}

pub fn choice<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) {
    let current = options.iter().find(|o| o.0 == *value).map_or("", |o| o.1);
    dropdown(ui, current, None, |ui| {
        for (v, label) in options {
            if menu::check(ui, *value == *v, label) {
                *value = *v;
            }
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
