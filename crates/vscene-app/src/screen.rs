//! Sets up vscene's own screen. Windows only lets an administrator do that, so the work happens in
//! a second, elevated process of the same program.

use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use egui::{Id, Modal, RichText, Ui};
use vscene_core::{Config, Display};
use vscene_win::own_screen;
use vscene_win::windows::core::{w, HSTRING};
use vscene_win::windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED};
use vscene_win::windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use vscene_win::windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
use vscene_win::windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use vscene_win::windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const INSTALL: &str = "--install-screen";
const REMOVE: &str = "--remove-screen";

type Size = (u32, u32);

/// Runs in the elevated process, which only does this one step.
pub fn elevated(args: &[String]) -> Option<Result<()>> {
    match args.first()?.as_str() {
        INSTALL => {
            let size = args.get(1).and_then(|s| s.split_once('x'));
            let size = size.and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
            Some(size.context("expected a size such as 1920x1080").and_then(own_screen::install))
        }
        REMOVE => Some(own_screen::uninstall()),
        _ => None,
    }
}

/// Returns `false` if the user cancelled. Errors were already shown by the other process.
fn run_elevated(args: &str) -> Result<bool> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let exe = HSTRING::from(std::env::current_exe()?.as_path());
        let args = HSTRING::from(args);
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: w!("runas"),
            lpFile: windows_ptr(&exe),
            lpParameters: windows_ptr(&args),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        if let Err(e) = ShellExecuteExW(&mut info) {
            return if e.code() == ERROR_CANCELLED.to_hresult() { Ok(false) } else { Err(e.into()) };
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1;
        let result = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        result?;
        if code != 0 {
            bail!("setting up the screen failed");
        }
        Ok(true)
    }
}

fn windows_ptr(s: &HSTRING) -> vscene_win::windows::core::PCWSTR {
    vscene_win::windows::core::PCWSTR(s.as_ptr())
}

#[derive(Default)]
enum Step {
    #[default]
    Idle,
    Ask(String, Size),
    /// The display to switch to the screen afterwards, if any.
    Working(Option<String>, Receiver<Result<bool>>),
    Failed(String),
}

#[derive(Default)]
pub struct ScreenSetup {
    step: Step,
    /// Result of the last check for the size hint; asking Windows every frame is wasteful.
    checked: Option<(Instant, Size, bool)>,
}

impl ScreenSetup {
    fn start(&mut self, display: Option<String>, args: String) {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(run_elevated(&args));
        });
        self.checked = None;
        self.step = Step::Working(display, rx);
    }

    /// The user picked the own screen as output.
    pub fn choose(&mut self, id: &str, d: &mut Display) {
        let size = (d.width, d.height);
        if own_screen::needs_setup(size) {
            self.step = Step::Ask(id.into(), size);
        } else {
            d.output = own_screen::OUTPUT.into();
        }
    }

    /// Offers the setup if the canvas was changed to a size that the screen does not have.
    pub fn size_hint(&mut self, ui: &mut Ui, id: &str, d: &Display) {
        if d.output != own_screen::OUTPUT || !matches!(self.step, Step::Idle) {
            return;
        }
        let size = (d.width, d.height);
        let fresh = self.checked.filter(|c| c.1 == size && c.0.elapsed() < Duration::from_secs(2));
        let (_, _, missing) =
            *self.checked.insert(fresh.unwrap_or_else(|| (Instant::now(), size, own_screen::needs_setup(size))));
        if missing && ui.button(format!("Set screen to {}x{}...", size.0, size.1)).clicked() {
            self.step = Step::Ask(id.into(), size);
        }
    }

    pub fn remove_button(&mut self, ui: &mut Ui, config: &mut Config) {
        if !matches!(self.step, Step::Idle) || !own_screen::installed() {
            return;
        }
        ui.menu_button("Remove vscene's screen", |ui| {
            ui.label("Outputs that use it are switched off.");
            if ui.button("Remove it from Windows").clicked() {
                for d in config.displays.values_mut().filter(|d| d.output == own_screen::OUTPUT) {
                    d.output = "off".into();
                }
                self.start(None, REMOVE.into());
                ui.close_menu();
            }
        });
    }

    /// Shows the dialog and applies the result to `config`.
    pub fn ui(&mut self, ctx: &egui::Context, config: &mut Config) {
        match &self.step {
            Step::Idle => {}
            Step::Ask(id, size) => {
                let (id, (w, h)) = (id.clone(), *size);
                let mut go = false;
                let mut close = false;
                let modal = Modal::new(Id::new("own screen")).show(ctx, |ui| {
                    ui.set_width(430.0);
                    if own_screen::installed() {
                        ui.heading(format!("Add {w}x{h} to vscene's screen"));
                        ui.add_space(6.0);
                        ui.label("The screen does not have this size yet. Windows asks for permission to change it.");
                    } else {
                        ui.heading("Set up vscene's screen");
                        ui.add_space(6.0);
                        ui.label(
                            "vscene adds a screen to Windows that you can share in Discord like a real one. \
                             It is only switched on while vscene uses it.",
                        );
                        ui.add_space(6.0);
                        ui.label(
                            "Windows asks for permission, and then whether to trust the driver from \
                             SignPath Foundation. You only do this once.",
                        );
                        ui.add_space(6.0);
                        ui.label("With sound turned on, viewers hear everything your computer plays.");
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        go = ui.button(RichText::new("Set up").strong()).clicked();
                        close = ui.button("Cancel").clicked();
                    });
                });
                if go {
                    self.start(Some(id), format!("{INSTALL} {w}x{h}"));
                } else if close || modal.should_close() {
                    self.step = Step::Idle;
                }
            }
            Step::Working(id, rx) => {
                Modal::new(Id::new("own screen")).show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Waiting for Windows...");
                    });
                });
                if let Ok(result) = rx.try_recv() {
                    let display = id.as_ref().and_then(|id| config.displays.get_mut(id));
                    self.step = match result {
                        Ok(done) => {
                            if let Some(d) = display.filter(|_| done) {
                                d.output = own_screen::OUTPUT.into();
                            }
                            Step::Idle
                        }
                        Err(e) => Step::Failed(format!("{e:#}")),
                    };
                }
            }
            Step::Failed(text) => {
                let mut close = false;
                let modal = Modal::new(Id::new("own screen")).show(ctx, |ui| {
                    ui.label(text);
                    close = ui.button("Close").clicked();
                });
                if close || modal.should_close() {
                    self.step = Step::Idle;
                }
            }
        }
    }
}
