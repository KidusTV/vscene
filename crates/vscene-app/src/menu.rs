//! One look for all menus, whether they open from a button or with a right click.

use egui::{
    pos2, vec2, AboveOrBelow, Align2, Color32, FontId, Id, PopupCloseBehavior, Rect, Response, Sense, Ui, Vec2,
    WidgetInfo, WidgetType,
};

use crate::icons::{self, Icon};
use crate::theme::{self, glass, DANGER, SECONDARY, TEXT};

const WIDTH: f32 = 252.0;
/// For pages with the titles of windows.
const WIDE: f32 = 320.0;

/// One row. Keeps the menu open; [`item`] is the usual choice.
fn entry(ui: &mut Ui, icon: Option<Icon>, text: &str, key: &str, color: Color32) -> Response {
    let width = ui.available_width();
    let key = theme::line(ui, key, FontId::proportional(12.5), width * 0.45);
    let taken = 46.0 + if key.size().x > 0.0 { key.size().x + 14.0 } else { 0.0 };
    let label = theme::line(ui, text, FontId::proportional(14.0), width - taken);
    let sense = if ui.is_enabled() { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(vec2(width, 32.0), sense);
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), text));
    if ui.is_enabled() && (r.hovered() || r.has_focus()) {
        let fill = if color == DANGER { DANGER.gamma_multiply(0.18) } else { glass(30) };
        ui.painter().rect_filled(rect, 8.0, fill);
    }
    if let Some(icon) = icon {
        let at = Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), Vec2::splat(15.0));
        icons::paint(ui.painter(), at, icon, if color == TEXT { SECONDARY } else { color });
    }
    theme::place(ui, pos2(rect.left() + 36.0, rect.center().y), Align2::LEFT_CENTER, label, color);
    theme::place(ui, pos2(rect.right() - 10.0, rect.center().y), Align2::RIGHT_CENTER, key, SECONDARY);
    r
}

fn close_after(ui: &mut Ui, r: &Response) -> bool {
    if r.clicked() {
        ui.close_menu();
    }
    r.clicked()
}

pub fn item(ui: &mut Ui, icon: Icon, text: &str, key: &str) -> bool {
    let r = entry(ui, Some(icon), text, key, TEXT);
    close_after(ui, &r)
}

pub fn item_if(ui: &mut Ui, enabled: bool, icon: Icon, text: &str, key: &str) -> bool {
    ui.add_enabled_ui(enabled, |ui| item(ui, icon, text, key)).inner
}

/// An entry of a list with one choice.
pub fn check(ui: &mut Ui, selected: bool, text: &str) -> bool {
    check_with(ui, selected, text, "")
}

/// Like [`check`], with a short explanation at the right edge.
pub fn check_with(ui: &mut Ui, selected: bool, text: &str, note: &str) -> bool {
    let r = entry(ui, selected.then_some(Icon::Check), text, note, TEXT);
    close_after(ui, &r)
}

pub fn plain(ui: &mut Ui, text: &str) -> bool {
    check(ui, false, text)
}

pub fn delete(ui: &mut Ui, text: &str, key: &str) -> bool {
    let r = entry(ui, Some(Icon::Trash), text, key, DANGER);
    close_after(ui, &r)
}

/// For things that cannot be undone: the first click only asks.
pub fn confirmed_delete(ui: &mut Ui, text: &str, question: &str) -> bool {
    let id = ui.id().with(text);
    let now = ui.ctx().cumulative_pass_nr();
    let asked = ui.data(|d| d.get_temp::<u64>(id)).is_some_and(|seen| now <= seen + 1);
    let r = entry(ui, Some(Icon::Trash), if asked { question } else { text }, "", DANGER);
    let clicked = r.clicked();
    ui.data_mut(|d| match asked != clicked {
        true => d.insert_temp(id, now),
        false => d.remove::<u64>(id),
    });
    if asked && clicked {
        ui.close_menu();
    }
    asked && clicked
}

/// A thin line between groups.
pub fn group(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().hline(rect.shrink2(vec2(8.0, 0.0)).x_range(), rect.center().y, egui::Stroke::new(1.0_f32, glass(26)));
}

fn body(ui: &mut Ui, width: f32, content: impl FnOnce(&mut Ui)) {
    let now = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|d| d.insert_temp(Id::new("open menu"), now));
    ui.set_width(width);
    // The layers have the longest menu, and it should fit without scrolling.
    let height = (ui.ctx().screen_rect().height() - 24.0).min(500.0);
    ui.set_max_height(height);
    ui.spacing_mut().item_spacing.y = 1.0;
    theme::scroll(ui, "menu", height, 6, 14.0, content);
}

/// Opens a menu when `button` is clicked. A click on an entry closes it.
pub fn below(ui: &Ui, button: &Response, width: f32, content: impl FnOnce(&mut Ui)) {
    let id = button.id.with("menu");
    if button.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    egui::popup_above_or_below_widget(ui, id, button, AboveOrBelow::Below, PopupCloseBehavior::CloseOnClick, |ui| {
        body(ui, width, content)
    });
}

/// Whether any menu was open in the last frame.
pub fn is_open(ctx: &egui::Context) -> bool {
    let now = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<u64>(Id::new("open menu"))).is_some_and(|seen| now <= seen + 1)
}

/// Opens a menu at the pointer when `target` is clicked with the right mouse button.
pub fn context(target: &Response, content: impl FnOnce(&mut Ui)) {
    let page = target.ctx.data(|d| d.get_temp::<Icon>(target.id.with("page")));
    target.context_menu(|ui| body(ui, if page.is_some() { WIDE } else { WIDTH }, content));
}

/// Lets a menu show a second page in place, for example the list of open windows.
pub struct Pages(Id);

impl Pages {
    /// Every menu starts with its first page.
    pub fn new(target: &Response) -> Self {
        let id = target.id.with("page");
        if target.secondary_clicked() {
            target.ctx.data_mut(|d| d.remove::<Icon>(id));
        }
        Self(id)
    }

    pub fn current(&self, ui: &Ui) -> Option<Icon> {
        ui.data(|d| d.get_temp(self.0))
    }

    pub fn open(&self, ui: &mut Ui, icon: Icon, text: &str) {
        if entry(ui, Some(icon), text, "›", TEXT).clicked() {
            ui.data_mut(|d| d.insert_temp(self.0, icon));
        }
    }

    pub fn back(&self, ui: &mut Ui, text: &str) {
        if entry(ui, Some(Icon::Left), text, "", SECONDARY).clicked() {
            ui.data_mut(|d| d.remove::<Icon>(self.0));
        }
        group(ui);
    }
}
