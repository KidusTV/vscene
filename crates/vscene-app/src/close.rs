//! What happens when the user closes the editor.
//!
//! Without a running output there is nothing to keep alive, so vscene quits. Otherwise it asks,
//! because both answers are plausible and a wrong guess ends a stream or leaves a hidden program.

use egui::{ComboBox, Context, Id, Modal, RichText, Ui};
use vscene_core::{Application, CloseAction, Config};

#[derive(Default)]
pub struct CloseDialog {
    open: bool,
    remember: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Background,
    Quit,
}

impl CloseDialog {
    /// Decides immediately, or opens the dialog and returns `None`.
    pub fn request(&mut self, config: &Config) -> Option<Decision> {
        let running = config.displays.values().any(|d| d.enabled && d.output != "off");
        match config.application.when_closed {
            _ if !running => Some(Decision::Quit),
            CloseAction::Background => Some(Decision::Background),
            CloseAction::Quit => Some(Decision::Quit),
            CloseAction::Ask => {
                self.open = true;
                None
            }
        }
    }

    /// Returns the answer, and the setting to store if the user wants it remembered.
    pub fn ui(&mut self, ctx: &Context) -> Option<(Decision, Option<CloseAction>)> {
        if !self.open {
            return None;
        }
        let mut decision = None;
        let modal = Modal::new(Id::new("close vscene")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading("Your output is still running");
            ui.add_space(6.0);
            ui.label("Keep it running without this window? You get the editor back by starting vscene again, or from the icon next to the clock.");
            ui.add_space(10.0);
            ui.checkbox(&mut self.remember, "Do this every time");
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Keep running").strong()).clicked() {
                    decision = Some(Decision::Background);
                }
                if ui.button("Stop output and quit").clicked() {
                    decision = Some(Decision::Quit);
                }
                if ui.button("Cancel").clicked() {
                    self.open = false;
                }
            });
        });
        if modal.should_close() {
            self.open = false;
        }
        let decision = decision?;
        self.open = false;
        let stored = std::mem::take(&mut self.remember).then_some(match decision {
            Decision::Background => CloseAction::Background,
            Decision::Quit => CloseAction::Quit,
        });
        Some((decision, stored))
    }
}

pub fn setting(ui: &mut Ui, application: &mut Application) {
    let name = |a| match a {
        CloseAction::Ask => "ask me",
        CloseAction::Background => "keep running",
        CloseAction::Quit => "quit vscene",
    };
    ui.horizontal(|ui| {
        ui.label("Closing the editor during an output:");
        let value = &mut application.when_closed;
        ComboBox::from_id_salt("when closed").selected_text(name(*value)).show_ui(ui, |ui| {
            for a in [CloseAction::Ask, CloseAction::Background, CloseAction::Quit] {
                ui.selectable_value(value, a, name(a));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_only_while_an_output_runs() {
        let mut dialog = CloseDialog::default();
        let mut config = Config::default();
        assert_eq!(dialog.request(&config), Some(Decision::Quit));
        config.displays.get_mut("main").unwrap().output = "window".into();
        assert_eq!(dialog.request(&config), None);
        config.application.when_closed = CloseAction::Background;
        assert_eq!(dialog.request(&config), Some(Decision::Background));
        config.displays.get_mut("main").unwrap().enabled = false;
        assert_eq!(dialog.request(&config), Some(Decision::Quit));
    }
}
