//! What is particular to running on a web page.

use crate::app::App;
use crate::lane::{Event, Run};
use crate::worker::{Calculator, Task};
use eframe::WebRunner;
use eframe::egui::{Context, Vec2};
use serde::de::DeserializeOwned;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use web_sys::{
    Blob, DedicatedWorkerGlobalScope, Document, Element, ErrorEvent, Event as PageEvent, HtmlCanvasElement, HtmlElement,
    MessageEvent, Url, Worker, js_sys,
};

/// Most likely it needed more room than a browser gives it.
pub const TOO_MUCH: &str = "this is too much for the browser to work out";

/// Starts the program in the worker, given where its script is and the compiled program.
/// `run` does the rest.
const START: &str = "onmessage = async ({ data: [script, program] }) => {
    onmessage = null;
    try {
        await (await import(script)).default({ module_or_path: program });
    } catch (e) {
        console.error(e);
        postMessage(false);
    }
};";

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(thread_local_v2, js_namespace = ["import", "meta"], js_name = url)]
    static SCRIPT: String;
}

/// Does tasks in a web worker, which is another copy of this program. It shares no memory with
/// the page, so everything goes between them as text.
pub struct Runner {
    worker: Worker,
    events: Rc<RefCell<VecDeque<Event>>>,
    /// The worker calls these for as long as it is running.
    _message: Closure<dyn FnMut(MessageEvent)>,
    _error: Closure<dyn FnMut(ErrorEvent)>,
}

impl Runner {
    fn new(ctx: &Context) -> Result<Runner, JsValue> {
        let blob = Blob::new_with_str_sequence(&js_sys::Array::of1(&START.into()))?;
        let url = Url::create_object_url_with_blob(&blob)?;
        let worker = Worker::new(&url)?;
        let events = Rc::new(RefCell::new(VecDeque::new()));
        let happened = {
            let (events, ctx) = (events.clone(), ctx.clone());
            move |event| {
                events.borrow_mut().push_back(event);
                ctx.request_repaint();
            }
        };
        let failed = happened.clone();
        let message = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
            let data = e.data();
            happened(match data.as_string() {
                Some(text) => Event::Answer(serde_json::from_str(&text).expect("it is the same program")),
                None if data.is_null() => Event::Ready,
                None => Event::Failed,
            });
        });
        let error = Closure::<dyn FnMut(ErrorEvent)>::new(move |_| failed(Event::Failed));
        worker.set_onmessage(Some(message.as_ref().unchecked_ref()));
        worker.set_onerror(Some(error.as_ref().unchecked_ref()));
        worker.post_message(&js_sys::Array::of2(&SCRIPT.with(|s| s.into()), &wasm_bindgen::module()))?;
        Ok(Runner { worker, events, _message: message, _error: error })
    }
}

impl Run for Runner {
    fn start(ctx: &Context) -> Option<Runner> {
        Runner::new(ctx).inspect_err(web_sys::console::error_1).ok()
    }

    fn send(&self, task: Task) {
        let text = serde_json::to_string(&task).expect("tasks can be written down");
        self.worker.post_message(&text.into()).expect("text can be sent");
    }

    fn receive(&self) -> Option<Event> {
        self.events.borrow_mut().pop_front()
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        self.worker.terminate();
    }
}

/// Does what the page asks, if this is a worker. Returns whether it is one.
fn serve() -> bool {
    let Ok(scope) = js_sys::global().dyn_into::<DedicatedWorkerGlobalScope>() else { return false };
    std::panic::set_hook(Box::new(|info| web_sys::console::error_1(&info.to_string().into())));
    let mut calculator = Calculator::default();
    let page = scope.clone();
    let message = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
        let text = e.data().as_string().expect("tasks are text");
        let answer = calculator.run(serde_json::from_str(&text).expect("it is the same program"));
        let text = serde_json::to_string(&answer).expect("answers can be written down");
        page.post_message(&text.into()).expect("text can be sent");
    });
    scope.set_onmessage(Some(message.into_js_value().unchecked_ref()));
    scope.post_message(&JsValue::NULL).expect("nothing can be sent");
    true
}

/// Milliseconds since 1970.
pub fn now() -> f64 {
    js_sys::Date::now()
}

/// What is saved at the moment, which another tab may have changed.
pub fn saved<T: DeserializeOwned>(storage: &dyn eframe::Storage, key: &str) -> Option<T> {
    eframe::get_value(storage, key)
}

/// The page decides how big the calculator is, going by `widen`.
pub fn resize(_: &Context, _: Vec2) {}

pub fn keep_on_screen(_: &eframe::Frame) {}

fn document() -> Document {
    web_sys::window().and_then(|w| w.document()).expect("this is a page")
}

/// The same program is on the page and in the workers that it starts.
pub fn run() {
    if serve() {
        return;
    }
    let canvas = document().get_element_by_id("calculator").expect("the page has a canvas");
    let canvas: HtmlCanvasElement = canvas.dyn_into().expect("it is a canvas");
    wasm_bindgen_futures::spawn_local(async move {
        let create = |cc: &eframe::CreationContext| {
            notice_clicks(cc.egui_ctx.clone());
            App::new(&cc.egui_ctx, App::load(cc.storage), vec![])
        };
        let started = WebRunner::new().start(canvas, Default::default(), Box::new(move |cc| Ok(Box::new(create(cc))))).await;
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
    static EXAMPLES: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
}

/// The calculator isn't told about clicks on the rest of the page, which should close menus.
/// They shouldn't stop it from being typed into either, unless they are on text to be copied.
fn notice_clicks(ctx: Context) {
    let clicked = Closure::<dyn Fn(PageEvent)>::new(move |event: PageEvent| {
        let target = event.target().and_then(|t| t.dyn_into::<Element>().ok());
        let Some(target) = target.filter(|t| !t.matches("#calculator, #calculator + input").unwrap_or(false)) else { return };
        let inside = |selector| target.closest(selector).ok().flatten();
        match event.type_().as_str() {
            "mousedown" if inside("code").is_none() => event.prevent_default(),
            "pointerdown" => {
                CLICKED_AWAY.set(true);
                ctx.request_repaint();
            }
            "click" => {
                if let Some(text) = inside("#more button").and_then(|b| b.text_content()) {
                    EXAMPLES.with_borrow_mut(|e| e.push(text));
                    show_calculator();
                    ctx.request_repaint();
                }
            }
            _ => {}
        }
    });
    for event in ["pointerdown", "mousedown", "click"] {
        document().add_event_listener_with_callback(event, clicked.as_ref().unchecked_ref()).ok();
    }
    clicked.forget();
}

/// Whether the page was clicked somewhere else since this was last asked.
pub fn clicked_away() -> bool {
    CLICKED_AWAY.take()
}

/// The examples on the page that were clicked since this was last asked.
pub fn examples() -> Vec<String> {
    EXAMPLES.take()
}

/// Scrolls to it, and lets it be typed into.
fn show_calculator() {
    if let Some(case) = document().get_element_by_id("case") {
        case.scroll_into_view_with_bool(false);
    }
    let input = document().query_selector("#calculator + input").ok().flatten();
    if let Some(input) = input.and_then(|e| e.dyn_into::<HtmlElement>().ok()) {
        input.focus().ok();
    }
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
