//! Panels that open on top of the editor: settings, the display and the scene.

use egui::{Align2, Button, Color32, Context, DragValue, Id, Modal, Ui, Vec2};
use vscene_core::{free_id, Config, Display, Scene};
use vscene_win::desktop;
use vscene_win::shared::UiEvent;

use super::scenes::NAME;
use super::{shorten, Editor, Panel};
use crate::fields::{confirmed, dropdown, edit, number_menu, row, setting, text_field, text_input, toggle};
use crate::icons::Icon;
use crate::menu;
use crate::theme::Hint as _;
use crate::theme::{self, Space, SECONDARY};

const SIZES: [(u32, u32); 5] = [(1280, 720), (1600, 900), (1920, 1080), (2560, 1440), (3840, 2160)];
const RATES: [u32; 6] = [30, 50, 60, 75, 120, 144];

impl Editor {
    pub(super) fn new_display(&mut self, config: &mut Config) {
        let id = free_id("display", |id| config.displays.contains_key(id));
        let name = format!("Display {}", config.displays.len() + 1);
        config.displays.insert(id.clone(), Display { name, ..Default::default() });
        let scene_id = free_id("scene", |id| config.scenes.contains_key(id));
        config.scenes.insert(scene_id, Scene { target_display: id.clone(), ..Default::default() });
        self.display = id;
        self.layer = None;
    }

    /// Shows the open panel, if any.
    pub(super) fn panels(&mut self, ctx: &Context, config: &mut Config) {
        let screen = ctx.screen_rect();
        let space = Space::new(screen);
        let below_bar = Vec2::new(-space.side, space.below_bar());
        let (align, offset, width) = match self.panel {
            Panel::None => return,
            Panel::Settings => (Align2::RIGHT_TOP, below_bar, 400.0),
            Panel::Hotkeys => (Align2::RIGHT_TOP, below_bar, 460.0),
            Panel::Display => (Align2::RIGHT_BOTTOM, Vec2::new(-space.side, -space.edge - NAME - 8.0), 340.0),
            Panel::Scene(x) => {
                let x = (x as f32).min(screen.width() - 388.0 - space.side);
                (Align2::LEFT_BOTTOM, Vec2::new(x, -space.edge - NAME - self.tile - 12.0), 340.0)
            }
        };
        // The same distance to the lower edge as to the bar.
        let height = screen.height() - space.below_bar() - space.side;
        let id = Id::new("panel");
        let modal = Modal::new(id)
            .area(Modal::default_area(id).anchor(align, offset))
            .backdrop_color(Color32::from_black_alpha(70))
            .frame(theme::sheet(ctx))
            .show(ctx, |ui| {
                ui.set_width(width + 48.0);
                ui.set_max_height(height);
                theme::scroll(ui, "panel", height, 24, 18.0, |ui| match self.panel {
                    Panel::Settings => self.settings_panel(ui, config),
                    Panel::Hotkeys => self.hotkeys_panel(ui, config),
                    Panel::Display => self.display_panel(ui, config),
                    Panel::Scene(_) => self.scene_panel(ui, config),
                    Panel::None => {}
                });
            });
        if modal.should_close() {
            self.panel = Panel::None;
        }
    }

    fn settings_panel(&mut self, ui: &mut Ui, config: &mut Config) {
        ui.heading("Settings");
        ui.add_space(4.0);
        let a = &mut config.application;
        toggle(ui, "Hide this editor from streams and screenshots", &mut a.hide_editor_from_capture);
        toggle(ui, "Start when I sign in", &mut a.restore_after_boot);
        toggle(ui, "Start in the tray", &mut a.start_minimized);
        crate::close::setting(ui, a);
        setting(ui, "Hotkeys", |ui| {
            if ui.button("Choose…").clicked() {
                self.panel = Panel::Hotkeys;
            }
        });
        self.screen.remove_button(ui, config);

        ui.add_space(4.0);
        ui.separator();
        ui.add_space(4.0);
        ui.label("Profiles").hint("A profile holds all displays, scenes and settings");
        ui.horizontal(|ui| {
            let ok = !self.profile_name.trim().is_empty();
            let (id, width) = (ui.id().with("profile"), ui.available_width() - 84.0);
            text_input(ui, id, &mut self.profile_name, |name| edit(name, "Name, e.g. Game night").desired_width(width));
            if ui.add_enabled(ok, Button::new("Save")).clicked() {
                let r = self.shared.store.save_profile(&self.profile_name, config);
                self.problem = r.err().map(|e| format!("{e:#}"));
                self.profile_name.clear();
            }
        });
        let names = self.shared.store.profiles();
        if names.is_empty() {
            ui.colored_label(SECONDARY, "Save the current setup to come back to it later.");
        }
        for name in names {
            setting(ui, &shorten(&name, 34), |ui| {
                if ui.button("Load").hint(format!("Replaces the current setup with “{name}”")).clicked() {
                    match self.shared.store.load_profile(&name) {
                        Ok(c) => *config = c,
                        Err(e) => self.problem = Some(format!("{e:#}")),
                    }
                    self.panel = Panel::None;
                }
            });
        }
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(4.0);
        if ui.button("Quit vscene").hint("Stops all outputs").clicked() {
            self.shared.emit(UiEvent::Quit);
        }
    }

    fn display_panel(&mut self, ui: &mut Ui, config: &mut Config) {
        let removable = config.displays.len() > 1;
        let Some(d) = config.displays.get_mut(&self.display) else {
            self.panel = Panel::None;
            return;
        };
        ui.heading("Display");
        ui.add_space(4.0);
        ui.push_id(&self.display, |ui| {
            row(ui, "Name", 96.0, |ui| text_field(ui, "name", &mut d.name, ""));
            row(ui, "Size", 96.0, |ui| {
                // Changing the size recreates GPU resources, so wait until the edit is complete.
                for v in [&mut d.width, &mut d.height] {
                    let input = DragValue::new(&mut *v).range(64..=7680).update_while_editing(false);
                    let r = ui.add_sized([64.0, 32.0], input);
                    number_menu(&r, v, None);
                }
                let more = theme::icon_button(ui, Icon::Down, "Common sizes", Vec2::splat(32.0), 20);
                menu::below(ui, &more, 260.0, |ui| {
                    for (w, h) in SIZES {
                        if menu::check(ui, (d.width, d.height) == (w, h), &format!("{w} x {h}")) {
                            (d.width, d.height) = (w, h);
                        }
                    }
                    menu::group(ui);
                    for (h, w) in SIZES.into_iter().take(4) {
                        if menu::check(ui, (d.width, d.height) == (w, h), &format!("{w} x {h} (portrait)")) {
                            (d.width, d.height) = (w, h);
                        }
                    }
                    menu::group(ui);
                    for m in desktop::monitors().into_iter().filter(|m| !m.is_own()) {
                        if menu::plain(ui, &format!("Like {}: {} x {}", m.device, m.width, m.height)) {
                            (d.width, d.height) = (m.width, m.height);
                        }
                    }
                });
            });
            row(ui, "", 96.0, |ui| {
                if ui.button("Swap width and height").clicked() {
                    (d.width, d.height) = (d.height, d.width);
                }
            });
            row(ui, "Frame rate", 96.0, |ui| {
                let current = format!("{:.4} fps", d.refresh_hz()).replace(".0000", "");
                dropdown(ui, &current, None, |ui| {
                    for r in RATES {
                        if menu::check(ui, d.refresh_num == r && d.refresh_den == 1, &format!("{r} fps")) {
                            (d.refresh_num, d.refresh_den) = (r, 1);
                        }
                    }
                });
            });
            toggle(ui, "Switched on", &mut d.enabled);
        });
        if removable {
            let name = shorten(&d.name, 24);
            let question = match config.scenes.values().filter(|s| s.target_display == self.display).count() {
                0 => format!("Delete “{name}”"),
                1 => format!("Delete “{name}” and its scene"),
                n => format!("Delete “{name}” and its {n} scenes"),
            };
            ui.add_space(8.0);
            if confirmed(ui, "Delete display", &question) {
                config.displays.remove(&self.display);
                config.scenes.retain(|_, s| s.target_display != self.display);
                self.panel = Panel::None;
            }
        }
    }
}
