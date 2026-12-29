//! The page that the calculator is on.

use crate::app::App;
use crate::worker::lane;
use eframe::WebRunner;
use eframe::egui::Context;
use std::cell::Cell;
use wasm_bindgen::prelude::*;
use web_sys::{Document, Element, Event, HtmlCanvasElement, HtmlElement};

fn document() -> Document {
    web_sys::window().and_then(|w| w.document()).expect("this is a page")
}

/// The same program is on the page and in the workers that it starts.
pub fn run() {
    if lane::serve() {
        return;
    }
    let canvas = document().get_element_by_id("calculator").expect("the page has a canvas");
    let canvas: HtmlCanvasElement = canvas.dyn_into().expect("it is a canvas");
    wasm_bindgen_futures::spawn_local(async move {
        let create = |cc: &eframe::CreationContext| {
            notice_clicks_away(cc.egui_ctx.clone());
            App::new(&cc.egui_ctx, App::load(cc.storage), vec![])
        };
        let started =
            WebRunner::new().start(canvas, Default::default(), Box::new(move |cc| Ok(Box::new(create(cc))))).await;
        let Some(loading) = document().get_element_by_id("loading") else { return };
        match started {
            Ok(()) => loading.remove(),
            Err(e) => {
                web_sys::console::error_1(&e);
                loading.set_text_content(Some("The calculator needs a browser with WebGL."));
            }
        }
    });
}

thread_local! {
    static CLICKED_AWAY: Cell<bool> = const { Cell::new(false) };
}

/// The calculator isn't told about clicks on the rest of the page, which should close menus.
/// They shouldn't stop it from being typed into either.
fn notice_clicks_away(ctx: Context) {
    let clicked = Closure::<dyn Fn(Event)>::new(move |event: Event| {
        let target = event.target().and_then(|t| t.dyn_into::<Element>().ok());
        if target.is_some_and(|t| !t.matches("#calculator, #calculator + input").unwrap_or(false)) {
            if event.type_() == "mousedown" {
                event.prevent_default();
            } else {
                CLICKED_AWAY.set(true);
                ctx.request_repaint();
            }
        }
    });
    for event in ["pointerdown", "mousedown"] {
        document().add_event_listener_with_callback(event, clicked.as_ref().unchecked_ref()).ok();
    }
    clicked.forget();
}

/// Whether the page was clicked somewhere else since this was last asked.
pub fn clicked_away() -> bool {
    CLICKED_AWAY.take()
}

/// Makes the calculator this much wider than usual, if there is room.
pub fn widen(extra: f32) {
    let case = document().get_element_by_id("case").and_then(|e| e.dyn_into::<HtmlElement>().ok());
    if let Some(case) = case {
        case.style().set_property("--extra", &format!("{extra}px")).ok();
        case.set_class_name(if extra > 0.0 { "wide" } else { "" });
    }
}

/// Whether this is mostly used by touching it, as a phone is.
pub fn is_touched() -> bool {
    let query = web_sys::window().and_then(|w| w.match_media("(pointer: coarse)").ok()?);
    query.is_some_and(|q| q.matches())
}

/// Whether a phone should bring up its own keyboard, which would cover the keypad.
pub fn allow_keyboard(allowed: bool) {
    // This is what eframe gets typing from.
    if let Ok(Some(input)) = document().query_selector("#calculator + input") {
        let mode = if allowed { "text" } else { "none" };
        if input.get_attribute("inputmode").as_deref() != Some(mode) {
            input.set_attribute("inputmode", mode).ok();
        }
    }
}
