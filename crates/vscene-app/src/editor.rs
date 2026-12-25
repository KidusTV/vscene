//! Panels around the canvas. All edits go through [`Shared::replace_from`], which validates them.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use egui::{
    pos2, vec2, Align2, Button, Color32, ComboBox, CornerRadius, DragValue, Rect, Response, RichText, ScrollArea,
    Sense, Slider, Stroke, StrokeKind, TextStyle, Ui, WidgetInfo, WidgetType,
};
use vscene_core::geometry::fit_into;
use vscene_core::{free_id, parse_color, Align, Config, Crop, Display, Effect, Fit, Layer, Scene, Source};
use vscene_win::gpu::Texture;
use vscene_win::shared::{lock, Preview, Status, UiEvent};
use vscene_win::Shared;
use vscene_win::{desktop, own_screen};

use crate::canvas::Canvas;
use crate::screen::ScreenSetup;
use crate::theme::{ACCENT, ON_WARNING, SECONDARY, SELECTED, WARNING};

const SIZES: [(u32, u32); 5] = [(1280, 720), (1600, 900), (1920, 1080), (2560, 1440), (3840, 2160)];
const RATES: [u32; 6] = [30, 50, 60, 75, 120, 144];

pub struct Editor {
    shared: Arc<Shared>,
    display: String,
    layer: Option<String>,
    canvas: Canvas,
    profile_name: String,
    screen: ScreenSetup,
    pub problem: Option<String>,
}

/// Id of the layer that is being dragged in the layer list.
struct DraggedLayer(String);

/// A text field that only applies its value once the user is done, so half-typed values never
/// reach the engine.
fn text_field(ui: &mut Ui, salt: &str, value: &mut String, hint: &str) -> bool {
    let id = ui.id().with(salt);
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| value.clone());
    let r = ui.add(
        egui::TextEdit::singleline(&mut text)
            .hint_text(RichText::new(hint).color(SECONDARY))
            .desired_width(f32::INFINITY),
    );
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
        return false;
    }
    ui.data_mut(|d| d.remove::<String>(id));
    if r.lost_focus() && *value != text {
        *value = text;
        return true;
    }
    false
}

fn color_field(ui: &mut Ui, value: &mut String) {
    let c = parse_color(value).unwrap_or([1.0; 4]);
    let mut c = c.map(|v| (v * 255.0).round() as u8);
    if ui.color_edit_button_srgba_unmultiplied(&mut c).changed() {
        *value = format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
        if c[3] != 255 {
            value.push_str(&format!("{:02X}", c[3]));
        }
    }
}

fn choice<T: PartialEq + Copy>(ui: &mut Ui, salt: &str, value: &mut T, options: &[(T, &str)]) {
    let current = options.iter().find(|o| o.0 == *value).map_or("", |o| o.1);
    ComboBox::from_id_salt(salt).selected_text(current).show_ui(ui, |ui| {
        for (v, label) in options {
            ui.selectable_value(value, *v, *label);
        }
    });
}

const EFFECTS: [(Effect, &str); 3] =
    [(Effect::Blackout, "Blackout"), (Effect::Pixelate, "Pixelate"), (Effect::Blur, "Blur")];

fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.into()
    } else {
        s.chars().take(max - 1).chain(['…']).collect()
    }
}

impl Editor {
    pub fn new(shared: Arc<Shared>, problem: Option<String>) -> Self {
        Self {
            shared,
            display: String::new(),
            layer: None,
            canvas: Canvas::default(),
            profile_name: String::new(),
            screen: ScreenSetup::default(),
            problem,
        }
    }

    /// Suggests the own screen for the first display.
    pub fn offer_own_screen(&mut self) {
        let (revision, mut config) = self.shared.versioned();
        if let Some((id, d)) = config.displays.iter_mut().next() {
            self.screen.choose(id, d);
        }
        self.problem = self.shared.replace_from(revision, config).err().map(|e| format!("{e:#}"));
    }

    pub fn display_texture(&self, preview: &Preview) -> Option<Texture> {
        preview.frames.get(&self.display).cloned()
    }

    pub fn ui(&mut self, ctx: &egui::Context, _: &Preview) {
        let (revision, mut config) = self.shared.versioned();
        let before = config.clone();
        let status = lock(&self.shared.status).clone();
        if !config.displays.contains_key(&self.display) {
            self.display = config.displays.keys().next().cloned().unwrap_or_default();
        }

        egui::TopBottomPanel::top("menu").show(ctx, |ui| self.top_bar(ui, &mut config));
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| self.status_bar(ui, &status));
        let scene_id = config.displays.get(&self.display).and_then(|d| d.active_scene.clone());
        if let Some(scene) = scene_id.as_ref().and_then(|id| config.scenes.get(id)) {
            if self.layer.as_ref().is_some_and(|l| scene.layer_index(l).is_none()) {
                self.layer = None;
            }
        }
        egui::SidePanel::left("scenes").default_width(250.0).show(ctx, |ui| {
            ScrollArea::vertical().show(ui, |ui| {
                self.scene_list(ui, &mut config);
                if let Some(id) = &scene_id {
                    ui.add_space(12.0);
                    self.layer_list(ui, &mut config, id, &status);
                }
            });
        });
        egui::SidePanel::right("properties").default_width(270.0).show(ctx, |ui| {
            ScrollArea::vertical().show(ui, |ui| {
                let scene = scene_id.as_ref().and_then(|id| config.scenes.get_mut(id));
                if let Some(scene) = scene {
                    match self.layer.as_ref().and_then(|l| scene.layer_index(l)) {
                        Some(i) => {
                            let canvas =
                                config.displays.get(&self.display).map_or((1920, 1080), |d| (d.width, d.height));
                            layer_properties(ui, &mut scene.layers[i], canvas);
                        }
                        None => {
                            ui.push_id(&scene_id, |ui| scene_properties(ui, scene));
                        }
                    }
                }
                ui.add_space(12.0);
                self.display_properties(ui, &mut config);
            });
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            let display = config.displays.get(&self.display).cloned();
            let scene = scene_id.as_ref().and_then(|id| config.scenes.get_mut(id));
            match (display, scene) {
                (Some(d), Some(s)) => self.canvas.ui(ui, &d, s, &mut self.layer),
                (Some(_), None) => {
                    ui.centered_and_justified(|ui| ui.label("This display has no scene yet. Create one on the left."));
                }
                _ => {
                    ui.centered_and_justified(|ui| ui.label("Create a display to get started."));
                }
            }
        });

        self.screen.ui(ctx, &mut config);
        if config != before {
            for s in config.scenes.values_mut() {
                s.renumber();
            }
            self.problem = self.shared.replace_from(revision, config).err().map(|e| format!("{e:#}"));
        }
    }

    fn top_bar(&mut self, ui: &mut Ui, config: &mut Config) {
        egui::menu::bar(ui, |ui| {
            ui.menu_button("vscene", |ui| {
                let a = &mut config.application;
                ui.checkbox(&mut a.restore_after_boot, "Start when I sign in");
                ui.checkbox(&mut a.start_minimized, "Start in the tray");
                ui.checkbox(&mut a.hide_editor_from_capture, "Hide this editor from streams and screenshots");
                crate::close::setting(ui, a);
                ui.horizontal(|ui| {
                    ui.label("Pause hotkey");
                    text_field(ui, "privacy", &mut config.hotkeys.privacy, "none");
                });
                self.screen.remove_button(ui, config);
                ui.separator();
                if ui.button("Quit").clicked() {
                    self.shared.emit(UiEvent::Quit);
                }
            });
            ui.menu_button("Profiles", |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.profile_name)
                            .hint_text(RichText::new("name").color(SECONDARY))
                            .desired_width(120.0),
                    );
                    let ok = !self.profile_name.is_empty();
                    if ui.add_enabled(ok, Button::new("Save current setup")).clicked() {
                        let r = self.shared.store.save_profile(&self.profile_name, config);
                        self.problem = r.err().map(|e| format!("{e:#}"));
                        ui.close_menu();
                    }
                });
                ui.separator();
                let names = self.shared.store.profiles();
                if names.is_empty() {
                    ui.colored_label(SECONDARY, "No saved profiles");
                }
                for name in names {
                    if ui.button(format!("Load {name}")).clicked() {
                        match self.shared.store.load_profile(&name) {
                            Ok(c) => *config = c,
                            Err(e) => self.problem = Some(format!("{e:#}")),
                        }
                        ui.close_menu();
                    }
                }
            });
            ui.separator();

            ui.label("Display");
            let name = config.displays.get(&self.display).map_or("-", |d| &d.name).to_string();
            ComboBox::from_id_salt("display").selected_text(name).show_ui(ui, |ui| {
                for (id, d) in &config.displays {
                    if ui.selectable_label(*id == self.display, &d.name).clicked() {
                        self.display = id.clone();
                        self.layer = None;
                    }
                }
                ui.separator();
                if ui.button("+ New display").clicked() {
                    let id = free_id("display", |id| config.displays.contains_key(id));
                    let name = format!("Display {}", config.displays.len() + 1);
                    config.displays.insert(id.clone(), Display { name, ..Default::default() });
                    let scene_id = free_id("scene", |id| config.scenes.contains_key(id));
                    let scene = Scene { target_display: id.clone(), ..Default::default() };
                    config.scenes.insert(scene_id, scene);
                    self.display = id;
                    self.layer = None;
                }
            });
            if let Some(d) = config.displays.get_mut(&self.display) {
                ui.label("Output");
                output_menu(ui, &self.display, d, &mut self.screen);
                self.screen.size_hint(ui, &self.display, d);
            }
            let paused = self.shared.privacy.load(Ordering::Relaxed);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if pause_button(ui, paused, config.hotkeys.privacy.trim()).clicked() {
                    self.shared.set_privacy(!paused);
                }
            });
        });
    }

    fn status_bar(&self, ui: &mut Ui, status: &Status) {
        ui.horizontal(|ui| {
            if let Some(d) = status.displays.get(&self.display) {
                ui.label(format!("{:.0} fps", d.fps)).on_hover_text("Frames are only drawn when something changes");
                ui.label(format!("{:.1} ms per frame", d.frame_ms));
                ui.label(format!("Output: {}", d.output));
            }
            ui.label(format!("GPU: {}", status.gpu));
            if let Some(e) = self.problem.as_ref().or(status.error.as_ref()) {
                ui.colored_label(WARNING, shorten(e, 120)).on_hover_text(e);
            }
        });
    }

    fn scene_list(&mut self, ui: &mut Ui, config: &mut Config) {
        ui.heading("Scenes");
        let active = config.displays.get(&self.display).and_then(|d| d.active_scene.clone());
        let ids: Vec<_> = config
            .scenes
            .iter()
            .filter(|(_, s)| s.target_display == self.display)
            .map(|(id, s)| (id.clone(), s.name.clone()))
            .collect();
        for (id, name) in &ids {
            ui.horizontal(|ui| {
                let selected = active.as_ref() == Some(id);
                if ui.selectable_label(selected, shorten(name, 28)).clicked() {
                    if let Some(d) = config.displays.get_mut(&self.display) {
                        d.active_scene = Some(id.clone());
                    }
                    self.layer = None;
                }
            });
        }
        ui.horizontal(|ui| {
            let add = |config: &mut Config, scene: Scene| {
                let id = free_id(&scene.name, |id| config.scenes.contains_key(id));
                config.scenes.insert(id.clone(), scene);
                if let Some(d) = config.displays.get_mut(&self.display) {
                    d.active_scene = Some(id);
                }
            };
            if ui.add_enabled(!config.displays.is_empty(), Button::new("+ Scene")).clicked() {
                let name = format!("Scene {}", ids.len() + 1);
                add(config, Scene { name, target_display: self.display.clone(), ..Default::default() });
            }
            let current = active.as_ref().and_then(|id| config.scenes.get(id)).cloned();
            if let Some(mut copy) = current {
                if ui.button("Duplicate").clicked() {
                    copy.name = format!("{} copy", copy.name);
                    copy.hotkey.clear();
                    add(config, copy);
                }
            }
            if let Some((id, name)) = ids.iter().find(|s| ids.len() > 1 && active.as_ref() == Some(&s.0)) {
                ui.menu_button("Delete", |ui| {
                    if ui.button(format!("Delete \"{}\"", shorten(name, 40))).clicked() {
                        config.scenes.remove(id);
                        ui.close_menu();
                    }
                });
            }
        });
    }

    fn layer_list(&mut self, ui: &mut Ui, config: &mut Config, scene_id: &str, status: &Status) {
        let size = config.displays.get(&self.display).map_or((1920.0, 1080.0), |d| (d.width as f32, d.height as f32));
        let Some(scene) = config.scenes.get_mut(scene_id) else { return };
        ui.horizontal(|ui| {
            ui.heading("Layers");
            ui.menu_button("+ Add", |ui| self.add_menu(ui, scene, size));
        });
        let mut moved = None;
        let count = scene.layers.len();
        for i in (0..count).rev() {
            let l = &mut scene.layers[i];
            let error = status.layers.get(&format!("{scene_id}/{}", l.id));
            let r = ui
                .horizontal(|ui| {
                    ui.checkbox(&mut l.visible, "").on_hover_text("Visible");
                    layer_row(ui, l, self.layer.as_ref() == Some(&l.id), error.is_some())
                })
                .inner
                .on_hover_text(error.map_or(l.source.kind(), |e| e));
            if r.clicked() {
                self.layer = Some(l.id.clone());
            }
            r.dnd_set_drag_payload(DraggedLayer(l.id.clone()));
            if let Some(dragged) = r.dnd_hover_payload::<DraggedLayer>() {
                // The list shows the top layer first, so the upper half of a row means "above it".
                let above = ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| p.y < r.rect.center().y);
                let y = if above { r.rect.top() - 1.0 } else { r.rect.bottom() + 1.0 };
                ui.painter().hline(r.rect.x_range(), y, Stroke::new(2.0_f32, ACCENT));
                if r.dnd_release_payload::<DraggedLayer>().is_some() {
                    moved = Some((dragged.0.clone(), if above { i + 1 } else { i }));
                }
            }
        }
        if let Some((id, slot)) = moved {
            if let Some(from) = scene.layer_index(&id) {
                scene.move_layer(from, slot);
            }
            self.layer = Some(id);
        }
        if let Some(i) = self.layer.as_ref().and_then(|id| scene.layer_index(id)) {
            // Dragging needs a steady hand, so the order can also be changed with buttons.
            ui.horizontal(|ui| {
                if ui.add_enabled(i + 1 < count, Button::new("Move up")).clicked() {
                    scene.move_layer(i, i + 2);
                } else if ui.add_enabled(i > 0, Button::new("Move down")).clicked() {
                    scene.move_layer(i, i - 1);
                }
            });
        }
        if let Some(i) = self.layer.as_ref().and_then(|id| scene.layer_index(id)) {
            ui.horizontal(|ui| {
                if ui.button("Duplicate layer").clicked() {
                    let mut copy = scene.layers[i].clone();
                    copy.id = scene.free_layer_id(&copy.id);
                    copy.x += 20.0;
                    copy.y += 20.0;
                    self.layer = Some(copy.id.clone());
                    scene.layers.insert(i + 1, copy);
                }
                if ui.button("Delete layer").clicked() {
                    scene.layers.remove(i);
                    self.layer = None;
                }
            });
        }
    }

    fn add_menu(&mut self, ui: &mut Ui, scene: &mut Scene, (w, h): (f32, f32)) {
        // The first picture is as large as the canvas allows, later ones start smaller on top.
        let picture = if scene.layers.is_empty() { (w, h) } else { (w / 2.0, h / 2.0) };
        let mut add = |base: &str, source: Source, space: (f32, f32)| {
            let (lw, lh) = natural_size(&source).map_or(space, |s| fit_into(s, space));
            let id = scene.free_layer_id(base);
            let (x, y) = ((w - lw) / 2.0, (h - lh) / 2.0);
            scene.layers.push(Layer::new(id.clone(), source, x.round(), y.round(), lw, lh));
            self.layer = Some(id);
        };
        ui.menu_button("Window", |ui| {
            ui.set_min_width(320.0);
            for win in desktop::windows() {
                let label = format!("{}  ({})", shorten(&win.title, 48), win.process);
                if ui.button(label).clicked() {
                    let base = win.process.trim_end_matches(".exe").to_string();
                    let source = Source::Window { window_selector: win.title, process: win.process, cursor: false };
                    add(&base, source, picture);
                    ui.close_menu();
                }
            }
        });
        ui.menu_button("Monitor", |ui| {
            ui.set_min_width(260.0);
            for m in desktop::monitors() {
                if ui.button(m.label()).clicked() {
                    add(&m.device, Source::Monitor { monitor_selector: m.id, cursor: true }, picture);
                    ui.close_menu();
                }
            }
        });
        if ui.button("Image...").clicked() {
            ui.close_menu();
            let types = ["png", "jpg", "jpeg", "webp", "bmp", "gif"];
            if let Some(path) = rfd::FileDialog::new().add_filter("Images", &types).pick_file() {
                add("image", Source::Image { path: path.display().to_string() }, picture);
            }
        }
        if ui.button("Text").clicked() {
            let source = Source::Text {
                text: "Text".into(),
                font: "Segoe UI".into(),
                size: 64.0,
                color: "#FFFFFF".into(),
                bold: false,
                align: Align::Center,
            };
            add("text", source, (640.0, 120.0));
            ui.close_menu();
        }
        if ui.button("Color area").clicked() {
            add("color", Source::Color { color: "#5E81F4".into() }, (400.0, 200.0));
            ui.close_menu();
        }
        if ui.button("Redaction").on_hover_text("Hides everything below it").clicked() {
            add("redact", Source::Redact { mode: Effect::Pixelate }, (400.0, 200.0));
            ui.close_menu();
        }
    }

    fn display_properties(&mut self, ui: &mut Ui, config: &mut Config) {
        let removable = config.displays.len() > 1;
        let Some(d) = config.displays.get_mut(&self.display) else { return };
        ui.push_id(&self.display, |ui| {
            ui.heading("Display");
            egui::Grid::new("display grid").num_columns(2).show(ui, |ui| {
                ui.label("Name");
                text_field(ui, "name", &mut d.name, "");
                ui.end_row();
                ui.label("Size");
                ui.horizontal(|ui| {
                    // Changing the size recreates GPU resources, so wait until the edit is complete.
                    for v in [&mut d.width, &mut d.height] {
                        ui.add(DragValue::new(v).range(64..=7680).update_while_editing(false));
                    }
                    ui.menu_button("⏷", |ui| {
                        for (w, h) in SIZES {
                            if ui.button(format!("{w} x {h}")).clicked() {
                                (d.width, d.height) = (w, h);
                                ui.close_menu();
                            }
                        }
                        ui.separator();
                        for (h, w) in SIZES.into_iter().take(4) {
                            if ui.button(format!("{w} x {h} (portrait)")).clicked() {
                                (d.width, d.height) = (w, h);
                                ui.close_menu();
                            }
                        }
                        ui.separator();
                        for m in desktop::monitors().into_iter().filter(|m| !m.is_own()) {
                            if ui.button(format!("Like {}: {} x {}", m.device, m.width, m.height)).clicked() {
                                (d.width, d.height) = (m.width, m.height);
                                ui.close_menu();
                            }
                        }
                    });
                    if ui.button("Rotate").on_hover_text("Swap width and height").clicked() {
                        (d.width, d.height) = (d.height, d.width);
                    }
                });
                ui.end_row();
                ui.label("Frame rate");
                let current = format!("{:.4} fps", d.refresh_hz()).replace(".0000", "");
                ComboBox::from_id_salt("rate").selected_text(current).show_ui(ui, |ui| {
                    for r in RATES {
                        if ui.selectable_label(d.refresh_num == r && d.refresh_den == 1, format!("{r} fps")).clicked() {
                            (d.refresh_num, d.refresh_den) = (r, 1);
                        }
                    }
                });
                ui.end_row();
                ui.label("Enabled");
                ui.checkbox(&mut d.enabled, "");
                ui.end_row();
            });
        });
        if removable {
            let name = shorten(&d.name, 40);
            let label = match config.scenes.values().filter(|s| s.target_display == self.display).count() {
                0 => format!("Delete \"{name}\""),
                1 => format!("Delete \"{name}\" and its scene"),
                n => format!("Delete \"{name}\" and its {n} scenes"),
            };
            ui.menu_button("Delete display", |ui| {
                if ui.button(label).clicked() {
                    config.displays.remove(&self.display);
                    config.scenes.retain(|_, s| s.target_display != self.display);
                    ui.close_menu();
                }
            });
        }
    }
}

/// The menu bar draws plain buttons like menu entries, so this one brings its own colors.
fn pause_button(ui: &mut Ui, paused: bool, hotkey: &str) -> Response {
    let (label, text, fill) = match paused {
        true => ("Resume output", ON_WARNING, WARNING),
        false => ("Pause output", Color32::WHITE, SELECTED),
    };
    ui.spacing_mut().button_padding = vec2(10.0, 3.0);
    let mut button = Button::new(RichText::new(label).color(text).strong()).fill(fill);
    if !hotkey.is_empty() {
        button = button.shortcut_text(RichText::new(hotkey).color(text));
    }
    let hint = match paused {
        true => "All outputs show \"Paused\". Click to show the scene again",
        false => "Shows \"Paused\" instead of the scene on all outputs",
    };
    ui.add(button).on_hover_text(hint)
}

/// A selectable entry of the layer list that can also be dragged.
fn layer_row(ui: &mut Ui, l: &Layer, selected: bool, problem: bool) -> Response {
    let size = vec2(ui.available_width(), ui.spacing().interact_size.y);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click_and_drag());
    r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), selected, &l.id));
    let fill = match (selected, r.hovered() || r.dragged()) {
        (true, _) => SELECTED,
        (false, true) => ui.visuals().widgets.hovered.weak_bg_fill,
        _ => Color32::TRANSPARENT,
    };
    let painter = ui.painter().with_clip_rect(rect.expand(2.0).intersect(ui.clip_rect()));
    painter.rect_filled(rect, 2.0, fill);
    if r.has_focus() {
        painter.rect_stroke(rect, 2.0, Stroke::new(1.0_f32, ACCENT), StrokeKind::Outside);
    }
    let color = match (selected, problem, l.visible) {
        (true, false, _) => Color32::WHITE,
        (_, true, _) => WARNING,
        (_, _, true) => ui.visuals().widgets.inactive.fg_stroke.color,
        _ => SECONDARY,
    };
    let icon = Rect::from_center_size(pos2(rect.left() + 12.0, rect.center().y), vec2(13.0, 11.0));
    source_icon(&painter, icon, &l.source, color);
    let font = TextStyle::Button.resolve(ui.style());
    painter.text(pos2(rect.left() + 25.0, rect.center().y), Align2::LEFT_CENTER, shorten(&l.id, 26), font, color);
    r
}

/// Drawn instead of written, because the built-in font has no matching symbols for all sources.
fn source_icon(painter: &egui::Painter, r: Rect, source: &Source, color: Color32) {
    let line = Stroke::new(1.0_f32, color);
    let frame = |r: Rect| painter.rect_stroke(r, 1.0, line, StrokeKind::Inside);
    match source {
        Source::Window { .. } => {
            frame(r);
            painter.rect_filled(Rect::from_min_size(r.min, vec2(r.width(), 3.5)), CornerRadius::ZERO, color);
        }
        Source::Monitor { .. } => {
            frame(Rect::from_min_max(r.min, pos2(r.right(), r.bottom() - 3.0)));
            painter.vline(r.center().x, r.bottom() - 3.0..=r.bottom(), line);
            painter.hline(r.center().x - 3.0..=r.center().x + 3.0, r.bottom(), line);
        }
        Source::Image { .. } => {
            frame(r);
            let at = |x: f32, y: f32| r.min + vec2(x, y);
            painter.line(vec![at(1.5, 9.0), at(5.0, 5.0), at(7.5, 7.5), at(9.0, 6.0), at(11.5, 9.0)], line);
            painter.circle_filled(at(9.0, 3.5), 1.2, color);
        }
        Source::Text { .. } => {
            painter.hline(r.left() + 2.0..=r.right() - 2.0, r.top() + 1.0, Stroke::new(2.0_f32, color));
            painter.vline(r.center().x, r.y_range(), Stroke::new(2.0_f32, color));
        }
        Source::Color { color: value } => {
            let [red, green, blue, _] = parse_color(value).unwrap_or([1.0; 4]).map(|v| (v * 255.0).round() as u8);
            painter.rect_filled(r, 1.0, Color32::from_rgb(red, green, blue));
            frame(r);
        }
        Source::Redact { .. } => {
            let cell = vec2(r.width() / 4.0, r.height() / 3.0);
            for (x, y) in [(0, 0), (2, 0), (1, 1), (3, 1), (0, 2), (2, 2)] {
                let min = r.min + vec2(x as f32 * cell.x, y as f32 * cell.y);
                painter.rect_filled(Rect::from_min_size(min, cell), CornerRadius::ZERO, color);
            }
        }
    }
}

fn output_menu(ui: &mut Ui, id: &str, d: &mut Display, screen: &mut ScreenSetup) {
    let current = match d.output.strip_prefix("monitor:") {
        _ if d.output == own_screen::OUTPUT => "Own screen",
        Some(_) => "Full screen on a monitor",
        None if d.output == "window" => "Window",
        None => "Off",
    };
    ComboBox::from_id_salt("output").selected_text(current).width(180.0).show_ui(ui, |ui| {
        ui.selectable_value(&mut d.output, "off".into(), "Off");
        ui.selectable_value(&mut d.output, "window".into(), "Window (picture only)");
        let own = d.output == own_screen::OUTPUT;
        if ui.selectable_label(own, "Own screen (picture and sound in Discord)").clicked() && !own {
            screen.choose(id, d);
        }
        for m in desktop::monitors().into_iter().filter(|m| !m.primary && !m.is_own()) {
            ui.selectable_value(&mut d.output, format!("monitor:{}", m.id), format!("Full screen on {}", m.label()));
        }
    });
}

fn scene_properties(ui: &mut Ui, s: &mut Scene) {
    ui.heading("Scene");
    egui::Grid::new("scene grid").num_columns(2).show(ui, |ui| {
        ui.label("Name");
        text_field(ui, "name", &mut s.name, "");
        ui.end_row();
        ui.label("Background");
        color_field(ui, &mut s.background);
        ui.end_row();
        ui.label("Hotkey");
        text_field(ui, "hotkey", &mut s.hotkey, "e.g. Ctrl+Alt+1");
        ui.end_row();
    });
}

/// Not known for sources without a shape of their own, or if the source is missing.
fn natural_size(source: &Source) -> Option<(f32, f32)> {
    desktop::source_size(source).map(|(w, h)| (w as f32, h as f32))
}

fn layer_properties(ui: &mut Ui, l: &mut Layer, canvas: (u32, u32)) {
    let id = l.id.clone();
    ui.push_id(id, |ui| {
        ui.heading(format!("{} layer", l.source.kind()));
        source_properties(ui, &mut l.source);
        ui.add_space(8.0);
        egui::Grid::new("layer grid").num_columns(2).show(ui, |ui| {
            let pair = |ui: &mut Ui, label: &str, a: &mut f32, b: &mut f32, min: f32| {
                ui.label(label);
                ui.horizontal(|ui| {
                    ui.add(DragValue::new(a).range(min..=20_000.0).max_decimals(1));
                    ui.add(DragValue::new(b).range(min..=20_000.0).max_decimals(1));
                });
                ui.end_row();
            };
            pair(ui, "Position", &mut l.x, &mut l.y, -20_000.0);
            pair(ui, "Size", &mut l.width, &mut l.height, 1.0);
            ui.label("Rotation");
            ui.add(DragValue::new(&mut l.rotation_deg).range(-360.0..=360.0).suffix("°"));
            ui.end_row();
            let area = matches!(l.source, Source::Redact { .. } | Source::Color { .. });
            let redact = matches!(l.source, Source::Redact { .. });
            if !redact {
                ui.label("Opacity");
                ui.add(Slider::new(&mut l.opacity, 0.0..=1.0));
                ui.end_row();
            }
            if !area {
                ui.label("Fit");
                let fits = [(Fit::Contain, "Show all"), (Fit::Cover, "Fill, cut off rest"), (Fit::Stretch, "Stretch")];
                choice(ui, "fit", &mut l.fit, &fits);
                ui.end_row();
                ui.label("Effect");
                let mut effects = vec![(None, "None")];
                effects.extend(EFFECTS.map(|(e, n)| (Some(e), n)));
                choice(ui, "effect", &mut l.effect, &effects);
                ui.end_row();
                ui.label("Crop");
                let mut on = l.crop.is_some();
                if ui.checkbox(&mut on, "Show only a part").changed() {
                    let full = Crop { x: 0.0, y: 0.0, width: canvas.0 as f32, height: canvas.1 as f32 };
                    l.crop = on.then_some(full);
                }
                ui.end_row();
                if let Some(c) = &mut l.crop {
                    pair(ui, "  from", &mut c.x, &mut c.y, 0.0);
                    pair(ui, "  size", &mut c.width, &mut c.height, 1.0);
                }
            }
            ui.label("Locked");
            ui.checkbox(&mut l.locked, "");
            ui.end_row();
        });
        if ui.button("Fill the whole canvas").clicked() {
            (l.x, l.y, l.width, l.height) = (0.0, 0.0, canvas.0 as f32, canvas.1 as f32);
        }
        let picture = matches!(l.source, Source::Window { .. } | Source::Monitor { .. } | Source::Image { .. });
        if picture
            && ui.button("Use the shape of the source").on_hover_text("Shows all of it without borders").clicked()
        {
            if let Some((sw, sh)) = natural_size(&l.source) {
                let size = l.crop.map_or((sw, sh), |c| (c.width.min(sw - c.x), c.height.min(sh - c.y)));
                let size = if size.0 > 0.0 && size.1 > 0.0 { size } else { (sw, sh) };
                let (w, h) = fit_into(size, (l.width, l.height));
                (l.x, l.y) = ((l.x + (l.width - w) / 2.0).round(), (l.y + (l.height - h) / 2.0).round());
                (l.width, l.height, l.fit) = (w, h, Fit::Contain);
            }
        }
    });
}

fn source_properties(ui: &mut Ui, source: &mut Source) {
    match source {
        Source::Window { window_selector, process, cursor } => {
            ui.label("Title contains");
            text_field(ui, "title", window_selector, "any window");
            ui.label("Program");
            text_field(ui, "process", process, "any program");
            ui.checkbox(cursor, "Show mouse pointer");
        }
        Source::Monitor { monitor_selector, cursor } => {
            let all = desktop::monitors();
            let current =
                desktop::find_monitor(&all, monitor_selector).map_or_else(|| "not connected".into(), |m| m.label());
            ComboBox::from_id_salt("monitor").selected_text(current).width(240.0).show_ui(ui, |ui| {
                for m in &all {
                    ui.selectable_value(monitor_selector, m.id.clone(), m.label());
                }
            });
            ui.checkbox(cursor, "Show mouse pointer");
        }
        Source::Image { path } => {
            text_field(ui, "path", path, "path");
        }
        Source::Text { text, font, size, color, bold, align } => {
            ui.add(egui::TextEdit::multiline(text).desired_rows(2).desired_width(f32::INFINITY));
            ui.colored_label(SECONDARY, "Placeholders: {time} {date} {fps} {frametime} {scene}");
            ui.label("Font");
            text_field(ui, "font", font, "Segoe UI");
            ui.horizontal(|ui| {
                ui.add(DragValue::new(size).range(4.0..=1000.0).suffix(" px"));
                color_field(ui, color);
                ui.checkbox(bold, "Bold");
                let options = [(Align::Left, "Left"), (Align::Center, "Center"), (Align::Right, "Right")];
                choice(ui, "align", align, &options);
            });
        }
        Source::Color { color } => color_field(ui, color),
        Source::Redact { mode } => {
            choice(ui, "mode", mode, &EFFECTS);
            if *mode != Effect::Blackout {
                ui.colored_label(
                    WARNING,
                    "Use Blackout for passwords and similar data: blurred text can sometimes be reconstructed.",
                );
            }
        }
    }
}
