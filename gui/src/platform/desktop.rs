//! What is particular to running in a window of its own.

use crate::app::{App, MIN_WIDTH, WINDOW};
use crate::lane::{Event, Run};
use crate::theme;
use crate::worker::{Calculator, Task};
use eframe::egui::{Color32, Context, IconData, Vec2, ViewportBuilder, ViewportCommand};
use serde::de::DeserializeOwned;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::SystemTime;

pub const TOO_MUCH: &str = "something went wrong while working this out";
const NAME: &str = "Calculator";
/// Brackets can be nested deeply enough to need more than the usual amount.
const STACK: usize = 64 << 20;

/// Does tasks on a thread.
pub struct Runner {
    tasks: Sender<Task>,
    events: Receiver<Event>,
    stop: Arc<AtomicBool>,
}

/// The thread's end of it.
struct Outgoing {
    events: Sender<Event>,
    ctx: Context,
}

impl Outgoing {
    /// Returns whether anyone is still interested.
    fn send(&self, event: Event) -> bool {
        let sent = self.events.send(event).is_ok();
        self.ctx.request_repaint();
        sent
    }
}

impl Drop for Outgoing {
    /// The thread is ending, which it only does by itself if it has panicked.
    fn drop(&mut self) {
        self.send(Event::Failed);
    }
}

impl Run for Runner {
    fn start(ctx: &Context) -> Option<Runner> {
        let (tasks, incoming) = channel();
        let (events, received) = channel();
        let outgoing = Outgoing { events, ctx: ctx.clone() };
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let run = move || {
            engine::stop_when(stopped);
            let mut calculator = Calculator::default();
            outgoing.send(Event::Ready);
            for task in incoming {
                if !outgoing.send(Event::Answer(calculator.run(task))) {
                    return;
                }
            }
        };
        std::thread::Builder::new().name("calculator".into()).stack_size(STACK).spawn(run).ok()?;
        Some(Runner { tasks, events: received, stop })
    }

    fn send(&self, task: Task) {
        // If it has ended there is a `Failed` to receive.
        self.tasks.send(task).ok();
    }

    fn receive(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Milliseconds since 1970.
pub fn now() -> f64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// What is saved at the moment, which another window may have changed.
pub fn saved<T: DeserializeOwned>(_: &dyn eframe::Storage, key: &str) -> Option<T> {
    // The storage only reads its file when the program starts.
    let file = eframe::storage_dir(NAME)?.join("app.ron");
    let saved: HashMap<String, String> = ron::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    ron::from_str(saved.get(key)?).ok()
}

pub fn resize(ctx: &Context, size: Vec2) {
    ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
}

/// There is nothing around the window to change.
pub fn widen(_: f32) {}

pub fn is_touched() -> bool {
    false
}

pub fn allow_keyboard(_: bool) {}

pub fn clicked_away() -> bool {
    false
}

pub fn examples() -> Vec<String> {
    vec![]
}

/// Moves the window left if its right side has gone off the screen.
pub fn keep_on_screen(frame: &eframe::Frame) {
    let Some(window) = frame.winit_window() else { return };
    let (Some(monitor), Ok(mut at)) = (window.current_monitor(), window.outer_position()) else { return };
    let left = monitor.position().x;
    let most = left + monitor.size().width as i32 - window.outer_size().width as i32;
    if at.x > most.max(left) {
        at.x = most.max(left);
        window.set_outer_position(at);
    }
}

/// An equals sign on a blue tile.
fn icon() -> IconData {
    const SIZE: i32 = 64;
    let mut rgba = vec![];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let corner = |v: i32| (12 - v).max(v - (SIZE - 13)).max(0);
            let inside = corner(x).pow(2) + corner(y).pow(2) <= 144;
            let bar = (16..48).contains(&x) && ((22..29).contains(&y) || (36..43).contains(&y));
            let color = if bar { Color32::WHITE } else { theme::ICON };
            rgba.extend(if inside { color.to_array() } else { [0; 4] });
        }
    }
    IconData { rgba, width: SIZE as u32, height: SIZE as u32 }
}

/// Makes the title bar part of the case. Before Windows 11 it is just dark.
#[cfg(windows)]
fn paint_title_bar(cc: &eframe::CreationContext) {
    use winit::platform::windows::{Color, WindowExtWindows};
    let color = |c: Color32| Color::from_rgb(c.r(), c.g(), c.b());
    if let Some(window) = cc.winit_window() {
        // The buttons are drawn to suit this, so it has to be set before the window is seen.
        window.set_theme(Some(winit::window::Theme::Dark));
        window.set_title_background_color(Some(color(theme::CASE)));
        window.set_title_text_color(color(theme::GOLD));
        window.set_border_color(Some(color(theme::EDGE)));
    }
}

/// Elsewhere the system decides.
#[cfg(not(windows))]
fn paint_title_bar(_: &eframe::CreationContext) {}

/// Any arguments are expressions to start with.
pub fn run() -> eframe::Result {
    let viewport = ViewportBuilder::default().with_inner_size(WINDOW).with_min_inner_size([MIN_WIDTH, 620.0]).with_icon(icon());
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    let start: Vec<String> = std::env::args().skip(1).collect();
    let create = |cc: &eframe::CreationContext| {
        paint_title_bar(cc);
        App::new(&cc.egui_ctx, App::load(cc.storage), start)
    };
    eframe::run_native(NAME, options, Box::new(|cc| Ok(Box::new(create(cc)))))
}
