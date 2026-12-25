//! Hotkeys: the list of all, and the dialog that waits for the keys.

use std::time::{Duration, Instant};

use egui::{
    pos2, vec2, Align2, Button, Color32, Context, FontId, Id, Modal, Rect, Response, RichText, Sense, Stroke,
    StrokeKind, Ui, Vec2, WidgetInfo, WidgetType,
};
use vscene_core::hotkey::{self, Action};
use vscene_core::Config;
use vscene_win::shared::lock;

use super::{Editor, Panel};
use crate::icons::{self, Icon};
use crate::menu;
use crate::theme::{self, glass, DANGER, SECONDARY, TEXT, WARNING};

/// Hotkeys come back this long after the editor stopped asking for keys, for whatever reason.
const PAUSE: Duration = Duration::from_millis(500);

/// What the user does while a hotkey is recorded.
#[derive(Default)]
pub struct Recorder {
    action: Option<Action>,
    /// Keys that are down right now.
    held: u32,
    key_down: bool,
    pressed: Option<(u32, Option<String>)>,
    /// Keys that already do something else.
    conflict: Option<(String, Action)>,
    message: Option<String>,
    /// The new hotkey must not act before its keys were released.
    letting_go: bool,
}

impl Editor {
    pub fn recording(&self) -> bool {
        self.recorder.action.is_some()
    }

    pub(super) fn record(&mut self, action: Action) {
        self.recorder = Recorder { action: Some(action), ..Default::default() };
    }

    /// Also when the window loses the focus, as the keys go somewhere else then.
    pub fn stop_recording(&mut self) {
        self.recorder = Recorder::default();
        *lock(&self.shared.recording_until) = None;
    }

    /// The modifiers that are down.
    pub fn hold(&mut self, modifiers: u32) {
        self.recorder.held = modifiers;
    }

    /// A key that is not a modifier. The name is missing if it cannot be part of a hotkey.
    pub fn press(&mut self, modifiers: u32, name: Option<&str>) {
        self.recorder.key_down = true;
        if self.recording() {
            self.recorder.pressed = Some((modifiers, name.map(Into::into)));
        }
    }

    pub fn release(&mut self) {
        self.recorder.key_down = false;
    }

    /// Decides what the pressed keys mean for the hotkey.
    fn take_keys(&mut self, config: &mut Config) {
        let r = &mut self.recorder;
        let (Some((modifiers, name)), Some(action)) = (r.pressed.take(), r.action.clone()) else { return };
        r.conflict = None;
        r.message = None;
        let Some(name) = name else {
            r.message = Some("This key cannot be used for a hotkey.".into());
            return;
        };
        let keys = hotkey::write(modifiers, &name);
        if name.starts_with("Num") && modifiers & 4 != 0 {
            r.message = Some("Windows does not support Shift with the number pad.".into());
        } else if hotkey::parse(&keys).is_err() {
            r.message = Some(format!("Hold Ctrl, Alt, Shift or Win as well, or you could not type {name} anymore."));
        } else if let Some(other) = config.uses_hotkey(&keys, &action) {
            r.conflict = Some((keys, other));
        } else {
            config.set_hotkey(&action, &keys);
            r.action = None;
            r.letting_go = true;
        }
    }

    pub(super) fn recorder_dialog(&mut self, ctx: &Context, config: &mut Config) {
        self.take_keys(config);
        let r = &mut self.recorder;
        r.letting_go &= r.held != 0 || r.key_down;
        if r.action.is_some() || r.letting_go {
            *lock(&self.shared.recording_until) = Some(Instant::now() + PAUSE);
        }
        let Some(action) = r.action.clone().filter(|a| a.exists(config)) else {
            r.action = None;
            return;
        };
        let current = config.hotkey(&action);
        let modal = Modal::new(Id::new("record hotkey"))
            .backdrop_color(Color32::from_black_alpha(120))
            .frame(theme::dialog(ctx))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                let title = theme::line(ui, &action.label(config), theme::semibold(18.0), 380.0);
                ui.label(title);
                ui.add_space(6.0);
                let (area, _) = ui.allocate_exact_size(vec2(380.0, 92.0), Sense::hover());
                ui.painter().rect_filled(area, 14.0, glass(14));
                let keys = match &r.conflict {
                    Some((keys, _)) => keys.clone(),
                    None if r.held != 0 => hotkey::write(r.held, ""),
                    None => String::new(),
                };
                let waiting = r.conflict.is_none();
                let border = Stroke::new(1.0_f32, glass(if waiting && r.held != 0 { 130 } else { 40 }));
                ui.painter().rect_stroke(area, 14.0, border, StrokeKind::Inside);
                if keys.is_empty() {
                    let hint = "Press the keys you want";
                    super::centered(ui, area, hint, FontId::proportional(16.0), SECONDARY);
                } else {
                    caps(ui, area, &keys, waiting);
                }
                // Always the same height, so the buttons stay where they are.
                let (text, color) = match (&r.conflict, &r.message) {
                    (Some((_, other)), _) => (format!("Now used for: {}", other.label(config)), WARNING),
                    (_, Some(m)) => (m.clone(), WARNING),
                    _ if !current.is_empty() => (format!("Now: {current}"), SECONDARY),
                    _ => ("It works everywhere, even while the editor is closed.".into(), SECONDARY),
                };
                ui.allocate_ui(vec2(380.0, 40.0), |ui| {
                    ui.set_min_height(40.0);
                    ui.label(RichText::new(text).color(color));
                });
                ui.horizontal(|ui| {
                    let mut done = false;
                    if let Some((keys, _)) = r.conflict.clone() {
                        if theme::primary(ui, "Use it here instead").clicked() {
                            config.set_hotkey(&action, &keys);
                            done = true;
                        }
                    }
                    if waiting
                        && !current.is_empty()
                        && ui.button(RichText::new("Remove hotkey").color(DANGER)).clicked()
                    {
                        config.set_hotkey(&action, "");
                        done = true;
                    }
                    done | ui.button("Cancel").clicked()
                })
                .inner
            });
        if modal.inner || modal.should_close() {
            self.stop_recording();
        }
    }

    pub(super) fn hotkeys_panel(&mut self, ui: &mut Ui, config: &mut Config) {
        ui.heading("Hotkeys");
        ui.colored_label(SECONDARY, "They work everywhere, even while the editor is closed.");
        ui.add_space(8.0);
        let taken = lock(&self.shared.status).taken_hotkeys.clone();
        let all = config.bindings();
        if all.is_empty() {
            ui.label("There are none. Everything also works with the mouse.");
        }
        for b in &all {
            let row = ui.allocate_response(vec2(ui.available_width(), 40.0), Sense::click());
            let fill = if row.contains_pointer() { 18 } else { 0 };
            ui.painter().rect_filled(row.rect.expand2(vec2(10.0, 0.0)), 10.0, glass(fill));
            let left = row.rect.left_center();
            icons::paint(ui.painter(), square(left + vec2(8.0, 0.0), 16.0), icon(&b.action), SECONDARY);

            let bin = square(row.rect.right_center() - vec2(13.0, 0.0), 26.0);
            let remove = ui.interact(bin, row.id.with("remove"), Sense::click());
            remove.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Remove hotkey"));
            let color = if remove.hovered() { DANGER } else { SECONDARY };
            icons::paint(ui.painter(), square(bin.center(), 15.0), Icon::Trash, color);
            theme::focus_ring(ui, &remove, 8.0);
            let remove = remove.on_hover_text("Remove this hotkey").clicked();

            let failed = taken.contains(&b.keys);
            let field = Rect::from_min_max(
                pos2(bin.left() - 168.0, bin.top() - 3.0),
                pos2(bin.left() - 8.0, bin.bottom() + 3.0),
            );
            let mut change = key_field(ui, field, row.id.with("keys"), &b.keys, failed).clicked();
            let room = field.left() - left.x - 40.0;
            let (y, note) = if failed { (-8.0, "Already in use elsewhere") } else { (0.0, "") };
            let label = b.action.label(config);
            let name = theme::line(ui, &label, FontId::proportional(14.0), room);
            theme::place(ui, left + vec2(30.0, y), Align2::LEFT_CENTER, name, TEXT);
            let note = theme::line(ui, note, FontId::proportional(12.0), room);
            theme::place(ui, left + vec2(30.0, 9.0), Align2::LEFT_CENTER, note, WARNING);

            let mut gone = remove;
            menu::context(&row, |ui| {
                change |= menu::item(ui, Icon::Keyboard, "Change the keys…", "");
                gone |= menu::delete(ui, "Remove hotkey", "");
            });
            row.on_hover_text(label);
            if gone {
                config.set_hotkey(&b.action, "");
            } else if change {
                self.record(b.action.clone());
            }
        }
        ui.add_space(8.0);
        let add = ui.add(Button::new("Add a hotkey…"));
        menu::below(ui, &add, 380.0, |ui| {
            let mut first = true;
            for group in choices(config) {
                let free: Vec<_> = group.into_iter().filter(|a| config.hotkey(a).is_empty()).collect();
                if !free.is_empty() && !std::mem::take(&mut first) {
                    menu::group(ui);
                }
                for a in free {
                    if menu::item(ui, icon(&a), &a.label(config), "") {
                        self.record(a);
                    }
                }
            }
        });
    }

    /// A field with the keys of an action, to be used next to a label.
    pub(super) fn hotkey_field(&mut self, ui: &mut Ui, config: &Config, action: Action) {
        let (rect, r) = ui.allocate_exact_size(vec2(160.0, 32.0), Sense::hover());
        let keys = config.hotkey(&action);
        let failed = lock(&self.shared.status).taken_hotkeys.contains(&keys);
        if key_field(ui, rect, r.id.with("keys"), &keys, failed).clicked() {
            self.record(action);
        }
    }

    pub(super) fn hotkeys_item(&mut self, ui: &mut Ui) {
        if menu::item(ui, Icon::Keyboard, "All hotkeys…", "") {
            self.panel = Panel::Hotkeys;
        }
    }
}

fn square(center: egui::Pos2, size: f32) -> Rect {
    Rect::from_center_size(center, Vec2::splat(size))
}

/// Everything a hotkey can do, in groups.
fn choices(config: &Config) -> Vec<Vec<Action>> {
    let mut scenes = Vec::new();
    let mut layers = Vec::new();
    for display in config.displays.keys() {
        let own: Vec<_> = config.scenes.iter().filter(|(_, s)| s.target_display == *display).collect();
        if own.len() > 1 {
            scenes.push(Action::NextScene { display: display.clone() });
            scenes.push(Action::PreviousScene { display: display.clone() });
        }
        for (id, s) in own {
            scenes.push(Action::Scene { scene: id.clone() });
            let layer = |l: &vscene_core::Layer| Action::ToggleLayer { scene: id.clone(), layer: l.id.clone() };
            layers.extend(s.layers.iter().rev().map(layer));
        }
    }
    let displays = config.displays.keys().map(|d| Action::ToggleDisplay { display: d.clone() }).collect();
    vec![vec![Action::TogglePause, Action::Pause, Action::Resume, Action::ShowEditor], scenes, layers, displays]
}

fn icon(action: &Action) -> Icon {
    match action {
        Action::TogglePause | Action::Pause => Icon::Pause,
        Action::Resume => Icon::Play,
        Action::ShowEditor => Icon::Window,
        Action::Scene { .. } | Action::NextScene { .. } | Action::PreviousScene { .. } => Icon::Image,
        Action::ToggleLayer { .. } => Icon::Visible,
        Action::ToggleDisplay { .. } => Icon::Quit,
    }
}

fn key_field(ui: &Ui, rect: Rect, id: Id, keys: &str, failed: bool) -> Response {
    let r = ui.interact(rect, id, Sense::click());
    let text = if keys.is_empty() { "Set keys…" } else { keys };
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, text));
    let hot = ui.ctx().animate_bool(r.id.with("hot"), r.hovered());
    ui.painter().rect_filled(rect, 9.0, glass(20 + (hot * 16.0) as u8));
    let color = match (failed, keys.is_empty()) {
        (true, _) => WARNING,
        (_, true) => SECONDARY,
        _ => TEXT,
    };
    super::centered(ui, rect.shrink2(vec2(8.0, 0.0)), text, FontId::proportional(13.5), color);
    theme::focus_ring(ui, &r, 9.0);
    r.on_hover_text(if failed {
        "Already in use elsewhere. Click to choose other keys"
    } else {
        "Click to choose the keys"
    })
}

/// Draws the keys like those of a keyboard. While `open`, more are expected.
fn caps(ui: &Ui, area: Rect, keys: &str, open: bool) {
    let mut names: Vec<&str> = keys.split('+').collect();
    if open {
        names.push("…");
    }
    let font = theme::medium(17.0);
    let texts: Vec<_> = names.iter().map(|n| theme::line(ui, n, font.clone(), 200.0)).collect();
    let width = |t: &egui::Galley| (t.size().x + 26.0).max(46.0);
    let gap = 8.0;
    let total: f32 = texts.iter().map(|t| width(t) + gap).sum::<f32>() - gap;
    let mut x = area.center().x - total / 2.0;
    for (k, text) in texts.into_iter().enumerate() {
        let w = width(&text);
        let cap = Rect::from_min_size(pos2(x, area.center().y - 23.0), vec2(w, 46.0));
        let next = open && k + 1 == names.len();
        if !next {
            ui.painter().rect_filled(cap.translate(vec2(0.0, 3.0)), 10.0, glass(24));
            ui.painter().rect_filled(cap, 10.0, theme::KEY);
        }
        ui.painter().rect_stroke(cap, 10.0, Stroke::new(1.0_f32, glass(60)), StrokeKind::Inside);
        theme::place(ui, cap.center(), Align2::CENTER_CENTER, text, if next { SECONDARY } else { TEXT });
        x += w + gap;
    }
}
