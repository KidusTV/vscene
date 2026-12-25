//! The editor window. All edits go through [`Shared::replace_from`], which validates them.
//!
//! The picture is the largest thing in the window and lights everything around it, so a look from
//! the corner of the eye is enough to tell a running output from a paused one.

mod layers;
mod scenes;
mod settings;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use egui::{
    pos2, vec2, AboveOrBelow, Align, Align2, CentralPanel, Color32, Context, FontId, Frame, Layout, Margin, Mesh, Rect,
    RichText, Shape, Stroke, TextureId, Ui, UiBuilder, Vec2,
};
use vscene_core::{Config, Display};
use vscene_win::gpu::Texture;
use vscene_win::shared::{lock, Preview, Status};
use vscene_win::Shared;
use vscene_win::{desktop, own_screen};

use crate::canvas::Canvas;
use crate::fields::menu;
use crate::icons::Icon;
use crate::painter::GLOW;
use crate::screen::ScreenSetup;
use crate::theme::{self, glass, GROUND, LIVE, ON_PAUSED, PAUSED, SECONDARY, TEXT, WARNING};

/// The panel that is open on top of the editor.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Panel {
    #[default]
    None,
    Settings,
    Display,
    /// Opened from the tile at this horizontal position.
    Scene(i32),
}

pub struct Editor {
    shared: Arc<Shared>,
    display: String,
    layer: Option<String>,
    canvas: Canvas,
    profile_name: String,
    screen: ScreenSetup,
    panel: Panel,
    /// Where the painter keeps the last picture of each scene.
    thumbs: BTreeMap<String, TextureId>,
    next_thumb: u64,
    remember: Option<TextureId>,
    /// Width by height of all pictures the painter has.
    pub ready: HashMap<TextureId, f32>,
    pub problem: Option<String>,
}

fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.into()
    } else {
        s.chars().take(max - 1).chain(['…']).collect()
    }
}

/// Places a new area for widgets at a fixed position.
fn region(ui: &mut Ui, name: &str, rect: Rect, layout: Layout, content: impl FnOnce(&mut Ui)) {
    let mut child = ui.new_child(UiBuilder::new().id_salt(name).max_rect(rect).layout(layout));
    content(&mut child);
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
            panel: Panel::None,
            thumbs: BTreeMap::new(),
            next_thumb: 16,
            remember: None,
            ready: HashMap::new(),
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

    /// Where to keep the current picture, if it shows the active scene.
    pub fn remember(&self) -> Option<TextureId> {
        self.remember
    }

    pub fn thumbs(&self) -> HashSet<TextureId> {
        self.thumbs.values().copied().collect()
    }

    pub fn ui(&mut self, ctx: &Context) {
        let (revision, mut config) = self.shared.versioned();
        let before = config.clone();
        let status = lock(&self.shared.status).clone();
        if !config.displays.contains_key(&self.display) {
            self.display = config.displays.keys().next().cloned().unwrap_or_default();
        }

        CentralPanel::default().frame(Frame::NONE.fill(GROUND)).show(ctx, |ui| self.window(ui, &mut config, &status));
        self.panels(ctx, &mut config);
        self.screen.ui(ctx, &mut config);
        self.track_pictures(&config, &status);

        if config != before {
            for s in config.scenes.values_mut() {
                s.renumber();
            }
            self.problem = self.shared.replace_from(revision, config).err().map(|e| format!("{e:#}"));
        }
    }

    fn paused(&self) -> bool {
        self.shared.privacy.load(Ordering::Relaxed)
    }

    fn window(&mut self, ui: &mut Ui, config: &mut Config, status: &Status) {
        let screen = ui.max_rect();
        let small = screen.width() < 1000.0 || screen.height() < 640.0;
        let (side, edge, gap) = if small { (14.0, 8.0, 10.0) } else { (24.0, 16.0, 18.0) };
        let area = screen.shrink2(vec2(side, edge));
        let tile = (screen.height() * 0.1).clamp(52.0, 90.0);
        let top = Rect::from_min_size(area.min, vec2(area.width(), 52.0));
        let bottom = Rect::from_min_max(pos2(area.left(), area.bottom() - tile - 40.0), area.max);
        let mut body =
            Rect::from_min_max(pos2(area.left(), top.bottom() + gap), pos2(area.right(), bottom.top() - gap));

        let live = config.displays.get(&self.display).is_some_and(|d| d.enabled && d.output != "off");
        self.backdrop(ui, screen, live);
        region(ui, "top", top, Layout::left_to_right(Align::Center), |ui| self.top_bar(ui, config, small));
        if let Some(line) = self.notice(ui, config, status, body) {
            body.min.y = line.bottom() + gap;
        }

        let scene_id = config.displays.get(&self.display).and_then(|d| d.active_scene.clone());
        if let Some(scene) = scene_id.as_ref().and_then(|id| config.scenes.get(id)) {
            if self.layer.as_ref().is_some_and(|l| scene.layer_index(l).is_none()) {
                self.layer = None;
            }
        }
        let width = if small { 252.0 } else { 268.0 };
        let list = Rect::from_min_max(pos2(body.right() - width, body.top()), body.max);
        let picture = Rect::from_min_max(body.min, pos2(list.left() - gap, body.bottom()));
        let display = config.displays.get(&self.display).cloned();
        let scene = scene_id.as_ref().and_then(|id| config.scenes.get_mut(id));
        match (display, scene_id.as_ref(), scene) {
            (Some(d), Some(id), Some(scene)) => {
                region(ui, "canvas", picture, Layout::top_down(Align::Center), |ui| {
                    let view = self.canvas.ui(ui, &d, scene, &mut self.layer);
                    if scene.layers.is_empty() {
                        self.empty_scene(ui, view, scene, &d);
                    }
                });
                region(ui, "layers", list, Layout::top_down(Align::Min), |ui| {
                    self.layer_panel(ui, scene, id, &d, status);
                });
            }
            (Some(_), ..) => {
                let center = Rect::from_center_size(body.center(), vec2(260.0, 90.0));
                region(ui, "no scene", center, Layout::top_down(Align::Center), |ui| {
                    ui.label("This display has no scene yet.");
                    if theme::primary(ui, "Create a scene").clicked() {
                        self.new_scene(config);
                    }
                });
            }
            _ => {
                let center = Rect::from_center_size(body.center(), vec2(260.0, 90.0));
                region(ui, "no display", center, Layout::top_down(Align::Center), |ui| {
                    ui.label("There is no display yet.");
                    if theme::primary(ui, "Create a display").clicked() {
                        self.new_display(config);
                    }
                });
            }
        }
        region(ui, "bottom", bottom, Layout::left_to_right(Align::Min), |ui| {
            self.strip(ui, config, status, tile, width)
        });
    }

    /// The light of the picture, turning amber while the output is paused.
    fn backdrop(&self, ui: &Ui, screen: Rect, live: bool) {
        let ctx = ui.ctx();
        let amber = ctx.animate_bool_with_time(ui.id().with("amber"), self.paused(), 0.35);
        let bright = 0.45 + 0.55 * ctx.animate_bool_with_time(ui.id().with("bright"), live, 0.35);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let light = Color32::from_gray((bright * (1.0 - amber) * 255.0) as u8);
        ui.painter().image(GLOW, screen, uv, light);
        if amber > 0.0 {
            // A warm light from the middle, darker towards the corners.
            let mut mesh = Mesh::default();
            let center = screen.center();
            mesh.colored_vertex(center, PAUSED.gamma_multiply(0.8 * amber));
            let edge = Color32::from_rgb(168, 88, 12).gamma_multiply(0.95 * amber);
            for k in 0..=32u32 {
                let (y, x) = (k as f32 / 32.0 * std::f32::consts::TAU).sin_cos();
                mesh.colored_vertex(center + vec2(x * screen.width(), y * screen.height()) * 0.72, edge);
                if k > 0 {
                    mesh.add_triangle(0, k, k + 1);
                }
            }
            ui.painter().add(Shape::mesh(mesh));
        }
        // Texts stand on the dark ends, whatever the picture shows.
        let stops = [(0.0, 1.0), (0.11, 0.8), (0.24, 0.36), (0.62, 0.32), (0.84, 0.78), (1.0, 0.88)];
        let mut veil = Mesh::default();
        for (k, (y, alpha)) in stops.into_iter().enumerate() {
            let y = screen.top() + y * screen.height();
            let color = GROUND.gamma_multiply(alpha);
            veil.colored_vertex(pos2(screen.left(), y), color);
            veil.colored_vertex(pos2(screen.right(), y), color);
            if k > 0 {
                let i = 2 * k as u32;
                veil.add_triangle(i - 2, i - 1, i);
                veil.add_triangle(i - 1, i, i + 1);
            }
        }
        ui.painter().add(Shape::mesh(veil));
    }

    fn top_bar(&mut self, ui: &mut Ui, config: &mut Config, small: bool) {
        let bar = ui.max_rect();
        let width_id = ui.id().with("capsule");
        let width = ui.data(|d| d.get_temp::<f32>(width_id)).unwrap_or(380.0);
        let capsule = Rect::from_center_size(bar.center(), vec2(width, bar.height()));

        let name = config.displays.get(&self.display).map_or("No display", |d| &d.name).to_string();
        let room = (capsule.left() - bar.left() - 44.0).max(40.0);
        let button = theme::drop_button(ui, &name, theme::medium(20.0), TEXT, room);
        let button = button.on_hover_text("Displays");
        menu(ui, &button, AboveOrBelow::Below, 220.0, |ui| {
            for (id, d) in &config.displays {
                if ui.selectable_label(*id == self.display, &d.name).clicked() {
                    self.display = id.clone();
                    self.layer = None;
                }
            }
            ui.separator();
            if ui.selectable_label(false, "New display").clicked() {
                self.new_display(config);
            }
            if config.displays.contains_key(&self.display)
                && ui.selectable_label(false, "Name, size and frame rate…").clicked()
            {
                self.panel = Panel::Display;
            }
        });

        let right = Rect::from_min_max(pos2(capsule.right(), bar.top()), bar.max);
        region(ui, "right", right, Layout::right_to_left(Align::Center), |ui| {
            if theme::labeled_icon(ui, Icon::Settings, "Settings").clicked() {
                self.panel = Panel::Settings;
            }
        });
        region(ui, "capsule", capsule, Layout::left_to_right(Align::Center), |ui| {
            let actual = self.capsule(ui, config, small);
            if (actual - width).abs() > 0.5 {
                ui.data_mut(|d| d.insert_temp(width_id, actual));
                ui.ctx().request_repaint();
            }
        });
    }

    /// Everything about the output in one place. Returns its width.
    fn capsule(&mut self, ui: &mut Ui, config: &mut Config, small: bool) -> f32 {
        let paused = self.paused();
        let any_live = config.displays.values().any(|d| d.enabled && d.output != "off");
        let hotkey = if small { String::new() } else { config.hotkeys.privacy.trim().to_string() };
        let (fill, text) = match paused {
            true => (PAUSED, ON_PAUSED),
            false => (Color32::from_rgba_premultiplied(8, 9, 13, 190), TEXT),
        };
        let border = if paused { Color32::TRANSPARENT } else { glass(28) };
        let frame = Frame::new().fill(fill).stroke(Stroke::new(1.0_f32, border)).corner_radius(26);
        let frame = frame.inner_margin(Margin { left: 20, right: 4, top: 4, bottom: 4 });
        let response = frame.show(ui, |ui| {
            ui.set_height(42.0);
            ui.spacing_mut().item_spacing.x = 14.0;
            let d = config.displays.get_mut(&self.display);
            let live = d.as_ref().is_some_and(|d| d.enabled && d.output != "off");
            let state = match (paused, live) {
                (true, _) => "Paused",
                (_, true) => "Live",
                _ if d.as_ref().is_some_and(|d| !d.enabled) => "Switched off",
                _ => "Not live",
            };
            let (dot, _) = ui.allocate_exact_size(Vec2::splat(12.0), egui::Sense::hover());
            match (paused, live) {
                (true, _) => {
                    ui.painter().rect_filled(Rect::from_center_size(dot.center(), Vec2::splat(11.0)), 2.5, text);
                }
                (_, true) => {
                    ui.painter().circle_filled(dot.center(), 9.0, LIVE.gamma_multiply(0.25));
                    ui.painter().circle_filled(dot.center(), 5.0, LIVE);
                }
                _ => {
                    ui.painter().circle_stroke(dot.center(), 4.5, Stroke::new(1.5_f32, SECONDARY));
                }
            }
            ui.label(RichText::new(state).font(theme::semibold(15.0)).color(text));
            if let Some(d) = d {
                if paused {
                    if any_live && !small {
                        ui.label(RichText::new("Others see “Paused”").color(text));
                    }
                } else if d.enabled {
                    let id = self.display.clone();
                    output_menu(ui, &id, d, &mut self.screen);
                }
            }
            // Pausing concerns all outputs, also those of other displays.
            if paused {
                let r = theme::pill(ui, Icon::Play, "Resume", &hotkey, ON_PAUSED, Color32::from_rgb(255, 226, 178));
                if r.on_hover_text("Shows the scene again").clicked() {
                    self.shared.set_privacy(false);
                }
            } else if any_live {
                let r = theme::pill(ui, Icon::Pause, "Pause", &hotkey, TEXT, GROUND);
                if r.on_hover_text("Shows “Paused” instead of the scene on all outputs").clicked() {
                    self.shared.set_privacy(true);
                }
            } else {
                ui.add_space(6.0);
            }
        });
        response.response.rect.width()
    }

    /// A line for problems that need attention. Returns its place if there is one.
    fn notice(&mut self, ui: &mut Ui, config: &mut Config, status: &Status, body: Rect) -> Option<Rect> {
        let d = config.displays.get(&self.display)?;
        let resize = self.screen.lacks_size(d);
        let output = status.displays.get(&self.display).filter(|s| s.output_failed && d.output != "off");
        let text = match (&self.problem, output, &status.error) {
            (Some(e), ..) => e.clone(),
            (_, Some(s), _) if !resize => format!("Output: {}", s.output),
            (_, None, Some(e)) => e.clone(),
            _ if resize => format!("vscene's screen does not have the size {} x {} yet.", d.width, d.height),
            _ => return None,
        };
        let line = Rect::from_min_size(body.min, vec2(body.width(), 38.0));
        ui.painter().rect_filled(line, 12.0, Color32::from_rgb(43, 32, 14));
        region(ui, "notice", line.shrink2(vec2(14.0, 3.0)), Layout::right_to_left(Align::Center), |ui| {
            if resize && self.problem.is_none() && ui.button("Add this size…").clicked() {
                self.screen.ask(&self.display, d);
            }
            if self.problem.is_some() && ui.button("Dismiss").clicked() {
                self.problem = None;
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(&text).color(WARNING)).truncate()).on_hover_text(&text);
            });
        });
        Some(line)
    }

    fn track_pictures(&mut self, config: &Config, status: &Status) {
        self.thumbs.retain(|id, _| config.scenes.contains_key(id));
        for id in config.scenes.keys().filter(|id| !self.thumbs.contains_key(*id)).cloned().collect::<Vec<_>>() {
            self.thumbs.insert(id, TextureId::User(self.next_thumb));
            self.next_thumb += 1;
        }
        // Right after a switch the picture still shows the previous scene.
        let active = config.displays.get(&self.display).and_then(|d| d.active_scene.as_ref());
        let drawn = status.displays.get(&self.display).and_then(|s| s.scene.as_ref());
        self.remember =
            active.filter(|id| Some(*id) == drawn && !self.paused()).and_then(|id| self.thumbs.get(id)).copied();
    }
}

fn output_menu(ui: &mut Ui, id: &str, d: &mut Display, screen: &mut ScreenSetup) {
    let current = match d.output.as_str() {
        own_screen::OUTPUT => "Own screen",
        "window" => "Window",
        "off" => "Choose an output",
        _ => "Full screen",
    };
    let button = theme::drop_button(ui, current, FontId::proportional(15.0), TEXT, 180.0);
    let button = button.on_hover_text("Where the picture is shown");
    menu(ui, &button, AboveOrBelow::Below, 300.0, |ui| {
        let own = d.output == own_screen::OUTPUT;
        if ui.selectable_label(own, "Own screen (picture and sound in Discord)").clicked() && !own {
            screen.choose(id, d);
        }
        ui.selectable_value(&mut d.output, "window".into(), "Window (picture only)");
        for m in desktop::monitors().into_iter().filter(|m| !m.primary && !m.is_own()) {
            ui.selectable_value(&mut d.output, format!("monitor:{}", m.id), format!("Full screen on {}", m.label()));
        }
        ui.selectable_value(&mut d.output, "off".into(), "Off");
    });
}

/// Text in the middle of an empty area.
fn centered(ui: &Ui, rect: Rect, text: &str, font: FontId, color: Color32) {
    theme::place(ui, rect.center(), Align2::CENTER_CENTER, theme::line(ui, text, font, rect.width()), color);
}
