//! The picture of the display over the whole screen, inside of the editor.

use std::time::Duration;

use egui::{pos2, vec2, Align2, Color32, Context, CursorIcon, Id, Key, Rect, Sense, Ui, UiBuilder, Vec2};
use vscene_core::hotkey::Action;
use vscene_core::Config;

use super::{Editor, Panel};
use crate::app::PREVIEW;
use crate::icons::Icon;
use crate::menu;
use crate::theme;

/// The controls and the pointer disappear this many seconds after the last movement.
const VISIBLE: f64 = 2.0;

impl Editor {
    pub fn fullscreen(&self) -> bool {
        self.fullscreen
    }

    pub(super) fn enter_fullscreen(&mut self) {
        self.fullscreen = true;
        self.panel = Panel::None;
    }

    pub fn leave_fullscreen(&mut self) {
        self.fullscreen = false;
    }

    /// How often the picture should be drawn, if that is more often than for editing.
    pub fn frame_interval(&self) -> Option<Duration> {
        let config = self.shared.config();
        let d = config.displays.get(&self.display).filter(|_| self.fullscreen)?;
        Some(Duration::from_secs_f64(1.0 / d.refresh_hz().max(1.0)))
    }

    pub(super) fn fullscreen_keys(&mut self, ctx: &Context) {
        let (toggle, leave) = ctx.input(|i| (i.key_pressed(Key::F11), i.key_pressed(Key::Escape)));
        // Escape closes a menu or a dialog first.
        let busy = ctx.memory(|m| m.top_modal_layer().is_some()) || menu::is_open(ctx);
        if self.fullscreen && (toggle || (leave && !busy)) {
            self.leave_fullscreen();
        } else if toggle && !busy {
            self.enter_fullscreen();
        }
    }

    pub(super) fn fullscreen_view(&mut self, ui: &mut Ui, config: &mut Config) {
        let screen = ui.max_rect();
        ui.painter().rect_filled(screen, 0.0, Color32::BLACK);
        let picture = ui.interact(screen, ui.id().with("fullscreen"), Sense::click());
        if let Some(d) = config.displays.get(&self.display) {
            let size = vec2(d.width as f32, d.height as f32);
            let zoom = (screen.width() / size.x).min(screen.height() / size.y);
            let view = Align2::CENTER_CENTER.align_size_within_rect(size * zoom, screen);
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(PREVIEW, view, uv, Color32::WHITE);
        }
        menu::context(&picture, |ui| self.fullscreen_menu(ui, config));

        let ctx = ui.ctx().clone();
        let id = Id::new("last movement");
        let now = ui.input(|i| i.time);
        let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO || i.pointer.any_down());
        let last = ctx.data(|d| d.get_temp::<f64>(id)).filter(|_| !moved && !menu::is_open(&ctx));
        // The controls also show right after the start, so the way out is known.
        let last = last.filter(|t| *t <= now).unwrap_or(now);
        ctx.data_mut(|d| d.insert_temp(id, last));

        let bar = Rect::from_min_size(screen.min, vec2(screen.width(), 74.0)).shrink2(vec2(16.0, 16.0));
        let show = ctx.animate_bool_with_time(id.with("show"), now - last < VISIBLE, 0.2);
        if show == 0.0 {
            ctx.set_cursor_icon(CursorIcon::None);
            return;
        }
        ui.set_opacity(show);
        let live = config.displays.get(&self.display).is_some_and(|d| d.enabled && d.output != "off");
        let first = if live { "Live" } else { "Not live" };
        let capsule = Rect::from_center_size(bar.center(), vec2(222.0, 50.0));
        ui.painter().rect_filled(capsule, 25.0, Color32::from_rgba_premultiplied(8, 9, 13, 215));
        let mut child = ui.new_child(UiBuilder::new().max_rect(capsule.shrink(4.0)));
        if let Some(to) = self.toggle.ui(&mut child, first, live, self.paused(), config.hotkeys.privacy.trim()) {
            self.shared.set_privacy(to);
        }
        let corner = Align2::RIGHT_CENTER.align_size_within_rect(Vec2::splat(40.0), bar);
        ui.painter().rect_filled(corner, 10.0, Color32::from_rgba_premultiplied(8, 9, 13, 215));
        let mut child = ui.new_child(UiBuilder::new().max_rect(corner));
        if theme::icon_button(&mut child, Icon::Collapse, "Leave full screen (Esc)", corner.size(), 18).clicked() {
            self.leave_fullscreen();
        }
    }

    fn fullscreen_menu(&mut self, ui: &mut Ui, config: &mut Config) {
        if menu::item(ui, Icon::Collapse, "Leave full screen", "Esc") {
            self.leave_fullscreen();
        }
        self.pause_item(ui, config);
        menu::group(ui);
        let active = config.displays.get(&self.display).and_then(|d| d.active_scene.clone());
        let mut picked = None;
        for (id, s) in config.scenes.iter().filter(|(_, s)| s.target_display == self.display) {
            if menu::check_with(ui, active.as_ref() == Some(id), &s.name, s.hotkey.trim()) {
                picked = Some(Action::Scene { scene: id.clone() });
            }
        }
        if let Some(action) = picked {
            action.apply(config);
        }
    }
}
