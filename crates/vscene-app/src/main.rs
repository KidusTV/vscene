#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod canvas;
#[cfg(windows)]
mod close;
#[cfg(windows)]
mod editor;
#[cfg(windows)]
mod fields;
#[cfg(windows)]
mod icons;
#[cfg(windows)]
mod keys;
#[cfg(windows)]
mod menu;
#[cfg(windows)]
mod painter;
#[cfg(windows)]
mod screen;
#[cfg(windows)]
mod theme;
#[cfg(windows)]
mod toggle;

#[cfg(windows)]
fn main() {
    if let Err(e) = app::run() {
        app::message_box(&format!("{e:#}"));
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("vscene only runs on Windows");
    std::process::exit(1);
}
