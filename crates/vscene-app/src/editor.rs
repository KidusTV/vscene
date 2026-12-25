//! The editor window. All edits go through [`Shared::replace_from`], which validates them.
//!
//! The picture is the largest thing in the window and lights everything around it, so a look from
//! the corner of the eye is enough to tell a running output from a paused one.

mod fullscreen;
mod hotkeys;
mod layers;
mod scenes;
mod settings;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use egui::{
    pos2, vec2, Align, Align2, CentralPanel, Color32, Context, FontId, Frame, Layout, Mesh, Rect, RichText, Sense,
    Shape, Stroke, StrokeKind, TextureId, Ui, UiBuilder, Vec2,
};
use vscene_core::hotkey::Action;
use vscene_core::Config;
use vscene_win::gpu::Texture;
use vscene_win::shared::{lock, Preview, Status, UiEvent};
use vscene_win::Shared;
use vscene_win::{desktop, own_screen};

use self::hotkeys::Recorder;
use crate::canvas::Canvas;
use crate::icons::Icon;
use crate::menu::{self, Pages};
use crate::painter::GLOW;
use crate::screen::ScreenSetup;
use crate::theme::Hint as _;
use crate::theme::{self, glass, mix, Space, GROUND, PAUSED, TEXT, WARNING};
use crate::toggle::Toggle;

/// The panel that is open on top of the editor.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Panel {
    #[default]
    None,
    Settings,
    Hotkeys,
    Display,
    /// Opened from the tile at this horizontal position.
    Scene(i32),
}

/// Toggle, divider and margins, without the name of the output.
const CAPSULE: f32 = 214.0 + 33.0 + 22.0 + 8.0 + 14.0;

pub struct Editor {
    shared: Arc<Shared>,
    display: String,
    layer: Option<String>,
    canvas: Canvas,
    profile_name: String,
    screen: ScreenSetup,
    panel: Panel,
    /// The scene in the open panel, which need not be the active one.
    edited: Option<String>,
    toggle: Toggle,
    recorder: Recorder,
    fullscreen: bool,
    /// Height of the box for the layers, if nothing had to scroll.
    list_height: f32,
    /// Height of the pictures of the scenes.
    tile: f32,
    /// Keys that show or hide a layer of the active scene.
    layer_keys: HashMap<String, String>,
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
            edited: None,
            toggle: Toggle::default(),
            recorder: Recorder::default(),
            fullscreen: false,
            list_height: f32::INFINITY,
            tile: 0.0,
            layer_keys: HashMap::new(),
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

        self.fullscreen_keys(ctx);
        CentralPanel::default().frame(Frame::NONE.fill(GROUND)).show(ctx, |ui| match self.fullscreen {
            true => self.fullscreen_view(ui, &mut config),
            false => self.window(ui, &mut config, &status),
        });
        self.panels(ctx, &mut config);
        self.recorder_dialog(ctx, &mut config);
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
        let space = Space::new(screen);
        let gap = space.gap;
        let area = screen.shrink2(vec2(space.side, space.edge));
        let width = if area.width() < 952.0 { 252.0 } else { 268.0 };
        let top = Rect::from_min_size(area.min, vec2(area.width(), space.bar));
        // In a tall window the pictures of the scenes take the room that the canvas cannot use.
        let tile = (screen.height() * 0.1).clamp(52.0, 90.0);
        let shape = config.displays.get(&self.display).map_or(1.0, |d| d.height as f32 / d.width as f32);
        let canvas = (area.width() - width - gap) * shape;
        let tile = (area.height() - space.bar - 2.0 * gap - scenes::NAME - canvas).clamp(tile, tile * 1.5);
        self.tile = tile;
        // In a wide window the layers take what the canvas leaves.
        let canvas = (area.height() - space.bar - 2.0 * gap - scenes::NAME - tile) / shape;
        let width = (area.width() - gap - canvas).clamp(width, 380.0);
        let bottom = Rect::from_min_max(pos2(area.left(), area.bottom() - tile - scenes::NAME), area.max);
        let mut body =
            Rect::from_min_max(pos2(area.left(), top.bottom() + gap), pos2(area.right(), bottom.top() - gap));

        let live = config.displays.get(&self.display).is_some_and(|d| d.enabled && d.output != "off");
        let ground = ui.interact(screen, ui.id().with("ground"), Sense::click());
        menu::context(&ground, |ui| self.window_menu(ui, config));
        self.backdrop(ui, screen, live);
        region(ui, "top", top, Layout::left_to_right(Align::Center), |ui| self.top_bar(ui, config));
        if let Some(line) = self.notice(ui, config, status, body) {
            body.min.y = line.bottom() + gap;
        }

        let scene_id = config.displays.get(&self.display).and_then(|d| d.active_scene.clone());
        if let Some(scene) = scene_id.as_ref().and_then(|id| config.scenes.get(id)) {
            if self.layer.as_ref().is_some_and(|l| scene.layer_index(l).is_none()) {
                self.layer = None;
            }
        }
        self.layer_keys = config
            .bindings()
            .into_iter()
            .filter_map(|b| match b.action {
                Action::ToggleLayer { scene, layer } if Some(&scene) == scene_id.as_ref() => Some((layer, b.keys)),
                _ => None,
            })
            .collect();
        let picture = Rect::from_min_max(body.min, pos2(body.right() - width - gap, body.bottom()));
        // Ends with the canvas, unless that would waste much room.
        let end = body.top() + picture.width() * shape;
        let end = if body.bottom() - end > 40.0 { body.bottom() } else { end.min(body.bottom()) };
        let list = Rect::from_min_max(pos2(body.right() - width, body.top()), pos2(body.right(), end));
        let display = config.displays.get(&self.display).cloned();
        let scene = scene_id.as_ref().and_then(|id| config.scenes.get_mut(id));
        match (display, scene_id.as_ref(), scene) {
            (Some(d), Some(id), Some(scene)) => {
                region(ui, "canvas", picture, Layout::top_down(Align::Center), |ui| {
                    let (view, r) = self.canvas.ui(ui, &d, scene, &mut self.layer);
                    let pages = Pages::new(&r);
                    menu::context(&r, |ui| match self.canvas.menu.clone() {
                        Some(layer) => self.layer_menu(ui, scene, id, &layer, &d),
                        None => self.add_menu(ui, &pages, scene, &d),
                    });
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
        let amber = self.toggle.amount();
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

    fn top_bar(&mut self, ui: &mut Ui, config: &mut Config) {
        let bar = ui.max_rect();
        let current = match config.displays.get(&self.display) {
            None => "No display",
            Some(d) if !d.enabled => "Switched off",
            Some(d) => match d.output.as_str() {
                own_screen::OUTPUT => "Own screen",
                "window" => "Window",
                "off" => "Choose an output",
                _ => "Full screen",
            },
        };
        let output = theme::line(ui, current, FontId::proportional(15.0), 120.0);
        // The same width in every state, so nothing next to it ever moves.
        let width = CAPSULE + output.size().x;
        let capsule = Rect::from_center_size(bar.center(), vec2(width, 50.0));

        let name = config.displays.get(&self.display).map_or("No display", |d| &d.name).to_string();
        let room = (capsule.left() - bar.left() - 44.0).max(40.0);
        let button = theme::drop_button(ui, &name, theme::medium(20.0), TEXT, room);
        let button = button.hint("Displays");
        menu::below(ui, &button, 250.0, |ui| {
            for (id, d) in &config.displays {
                if menu::check(ui, *id == self.display, &d.name) {
                    self.display = id.clone();
                    self.layer = None;
                }
            }
            menu::group(ui);
            self.display_menu(ui, config);
        });
        menu::context(&button, |ui| self.display_menu(ui, config));

        let right = Rect::from_min_max(pos2(capsule.right(), bar.top()), bar.max);
        region(ui, "right", right, Layout::right_to_left(Align::Center), |ui| {
            let size = Vec2::splat(40.0);
            let r = theme::icon_button(ui, Icon::Settings, "Settings", size, 18);
            if r.clicked() {
                self.panel = Panel::Settings;
            }
            menu::context(&r, |ui| self.window_menu(ui, config));
            if theme::icon_button(ui, Icon::Expand, "Full screen (F11)", size, 18).clicked() {
                self.enter_fullscreen();
            }
        });

        let t = self.toggle.amount();
        let ground = ui.interact(capsule, ui.id().with("capsule"), Sense::click());
        ui.painter().rect_filled(capsule, 25.0, Color32::from_rgba_premultiplied(8, 9, 13, 200));
        let border = Stroke::new(1.0_f32, mix(glass(28), PAUSED.gamma_multiply(0.5), t));
        ui.painter().rect_stroke(capsule, 25.0, border, StrokeKind::Inside);
        region(ui, "capsule", capsule.shrink(4.0), Layout::left_to_right(Align::Center), |ui| {
            self.capsule(ui, config, current);
        });
        menu::context(&ground, |ui| self.output_menu(ui, config));
    }

    /// Everything about the output in one place.
    fn capsule(&mut self, ui: &mut Ui, config: &mut Config, current: &str) {
        ui.spacing_mut().item_spacing.x = 0.0;
        let paused = self.paused();
        let live = config.displays.get(&self.display).is_some_and(|d| d.enabled && d.output != "off");
        let first = if live { "Live" } else { "Not live" };
        // Pausing concerns all outputs, also those of other displays.
        if let Some(to) = self.toggle.ui(ui, first, live, paused, config.hotkeys.privacy.trim()) {
            self.shared.set_privacy(to);
        }
        ui.add_space(16.0);
        let (line, _) = ui.allocate_exact_size(vec2(1.0, 20.0), Sense::hover());
        ui.painter().rect_filled(line, 0.0, glass(40));
        ui.add_space(16.0);
        let button = theme::drop_button(ui, current, FontId::proportional(15.0), TEXT, 120.0);
        let button = button.hint("Where the picture is shown");
        menu::below(ui, &button, 330.0, |ui| self.outputs(ui, config));
        menu::context(&button, |ui| self.output_menu(ui, config));
    }

    fn outputs(&mut self, ui: &mut Ui, config: &mut Config) {
        let Some(d) = config.displays.get_mut(&self.display) else { return };
        if !d.enabled {
            if menu::item(ui, Icon::Play, "Switch this display on", "") {
                d.enabled = true;
            }
            return;
        }
        let own = d.output == own_screen::OUTPUT;
        if menu::check_with(ui, own, "Own screen", "sound in Discord") && !own {
            self.screen.choose(&self.display, d);
        }
        let mut others = vec![("window".to_string(), "Window".to_string(), "picture only")];
        for m in desktop::monitors().into_iter().filter(|m| !m.primary && !m.is_own()) {
            others.push((format!("monitor:{}", m.id), format!("Full screen on {}", m.label()), ""));
        }
        others.push(("off".into(), "Off".into(), ""));
        for (output, name, note) in others {
            if menu::check_with(ui, d.output == output, &name, note) {
                d.output = output;
            }
        }
    }

    fn output_menu(&mut self, ui: &mut Ui, config: &mut Config) {
        self.pause_item(ui, config);
        menu::group(ui);
        self.outputs(ui, config);
        menu::group(ui);
        if menu::item(ui, Icon::Keyboard, "Hotkey to pause…", "") {
            self.record(Action::TogglePause);
        }
        self.hotkeys_item(ui);
    }

    fn pause_item(&self, ui: &mut Ui, config: &Config) {
        let paused = self.paused();
        let (icon, text) = if paused { (Icon::Play, "Resume output") } else { (Icon::Pause, "Pause output") };
        if menu::item(ui, icon, text, config.hotkeys.privacy.trim()) {
            self.shared.set_privacy(!paused);
        }
    }

    /// For the display itself, wherever its name, size or frame rate is shown.
    fn display_menu(&mut self, ui: &mut Ui, config: &mut Config) {
        if let Some(d) = config.displays.get_mut(&self.display) {
            if menu::item(ui, Icon::Edit, "Name, size and frame rate…", "") {
                self.panel = Panel::Display;
            }
            let (icon, text) = if d.enabled { (Icon::Quit, "Switch off") } else { (Icon::Play, "Switch on") };
            if menu::item(ui, icon, text, "") {
                d.enabled = !d.enabled;
            }
        }
        if menu::item(ui, Icon::Plus, "New display", "") {
            self.new_display(config);
        }
    }

    /// For everything that has no menu of its own.
    fn window_menu(&mut self, ui: &mut Ui, config: &mut Config) {
        self.pause_item(ui, config);
        if config.displays.contains_key(&self.display) && menu::item(ui, Icon::Plus, "New scene", "") {
            self.new_scene(config);
        }
        if menu::item(ui, Icon::Expand, "Full screen", "F11") {
            self.enter_fullscreen();
        }
        menu::group(ui);
        let hide = &mut config.application.hide_editor_from_capture;
        let (icon, text) = match *hide {
            true => (Icon::Visible, "Show editor in streams"),
            false => (Icon::Hidden, "Hide editor from streams"),
        };
        if menu::item(ui, icon, text, "") {
            *hide = !*hide;
        }
        self.hotkeys_item(ui);
        if menu::item(ui, Icon::Settings, "Settings…", "") {
            self.panel = Panel::Settings;
        }
        menu::group(ui);
        if menu::item(ui, Icon::Quit, "Quit vscene", "") {
            self.shared.emit(UiEvent::Quit);
        }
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
                ui.add(egui::Label::new(RichText::new(&text).color(WARNING)).truncate()).hint(&text);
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

/// Text in the middle of an empty area.
fn centered(ui: &Ui, rect: Rect, text: &str, font: FontId, color: Color32) {
    theme::place(ui, rect.center(), Align2::CENTER_CENTER, theme::line(ui, text, font, rect.width()), color);
}
