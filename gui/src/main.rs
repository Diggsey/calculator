//! A window, or a web page, for the calculator. Everything it knows about numbers comes from the engine.

// Otherwise a console window opens as well.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod items;
mod keypad;
mod menu;
mod theme;
mod typeset;
#[cfg(target_arch = "wasm32")]
mod web;
mod worker;

#[cfg(not(target_arch = "wasm32"))]
use app::App;
#[cfg(not(target_arch = "wasm32"))]
use eframe::egui::{IconData, ViewportBuilder};

/// An equals sign on a blue tile.
#[cfg(not(target_arch = "wasm32"))]
fn icon() -> IconData {
    const SIZE: i32 = 64;
    let mut rgba = vec![];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let corner = |v: i32| (12 - v).max(v - (SIZE - 13)).max(0);
            let inside = corner(x).pow(2) + corner(y).pow(2) <= 144;
            let bar = (16..48).contains(&x) && ((22..29).contains(&y) || (36..43).contains(&y));
            rgba.extend(match (inside, bar) {
                (false, _) => [0, 0, 0, 0],
                (true, true) => [255, 255, 255, 255],
                (true, false) => [37, 99, 235, 255],
            });
        }
    }
    IconData { rgba, width: SIZE as u32, height: SIZE as u32 }
}

/// Makes the title bar part of the case. Before Windows 11 it is just dark.
#[cfg(windows)]
fn paint_title_bar(cc: &eframe::CreationContext) {
    use winit::platform::windows::{Color, WindowExtWindows};
    let color = |c: eframe::egui::Color32| Color::from_rgb(c.r(), c.g(), c.b());
    if let Some(window) = cc.winit_window() {
        // The buttons are drawn to suit this, so it has to be set before the window is seen.
        window.set_theme(Some(winit::window::Theme::Dark));
        window.set_title_background_color(Some(color(theme::CASE)));
        window.set_title_text_color(color(theme::GOLD));
        window.set_border_color(Some(color(theme::EDGE)));
    }
}

/// Elsewhere the system decides.
#[cfg(not(any(windows, target_arch = "wasm32")))]
fn paint_title_bar(_: &eframe::CreationContext) {}

#[cfg(target_arch = "wasm32")]
fn main() {
    web::run();
}

/// Any arguments are expressions to start with.
#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    let viewport =
        ViewportBuilder::default().with_inner_size([480.0, 920.0]).with_min_inner_size([app::MIN_WIDTH, 620.0]).with_icon(icon());
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    let start: Vec<String> = std::env::args().skip(1).collect();
    let create = |cc: &eframe::CreationContext| {
        paint_title_bar(cc);
        App::new(&cc.egui_ctx, App::load(cc.storage), start)
    };
    eframe::run_native("Calculator", options, Box::new(|cc| Ok(Box::new(create(cc)))))
}
