//! The layers of the scene, and the properties of the selected one.

use egui::{
    pos2, vec2, AboveOrBelow, Align as Side, Align2, Color32, DragValue, FontId, Layout, Rect, Response, RichText,
    ScrollArea, Sense, Slider, Stroke, TextEdit, Ui, Vec2, WidgetInfo, WidgetType,
};
use vscene_core::geometry::fit_into;
use vscene_core::{Align, Crop, Display, Effect, Fit, Layer, Scene, Source};
use vscene_win::desktop;
use vscene_win::shared::Status;

use super::{shorten, Editor};
use crate::fields::{choice, color_field, combo, menu, row, text_field, toggle};
use crate::icons::{self, Icon};
use crate::theme::{self, glass, DANGER, GROUND, SECONDARY, TEXT, WARNING};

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

impl Editor {
    pub(super) fn layer_panel(&mut self, ui: &mut Ui, scene: &mut Scene, scene_id: &str, d: &Display, status: &Status) {
        let height = ui.available_height() - 32.0;
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
                ui.label(RichText::new("Layers").font(theme::medium(15.0)));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let width = (ui.available_width() - 25.0) / 6.0;
                    for kind in KINDS {
                        let hint = match kind {
                            Icon::Redact => "Add a hidden area. It covers everything below it".into(),
                            _ => format!("Add {}", kind_name(kind).to_lowercase()),
                        };
                        let r = theme::icon_button(ui, kind, &hint, vec2(width, 34.0), 20);
                        self.add_on_click(ui, &r, kind, scene, d);
                    }
                });
                self.layer_list(ui, scene, scene_id, status);
                let selected = self.layer.as_ref().and_then(|id| scene.layer_index(id));
                if let Some(i) = selected {
                    ui.add_space(4.0);
                    ui.separator();
                    let error = status.layers.get(&format!("{scene_id}/{}", scene.layers[i].id));
                    self.selected_layer(ui, scene, i, d, error);
                }
            });
        });
    }

    /// Offers the most useful sources in the middle of an empty canvas.
    pub(super) fn empty_scene(&mut self, ui: &mut Ui, view: Rect, scene: &mut Scene, d: &Display) {
        let columns = if view.width() < 400.0 { 2 } else { 4 };
        let size = vec2(92.0, 78.0);
        let block = vec2(size.x * columns as f32 + 8.0 * (columns - 1) as f32, 46.0 + (86 * 4 / columns) as f32);
        let area = Rect::from_center_size(view.center(), block);
        // The background of the scene can have any color.
        ui.painter().rect_filled(area.expand(20.0), 18.0, GROUND.gamma_multiply(0.86));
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
        let (w, h) = (d.width as f32, d.height as f32);
        // The first picture is as large as the canvas allows, later ones start smaller on top.
        let picture = if scene.layers.is_empty() { (w, h) } else { (w / 2.0, h / 2.0) };
        let mut add = |base: &str, source: Source, space: (f32, f32)| {
            let (lw, lh) = natural_size(&source).map_or(space, |s| fit_into(s, space));
            let id = scene.free_layer_id(base);
            let (x, y) = ((w - lw) / 2.0, (h - lh) / 2.0);
            scene.layers.push(Layer::new(id.clone(), source, x.round(), y.round(), lw, lh));
            self.layer = Some(id);
        };
        match kind {
            Icon::Window => menu(ui, button, AboveOrBelow::Below, 320.0, |ui| {
                let all = desktop::windows();
                if all.is_empty() {
                    ui.colored_label(SECONDARY, "No window is open");
                }
                for win in all {
                    let label = format!("{}  ({})", shorten(&win.title, 40), win.process);
                    if ui.selectable_label(false, label).clicked() {
                        let base = win.process.trim_end_matches(".exe").to_string();
                        let source = Source::Window { window_selector: win.title, process: win.process, cursor: false };
                        add(&base, source, picture);
                    }
                }
            }),
            Icon::Monitor => menu(ui, button, AboveOrBelow::Below, 240.0, |ui| {
                for m in desktop::monitors() {
                    if ui.selectable_label(false, m.label()).clicked() {
                        add(&m.device, Source::Monitor { monitor_selector: m.id, cursor: true }, picture);
                    }
                }
            }),
            _ if !button.clicked() => {}
            Icon::Image => {
                let types = ["png", "jpg", "jpeg", "webp", "bmp", "gif"];
                if let Some(path) = rfd::FileDialog::new().add_filter("Images", &types).pick_file() {
                    add("image", Source::Image { path: path.display().to_string() }, picture);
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
                add("text", source, (640.0, 120.0));
            }
            Icon::Color => add("color", Source::Color { color: "#5E81F4".into() }, (400.0, 200.0)),
            _ => add("redact", Source::Redact { mode: Effect::Pixelate }, (400.0, 200.0)),
        }
    }

    fn layer_list(&mut self, ui: &mut Ui, scene: &mut Scene, scene_id: &str, status: &Status) {
        let mut moved = None;
        ui.spacing_mut().item_spacing.y = 2.0;
        for i in (0..scene.layers.len()).rev() {
            let l = &mut scene.layers[i];
            let error = status.layers.get(&format!("{scene_id}/{}", l.id));
            let r = layer_row(ui, l, self.layer.as_ref() == Some(&l.id), error);
            if r.clicked() {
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
        }
        ui.spacing_mut().item_spacing.y = 7.0;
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
        ui.horizontal(|ui| {
            let kind = kind_name((&scene.layers[i].source).into());
            ui.label(RichText::new(kind).font(theme::medium(15.0)));
            // Dragging needs a steady hand, so the order can also be changed with buttons.
            ui.with_layout(Layout::right_to_left(Side::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let size = Vec2::splat(30.0);
                ui.add_enabled_ui(i > 0, |ui| {
                    if theme::icon_button(ui, Icon::MoveDown, "Move down", size, 0).clicked() {
                        target = Some(i.saturating_sub(1));
                    }
                });
                ui.add_enabled_ui(i + 1 < count, |ui| {
                    if theme::icon_button(ui, Icon::MoveUp, "Move up", size, 0).clicked() {
                        target = Some(i + 2);
                    }
                });
            });
        });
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
        ui.add_space(4.0);
        let mut copy = false;
        let mut delete = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = if ui.available_width() < 220.0 { 8.0 } else { 14.0 };
            if theme::text_button(ui, "Fill", TEXT).on_hover_text("Make it as large as the canvas").clicked() {
                (l.x, l.y, l.width, l.height) = (0.0, 0.0, canvas.0, canvas.1);
            }
            let (lock, hint) = match l.locked {
                true => ("Unlock", "Allow changes on the canvas"),
                false => ("Lock", "Protect it from changes on the canvas"),
            };
            if theme::text_button(ui, lock, TEXT).on_hover_text(hint).clicked() {
                l.locked = !l.locked;
            }
            copy = theme::text_button(ui, "Duplicate", TEXT).clicked();
            ui.with_layout(Layout::right_to_left(Side::Center), |ui| {
                delete = theme::text_button(ui, "Delete", DANGER).clicked();
            });
        });
        if copy {
            let mut copy = scene.layers[i].clone();
            copy.id = scene.free_layer_id(&copy.id);
            copy.x += 20.0;
            copy.y += 20.0;
            self.layer = Some(copy.id.clone());
            scene.layers.insert(i + 1, copy);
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
    let room = rect.width() - 36.0 - 38.0 - if error.is_some() { 20.0 } else { 0.0 };
    let name = theme::line(ui, &l.id, FontId::proportional(14.0), room);
    theme::place(ui, pos2(rect.left() + 36.0, rect.center().y), Align2::LEFT_CENTER, name, color);
    if error.is_some() {
        let at = middle(rect.right() - 46.0);
        ui.painter().circle_filled(at.center(), 7.5, WARNING);
        super::centered(ui, at, "!", theme::semibold(12.0), Color32::BLACK);
    }

    let button = Rect::from_min_max(pos2(rect.right() - 36.0, rect.top()), rect.max);
    let eye = ui.interact(button, r.id.with("eye"), Sense::click());
    eye.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), l.visible, "Visible"));
    if eye.clicked() {
        l.visible = !l.visible;
    }
    let icon = if l.visible { Icon::Visible } else { Icon::Hidden };
    let color = if eye.hovered() || selected { TEXT } else { SECONDARY };
    icons::paint(ui.painter(), middle(button.center().x), icon, color);
    theme::focus_ring(ui, &eye, 9.0);
    eye.on_hover_text(if l.visible { "Hide this layer" } else { "Show this layer" });
    match error {
        Some(e) => r.on_hover_text(e),
        None => r,
    }
}

fn number(ui: &mut Ui, prefix: &str, value: &mut f32, min: f32, width: f32) {
    // Four digits must fit, or the panel would grow.
    ui.spacing_mut().button_padding.x = 4.0;
    let input = DragValue::new(value).range(min..=20_000.0).max_decimals(1).prefix(prefix);
    ui.add_sized([width, 32.0], input);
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
        ui.add_sized([width, 32.0], DragValue::new(&mut l.rotation_deg).range(-360.0..=360.0).suffix("°"));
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
        choice(ui, "fit", &mut l.fit, &fits);
    });
    row(ui, "Effect", LABEL, |ui| {
        let mut effects = vec![(None, "None")];
        effects.extend(EFFECTS.map(|(e, n)| (Some(e), n)));
        choice(ui, "effect", &mut l.effect, &effects);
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
    let picture = matches!(l.source, Source::Window { .. } | Source::Monitor { .. } | Source::Image { .. });
    if picture && ui.button("Use the shape of the source").on_hover_text("Shows all of it without borders").clicked() {
        if let Some((sw, sh)) = natural_size(&l.source) {
            let size = l.crop.map_or((sw, sh), |c| (c.width.min(sw - c.x), c.height.min(sh - c.y)));
            let size = if size.0 > 0.0 && size.1 > 0.0 { size } else { (sw, sh) };
            let (w, h) = fit_into(size, (l.width, l.height));
            (l.x, l.y) = ((l.x + (l.width - w) / 2.0).round(), (l.y + (l.height - h) / 2.0).round());
            (l.width, l.height, l.fit) = (w, h, Fit::Contain);
        }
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
            combo("monitor").selected_text(current).width(width).truncate().show_ui(ui, |ui| {
                for m in &all {
                    ui.selectable_value(monitor_selector, m.id.clone(), m.label());
                }
            });
            toggle(ui, "Show mouse pointer", cursor);
        }
        Source::Image { path } => row(ui, "File", LABEL, |ui| text_field(ui, "path", path, "path")),
        Source::Text { text, font, size, color, bold, align } => {
            let input = TextEdit::multiline(text).desired_rows(2).desired_width(f32::INFINITY);
            ui.add(input.margin(vec2(10.0, 7.0)))
                .on_hover_text("Filled in for you: {time} {date} {fps} {frametime} {scene}");
            row(ui, "Font", LABEL, |ui| text_field(ui, "font", font, "Segoe UI"));
            row(ui, "Style", LABEL, |ui| {
                let width = (ui.available_width() - 92.0).min(80.0);
                ui.spacing_mut().button_padding.x = 6.0;
                ui.add_sized([width, 32.0], DragValue::new(size).range(4.0..=1000.0).suffix(" px"));
                color_field(ui, color);
                let style = if *bold { theme::semibold(15.0) } else { FontId::proportional(15.0) };
                if ui.selectable_label(*bold, RichText::new("B").font(style)).on_hover_text("Bold").clicked() {
                    *bold = !*bold;
                }
            });
            theme::segments(ui, align, &[(Align::Left, "Left"), (Align::Center, "Center"), (Align::Right, "Right")]);
        }
        Source::Color { color } => row(ui, "Color", LABEL, |ui| color_field(ui, color)),
        Source::Redact { mode } => {
            ui.colored_label(SECONDARY, "Hide with");
            theme::segments(ui, mode, &EFFECTS);
            if *mode != Effect::Blackout {
                let how = if *mode == Effect::Blur { "Blurred" } else { "Pixelated" };
                let hint = format!("Use Blackout for passwords. {how} text can sometimes be reconstructed.");
                ui.label(RichText::new(hint).size(13.0).color(WARNING));
            }
        }
    }
}
