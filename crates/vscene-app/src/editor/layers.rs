//! The layers of the scene, and the properties of the selected one.

use egui::{
    pos2, vec2, Align as Side, Align2, Color32, DragValue, FontId, Layout, Rect, Response, RichText, Sense, Slider,
    Stroke, TextEdit, Ui, Vec2, WidgetInfo, WidgetType,
};
use vscene_core::geometry::fit_into;
use vscene_core::hotkey::Action;
use vscene_core::{Align, Crop, Display, Effect, Fit, Layer, Scene, Source};
use vscene_win::desktop;
use vscene_win::shared::Status;

use super::{shorten, Editor};
use crate::fields::{choice, color_field, dropdown, number_menu, row, text_field, text_input, toggle};
use crate::icons::{self, Icon};
use crate::menu::{self, Pages};
use crate::theme::Hint as _;
use crate::theme::{self, glass, Space, DANGER, GROUND, SECONDARY, TEXT, WARNING};

const EFFECTS: [(Effect, &str); 3] =
    [(Effect::Blackout, "Blackout"), (Effect::Pixelate, "Pixelate"), (Effect::Blur, "Blur")];
const KINDS: [Icon; 6] = [Icon::Window, Icon::Monitor, Icon::Image, Icon::Text, Icon::Color, Icon::Redact];
const LABEL: f32 = 66.0;

/// Id of the layer that is being dragged in the list.
struct DraggedLayer(String);

fn kind_name(kind: Icon) -> &'static str {
    match kind {
        Icon::Window => "Window",
        Icon::Monitor => "Monitor",
        Icon::Image => "Image",
        Icon::Text => "Text",
        Icon::Color => "Color area",
        _ => "Hidden area",
    }
}

/// Not known for sources without a shape of their own, or if the source is missing.
fn natural_size(source: &Source) -> Option<(f32, f32)> {
    desktop::source_size(source).map(|(w, h)| (w as f32, h as f32))
}

/// The name of a box.
fn title(ui: &mut Ui, text: &str) {
    let text = theme::line(ui, text, theme::medium(15.0), ui.available_width());
    ui.label(text);
    ui.add_space(4.0);
}

/// Six buttons over the whole width.
fn six(ui: &mut Ui, buttons: impl FnOnce(&mut Ui, Vec2)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let width = (ui.available_width() - 20.0) / 6.0;
        buttons(ui, vec2(width, 32.0));
    });
}

impl Editor {
    pub(super) fn layer_panel(&mut self, ui: &mut Ui, scene: &mut Scene, scene_id: &str, d: &Display, status: &Status) {
        let room = ui.available_rect_before_wrap();
        let ground = ui.interact(room, ui.id().with("ground"), Sense::click());
        let pages = Pages::new(&ground);
        menu::context(&ground, |ui| self.add_menu(ui, &pages, scene, d));
        // Two boxes over the whole height, so the lower one ends with the canvas.
        let gap = Space::new(ui.ctx().screen_rect()).gap;
        let low = room.height() < 420.0;
        let split = self.list_height.min(room.height() * if low { 0.5 } else { 0.48 }).round();
        let list = Rect::from_min_size(room.min, vec2(room.width(), split));
        let settings = Rect::from_min_max(pos2(room.left(), list.bottom() + gap), room.max);
        super::region(ui, "list", list, Layout::top_down(Side::Min), |ui| {
            ui.painter().add(theme::card().paint(list));
            theme::scroll(ui, "layers", list.height(), 16, 18.0, |ui| self.list(ui, scene, scene_id, d, status, low));
        });
        super::region(ui, "settings", settings, Layout::top_down(Side::Min), |ui| {
            ui.painter().add(theme::card().paint(settings));
            let Some(i) = self.layer.as_ref().and_then(|id| scene.layer_index(id)) else {
                super::centered(ui, settings.shrink(16.0), "Select a layer", FontId::proportional(14.0), SECONDARY);
                return;
            };
            let id = scene.layers[i].id.clone();
            let error = status.layers.get(&format!("{scene_id}/{id}"));
            // Every layer starts at the top.
            theme::scroll(ui, &format!("settings {id}"), settings.height(), 16, 18.0, |ui| {
                if !low {
                    title(ui, &id);
                }
                self.selected_layer(ui, scene, i, d, error);
            });
        });
    }

    fn list(&mut self, ui: &mut Ui, scene: &mut Scene, scene_id: &str, d: &Display, status: &Status, low: bool) {
        // The buttons say enough where room is scarce.
        if !low {
            title(ui, "Layers");
        }
        six(ui, |ui, size| {
            for kind in KINDS {
                let hint = match kind {
                    Icon::Redact => "Add a hidden area. It covers everything below it".into(),
                    _ => format!("Add {}", kind_name(kind).to_lowercase()),
                };
                let r = theme::icon_button(ui, kind, &hint, size, 20);
                self.add_on_click(ui, &r, kind, scene, d);
            }
        });
        ui.add_space(4.0);
        self.layer_list(ui, scene, scene_id, d, status);
        self.list_height = ui.min_rect().height() + 32.0;
    }

    /// Offers the most useful sources in the middle of an empty canvas.
    pub(super) fn empty_scene(&mut self, ui: &mut Ui, view: Rect, scene: &mut Scene, d: &Display) {
        let columns = if view.width() < 400.0 { 2 } else { 4 };
        let size = vec2(92.0, 78.0);
        let block = vec2(size.x * columns as f32 + 8.0 * (columns - 1) as f32, 46.0 + (86 * 4 / columns) as f32);
        let area = Rect::from_center_size(view.center(), block);
        // The background of the scene can have any color.
        ui.painter().rect_filled(area.expand(24.0), 18.0, GROUND.gamma_multiply(0.86));
        let title = Rect::from_min_size(area.min, vec2(area.width(), 26.0));
        super::centered(ui, title, "What do you want to show?", theme::medium(17.0), TEXT);
        for (k, kind) in KINDS.into_iter().take(4).enumerate() {
            let (x, y) = ((k % columns) as f32, (k / columns) as f32);
            let rect = Rect::from_min_size(area.min + vec2(x * (size.x + 8.0), 46.0 + y * (size.y + 8.0)), size);
            let r = ui.interact(rect, ui.id().with(("first", k)), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, kind_name(kind)));
            ui.painter().rect_filled(rect, 12.0, glass(if r.hovered() { 50 } else { 28 }));
            let icon = Rect::from_center_size(rect.center() - vec2(0.0, 12.0), Vec2::splat(22.0));
            icons::paint(ui.painter(), icon, kind, TEXT);
            let label = rect.translate(vec2(0.0, 20.0));
            super::centered(ui, label, kind_name(kind), FontId::proportional(14.0), TEXT);
            theme::focus_ring(ui, &r, 12.0);
            self.add_on_click(ui, &r, kind, scene, d);
        }
    }

    fn add_on_click(&mut self, ui: &Ui, button: &Response, kind: Icon, scene: &mut Scene, d: &Display) {
        match kind {
            Icon::Window => menu::below(ui, button, 320.0, |ui| self.window_list(ui, scene, d)),
            Icon::Monitor => menu::below(ui, button, 250.0, |ui| self.monitor_list(ui, scene, d)),
            _ if button.clicked() => self.add_kind(kind, scene, d),
            _ => {}
        }
    }

    fn window_list(&mut self, ui: &mut Ui, scene: &mut Scene, d: &Display) {
        let all = desktop::windows();
        if all.is_empty() {
            ui.add_enabled_ui(false, |ui| menu::plain(ui, "No window is open"));
        }
        for win in all {
            if menu::plain(ui, &format!("{}  ({})", shorten(&win.title, 40), win.process)) {
                let base = win.process.trim_end_matches(".exe").to_string();
                let source = Source::Window { window_selector: win.title, process: win.process, cursor: false };
                self.add(&base, source, None, scene, d);
            }
        }
    }

    fn monitor_list(&mut self, ui: &mut Ui, scene: &mut Scene, d: &Display) {
        for m in desktop::monitors() {
            if menu::plain(ui, &m.label()) {
                let source = Source::Monitor { monitor_selector: m.id, cursor: true };
                self.add(&m.device, source, None, scene, d);
            }
        }
    }

    /// Adds a layer that needs no choice from a list.
    fn add_kind(&mut self, kind: Icon, scene: &mut Scene, d: &Display) {
        match kind {
            Icon::Image => {
                let types = ["png", "jpg", "jpeg", "webp", "bmp", "gif"];
                if let Some(path) = rfd::FileDialog::new().add_filter("Images", &types).pick_file() {
                    self.add("image", Source::Image { path: path.display().to_string() }, None, scene, d);
                }
            }
            Icon::Text => {
                let source = Source::Text {
                    text: "Text".into(),
                    font: "Segoe UI".into(),
                    size: 64.0,
                    color: "#FFFFFF".into(),
                    bold: false,
                    align: Align::Center,
                };
                self.add("text", source, Some((640.0, 120.0)), scene, d);
            }
            Icon::Color => {
                self.add("color", Source::Color { color: "#5E81F4".into() }, Some((400.0, 200.0)), scene, d);
            }
            _ => self.add("redact", Source::Redact { mode: Effect::Pixelate }, Some((400.0, 200.0)), scene, d),
        }
    }

    fn add(&mut self, base: &str, source: Source, size: Option<(f32, f32)>, scene: &mut Scene, d: &Display) {
        let (w, h) = (d.width as f32, d.height as f32);
        // The first picture is as large as the canvas allows, later ones start smaller on top.
        let picture = if scene.layers.is_empty() { (w, h) } else { (w / 2.0, h / 2.0) };
        let space = size.unwrap_or(picture);
        let (lw, lh) = natural_size(&source).map_or(space, |s| fit_into(s, space));
        let id = scene.free_layer_id(base);
        let (x, y) = ((w - lw) / 2.0, (h - lh) / 2.0);
        scene.layers.push(Layer::new(id.clone(), source, x.round(), y.round(), lw, lh));
        self.layer = Some(id);
    }

    /// For places without a layer.
    pub(super) fn add_menu(&mut self, ui: &mut Ui, pages: &Pages, scene: &mut Scene, d: &Display) {
        match pages.current(ui) {
            Some(Icon::Window) => {
                pages.back(ui, "Add window");
                self.window_list(ui, scene, d);
            }
            Some(_) => {
                pages.back(ui, "Add monitor");
                self.monitor_list(ui, scene, d);
            }
            None => {
                for kind in KINDS {
                    let text = format!("Add {}", kind_name(kind).to_lowercase());
                    if matches!(kind, Icon::Window | Icon::Monitor) {
                        pages.open(ui, kind, &text);
                    } else if menu::item(ui, kind, &text, "") {
                        self.add_kind(kind, scene, d);
                    }
                }
            }
        }
    }

    /// The same menu for a layer in the list and on the canvas.
    pub(super) fn layer_menu(&mut self, ui: &mut Ui, scene: &mut Scene, scene_id: &str, id: &str, d: &Display) {
        let Some(i) = scene.layer_index(id) else {
            ui.close_menu();
            return;
        };
        let last = scene.layers.len() - 1;
        let l = &mut scene.layers[i];
        let (icon, text) = if l.visible { (Icon::Hidden, "Hide") } else { (Icon::Visible, "Show") };
        if menu::item(ui, icon, text, "") {
            l.visible = !l.visible;
        }
        let (icon, text) = if l.locked { (Icon::Unlock, "Unlock") } else { (Icon::Lock, "Lock") };
        if menu::item(ui, icon, text, "") {
            l.locked = !l.locked;
        }
        let keys = self.layer_keys.get(id).cloned().unwrap_or_default();
        if menu::item(ui, Icon::Keyboard, "Hotkey…", &keys) {
            self.record(Action::ToggleLayer { scene: scene_id.into(), layer: id.into() });
        }
        menu::group(ui);
        let (w, h) = (d.width as f32, d.height as f32);
        if menu::item(ui, Icon::Fill, "Fill the canvas", "") {
            (l.x, l.y, l.width, l.height) = (0.0, 0.0, w, h);
        }
        if menu::item(ui, Icon::Center, "Center on the canvas", "") {
            center(l, (w, h));
        }
        if is_picture(&l.source) && menu::item(ui, Icon::Shape, "Use the shape of the source", "") {
            use_shape(l);
        }
        let mut slot = None;
        if last > 0 {
            menu::group(ui);
            for (enabled, icon, text, to) in [
                (i < last, Icon::ToFront, "Bring to front", last + 1),
                (i < last, Icon::MoveUp, "Move up", i + 2),
                (i > 0, Icon::MoveDown, "Move down", i.saturating_sub(1)),
                (i > 0, Icon::ToBack, "Send to back", 0),
            ] {
                if menu::item_if(ui, enabled, icon, text, "") {
                    slot = Some(to);
                }
            }
        }
        menu::group(ui);
        if menu::item(ui, Icon::Copy, "Duplicate", "") {
            self.duplicate(scene, i);
        } else if menu::delete(ui, "Delete", "Del") {
            scene.layers.remove(i);
            self.layer = None;
        } else if let Some(slot) = slot {
            scene.move_layer(i, slot);
        }
    }

    fn duplicate(&mut self, scene: &mut Scene, i: usize) {
        let mut copy = scene.layers[i].clone();
        copy.id = scene.free_layer_id(&copy.id);
        copy.x += 20.0;
        copy.y += 20.0;
        self.layer = Some(copy.id.clone());
        scene.layers.insert(i + 1, copy);
    }

    fn layer_list(&mut self, ui: &mut Ui, scene: &mut Scene, scene_id: &str, d: &Display, status: &Status) {
        let mut moved = None;
        let mut menus = Vec::new();
        ui.spacing_mut().item_spacing.y = 2.0;
        for i in (0..scene.layers.len()).rev() {
            let l = &mut scene.layers[i];
            let error = status.layers.get(&format!("{scene_id}/{}", l.id));
            let r = layer_row(ui, l, self.layer.as_ref() == Some(&l.id), error);
            if r.clicked() || r.secondary_clicked() {
                self.layer = Some(l.id.clone());
            }
            r.dnd_set_drag_payload(DraggedLayer(l.id.clone()));
            if let Some(dragged) = r.dnd_hover_payload::<DraggedLayer>() {
                // The list shows the top layer first, so the upper half of a row means "above it".
                let above = ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| p.y < r.rect.center().y);
                let y = if above { r.rect.top() - 1.0 } else { r.rect.bottom() + 1.0 };
                ui.painter().hline(r.rect.x_range(), y, Stroke::new(2.0_f32, Color32::WHITE));
                if r.dnd_release_payload::<DraggedLayer>().is_some() {
                    moved = Some((dragged.0.clone(), if above { i + 1 } else { i }));
                }
            }
            let r = match self.layer_keys.get(&l.id) {
                Some(keys) => r.hint(format!("{keys} shows or hides it")),
                None => r,
            };
            menus.push((r, l.id.clone()));
        }
        for (r, id) in menus {
            menu::context(&r, |ui| self.layer_menu(ui, scene, scene_id, &id, d));
        }
        ui.spacing_mut().item_spacing.y = 8.0;
        if let Some((id, slot)) = moved {
            if let Some(from) = scene.layer_index(&id) {
                scene.move_layer(from, slot);
            }
            self.layer = Some(id);
        }
    }

    fn selected_layer(&mut self, ui: &mut Ui, scene: &mut Scene, i: usize, d: &Display, error: Option<&String>) {
        let count = scene.layers.len();
        let canvas = (d.width as f32, d.height as f32);
        let mut target = None;
        let mut copy = false;
        let mut delete = false;
        six(ui, |ui, size| {
            // Dragging needs a steady hand, so the order can also be changed with buttons.
            ui.add_enabled_ui(i + 1 < count, |ui| {
                if theme::icon_button(ui, Icon::MoveUp, "Move up", size, 20).clicked() {
                    target = Some(i + 2);
                }
            });
            ui.add_enabled_ui(i > 0, |ui| {
                if theme::icon_button(ui, Icon::MoveDown, "Move down", size, 20).clicked() {
                    target = Some(i.saturating_sub(1));
                }
            });
            let l = &mut scene.layers[i];
            if theme::icon_button(ui, Icon::Fill, "Fill the canvas", size, 20).clicked() {
                (l.x, l.y, l.width, l.height) = (0.0, 0.0, canvas.0, canvas.1);
            }
            if theme::icon_button(ui, Icon::Center, "Center on the canvas", size, 20).clicked() {
                center(l, canvas);
            }
            copy = theme::icon_button(ui, Icon::Copy, "Duplicate", size, 20).clicked();
            delete = theme::colored_icon_button(ui, Icon::Trash, "Delete (Del)", size, 20, DANGER).clicked();
        });
        ui.add_space(4.0);
        if let Some(e) = error {
            ui.colored_label(WARNING, e);
        }
        let l = &mut scene.layers[i];
        ui.push_id(l.id.clone(), |ui| {
            source_properties(ui, &mut l.source);
            ui.add_space(4.0);
            placement(ui, l);
            appearance(ui, l, canvas);
        });
        if copy {
            self.duplicate(scene, i);
        } else if delete {
            scene.layers.remove(i);
            self.layer = None;
        } else if let Some(slot) = target {
            scene.move_layer(i, slot);
        }
    }
}

/// A selectable entry of the list that can also be dragged, with a switch for its visibility.
fn layer_row(ui: &mut Ui, l: &mut Layer, selected: bool, error: Option<&String>) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click_and_drag());
    r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), selected, &l.id));
    let fill = match (selected, r.hovered() || r.dragged()) {
        (true, _) => glass(34),
        (false, true) => glass(16),
        _ => Color32::TRANSPARENT,
    };
    ui.painter().rect_filled(rect, 9.0, fill);
    theme::focus_ring(ui, &r, 9.0);
    let color = match (error.is_some(), l.visible) {
        (true, _) => WARNING,
        (_, true) => TEXT,
        _ => SECONDARY,
    };
    let middle = |x: f32| Rect::from_center_size(pos2(x, rect.center().y), Vec2::splat(16.0));
    icons::paint(ui.painter(), middle(rect.left() + 18.0), (&l.source).into(), color);
    // The color alone would not tell everyone that something is wrong.
    let room = rect.width() - 36.0 - 66.0 - if error.is_some() { 20.0 } else { 0.0 };
    let name = theme::line(ui, &l.id, FontId::proportional(14.0), room);
    theme::place(ui, pos2(rect.left() + 36.0, rect.center().y), Align2::LEFT_CENTER, name, color);
    if error.is_some() {
        let at = middle(rect.right() - 74.0);
        ui.painter().circle_filled(at.center(), 7.5, WARNING);
        super::centered(ui, at, "!", theme::semibold(12.0), Color32::BLACK);
    }

    let lock = Rect::from_min_max(pos2(rect.right() - 32.0, rect.top()), rect.max);
    let (icon, hint) = match l.locked {
        true => (Icon::Lock, "Unlock this layer"),
        false => (Icon::Unlock, "Lock this layer, so the mouse cannot change it on the canvas"),
    };
    if row_switch(ui, &r, lock, icon, l.locked, "Locked", hint) {
        l.locked = !l.locked;
    }
    let eye = lock.translate(vec2(-28.0, 0.0));
    let (icon, hint) = match l.visible {
        true => (Icon::Visible, "Hide this layer"),
        false => (Icon::Hidden, "Show this layer"),
    };
    if row_switch(ui, &r, eye, icon, !l.visible, "Hidden", hint) {
        l.visible = !l.visible;
    }
    match error {
        Some(e) => r.hint(e),
        None => r,
    }
}

/// A small symbol in a row. It stays quiet until its state differs from the usual one.
fn row_switch(ui: &Ui, row: &Response, area: Rect, icon: Icon, on: bool, name: &str, hint: &str) -> bool {
    let r = ui.interact(area, row.id.with(name), Sense::click());
    r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), on, name));
    let hot = ui.ctx().animate_bool(r.id.with("hot"), r.hovered());
    let place = Rect::from_center_size(area.center(), Vec2::splat(27.0));
    ui.painter().rect_filled(place, 8.0, glass((hot * 26.0) as u8));
    let quiet = if row.contains_pointer() { SECONDARY } else { SECONDARY.gamma_multiply(0.62) };
    let color = theme::mix(if on { TEXT } else { quiet }, TEXT, hot);
    icons::paint(ui.painter(), Rect::from_center_size(area.center(), Vec2::splat(16.0)), icon, color);
    theme::focus_ring(ui, &r, 8.0);
    r.hint(hint).clicked()
}

fn number(ui: &mut Ui, prefix: &str, value: &mut f32, min: f32, width: f32) {
    // Four digits must fit, or the panel would grow.
    ui.spacing_mut().button_padding.x = 4.0;
    let input = DragValue::new(value).range(min..=20_000.0).max_decimals(1).prefix(prefix);
    let r = ui.add_sized([width, 32.0], input);
    number_menu(&r, value, None);
}

fn pair(ui: &mut Ui, label: &str, (a, x): (&str, &mut f32), (b, y): (&str, &mut f32), min: f32) {
    row(ui, label, LABEL, |ui| {
        let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
        number(ui, a, x, min, width);
        number(ui, b, y, min, width);
    });
}

fn placement(ui: &mut Ui, l: &mut Layer) {
    pair(ui, "Position", ("X  ", &mut l.x), ("Y  ", &mut l.y), -20_000.0);
    pair(ui, "Size", ("W  ", &mut l.width), ("H  ", &mut l.height), 1.0);
    row(ui, "Rotation", LABEL, |ui| {
        let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
        let input = DragValue::new(&mut l.rotation_deg).range(-360.0..=360.0).suffix("°");
        let r = ui.add_sized([width, 32.0], input);
        number_menu(&r, &mut l.rotation_deg, Some(0.0));
    });
}

fn appearance(ui: &mut Ui, l: &mut Layer, canvas: (f32, f32)) {
    if matches!(l.source, Source::Redact { .. }) {
        return;
    }
    row(ui, "Opacity", LABEL, |ui| {
        let mut percent = (l.opacity * 100.0).round();
        ui.spacing_mut().slider_width = (ui.available_width() - 70.0).max(40.0);
        let value = Slider::new(&mut percent, 0.0..=100.0).suffix("%").integer();
        if ui.add(value).changed() {
            l.opacity = percent / 100.0;
        }
    });
    if matches!(l.source, Source::Color { .. }) {
        return;
    }
    row(ui, "Fit", LABEL, |ui| {
        let fits = [(Fit::Contain, "Show all"), (Fit::Cover, "Fill, cut off rest"), (Fit::Stretch, "Stretch")];
        choice(ui, &mut l.fit, &fits);
    });
    row(ui, "Effect", LABEL, |ui| {
        let mut effects = vec![(None, "None")];
        effects.extend(EFFECTS.map(|(e, n)| (Some(e), n)));
        choice(ui, &mut l.effect, &effects);
    });
    let mut part = l.crop.is_some();
    toggle(ui, "Show only a part", &mut part);
    if part != l.crop.is_some() {
        l.crop = part.then_some(Crop { x: 0.0, y: 0.0, width: canvas.0, height: canvas.1 });
    }
    if let Some(c) = &mut l.crop {
        pair(ui, "From", ("X  ", &mut c.x), ("Y  ", &mut c.y), 0.0);
        pair(ui, "Part", ("W  ", &mut c.width), ("H  ", &mut c.height), 1.0);
    }
    if is_picture(&l.source)
        && ui.button("Use the shape of the source").hint("Shows all of it without borders").clicked()
    {
        use_shape(l);
    }
}

fn is_picture(source: &Source) -> bool {
    matches!(source, Source::Window { .. } | Source::Monitor { .. } | Source::Image { .. })
}

fn center(l: &mut Layer, (w, h): (f32, f32)) {
    (l.x, l.y) = (((w - l.width) / 2.0).round(), ((h - l.height) / 2.0).round());
}

/// Makes the layer show all of its source without borders.
fn use_shape(l: &mut Layer) {
    if let Some((sw, sh)) = natural_size(&l.source) {
        let size = l.crop.map_or((sw, sh), |c| (c.width.min(sw - c.x), c.height.min(sh - c.y)));
        let size = if size.0 > 0.0 && size.1 > 0.0 { size } else { (sw, sh) };
        let (w, h) = fit_into(size, (l.width, l.height));
        (l.x, l.y) = ((l.x + (l.width - w) / 2.0).round(), (l.y + (l.height - h) / 2.0).round());
        (l.width, l.height, l.fit) = (w, h, Fit::Contain);
    }
}

fn source_properties(ui: &mut Ui, source: &mut Source) {
    match source {
        Source::Window { window_selector, process, cursor } => {
            row(ui, "Title", LABEL, |ui| text_field(ui, "title", window_selector, "any window"));
            row(ui, "Program", LABEL, |ui| text_field(ui, "process", process, "any program"));
            toggle(ui, "Show mouse pointer", cursor);
        }
        Source::Monitor { monitor_selector, cursor } => {
            let all = desktop::monitors();
            let current =
                desktop::find_monitor(&all, monitor_selector).map_or_else(|| "not connected".into(), |m| m.label());
            let width = ui.available_width();
            dropdown(ui, &current, Some(width), |ui| {
                for m in &all {
                    if menu::check(ui, *monitor_selector == m.id, &m.label()) {
                        *monitor_selector = m.id.clone();
                    }
                }
            });
            toggle(ui, "Show mouse pointer", cursor);
        }
        Source::Image { path } => row(ui, "File", LABEL, |ui| text_field(ui, "path", path, "path")),
        Source::Text { text, font, size, color, bold, align } => {
            let id = ui.id().with("text");
            text_input(ui, id, text, |text| {
                TextEdit::multiline(text).desired_rows(2).desired_width(f32::INFINITY).margin(vec2(10.0, 7.0))
            })
            .hint("Filled in for you: {time} {date} {fps} {frametime} {scene}");
            row(ui, "Font", LABEL, |ui| text_field(ui, "font", font, "Segoe UI"));
            row(ui, "Style", LABEL, |ui| {
                let width = (ui.available_width() - 92.0).min(80.0);
                ui.spacing_mut().button_padding.x = 6.0;
                let r = ui.add_sized([width, 32.0], DragValue::new(size).range(4.0..=1000.0).suffix(" px"));
                number_menu(&r, size, Some(64.0));
                color_field(ui, color);
                let style = if *bold { theme::semibold(15.0) } else { FontId::proportional(15.0) };
                if ui.selectable_label(*bold, RichText::new("B").font(style)).hint("Bold").clicked() {
                    *bold = !*bold;
                }
            });
            theme::segments(ui, align, &[(Align::Left, "Left"), (Align::Center, "Center"), (Align::Right, "Right")]);
        }
        Source::Color { color } => row(ui, "Color", LABEL, |ui| color_field(ui, color)),
        Source::Redact { mode } => {
            theme::segments(ui, mode, &EFFECTS);
            if *mode != Effect::Blackout {
                let how = if *mode == Effect::Blur { "Blurred" } else { "Pixelated" };
                let hint = format!("Use Blackout for passwords. {how} text can sometimes be reconstructed.");
                ui.label(RichText::new(hint).size(13.0).color(WARNING));
            }
        }
    }
}
