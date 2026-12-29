//! A window for the calculator. Everything it knows about numbers comes from the engine.

// Otherwise a console window opens as well.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod keypad;
mod theme;
mod typeset;
mod worker;

use app::App;
use eframe::egui::{IconData, ViewportBuilder};

/// An equals sign on a blue tile.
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

/// Any arguments are expressions to start with.
fn main() -> eframe::Result {
    let viewport =
        ViewportBuilder::default().with_inner_size([480.0, 880.0]).with_min_inner_size([360.0, 620.0]).with_icon(icon());
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    let start: Vec<String> = std::env::args().skip(1).collect();
    eframe::run_native("Calculator", options, Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx, App::load(cc.storage), start)))))
}
