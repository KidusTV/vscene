//! The scenes of a display as pictures below the canvas.

use egui::{
    pos2, vec2, Align, Align2, Color32, FontId, Layout, Rect, Response, ScrollArea, Sense, Shape, Stroke, StrokeKind,
    Ui, Vec2, WidgetInfo, WidgetType,
};
use vscene_core::geometry::corners;
use vscene_core::hotkey::Action;
use vscene_core::{free_id, parse_color, Config, Display, Scene, Source};
use vscene_win::shared::Status;

use super::{shorten, Editor, Panel};
use crate::fields::{color_field, confirmed, row, text_field};
use crate::icons::{self, Icon};
use crate::menu;
use crate::theme::Hint as _;
use crate::theme::{self, glass, GROUND, SECONDARY, TEXT};

const FULL: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(1.0, 1.0) };

/// Room below the pictures for the names and the scroll thumb.
pub const NAME: f32 = 40.0;
/// Around a picture, for the ring of the active scene.
const RING: f32 = 3.0;
/// From a picture to the middle of its name.
const LINE: f32 = 16.0;

impl Editor {
    pub(super) fn new_scene(&mut self, config: &mut Config) {
        let count = config.scenes.values().filter(|s| s.target_display == self.display).count();
        let name = format!("Scene {}", count + 1);
        self.add_scene(config, Scene { name, target_display: self.display.clone(), ..Default::default() });
    }

    fn add_scene(&mut self, config: &mut Config, scene: Scene) {
        let id = free_id(&scene.name, |id| config.scenes.contains_key(id));
        config.scenes.insert(id.clone(), scene);
        if let Some(d) = config.displays.get_mut(&self.display) {
            d.active_scene = Some(id);
        }
        self.layer = None;
    }

    pub(super) fn strip(&mut self, ui: &mut Ui, config: &mut Config, status: &Status, height: f32, side: f32) {
        let area = ui.max_rect();
        let ground = ui.interact(area, ui.id().with("ground"), Sense::click());
        menu::context(&ground, |ui| {
            if menu::item(ui, Icon::Plus, "New scene", "") {
                self.new_scene(config);
            }
        });
        let Some(d) = config.displays.get(&self.display).cloned() else { return };
        // On the same line as the names of the scenes.
        let line = area.top() + height + LINE;
        let corner = Rect::from_min_max(pos2(area.right() - side, line - 14.0), pos2(area.right(), line + 14.0));
        super::region(ui, "display", corner, Layout::right_to_left(Align::Center), |ui| {
            let fps = format!("{:.2}", d.refresh_hz()).trim_end_matches('0').trim_end_matches('.').to_string();
            let text = format!("{} x {}   {fps} fps", d.width, d.height);
            let mut hint = "Size and frame rate".to_string();
            if let Some(s) = status.displays.get(&self.display) {
                // Frames are only drawn when something changes, so this is often less.
                hint += &format!("\nNow drawing {:.0} fps, {:.1} ms per frame\n{}", s.fps, s.frame_ms, status.gpu);
            }
            let r = theme::text_button(ui, &text, SECONDARY).hint(hint);
            if r.clicked() {
                self.panel = Panel::Display;
            }
            menu::context(&r, |ui| self.display_menu(ui, config));
        });

        let list = Rect::from_min_max(area.min - vec2(RING, RING), pos2(corner.left() - 16.0, area.bottom()));
        super::region(ui, "scenes", list, Layout::top_down(Align::Min), |ui| {
            ScrollArea::horizontal().auto_shrink([false, true]).show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0 - 2.0 * RING;
                    self.tiles(ui, config, &d, height);
                });
            });
        });
    }

    fn tiles(&mut self, ui: &mut Ui, config: &mut Config, d: &Display, height: f32) {
        let aspect = d.width as f32 / d.height as f32;
        let picture = vec2(height * aspect.clamp(0.4, 2.4), height);
        let mut picked = None;
        let mut menus = Vec::new();
        for (id, s) in config.scenes.iter().filter(|(_, s)| s.target_display == self.display) {
            let active = d.active_scene.as_ref() == Some(id);
            let (tile, view) = scene_tile(ui, picture, s, active);
            let known =
                self.thumbs.get(id).filter(|t| self.ready.get(t).is_some_and(|a| (a / aspect - 1.0).abs() < 0.03));
            match known {
                Some(texture) => {
                    let shape = egui::epaint::RectShape::filled(view, 9.0, Color32::WHITE);
                    ui.painter().add(shape.with_texture(*texture, FULL));
                }
                None => sketch(ui, view, s, d),
            }
            if !active && !tile.hovered() {
                ui.painter().rect_filled(view, 9.0, GROUND.gamma_multiply(0.38));
            }
            if tile.clicked() {
                picked = Some(id.clone());
            }
            if active {
                let at = Rect::from_min_size(view.right_top() + vec2(-32.0, 6.0), vec2(26.0, 22.0));
                let r = ui.interact(at, tile.id.with("more"), Sense::click());
                r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Scene settings"));
                ui.painter().rect_filled(at, 7.0, GROUND.gamma_multiply(if r.hovered() { 1.0 } else { 0.8 }));
                let icon = Rect::from_center_size(at.center(), Vec2::splat(13.0));
                icons::paint(ui.painter(), icon, Icon::More, TEXT);
                theme::focus_ring(ui, &r, 7.0);
                let r = r.hint("Scene settings");
                if r.clicked() {
                    self.edited = Some(id.clone());
                    self.panel = Panel::Scene(tile.rect.left() as i32);
                }
                // Its menu is that of the tile.
                menus.push((r, id.clone()));
            }
            menus.push((tile, id.clone()));
        }
        if let (Some(id), Some(d)) = (picked, config.displays.get_mut(&self.display)) {
            if d.active_scene.as_ref() != Some(&id) {
                d.active_scene = Some(id);
                self.layer = None;
            }
        }
        for (r, id) in menus {
            menu::context(&r, |ui| self.scene_menu(ui, config, &id, r.rect.left()));
        }
        if new_tile(ui, height).clicked() {
            self.new_scene(config);
        }
    }

    fn scene_menu(&mut self, ui: &mut Ui, config: &mut Config, id: &str, left: f32) {
        let Some(scene) = config.scenes.get(id).cloned() else {
            ui.close_menu();
            return;
        };
        let alone = config.scenes.values().filter(|s| s.target_display == self.display).count() < 2;
        if let Some(d) = config.displays.get_mut(&self.display) {
            let active = d.active_scene.as_deref() == Some(id);
            if menu::item_if(ui, !active, Icon::Play, "Show this scene", scene.hotkey.trim()) {
                d.active_scene = Some(id.into());
                self.layer = None;
            }
        }
        if menu::item(ui, Icon::Edit, "Name and background…", "") {
            self.edited = Some(id.into());
            self.panel = Panel::Scene(left as i32);
        }
        let action = Action::Scene { scene: id.into() };
        if menu::item(ui, Icon::Keyboard, "Hotkey…", "") {
            self.record(action);
        }
        if menu::item(ui, Icon::Copy, "Duplicate", "") {
            let name = format!("{} copy", scene.name);
            self.add_scene(config, Scene { name, hotkey: String::new(), ..scene.clone() });
        }
        if !alone {
            menu::group(ui);
            if menu::confirmed_delete(ui, "Delete", "Click again to delete") {
                config.scenes.remove(id);
            }
        }
    }

    pub(super) fn scene_panel(&mut self, ui: &mut Ui, config: &mut Config) {
        let Some((id, scene)) = self.edited.clone().and_then(|id| config.scenes.get_mut(&id).map(|s| (id, s))) else {
            self.panel = Panel::None;
            return;
        };
        ui.heading("Scene");
        ui.add_space(4.0);
        ui.push_id(&id, |ui| {
            row(ui, "Name", 96.0, |ui| text_field(ui, "name", &mut scene.name, ""));
            row(ui, "Background", 96.0, |ui| color_field(ui, &mut scene.background));
        });
        let copy = scene.clone();
        row(ui, "Hotkey", 96.0, |ui| self.hotkey_field(ui, config, Action::Scene { scene: id.clone() }));
        ui.add_space(8.0);
        let alone = config.scenes.values().filter(|s| s.target_display == self.display).count() < 2;
        ui.horizontal(|ui| {
            if ui.button("Duplicate").clicked() {
                let name = format!("{} copy", copy.name);
                self.add_scene(config, Scene { name, hotkey: String::new(), ..copy.clone() });
                self.panel = Panel::None;
            }
            if !alone && confirmed(ui, "Delete", &format!("Delete “{}”", shorten(&copy.name, 22))) {
                config.scenes.remove(&id);
                self.panel = Panel::None;
            }
        });
    }
}

/// A square as high as the pictures, with its label on the line of the names.
fn new_tile(ui: &mut Ui, height: f32) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(height + 2.0 * RING, height + NAME), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "New scene"));
    let view = Rect::from_min_size(rect.min + vec2(RING, RING), Vec2::splat(height));
    let hot = ui.ctx().animate_bool(r.id.with("hot"), r.hovered());
    ui.painter().rect_filled(view, 9.0, glass(14 + (hot * 22.0) as u8));
    let border = Stroke::new(1.0_f32, glass(30 + (hot * 50.0) as u8));
    ui.painter().rect_stroke(view, 9.0, border, StrokeKind::Outside);
    let color = theme::mix(SECONDARY, TEXT, hot);
    icons::paint(ui.painter(), Rect::from_center_size(view.center(), Vec2::splat(20.0)), Icon::Plus, color);
    let text = if height < 72.0 { "New" } else { "New scene" };
    let label = theme::line(ui, text, FontId::proportional(14.0), height + 6.0);
    theme::place(ui, pos2(view.center().x, view.bottom() + LINE), Align2::CENTER_CENTER, label, color);
    theme::focus_ring(ui, &r, 12.0);
    r.hint("New scene")
}

/// Name and hotkey below the place for the picture, which is returned as well.
fn scene_tile(ui: &mut Ui, picture: Vec2, s: &Scene, active: bool) -> (Response, Rect) {
    let width = picture.x.max(96.0) + 2.0 * RING;
    let (rect, r) = ui.allocate_exact_size(vec2(width, picture.y + NAME), Sense::click());
    r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, active, &s.name));
    let view = Rect::from_min_size(rect.min + vec2(RING, RING), picture);
    if active {
        ui.painter().rect_stroke(view.expand(1.0), 10.0, Stroke::new(2.0_f32, Color32::WHITE), StrokeKind::Outside);
    } else {
        ui.painter().rect_stroke(view, 9.0, Stroke::new(1.0_f32, glass(30)), StrokeKind::Outside);
    }
    if r.has_focus() {
        ui.painter().rect_stroke(rect, 12.0, Stroke::new(1.5_f32, Color32::WHITE), StrokeKind::Inside);
    }
    let line = |text: &str, font, width| theme::line(ui, text, font, width);
    let y = view.bottom() + LINE;
    let key = line(s.hotkey.trim(), FontId::proportional(12.0), width * 0.5);
    let room = width - 6.0 - if key.size().x > 0.0 { key.size().x + 8.0 } else { 0.0 };
    let font = if active { theme::semibold(14.0) } else { FontId::proportional(14.0) };
    let name = line(&s.name, font, width - 6.0);
    // A long hotkey must not hide the name.
    let key_fits = name.size().x <= room;
    theme::place(ui, pos2(rect.left() + RING, y), Align2::LEFT_CENTER, name, if active { TEXT } else { SECONDARY });
    if key_fits {
        theme::place(ui, pos2(rect.right() - RING, y), Align2::RIGHT_CENTER, key, SECONDARY);
    }
    let hint = if s.hotkey.trim().is_empty() { s.name.clone() } else { format!("{} ({})", s.name, s.hotkey) };
    (r.hint(hint), view)
}

/// Shows where the layers are, for scenes that were not drawn since vscene started.
fn sketch(ui: &Ui, view: Rect, s: &Scene, d: &Display) {
    let [r, g, b, _] = parse_color(&s.background).unwrap_or([0.0, 0.0, 0.0, 1.0]).map(|v| (v * 255.0) as u8);
    ui.painter().rect_filled(view, 9.0, Color32::from_rgb(r, g, b));
    let painter = ui.painter().with_clip_rect(view.shrink(3.0).intersect(ui.clip_rect()));
    let zoom = view.width() / d.width as f32;
    for l in s.layers.iter().filter(|l| l.visible) {
        let points: Vec<_> = corners(l).iter().map(|(x, y)| view.min + vec2(*x, *y) * zoom).collect();
        let fill = match &l.source {
            Source::Color { color } => {
                let [r, g, b, a] = parse_color(color).unwrap_or([1.0; 4]).map(|v| (v * 255.0) as u8);
                Color32::from_rgba_unmultiplied(r, g, b, a)
            }
            Source::Redact { .. } => Color32::from_rgb(70, 73, 88),
            Source::Text { .. } => Color32::TRANSPARENT,
            _ => Color32::from_rgb(44, 47, 60),
        };
        painter.add(Shape::convex_polygon(points.clone(), fill, Stroke::new(1.0_f32, Color32::from_rgb(92, 96, 114))));
        let bounds = Rect::from_points(&points);
        if bounds.width().min(bounds.height()) > 16.0 {
            icons::paint(
                &painter,
                Rect::from_center_size(bounds.center(), Vec2::splat(12.0)),
                (&l.source).into(),
                SECONDARY,
            );
        }
    }
}
