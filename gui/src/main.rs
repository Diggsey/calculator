//! A window, or a web page, for the calculator. Everything it knows about numbers comes from the engine.

// Otherwise a console window opens as well.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod items;
mod keypad;
mod lane;
mod menu;
/// What differs between a window and a web page. Both have the same functions.
#[cfg_attr(not(target_arch = "wasm32"), path = "platform/desktop.rs")]
#[cfg_attr(target_arch = "wasm32", path = "platform/web.rs")]
mod platform;
mod theme;
mod typeset;
mod worker;

#[cfg(target_arch = "wasm32")]
fn main() {
    platform::run();
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    platform::run()
}
