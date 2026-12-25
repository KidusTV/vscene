//! Windows engine. The crate is empty on other systems so the workspace still builds there.
#![cfg(windows)]

pub mod autostart;
pub mod capture;
pub mod desktop;
pub mod engine;
pub mod gpu;
pub mod output;
pub mod own_screen;
pub mod pipe;
pub mod shared;
pub mod text;

pub use shared::Shared;
pub use windows;
