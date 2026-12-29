//! The window: past calculations, the answer and its other forms, and somewhere to type.

use crate::items::{self, BLANK};
use crate::keypad::{self, Mode, Press};
use crate::menu::{self, Choice, Menu, Offer, Outcome};
use crate::theme;
use crate::typeset::{self, Style};
use crate::worker::{Answer, Reply, Request, State, View, Worker};
use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{
    Align, Button, CentralPanel, CollapsingHeader, ComboBox, Context, Event, EventFilter, FontDefinitions, FontFamily, FontId,
    Frame, Id, Key, Label,
    Layout, Modifiers, Panel, RawInput, RichText, ScrollArea, Stroke, TextEdit, TextStyle, ThemePreference, Ui, Vec2,
};
use engine::functions::{CONSTANTS, FUNCTIONS};
use engine::units::UNITS;
use engine::Math;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::time::Duration;

/// Something in the reference panel: what it is called, what it does, and what it types.
type Item = (&'static str, &'static str, String);

/// A calculation that has been entered.
#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    input: String,
    /// `None` until it has been worked out.
    result: Option<Result<String, String>>,
    /// What to type to get the result back, and its decimal. Empty if there is nothing.
    #[serde(default)]
    exact: String,
    #[serde(default)]
    decimal: String,
}

impl Entry {
    fn new(input: String) -> Entry {
        Entry { input, result: None, exact: String::new(), decimal: String::new() }
    }

    /// The exact result, as something to type.
    fn copy(&self) -> Option<String> {
        // History from before this was kept has only what was shown.
        let shown = self.result.as_ref().and_then(|r| r.as_ref().ok()).filter(|t| !t.contains(['…', '≈']));
        Some(&self.exact).filter(|x| !x.is_empty()).or(shown).cloned()
    }

    /// Takes on what the session is showing.
    fn show(&mut self, state: &State) {
        let Some(view) = state.shown() else { return };
        self.result = Some(Ok(view.text.clone()));
        // The form shown, or the simplest if that one has been cut short.
        let exact = Some(view).filter(|v| v.exact).or(state.views.iter().find(|v| v.exact));
        self.exact = exact.map_or(String::new(), |v| v.input.clone());
        self.decimal = decimal(&state.views).unwrap_or_default();
    }
}

/// The digits of an answer, to type in. A whole number has no other form for them.
fn decimal(views: &[View]) -> Option<String> {
    let view = views.iter().find(|v| v.label == "decimal").or(views.first().filter(|v| is_decimal(&v.number)))?;
    Some(view.input.clone()).filter(|x| !x.is_empty())
}

/// The decimal, or if that is what is shown, the simplest of the others.
fn other_form(state: &State) -> Option<usize> {
    let views = &state.views;
    let decimal = views.iter().position(|v| v.label == "decimal");
    let decimal = decimal.or((is_decimal(&views.first()?.number)).then_some(0))?;
    let other = if state.form != decimal { decimal } else { (decimal == 0) as usize };
    (other < views.len()).then_some(other)
}

fn is_decimal(number: &str) -> bool {
    number.chars().all(|c| c.is_ascii_digit() || "-.".contains(c))
}

/// Everything here can be typed or pasted back into the calculator.
fn entry_menu(ui: &mut Ui, entry: &Entry) -> Option<Action> {
    let mut action = None;
    let decimal = Some(&entry.decimal).filter(|x| !x.is_empty());
    if let Some(exact) = entry.copy() {
        if ui.button("Copy result").clicked() {
            action = Some(Action::Copy(exact.clone()));
        }
        if let Some(decimal) = decimal.filter(|d| **d != exact)
            && ui.button("Copy as a decimal").clicked()
        {
            action = Some(Action::Copy(decimal.clone()));
        }
        if ui.button("Use in the next calculation").clicked() {
            action = Some(Action::Insert(exact));
        }
        ui.separator();
    }
    if ui.button("Copy calculation").clicked() {
        action = Some(Action::Copy(entry.input.clone()));
    }
    if ui.button("Edit calculation").clicked() {
        action = Some(Action::Edit(entry.input.clone()));
    }
    action
}

/// What was chosen from the menu of a calculation or an answer.
enum Action {
    Copy(String),
    /// Puts it in the input, with whatever is there already.
    Insert(String),
    /// Puts it in place of the input.
    Edit(String),
}

/// What is kept while the window is closed.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    entries: Vec<Entry>,
    /// Stored values, as the engine writes them.
    values: String,
    mode: Mode,
    hide_keypad: bool,
    /// Whether the display is light on dark.
    night: bool,
    reference: bool,
    /// Whether the window was made wider for the reference panel, and how wide that is.
    widened: bool,
    reference_width: f32,
}

pub const MIN_WIDTH: f32 = 360.0;
const REFERENCE_WIDTH: f32 = 236.0;
/// How many frames to wait for the window to change size, as it might not be allowed to.
const PATIENCE: u32 = 30;

const SAVED: &str = "calculator";
/// The most calculations kept, as all of them are drawn each time.
const MAX_ENTRIES: usize = 500;

/// Where the reference panel is. The window changes size to make room for it, rather than
/// everything else.
struct SidePanel {
    shown: bool,
    width: f32,
    widened: bool,
    /// Whether it is about to be shown, how wide the window will be, and how long that has
    /// left to happen.
    changing: Option<(bool, f32, u32)>,
}

impl SidePanel {
    /// Shows or hides it once the window is the right size, so that nothing jumps about.
    fn update(&mut self, ctx: &Context, wanted: bool) {
        let window = ctx.content_rect().size();
        if let Some((show, target, patience)) = self.changing {
            let done = if show { window.x >= target - 1.0 } else { window.x <= target + 1.0 };
            if done || patience == 0 {
                self.shown = show;
                self.widened = show && done;
                self.changing = None;
            } else {
                self.changing = Some((show, target, patience - 1));
                ctx.request_repaint();
            }
        } else if wanted != self.shown {
            #[cfg(target_arch = "wasm32")]
            crate::web::widen(if wanted { self.width } else { 0.0 });
            let fixed = ctx.input(|i| i.viewport().maximized == Some(true) || i.viewport().fullscreen == Some(true));
            if fixed || !(wanted || self.widened) {
                self.shown = wanted;
                self.widened = false;
                return;
            }
            let change = if wanted { self.width } else { -self.width };
            let target = (window.x + change).max(MIN_WIDTH);
            #[cfg(not(target_arch = "wasm32"))]
            ctx.send_viewport_cmd(eframe::egui::ViewportCommand::InnerSize(Vec2::new(target, window.y)));
            self.changing = Some((wanted, target, PATIENCE));
            ctx.request_repaint();
        }
    }
}

pub struct App {
    /// What was typed that hasn't been dealt with yet.
    events: VecDeque<Event>,
    worker: Worker,
    /// How things were as of the last reply.
    state: State,
    /// Its stored values, as text.
    values: String,
    entries: Vec<Entry>,
    /// Requests that haven't been answered yet.
    waiting: usize,
    /// Why the last change to the answer couldn't be made.
    problem: Option<String>,
    input: String,
    /// What the current input would give, once that has been worked out.
    preview: Option<String>,
    previewed: String,
    /// An input, and the units that it could be converted to.
    convertible: Option<(String, Vec<String>)>,
    menu: Option<Menu>,
    /// The input, if it has a 1 that was only added to divide by a unit.
    implied: Option<String>,
    /// Where Up and Down have got to in `entries`, and what was typed before.
    recalled: Option<(usize, String)>,
    mode: Mode,
    keypad: bool,
    night: bool,
    /// Whether the reference panel is wanted. It is only for the advanced mode.
    reference: bool,
    panel: SidePanel,
    search: String,
    /// What was copied, and when.
    copied: Option<(String, f64)>,
    /// Both ends of the selection, as of the last frame.
    cursor: Option<(usize, usize)>,
    /// The heights of the keys and of the input, when last drawn.
    heights: Vec2,
}

fn input_id() -> Id {
    Id::unique("input")
}

fn mono(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Monospace))
}

impl App {
    /// Brings back whatever was saved, if anything was.
    pub fn load(storage: Option<&dyn eframe::Storage>) -> Saved {
        storage.and_then(|s| eframe::get_value(s, SAVED)).unwrap_or_default()
    }

    pub fn new(ctx: &Context, saved: Saved, start: Vec<String>) -> App {
        // The case is dark whatever the system is.
        ctx.set_theme(ThemePreference::Dark);
        ctx.all_styles_mut(|style| {
            style.visuals = theme::case();
            style.spacing.item_spacing = Vec2::new(6.0, 6.0);
            style.spacing.button_padding = Vec2::new(8.0, 4.0);
            for (text, size) in [(TextStyle::Body, 14.0), (TextStyle::Button, 14.0), (TextStyle::Small, 11.5)] {
                style.text_styles.insert(text, FontId::proportional(size));
            }
        });
        // The font for ordinary text has no ∛, for one, but the other does.
        let mut fonts = FontDefinitions::default();
        fonts.families.entry(FontFamily::Proportional).or_default().push("Hack".into());
        ctx.set_fonts(fonts);
        let mut app = App {
            events: VecDeque::new(),
            worker: Worker::new(ctx),
            state: State::default(),
            values: saved.values.clone(),
            entries: saved.entries,
            waiting: 0,
            problem: None,
            input: String::new(),
            preview: None,
            previewed: String::new(),
            convertible: None,
            menu: None,
            implied: None,
            recalled: None,
            mode: saved.mode,
            keypad: !saved.hide_keypad,
            night: saved.night,
            reference: saved.reference,
            panel: SidePanel {
                shown: saved.reference && saved.mode == Mode::Advanced,
                width: if saved.reference_width > 0.0 { saved.reference_width } else { REFERENCE_WIDTH },
                widened: saved.widened,
                changing: None,
            },
            search: String::new(),
            copied: None,
            cursor: None,
            heights: Vec2::ZERO,
        };
        #[cfg(target_arch = "wasm32")]
        if app.panel.shown {
            crate::web::widen(app.panel.width);
        }
        if !saved.values.is_empty() {
            app.send(Request::Restore(saved.values));
        }
        start.into_iter().for_each(|text| app.enter(text));
        app
    }

    fn saved(&self) -> Saved {
        // Something still being worked out would never be finished.
        let entries = self.entries.iter().filter(|e| e.result.is_some()).cloned().collect();
        Saved {
            entries,
            values: self.values.clone(),
            mode: self.mode,
            hide_keypad: !self.keypad,
            night: self.night,
            reference: self.reference,
            widened: self.panel.widened,
            reference_width: self.panel.width,
        }
    }

    /// Forgets every calculation, and the stored values too unless they are to be kept.
    fn clear(&mut self, keep_values: bool) {
        self.entries.clear();
        self.recalled = None;
        let values = if keep_values { self.values.clone() } else { String::new() };
        self.send(Request::Restore(values));
    }

    fn send(&mut self, request: Request) {
        self.waiting += 1;
        self.worker.send(request);
    }

    fn enter(&mut self, text: String) {
        if text.trim().is_empty() {
            return;
        }
        self.worker.send(Request::Enter(text.clone()));
        self.waiting += 1;
        self.entries.push(Entry::new(text));
        let extra = self.entries.len().saturating_sub(MAX_ENTRIES);
        self.entries.drain(..extra);
        self.recalled = None;
    }

    fn reply(&mut self, Reply { entered, state, saved, error }: Reply) {
        self.waiting -= 1;
        self.state = state;
        self.values = saved;
        let entry = if entered {
            self.entries.iter_mut().find(|e| e.result.is_none())
        } else {
            // Changes the last answer, which others may be queued behind.
            self.entries.iter_mut().rfind(|e| e.result.is_some())
        };
        if let Some(entry) = entry {
            match &error {
                Some(e) if entered => entry.result = Some(Err(e.clone())),
                _ => entry.show(&self.state),
            }
        }
        self.problem = error.filter(|_| !entered);
        // Stored values may have changed.
        self.previewed.clear();
    }

    fn receive(&mut self) {
        while let Some(answer) = self.worker.receive() {
            match answer {
                Answer::Reply(reply) => self.reply(reply),
                Answer::Preview(preview) if preview.text == self.input => {
                    self.preview = preview.result;
                    self.convertible = Some((preview.text, preview.units));
                }
                Answer::Values(values) => {
                    if let Some(menu) = &mut self.menu {
                        menu.values = values;
                    }
                }
                Answer::Preview(_) | Answer::Recovered => {}
            }
        }
        if self.previewed != self.input {
            self.previewed = self.input.clone();
            if self.input.trim().is_empty() {
                self.preview = None;
            } else {
                self.worker.preview(self.values.clone(), self.input.clone());
            }
        }
    }

    /// Types something in place of whatever is selected, or around it for a function.
    fn insert(&mut self, ctx: &Context, text: &str) {
        let state = TextEditState::load(ctx, input_id()).unwrap_or_default();
        let length = self.input.chars().count();
        let (from, to) = match state.cursor.char_range() {
            Some(range) => {
                let range = range.as_sorted_char_range();
                (range.start.0.min(length), range.end.0.min(length))
            }
            None => (length, length),
        };
        let chars: Vec<char> = self.input.chars().collect();
        let (before, after) = (chars[..from].iter().collect::<String>(), chars[to..].iter().collect::<String>());
        let selected: String = chars[from..to].iter().collect();
        if from < to
            && let Some((left, right)) = items::wrap(&before, &selected, text, &after)
            // A blank is replaced, except by something that goes after it, as in □².
            && (selected.chars().ne([BLANK]) || left.trim().is_empty())
        {
            self.input = format!("{before}{left}{selected}{right}{after}");
            let start = from + left.chars().count();
            let mut inside = self.input.chars().skip(start).take(to - from + right.chars().count());
            let end = start + to - from + right.chars().count();
            let blank = inside.position(|c| c == BLANK).map(|i| start + i);
            self.put_cursor(ctx, state, blank.unwrap_or(end), blank.is_some());
            return;
        }
        // Whether there is a 1 only because something had to be divided.
        let implied = self.implied.take().is_some_and(|input| input == self.input);
        if from == to
            && let Some(before) = items::multiply(&before, text, implied)
        {
            self.input = format!("{before}{after}");
            self.put_cursor(ctx, state, before.chars().count(), false);
            return;
        }
        let dividing = items::is_per(text);
        let text = items::typed(&before, text, &after);
        let implied = dividing && (implied || text.trim_start().starts_with("1/"));
        self.input = format!("{before}{text}{after}");
        self.implied = implied.then(|| self.input.clone());
        let blank = text.chars().position(|c| c == BLANK);
        self.put_cursor(ctx, state, from + blank.unwrap_or(text.chars().count()), blank.is_some());
    }

    /// Puts the cursor somewhere, and selects the blank there if there is one.
    fn put_cursor(&mut self, ctx: &Context, mut state: TextEditState, at: usize, blank: bool) {
        let end = at + blank as usize;
        self.cursor = Some((end, at));
        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(at), CCursor::new(end))));
        state.store(ctx, input_id());
        self.recalled = None;
        ctx.memory_mut(|m| m.request_focus(input_id()));
    }

    /// Types a value, in brackets if it would otherwise mix with what is around it.
    fn insert_value(&mut self, ctx: &Context, value: &str) {
        let whole = self.input.trim().is_empty() || value.len() > 1 && value.chars().all(|c| c.is_ascii_digit() || c == '.');
        self.insert(ctx, &if whole { value.to_string() } else { format!("({value})") });
    }

    fn act(&mut self, ctx: &Context, action: Action) {
        match action {
            Action::Copy(text) => {
                self.copied = Some((text.clone(), ctx.input(|i| i.time)));
                ctx.copy_text(text);
            }
            Action::Insert(text) => self.insert_value(ctx, &text),
            Action::Edit(text) => self.replace(ctx, text),
        }
    }

    fn delete(&mut self, ctx: &Context) {
        if self.delete_item(ctx, false) {
            return;
        }
        let mut state = TextEditState::load(ctx, input_id()).unwrap_or_default();
        if let Some(range) = state.cursor.char_range().filter(CCursorRange::is_empty) {
            let at = range.primary.index.0;
            state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(at.saturating_sub(1)), CCursor::new(at))));
            state.store(ctx, input_id());
        }
        self.insert(ctx, "");
    }

    /// Selects the next blank to fill in, or the one before. Returns whether there is one.
    fn go_to_blank(&mut self, ctx: &Context, forwards: bool) -> bool {
        let state = TextEditState::load(ctx, input_id()).unwrap_or_default();
        let at = state.cursor.char_range().map_or(0, |r| r.as_sorted_char_range().start.0);
        // The one that the cursor is just before counts as the next, unless it is selected.
        let selected = state.cursor.char_range().is_some_and(|r| !r.is_empty());
        let next = match at.checked_sub(1) {
            _ if selected || !forwards => items::next_blank(&self.input, at, forwards),
            Some(before) => items::next_blank(&self.input, before, true),
            None if self.input.starts_with(BLANK) => Some(0),
            None => items::next_blank(&self.input, 0, true),
        };
        if let Some(next) = next {
            self.put_cursor(ctx, state, next, true);
        }
        next.is_some()
    }

    /// Works out what has been typed, if it is all there.
    fn submit(&mut self, ctx: &Context) {
        if !self.go_to_blank(ctx, true) {
            let text = std::mem::take(&mut self.input);
            self.enter(text);
        }
    }

    /// Deletes all of something like `floor(` that is beside the cursor. Does nothing if there
    /// isn't one, or if anything is selected.
    fn delete_item(&mut self, ctx: &Context, forwards: bool) -> bool {
        let mut state = TextEditState::load(ctx, input_id()).unwrap_or_default();
        let length = self.input.chars().count();
        let (start, end) = state.cursor.char_range().map_or((length, length), |range| {
            let range = range.as_sorted_char_range();
            (range.start.0.min(length), range.end.0.min(length))
        });
        // The one character that would go, if that is all.
        let single = match end - start {
            0 if forwards => Some(start),
            0 => start.checked_sub(1),
            1 => Some(start),
            _ => None,
        };
        if let Some(single) = single.filter(|i| self.input.chars().nth(*i) == Some(BLANK))
            && let Some((text, at)) = items::remove_blank(&self.input, single)
        {
            self.input = text;
            self.put_cursor(ctx, state, at, false);
            return true;
        }
        if start != end {
            return false;
        }
        let at = start;
        let Some(item) = items::beside(&self.input, at, forwards) else { return false };
        self.cursor = Some((item.start, item.start));
        state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(item.start))));
        state.store(ctx, input_id());
        self.input = items::remove(&self.input, item);
        self.recalled = None;
        ctx.memory_mut(|m| m.request_focus(input_id()));
        true
    }

    /// Without the focus, the input forgets what was selected.
    fn keep_selection(&self, ctx: &Context) {
        let Some((primary, secondary)) = self.cursor.filter(|(a, b)| a != b) else { return };
        let Some(mut state) = TextEditState::load(ctx, input_id()) else { return };
        if state.cursor.char_range().is_some_and(|r| r.is_empty() && r.primary.index.0 == primary) {
            state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(secondary), CCursor::new(primary))));
            state.store(ctx, input_id());
        }
    }

    /// Keeps the cursor out of the middle of things like `floor(`.
    fn snap_cursor(&mut self, ctx: &Context, changed: bool) {
        let Some(mut state) = TextEditState::load(ctx, input_id()) else { return };
        let Some(range) = state.cursor.char_range() else { return };
        let ends = (range.primary.index.0, range.secondary.index.0);
        let before = self.cursor.replace(ends);
        // While something is being typed it might not be what it looks like yet.
        if changed || before == Some(ends) {
            return;
        }
        // Going next to a blank selects it, but it can be left again.
        let blank = |at: usize| self.input.chars().nth(at) == Some(BLANK);
        let near = [Some(ends.0), ends.0.checked_sub(1)].into_iter().flatten().find(|at| blank(*at));
        if let Some(at) = near.filter(|_| range.is_empty())
            && !before.is_some_and(|(a, b)| a.min(b) == at && a.max(b) == at + 1)
        {
            self.put_cursor(ctx, state, at, true);
            ctx.request_repaint();
            return;
        }
        let pointing = ctx.input(|i| i.pointer.any_down() || i.pointer.any_released());
        let from = before.filter(|_| !pointing).map(|b| b.0);
        let primary = items::snap(&self.input, ends.0, from);
        let secondary = if range.is_empty() { primary } else { items::snap(&self.input, ends.1, None) };
        if (primary, secondary) != ends {
            state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(secondary), CCursor::new(primary))));
            state.store(ctx, input_id());
            self.cursor = Some((primary, secondary));
            ctx.request_repaint();
        }
    }

    fn press(&mut self, ctx: &Context, press: Press) {
        match press {
            Press::Type(text) => self.insert(ctx, text),
            Press::Delete => self.delete(ctx),
            Press::Clear => self.replace(ctx, String::new()),
            Press::MoreDigits => self.send(Request::MoreDigits),
            Press::Enter => self.submit(ctx),
            Press::Menu(kind) => {
                // Pressing the key again closes it.
                let open = self.menu.take().is_some_and(|m| m.kind == kind);
                if !open {
                    self.menu = Some(Menu::new(ctx, kind));
                    if matches!(kind, menu::Kind::Recall | menu::Kind::Store) {
                        self.worker.list(self.values.clone());
                    }
                }
            }
            Press::Decimal => {
                if let Some(form) = other_form(&self.state) {
                    self.send(Request::Form(form));
                }
            }
        }
        ctx.memory_mut(|m| m.request_focus(input_id()));
    }

    /// What is being typed without any name for it, or else the last answer.
    fn to_store(&self) -> Option<String> {
        let text = match engine::assignment(&self.input) {
            Some(Ok((_, value))) => value.trim(),
            _ => self.input.trim(),
        };
        if !text.is_empty() {
            return Some(text.into());
        }
        (!self.state.views.is_empty()).then(|| "ans".into())
    }

    fn offer(&self, menu: &Menu) -> Offer {
        let offer = |title: &str, choices, otherwise| Offer { title: title.into(), choices, otherwise, new_name: false };
        match menu.kind {
            // It has a list of its own.
            menu::Kind::Unit | menu::Kind::Per => offer("", vec![], ""),
            menu::Kind::Convert => match self.targets() {
                Ok(units) => {
                    let choices = units.iter().map(|u| Choice::unit(u)).collect();
                    offer("Convert to", choices, "There is nothing to convert this to")
                }
                Err(otherwise) => offer("", vec![], otherwise),
            },
            menu::Kind::Recall | menu::Kind::Store => {
                let names = &self.state.names;
                let value = |name: &str| menu.values.iter().find(|v| v.0 == name).map_or(String::new(), |v| v.1.clone());
                let choice = |name: &str, about| Choice { text: name.into(), about };
                let mut choices: Vec<_> = names.iter().map(|name| choice(name, value(name))).collect();
                if menu.kind == menu::Kind::Recall {
                    return offer("Use a stored value", choices, "Nothing is stored yet.\nShift-click or right-click to store something.");
                }
                if self.input.contains(BLANK) {
                    return offer("", vec![], "Fill in each □ first");
                }
                let Some(text) = self.to_store() else { return offer("", vec![], "There is nothing to store yet") };
                let free = ["x", "y", "z"].into_iter().filter(|n| !names.iter().any(|name| name == n) && engine::reserved(n).is_none());
                choices.extend(free.map(|name| choice(name, "new".into())));
                Offer { new_name: true, ..offer(&format!("Store {text} as"), choices, "") }
            }
        }
    }

    /// The units that the input, or if there is none the last answer, can be converted to.
    fn targets(&self) -> Result<Vec<String>, &'static str> {
        let units = if self.input.trim().is_empty() {
            self.state.units.clone()
        } else {
            match &self.convertible {
                Some((text, units)) if *text == self.input => units.clone(),
                _ => return Err("Working…"),
            }
        };
        if units.is_empty() {
            return Err("Finish the calculation first, to see\nwhat it can be converted to");
        }
        if units.iter().all(String::is_empty) {
            return Ok(vec!["%".into(), "ppm".into()]);
        }
        Ok(units.into_iter().filter(|u| !u.is_empty()).collect())
    }

    fn show_menu(&mut self, ctx: &Context) {
        let Some(mut menu) = self.menu.take() else { return };
        let offer = self.offer(&menu);
        let store = |app: &mut App, name: &str| {
            if let Some(text) = app.to_store() {
                app.input.clear();
                app.enter(format!("{name} = {text}"));
            }
        };
        match (menu.show(ctx, &offer), menu.kind) {
            (Outcome::Open, _) => self.menu = Some(menu),
            (Outcome::Closed, _) => {}
            (Outcome::Named(name), _) => store(self, &name),
            (Outcome::Unit(unit), menu::Kind::Per) => self.insert(ctx, &menu::per(&unit)),
            // This one is written before the number.
            (Outcome::Unit(unit), _) if unit == "pH" => self.insert(ctx, "pH "),
            (Outcome::Unit(unit), _) => self.insert(ctx, &format!(" {unit}")),
            (Outcome::Chose(_), menu::Kind::Unit | menu::Kind::Per) => {}
            (Outcome::Chose(i), menu::Kind::Convert) => {
                let unit = self.targets().ok().and_then(|units| units.get(i).cloned());
                if let Some(unit) = unit {
                    self.convert(ctx, &unit);
                }
            }
            (Outcome::Chose(i), menu::Kind::Recall) => self.insert(ctx, &offer.choices[i].text),
            (Outcome::Chose(i), menu::Kind::Store) => store(self, &offer.choices[i].text),
        }
        if self.menu.is_none() {
            ctx.memory_mut(|m| m.request_focus(input_id()));
        }
    }

    /// Adds a conversion to the input, in place of any it ends with.
    fn convert(&mut self, ctx: &Context, unit: &str) {
        let units = self.targets().unwrap_or_default();
        let text = self.input.trim();
        let text = match text.rsplit_once(" to ") {
            Some((value, old)) if units.iter().any(|u| u == old.trim()) => value,
            _ if text.is_empty() => "ans",
            _ => text,
        };
        self.replace(ctx, format!("{} to {unit}", text.trim_end()));
    }

    fn replace(&mut self, ctx: &Context, text: String) {
        let mut state = TextEditState::load(ctx, input_id()).unwrap_or_default();
        let at = text.chars().count();
        self.cursor = Some((at, at));
        state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(at))));
        state.store(ctx, input_id());
        self.input = text;
        ctx.memory_mut(|m| m.request_focus(input_id()));
    }

    fn recall(&mut self, ctx: &Context, back: bool) {
        let (at, typed) = self.recalled.clone().unwrap_or((self.entries.len(), self.input.clone()));
        let at = if back { at.saturating_sub(1) } else { at + 1 };
        let text = match self.entries.get(at) {
            Some(entry) => entry.input.clone(),
            None if self.recalled.is_none() => return,
            None => typed.clone(),
        };
        self.recalled = (at < self.entries.len()).then_some((at, typed));
        self.replace(ctx, text);
    }

    /// The keys that do something other than type, taken before the input can use them.
    fn shortcuts(&mut self, ctx: &Context) {
        if self.menu.is_some() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.menu = None;
        }
        if !ctx.memory(|m| m.has_focus(input_id())) {
            return;
        }
        let pressed = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        if self.input.contains(BLANK) {
            for (modifiers, forwards) in [(Modifiers::SHIFT, false), (Modifiers::NONE, true)] {
                if pressed(modifiers, Key::Tab) {
                    self.go_to_blank(ctx, forwards);
                }
            }
        }
        // Those with Shift go first, because it is ignored by the ones without.
        let changes = [
            (Modifiers::SHIFT, Key::Tab, Request::PreviousForm),
            (Modifiers::NONE, Key::Tab, Request::NextForm),
            (Modifiers::ALT | Modifiers::SHIFT, Key::U, Request::PreviousUnit),
            (Modifiers::ALT, Key::U, Request::NextUnit),
            (Modifiers::ALT, Key::M, Request::MoreDigits),
        ];
        for (modifiers, key, request) in changes {
            if pressed(modifiers, key) {
                self.send(request);
            }
        }
        for (key, forwards) in [(Key::Backspace, false), (Key::Delete, true)] {
            // Only taken if there is something to do, as otherwise the input deals with it.
            if ctx.input(|i| i.key_pressed(key) && i.modifiers.is_none()) && self.delete_item(ctx, forwards) {
                pressed(Modifiers::NONE, key);
            }
        }
        if pressed(Modifiers::NONE, Key::ArrowUp) {
            self.recall(ctx, true);
        }
        if pressed(Modifiers::NONE, Key::ArrowDown) {
            self.recall(ctx, false);
        }
        if pressed(Modifiers::NONE, Key::Escape) {
            self.replace(ctx, String::new());
        }
        if pressed(Modifiers::NONE, Key::Enter) {
            self.submit(ctx);
        }
    }

    pub fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.shortcuts(&ctx);
        self.receive();
        Panel::top("bar").show(ui, |ui| self.bar(ui));
        self.panel.update(&ctx, self.reference && self.mode == Mode::Advanced);
        if self.panel.shown {
            let panel = Panel::right("reference").default_size(REFERENCE_WIDTH).show(ui, |ui| self.reference(ui));
            self.panel.width = panel.response.rect.width();
        }
        let mut heights = Vec2::ZERO;
        if self.keypad {
            let keys = Panel::bottom("keys").show_separator_line(false).show(ui, |ui| self.keys(ui));
            heights.x = keys.response.rect.height();
        }
        let case = Frame::NONE.fill(theme::CASE).inner_margin(10.0);
        CentralPanel::default().frame(case).show(ui, |ui| {
            let visuals = theme::display(self.night);
            let bezel = Stroke::new(3.0, theme::EDGE);
            let glass = Frame::NONE.fill(visuals.panel_fill).stroke(bezel).corner_radius(5.0).inner_margin(8.0);
            glass.show(ui, |ui| {
                *ui.visuals_mut() = visuals;
                let entry = Panel::bottom("entry").frame(Frame::NONE).show_separator_line(false);
                heights.y = entry.show(ui, |ui| self.entry(ui, heights.x)).response.rect.height();
                CentralPanel::default().frame(Frame::NONE).show(ui, |ui| self.history(ui));
            });
        });
        self.show_menu(&ctx);
        if (heights - self.heights).abs().max_elem() > 0.5 {
            // They were put where the last ones would have fitted, so do it again before it is seen.
            self.heights = heights;
            ctx.request_discard("the keys moved");
        }
        if ctx.memory(|m| m.focused().is_none()) {
            ctx.memory_mut(|m| m.request_focus(input_id()));
        }
    }

    fn bar(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for (mode, name) in [(Mode::Simple, "Simple"), (Mode::Advanced, "Advanced")] {
                ui.selectable_value(&mut self.mode, mode, name);
            }
            ui.separator();
            if self.mode == Mode::Advanced {
                ui.toggle_value(&mut self.reference, "Reference");
            }
            // Not while something is being worked out, as it would come back afterwards.
            ui.add_enabled_ui(self.waiting == 0, |ui| {
                ui.menu_button("Clear", |ui| {
                    if ui.button("History").clicked() {
                        self.clear(true);
                    }
                    if ui.button("History and stored values").clicked() {
                        self.clear(false);
                    }
                });
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.menu_button("View", |ui| {
                    ui.checkbox(&mut self.keypad, "Keypad");
                    ui.checkbox(&mut self.night, "Dark display");
                });
                if self.waiting > 0 {
                    ui.spinner();
                }
                let now = ui.input(|i| i.time);
                self.copied.take_if(|(_, at)| now - *at > 2.0);
                if let Some((text, at)) = &self.copied {
                    ui.add(Label::new(RichText::new(format!("Copied {text}")).small().weak()).truncate());
                    ui.ctx().request_repaint_after(Duration::from_secs_f64((at + 2.1 - now).max(0.0)));
                }
            });
        });
        ui.add_space(4.0);
    }

    fn history(&mut self, ui: &mut Ui) {
        if self.entries.is_empty() {
            #[cfg(target_arch = "wasm32")]
            let touch = crate::web::is_touched();
            #[cfg(not(target_arch = "wasm32"))]
            let touch = false;
            let examples = match self.mode {
                Mode::Simple => "Type a calculation, such as\n12.50 * 4 + 3",
                Mode::Advanced if touch => "Type a calculation, such as\nsqrt(8) + 1/2\n60 mph * 30 min to km\n20 °C to °F\n\nHold a key down\nto do what is written above it",
                Mode::Advanced => "Type a calculation, such as\nsqrt(8) + 1/2\n60 mph * 30 min to km\n20 °C to °F\n\nRight-click a key, or hold Shift,\nto do what is written above it",
            };
            ui.centered_and_justified(|ui| ui.weak(examples));
            return;
        }
        let mut action = None;
        ScrollArea::vertical().auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
            let last = self.entries.len() - 1;
            for (i, entry) in self.entries.iter().enumerate() {
                let (weak, strong) = (ui.visuals().weak_text_color(), ui.visuals().strong_text_color());
                let style = |size, color| Style { size, color, selected: false, one_line: false };
                let input = typeset::show(ui, &Math::read(&entry.input), &entry.input, style(14.0, weak));
                let menu = |ui: &mut Ui| entry_menu(ui, entry);
                input.context_menu(|ui| action = menu(ui).or(action.take()));
                if input.on_hover_text("Click to edit, right-click for more").clicked() {
                    action = Some(Action::Edit(entry.input.clone()));
                }
                let size = match (i == last, self.mode) {
                    (true, Mode::Simple) => 32.0,
                    (true, Mode::Advanced) => 23.0,
                    (false, _) => 17.0,
                };
                match &entry.result {
                    None => {
                        ui.weak("Working…");
                    }
                    Some(Err(e)) => {
                        ui.add(Label::new(RichText::new(e).color(ui.visuals().error_fg_color)).wrap());
                    }
                    Some(Ok(text)) => {
                        let result = typeset::show(ui, &Math::read(text), text, style(size, strong));
                        result.context_menu(|ui| action = menu(ui).or(action.take()));
                        if result.on_hover_text("Click to copy, right-click for more").clicked() {
                            action = entry.copy().map(Action::Copy);
                        }
                    }
                }
                if i < last {
                    ui.separator();
                }
            }
        });
        if let Some(action) = action {
            self.act(&ui.ctx().clone(), action);
        }
    }

    /// Ways to change how the answer is shown.
    fn choices(&mut self, ui: &mut Ui, height: f32) {
        let (mut request, mut action) = (None, None);
        ui.horizontal(|ui| {
            let units = &self.state.units;
            if units.len() > 1 {
                let name = |unit: &str| if unit.is_empty() { "no unit".to_string() } else { unit.to_string() };
                let combo = ComboBox::from_id_salt("unit").selected_text(name(&units[self.state.unit]));
                combo.show_ui(ui, |ui| {
                    for (i, unit) in units.iter().enumerate() {
                        if ui.selectable_label(i == self.state.unit, name(unit)).clicked() {
                            request = Some(Request::Unit(i));
                        }
                    }
                });
            }
            if ui.button("More digits").on_hover_text("Alt+M").clicked() {
                request = Some(Request::MoreDigits);
            }
        });
        ScrollArea::vertical().id_salt("forms").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            for (i, view) in self.state.views.iter().enumerate() {
                ui.horizontal(|ui| {
                    let left = Layout::left_to_right(Align::Center);
                    ui.allocate_ui_with_layout(Vec2::new(105.0, 18.0), left, |ui| {
                        ui.set_min_width(105.0);
                        ui.label(RichText::new(&view.label).small().weak());
                    });
                    let hint = match view.exact {
                        true => "Copy, to paste into a calculation",
                        false => "Copy the digits shown, to paste into a calculation",
                    };
                    let copy = ui.add_enabled(!view.input.is_empty(), Button::new(RichText::new("Copy").small()));
                    if copy.on_hover_text(hint).clicked() {
                        action = Some(Action::Copy(view.input.clone()));
                    }
                    let color = ui.visuals().text_color();
                    let style = Style { size: 14.0, color, selected: i == self.state.form, one_line: true };
                    if typeset::show(ui, &Math::read(&view.text), &view.text, style).clicked() {
                        request = Some(Request::Form(i));
                    }
                });
            }
        });
        if let Some(request) = request {
            self.send(request);
        }
        if let Some(action) = action {
            self.act(&ui.ctx().clone(), action);
        }
    }

    /// `keys` is how much of the window the keys take.
    fn entry(&mut self, ui: &mut Ui, keys: f32) {
        if let Some(problem) = &self.problem {
            ui.add(Label::new(RichText::new(problem).color(ui.visuals().error_fg_color)).wrap());
        }
        // Some of the history has to fit as well. In a small window there are still the keys.
        let room = ui.ctx().content_rect().height() - keys - 300.0;
        if self.mode == Mode::Advanced && !self.state.views.is_empty() && room > 40.0 {
            ui.separator();
            self.choices(ui, room.min(190.0));
            ui.separator();
        }
        let preview = self.preview.as_deref().filter(|_| !self.input.trim().is_empty());
        let preview = preview.map_or(String::new(), |p| format!("= {p}"));
        // Always as tall as a fraction, so that the input doesn't move while typing.
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 34.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_height(34.0);
            if let Some(result) = preview.strip_prefix("= ") {
                let math = Math::Row(vec![Math::Text("= ".into()), Math::read(result)]);
                let color = ui.visuals().weak_text_color();
                typeset::show(ui, &math, &preview, Style { size: 14.0, color, selected: false, one_line: true });
            }
        });
        let edit = TextEdit::singleline(&mut self.input)
            .id(input_id())
            .font(FontId::monospace(if self.mode == Mode::Simple { 24.0 } else { 18.0 }))
            .hint_text("Type a calculation")
            .margin(Vec2::new(8.0, 8.0))
            .desired_width(f32::INFINITY)
            // Tab and Escape have other uses here than leaving the input.
            .event_filter(EventFilter { tab: true, escape: true, horizontal_arrows: true, vertical_arrows: true });
        let changed = ui.add(edit).changed();
        // A click on a key takes the focus away while the input is being drawn.
        if !changed && !ui.memory(|m| m.has_focus(input_id())) {
            self.keep_selection(ui.ctx());
        }
        if changed {
            self.recalled = None;
        }
        self.snap_cursor(&ui.ctx().clone(), changed);
    }

    fn keys(&mut self, ui: &mut Ui) {
        let window = ui.ctx().content_rect().height();
        if let Some(press) = keypad::show(ui, self.mode, window) {
            self.press(&ui.ctx().clone(), press);
        }
        ui.add_space(6.0);
    }

    /// Everything that can be used by name. Clicking one types it.
    fn reference(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ui.add(TextEdit::singleline(&mut self.search).hint_text("Search").desired_width(f32::INFINITY));
        let wanted = self.search.to_lowercase();
        let found = |texts: &[&str]| texts.iter().any(|t| t.to_lowercase().contains(&wanted));
        let functions = FUNCTIONS
            .iter()
            .filter(|f| found(&[f.usage, f.about]) || found(f.aliases))
            .map(|f| (f.usage, f.about, format!("{}({})", f.name, vec!["□"; f.arguments.0].join(", "))));
        let constants = CONSTANTS
            .iter()
            .filter(|c| found(&[c.name, c.about]) || found(c.aliases))
            .map(|c| (c.name, c.about, c.name.to_string()));
        let units = UNITS
            .iter()
            .filter(|u| found(&[u.symbol, u.name]) || found(u.aliases))
            .map(|u| (u.symbol, u.name, format!(" {}", u.symbol)));
        let sections: [(&str, Vec<Item>); 3] =
            [("Functions", functions.collect()), ("Constants", constants.collect()), ("Units", units.collect())];
        let mut chosen = None;
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for (heading, rows) in &sections {
                if rows.is_empty() {
                    continue;
                }
                // A search opens every section with something in it.
                let open = (!wanted.is_empty()).then_some(true);
                CollapsingHeader::new(*heading).default_open(true).open(open).show(ui, |ui| {
                    for (name, about, text) in rows {
                        let row = ui.add(Button::new(mono(*name, 13.0)).frame(false));
                        if row.clicked() {
                            chosen = Some(text.clone());
                        }
                        ui.add(Label::new(RichText::new(*about).small().weak()).wrap());
                    }
                });
            }
        });
        if let Some(text) = chosen {
            self.insert(&ui.ctx().clone(), &text);
        }
    }
}

/// Moves the window left if its right side has gone off the screen.
#[cfg(not(target_arch = "wasm32"))]
fn keep_on_screen(frame: &eframe::Frame) {
    let Some(window) = frame.winit_window() else { return };
    let (Some(monitor), Ok(mut at)) = (window.current_monitor(), window.outer_position()) else { return };
    let left = monitor.position().x;
    let most = left + monitor.size().width as i32 - window.outer_size().width as i32;
    if at.x > most.max(left) {
        at.x = most.max(left);
        window.set_outer_position(at);
    }
}

/// Takes the events that can be dealt with together. Keys such as Enter are acted on before
/// anything typed is, so those that came after some typing have to wait for the next frame,
/// and so does typing that came after them.
fn take_events(events: &mut VecDeque<Event>) -> Vec<Event> {
    use Key::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Backspace, Delete, Enter, Escape, Tab};
    let command = |e: &Event| {
        let keys = [Enter, Escape, Tab, Backspace, Delete, ArrowUp, ArrowDown, ArrowLeft, ArrowRight];
        matches!(e, Event::Key { key, pressed: true, .. } if keys.contains(key))
    };
    let typing = |e: &Event| matches!(e, Event::Text(_) | Event::Paste(_));
    let mut last = None;
    let ready = events.iter().take_while(|e| {
        let kind = if command(e) { Some(true) } else { typing(e).then_some(false) };
        let same = last.is_none() || kind.is_none() || (last == Some(false) && kind == last);
        last = kind.or(last);
        same
    });
    let count = ready.count();
    events.drain(..count).collect()
}

/// A click that is nowhere near anything.
#[cfg(any(target_arch = "wasm32", test))]
fn click_away() -> Vec<Event> {
    let pos = eframe::egui::pos2(-1000.0, -1000.0);
    let button = |pressed| Event::PointerButton {
        pos,
        button: eframe::egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    vec![Event::PointerMoved(pos), button(true), button(false), Event::PointerGone]
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        #[cfg(target_arch = "wasm32")]
        if crate::web::clicked_away() {
            input.events.extend(click_away());
        }
        self.events.extend(input.events.drain(..));
        input.events = take_events(&mut self.events);
        if !self.events.is_empty() {
            ctx.request_repaint();
        }
    }

    fn ui(&mut self, ui: &mut Ui, #[cfg_attr(target_arch = "wasm32", allow(unused))] frame: &mut eframe::Frame) {
        #[cfg(not(target_arch = "wasm32"))]
        let shown = self.panel.shown;
        self.draw(ui);
        #[cfg(not(target_arch = "wasm32"))]
        if self.panel.shown && !shown {
            keep_on_screen(frame);
        }
        #[cfg(target_arch = "wasm32")]
        {
            // The keypad is enough for the input, but nothing else can be typed with it.
            let elsewhere = ui.memory(|m| m.focused().is_some_and(|id| id != input_id()));
            crate::web::allow_keyboard(!self.keypad || elsewhere);
        }
    }

    /// Called every so often as well as on closing.
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, SAVED, &self.saved());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{self, PointerButton, Rect, pos2};
    use std::time::Instant;

    /// The app without a window.
    struct Screen {
        ctx: Context,
        app: App,
        size: Vec2,
        maximized: bool,
    }

    impl Screen {
        fn new(start: &[&str]) -> Screen {
            Screen::reopened(Saved::default(), start)
        }

        fn reopened(saved: Saved, start: &[&str]) -> Screen {
            let ctx = Context::default();
            let app = App::new(&ctx, saved, start.iter().map(|s| s.to_string()).collect());
            let mut screen = Screen { ctx, app, size: Vec2::new(520.0, 720.0), maximized: false };
            screen.settle();
            screen
        }

        fn frame(&mut self, events: Vec<Event>) {
            let screen_rect = Some(Rect::from_min_size(pos2(0.0, 0.0), self.size));
            let mut input = RawInput { screen_rect, events, ..Default::default() };
            input.viewports.entry(input.viewport_id).or_default().maximized = Some(self.maximized);
            eframe::App::raw_input_hook(&mut self.app, &self.ctx, &mut input);
            let mut output = self.ctx.run_ui(input, |ui| self.app.draw(ui));
            // There is nothing to upload them to.
            output.textures_delta.clear();
            for command in output.viewport_output.values().flat_map(|v| &v.commands) {
                if let egui::ViewportCommand::InnerSize(size) = command {
                    self.size = *size;
                }
            }
        }

        /// Draws until everything asked for has been worked out.
        fn settle(&mut self) {
            let start = Instant::now();
            self.frame(vec![]);
            self.frame(vec![]);
            while self.app.waiting > 0 {
                assert!(start.elapsed().as_secs() < 20, "no reply");
                std::thread::sleep(std::time::Duration::from_millis(2));
                self.frame(vec![]);
            }
        }

        fn write(&mut self, text: &str) {
            self.frame(vec![Event::Text(text.into())]);
        }

        fn press(&mut self, modifiers: Modifiers, key: Key) {
            let event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
            self.frame(vec![Event::ModifiersChanged(modifiers), event(true)]);
            self.frame(vec![event(false), Event::ModifiersChanged(Modifiers::NONE)]);
            self.settle();
        }

        fn enter(&mut self, text: &str) {
            self.write(text);
            self.press(Modifiers::NONE, Key::Enter);
        }

        fn last(&self) -> &str {
            match &self.app.entries.last().unwrap().result {
                Some(Ok(text) | Err(text)) => text,
                None => panic!("not worked out"),
            }
        }
    }

    #[test]
    fn typing_and_entering() {
        let mut s = Screen::new(&[]);
        s.enter("sqrt(8) + 1/2");
        assert_eq!((s.last(), s.app.input.as_str()), ("1/2 + 2√2", ""));
        s.enter("ans * 2");
        assert_eq!(s.last(), "1 + 4√2");
        s.enter("1/0");
        assert_eq!(s.last(), "division by zero");
        // The earlier answers stay as they were.
        assert_eq!(s.app.entries[1].result, Some(Ok("1 + 4√2".into())));
    }

    #[test]
    fn expressions_to_start_with() {
        let s = Screen::new(&["x = 3/4", "x + 1/4", "20 °C to °F"]);
        let results: Vec<_> = s.app.entries.iter().map(|e| e.result.clone().unwrap().unwrap()).collect();
        assert_eq!(results, ["0.75", "1", "68 °F"]);
    }

    /// Somewhere to save that isn't a file.
    #[derive(Default)]
    struct Memory(std::collections::HashMap<String, String>);

    impl eframe::Storage for Memory {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.into(), value);
        }
        fn remove_string(&mut self, key: &str) {
            self.0.remove(key);
        }
        fn flush(&mut self) {}
    }

    #[test]
    fn closing_and_opening_again() {
        let mut s = Screen::new(&["x = sqrt(2) km", "1/0", "2 W to dBm"]);
        s.app.keypad = false;
        s.app.mode = Mode::Simple;
        s.press(Modifiers::ALT, Key::U);
        let mut storage = Memory::default();
        eframe::App::save(&mut s.app, &mut storage);

        let mut again = Screen::reopened(App::load(Some(&storage)), &[]);
        assert_eq!(again.app.problem, None);
        assert!(!again.app.keypad && again.app.mode == Mode::Simple);
        for (old, new) in s.app.entries.iter().zip(&again.app.entries) {
            assert_eq!((&old.input, &old.result), (&new.input, &new.result));
        }
        assert_eq!(again.app.entries.len(), 3);
        again.press(Modifiers::NONE, Key::ArrowUp);
        assert_eq!(again.app.input, "2 W to dBm");
        again.press(Modifiers::NONE, Key::Escape);
        again.enter("ans");
        assert_eq!(again.last(), s.last());
        again.enter("x^2");
        assert_eq!(again.last(), "2 km^2");
    }

    #[test]
    fn a_damaged_file_is_not_fatal() {
        let mut storage = Memory::default();
        eframe::Storage::set_string(&mut storage, SAVED, "(entries: [oops".into());
        assert!(App::load(Some(&storage)).entries.is_empty());
        let saved = Saved { values: "x\tnonsense(\t\t\ny\t2\t\t\n".into(), ..Saved::default() };
        let mut s = Screen::reopened(saved, &[]);
        assert_eq!(s.app.problem.as_deref(), Some("couldn't bring back x"));
        s.enter("y");
        assert_eq!((s.last(), &s.app.problem), ("2", &None));
    }

    #[test]
    fn what_is_copied_can_be_typed_back() {
        let mut s = Screen::new(&["60 mph to km/h"]);
        let entry = |s: &Screen| s.app.entries[0].clone();
        assert_eq!(entry(&s).copy().as_deref(), Some("96 1752/3125 km/h"));
        assert_eq!(entry(&s).decimal, "96.56064 km/h");
        s.press(Modifiers::NONE, Key::Tab);
        assert_eq!((s.last(), entry(&s).copy().as_deref()), ("(301752/3125) km/h", Some("(301752/3125) km/h")));

        let mut s = Screen::new(&["1/3 + sqrt(2)"]);
        s.press(Modifiers::SHIFT, Key::Tab);
        assert_eq!(s.last(), "1.74754689570…");
        assert_eq!((entry(&s).copy().as_deref(), entry(&s).decimal.as_str()), (Some("1/3 + √2"), "1.74754689570"));

        // A repeating decimal is copied as something that can be read.
        let mut s = Screen::new(&["1/3"]);
        s.press(Modifiers::NONE, Key::Tab);
        assert_eq!((s.last(), entry(&s).copy().as_deref()), ("0.(3)", Some("1/3")));

        let s = Screen::new(&["2^10"]);
        assert_eq!((entry(&s).copy().as_deref(), entry(&s).decimal.as_str()), (Some("1024"), "1024"));
        let s = Screen::new(&["1/0"]);
        assert_eq!((entry(&s).copy(), entry(&s).decimal.as_str()), (None, ""));
    }

    #[test]
    fn using_a_result_again() {
        let mut s = Screen::new(&["1/2 + sqrt(2)"]);
        let ctx = s.ctx.clone();
        let exact = s.app.entries[0].copy().unwrap();
        s.app.act(&ctx, Action::Insert(exact.clone()));
        s.settle();
        assert_eq!(s.app.input, "1/2 + √2");
        s.press(Modifiers::NONE, Key::Escape);
        s.write("2 * ");
        s.app.act(&ctx, Action::Insert(exact));
        s.settle();
        assert_eq!(s.app.input, "2 * (1/2 + √2)");
        s.press(Modifiers::NONE, Key::Enter);
        assert_eq!(s.last(), "1 + 2√2");
        s.app.act(&ctx, Action::Copy("7".into()));
        s.settle();
        assert_eq!(s.app.copied.as_ref().unwrap().0, "7");
    }

    #[test]
    fn layouts_take_sensible_room() {
        let s = Screen::new(&[]);
        let measure = |text: &str| {
            let mut out = None;
            let input = RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), Vec2::splat(500.0))), ..Default::default() };
            let mut output = s.ctx.run_ui(input, |ui| out = Some(typeset::size(ui, &Math::read(text), 20.0)));
            output.textures_delta.clear();
            out.unwrap()
        };
        let one = measure("1");
        let (fraction, power, root) = (measure("1/2"), measure("1^2"), measure("√1"));
        assert!(fraction.top() < one.top() && fraction.bottom() > one.bottom() && fraction.width() < one.width() * 2.0);
        assert!(power.top() < one.top() && power.bottom() == one.bottom());
        assert!(root.top() < one.top() && root.width() > one.width());
        assert!(measure("(1/2)^2").height() > fraction.height());
        // Everything has a size, however odd.
        for text in ["", "≈ 0.5…", "root(1/2, 1/3)^(1/4)/|2/3|", "can't be worked out"] {
            assert!(measure(text).is_finite(), "{text}");
        }
    }

    #[test]
    fn clearing() {
        let mut s = Screen::new(&["x = 2", "x + 1"]);
        s.app.clear(true);
        s.settle();
        assert!(s.app.entries.is_empty() && s.app.state.views.is_empty());
        s.enter("x");
        assert_eq!(s.last(), "2");
        s.app.clear(false);
        s.settle();
        s.enter("x");
        assert_eq!(s.last(), "unknown name 'x'");
    }

    #[test]
    fn only_so_much_history_is_kept() {
        let entry = |i: usize| Entry { result: Some(Ok(i.to_string())), ..Entry::new(i.to_string()) };
        let saved = Saved { entries: (0..MAX_ENTRIES).map(entry).collect(), ..Saved::default() };
        let s = Screen::reopened(saved, &["1 + 1"]);
        assert_eq!((s.app.entries.len(), s.app.entries[0].input.as_str(), s.last()), (MAX_ENTRIES, "1", "2"));
    }

    #[test]
    fn keys_change_the_answer() {
        let mut s = Screen::new(&["(1/3) km"]);
        s.press(Modifiers::SHIFT, Key::Tab);
        assert_eq!(s.last(), "0.333333333333… km");
        s.press(Modifiers::ALT, Key::U);
        assert_eq!(s.last(), "333.333333333… m");
        s.press(Modifiers::ALT | Modifiers::SHIFT, Key::U);
        assert_eq!(s.last(), "0.333333333333… km");
        s.press(Modifiers::NONE, Key::Tab);
        assert_eq!(s.last(), "(1/3) km");
        s.press(Modifiers::ALT, Key::M);
        assert_eq!(s.last(), "0.333333333333333333333333… km");
        assert_eq!(s.app.input, "");
    }

    #[test]
    fn earlier_calculations_come_back() {
        let mut s = Screen::new(&["1 + 1", "2 + 2"]);
        s.write("5");
        s.press(Modifiers::NONE, Key::ArrowUp);
        assert_eq!(s.app.input, "2 + 2");
        s.press(Modifiers::NONE, Key::ArrowUp);
        s.press(Modifiers::NONE, Key::ArrowUp);
        assert_eq!(s.app.input, "1 + 1");
        s.press(Modifiers::NONE, Key::ArrowDown);
        s.press(Modifiers::NONE, Key::ArrowDown);
        assert_eq!(s.app.input, "5");
        s.write("0");
        assert_eq!(s.app.input, "50");
    }

    #[test]
    fn buttons_type_at_the_cursor() {
        let mut s = Screen::new(&[]);
        let ctx = s.ctx.clone();
        for text in ["sqrt(□)", "1", "6"] {
            s.app.insert(&ctx, text);
            s.settle();
        }
        assert_eq!(s.app.input, "sqrt(16)");
        s.app.delete(&ctx);
        s.settle();
        s.write("8");
        s.press(Modifiers::NONE, Key::Enter);
        assert_eq!((s.app.entries[0].input.as_str(), s.last()), ("sqrt(18)", "3√2"));
    }

    /// Clicks a key by what is written on it.
    fn click(s: &mut Screen, label: &str) {
        click_with(s, label, PointerButton::Primary, Modifiers::NONE);
    }

    fn click_with(s: &mut Screen, label: &str, button: PointerButton, modifiers: Modifiers) {
        // Positions are as of the frame before, and an answer may have moved the keys since.
        s.frame(vec![]);
        let pos = s.ctx.read_response(keypad::key_id(label)).unwrap_or_else(|| panic!("no key {label}")).rect.center();
        let event = |pressed| Event::PointerButton { pos, button, pressed, modifiers };
        s.frame(vec![Event::ModifiersChanged(modifiers), Event::PointerMoved(pos), event(true)]);
        // It is held down for a few frames.
        s.frame(vec![]);
        s.frame(vec![]);
        s.frame(vec![event(false)]);
        s.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        s.settle();
    }

    /// Clicks something in the menu that is open.
    fn choose(s: &mut Screen, text: &str) {
        s.settle();
        let menu = s.app.menu.take().expect("a menu is open");
        let choices: Vec<_> = s.app.offer(&menu).choices.into_iter().map(|c| c.text).collect();
        s.app.menu = Some(menu);
        assert!(choices.iter().any(|c| c == text), "{text} isn't one of {choices:?}");
        let area = s.ctx.memory(|m| m.area_rect(Id::unique("menu"))).expect("it is drawn");
        // The rows are all the same height, so try each until it is the right one.
        let row = choices.iter().position(|c| c == text).unwrap() as f32;
        let heading = 6.0 + 16.0 + 6.0;
        let pos = pos2(area.left() + 30.0, area.top() + heading + row * 28.0 + 11.0);
        let event = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        s.frame(vec![Event::PointerMoved(pos), event(true)]);
        s.frame(vec![event(false)]);
        s.settle();
        assert!(s.app.menu.is_none(), "{text} wasn't chosen");
    }

    fn wait_for_preview(s: &mut Screen) {
        let start = Instant::now();
        while !matches!(&s.app.convertible, Some((text, _)) if *text == s.app.input) {
            assert!(start.elapsed().as_secs() < 20, "no preview");
            s.frame(vec![]);
        }
    }

    #[test]
    fn choosing_from_menus() {
        let mut s = Screen::new(&["60 mph"]);
        // With nothing typed it is the answer that is converted.
        click(&mut s, "to");
        choose(&mut s, "m/s");
        assert_eq!(s.app.input, "ans to m/s");
        s.press(Modifiers::NONE, Key::Escape);
        s.write("5 km + 1 mi");
        wait_for_preview(&mut s);
        click(&mut s, "to");
        choose(&mut s, "m");
        assert_eq!(s.app.input, "5 km + 1 mi to m");
        wait_for_preview(&mut s);
        click(&mut s, "to");
        choose(&mut s, "ft");
        assert_eq!(s.app.input, "5 km + 1 mi to ft");
        // Storing it, and using that.
        click_with(&mut s, "x", PointerButton::Secondary, Modifiers::NONE);
        choose(&mut s, "y");
        assert_eq!(s.app.entries[1].input, "y = 5 km + 1 mi to ft");
        ["2", "×", "x"].iter().for_each(|key| click(&mut s, key));
        choose(&mut s, "y");
        assert_eq!(s.app.input, "2 * y");
        // Escape closes the menu and leaves the input, and so does the key it came from.
        click(&mut s, "x");
        assert!(s.app.menu.is_some());
        s.press(Modifiers::NONE, Key::Escape);
        assert!(s.app.menu.is_none());
        ["x", "x"].iter().for_each(|key| click(&mut s, key));
        assert!(s.app.menu.is_none());
        assert_eq!(s.app.input, "2 * y");
        // A click elsewhere closes it too.
        ["x", "AC"].iter().for_each(|key| click(&mut s, key));
        assert!(s.app.menu.is_none());
    }

    #[test]
    fn entering_units() {
        let mut s = Screen::new(&[]);
        // Finds the first one like what is typed.
        let unit = |s: &mut Screen, search: &str| {
            click(s, "unit");
            s.frame(vec![]);
            s.write(search);
            s.press(Modifiers::NONE, Key::Enter);
            s.settle();
            assert!(s.app.menu.is_none());
        };
        ["6", "0"].iter().for_each(|key| click(&mut s, key));
        unit(&mut s, "km");
        click(&mut s, "÷");
        unit(&mut s, "hour");
        assert_eq!(s.app.input, "60 km/h");
        click(&mut s, "=");
        assert_eq!(s.last(), "60 km/h");
        ["1", "2"].iter().for_each(|key| click(&mut s, key));
        unit(&mut s, "ft");
        assert_eq!(s.app.input, "12 ft");
        click(&mut s, "Del");
        assert_eq!(s.app.input, "12");
        unit(&mut s, "pH");
        assert_eq!(s.app.input, "12pH ");
        s.press(Modifiers::NONE, Key::Escape);
        // Clicking one that is listed.
        click(&mut s, "3");
        click(&mut s, "unit");
        s.settle();
        let area = s.ctx.memory(|m| m.area_rect(Id::unique("menu"))).expect("it is drawn");
        let pos = area.left_top() + Vec2::new(16.0, 66.0);
        let event = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        s.frame(vec![Event::PointerMoved(pos), event(true)]);
        s.frame(vec![event(false)]);
        s.settle();
        assert_eq!(s.app.input, "3 m");
        let first = |search: &str| menu::find_units(search, false)[0].units[0].clone();
        for (search, want) in [("m", "m"), ("", "m"), ("inch", "in"), ("speed", "m/s"), ("KG", "kg"), ("celsius", "°C"), ("min", "min")] {
            assert_eq!(first(search), want, "{search}");
        }
        assert!(menu::find_units("nothing", false).is_empty());
        // Every one that is offered to divide by works, and only readings are left out.
        let all = |dividing| -> Vec<String> { menu::find_units("", dividing).into_iter().flat_map(|g| g.units).collect() };
        let divisors = all(true);
        let missing: Vec<_> = all(false).into_iter().filter(|u| !divisors.contains(u)).collect();
        assert_eq!(missing, ["°C", "°F", "dBm", "dBW", "dBV", "pH", "%"]);
        s.press(Modifiers::NONE, Key::Escape);
        for (button, modifiers, search, want) in [
            (PointerButton::Primary, Modifiers::NONE, "km", "90 km"),
            (PointerButton::Secondary, Modifiers::NONE, "h", "90 km/h"),
            (PointerButton::Primary, Modifiers::SHIFT, "m/s", "90 km/h/(m/s)"),
        ] {
            if s.app.input.is_empty() {
                s.write("90");
            }
            click_with(&mut s, "unit", button, modifiers);
            s.frame(vec![]);
            s.write(search);
            s.press(Modifiers::NONE, Key::Enter);
            s.settle();
            assert_eq!(s.app.input, want);
        }
        click(&mut s, "=");
        assert_eq!(s.last(), "90 km·s/(h·m)");
        // In either order.
        let per = (PointerButton::Secondary, "s");
        let times = (PointerButton::Primary, "m");
        for (typed, order, want) in [
            ("", [per, times], "m/s"),
            ("", [times, per], "m/s"),
            ("1", [per, times], "1 m/s"),
            ("60", [per, times], "60 m/s"),
        ] {
            s.press(Modifiers::NONE, Key::Escape);
            typed.chars().for_each(|c| click(&mut s, &c.to_string()));
            for (button, search) in order {
                click_with(&mut s, "unit", button, Modifiers::NONE);
                s.frame(vec![]);
                s.write(search);
                s.press(Modifiers::NONE, Key::Enter);
                s.settle();
            }
            assert_eq!(s.app.input, want);
            s.write(" + 1 m/s");
            s.press(Modifiers::NONE, Key::Enter);
            s.settle();
            assert_eq!(s.last(), if typed == "60" { "61 m/s" } else { "2 m/s" });
        }
    }

    #[test]
    fn clicking_away_closes_menus() {
        let mut s = Screen::new(&["5 km"]);
        s.app.input = "2 + 3".into();
        for kind in [menu::Kind::Unit, menu::Kind::Convert, menu::Kind::Recall] {
            s.app.menu = Some(Menu::new(&s.ctx, kind));
            s.settle();
            assert!(s.app.menu.is_some());
            s.frame(click_away());
            s.settle();
            assert!(s.app.menu.is_none(), "{kind:?}");
        }
        assert_eq!(s.app.input, "2 + 3");
    }

    #[test]
    fn menus_with_nothing_to_offer() {
        let mut s = Screen::new(&[]);
        let offer = |s: &Screen, kind| s.app.offer(&Menu::new(&s.ctx, kind));
        for kind in [menu::Kind::Convert, menu::Kind::Recall, menu::Kind::Store] {
            let offer = offer(&s, kind);
            assert!(offer.choices.is_empty() && !offer.otherwise.is_empty() && !offer.new_name, "{kind:?}");
        }
        s.write("5 km +");
        wait_for_preview(&mut s);
        assert!(offer(&s, menu::Kind::Convert).choices.is_empty());
        assert_eq!(offer(&s, menu::Kind::Store).title, "Store 5 km + as");
        s.press(Modifiers::NONE, Key::Escape);
        s.enter("x = 3");
        s.write("z = x^2");
        let store = offer(&s, menu::Kind::Store);
        assert_eq!(store.title, "Store x^2 as");
        assert_eq!(store.choices.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["x", "y", "z"]);
    }

    #[test]
    fn filling_in_blanks() {
        let mut s = Screen::new(&["1/3"]);
        click(&mut s, "nCr");
        assert_eq!(s.app.input, "nCr(□, □)");
        s.write("5");
        s.press(Modifiers::NONE, Key::Tab);
        s.write("2");
        assert_eq!(s.app.input, "nCr(5, 2)");
        // With none left, Tab is for the answer again.
        s.press(Modifiers::NONE, Key::Tab);
        assert_eq!(s.last(), "0.(3)");
        s.press(Modifiers::NONE, Key::Escape);
        // One function in another, going around in both directions.
        ["gcd", "floor"].iter().for_each(|key| click(&mut s, key));
        assert_eq!(s.app.input, "gcd(floor(□), □)");
        s.press(Modifiers::NONE, Key::Tab);
        s.press(Modifiers::NONE, Key::Tab);
        s.write("7.5");
        s.press(Modifiers::SHIFT, Key::Tab);
        s.write("1");
        assert_eq!(s.app.input, "gcd(floor(7.5), 1)");
        s.press(Modifiers::NONE, Key::Backspace);
        assert_eq!(s.app.input, "gcd(floor(7.5), )");
        s.press(Modifiers::NONE, Key::Escape);
        // Enter goes to what is missing.
        click(&mut s, "gcd");
        s.write("4");
        s.press(Modifiers::NONE, Key::Enter);
        assert_eq!((s.app.input.as_str(), s.app.entries.len()), ("gcd(4, □)", 1));
        ["6", "="].iter().for_each(|key| click(&mut s, key));
        assert_eq!((s.app.entries[1].input.as_str(), s.last()), ("gcd(4, 6)", "2"));
        // Something that goes after it leaves it to be filled in.
        ["√x", "x^2"].iter().for_each(|key| click(&mut s, key));
        s.write("3");
        assert_eq!(s.app.input, "sqrt(3²)");
        s.press(Modifiers::NONE, Key::Escape);
        ["2", "x^y", "3"].iter().for_each(|key| click(&mut s, key));
        assert_eq!(s.app.input, "2^3");
        s.press(Modifiers::NONE, Key::Escape);
        // The arrow keys stop at them, and Backspace takes away all of an empty function.
        ["1", "+", "gcd"].iter().for_each(|key| click(&mut s, key));
        for _ in 0..6 {
            s.press(Modifiers::NONE, Key::ArrowRight);
        }
        for _ in 0..3 {
            s.press(Modifiers::NONE, Key::ArrowLeft);
        }
        s.press(Modifiers::SHIFT, Key::Tab);
        s.press(Modifiers::SHIFT, Key::Tab);
        click(&mut s, "Del");
        assert!(["1 + ", "1 + gcd(□, □)"].contains(&s.app.input.as_str()), "{}", s.app.input);
    }

    #[test]
    fn typing_faster_than_it_draws() {
        let mut s = Screen::new(&[]);
        let press = |key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        let text = |t: &str| Event::Text(t.into());
        s.frame(vec![
            text("x = "), text("78"), press(Key::Backspace), press(Key::Enter), text("x + 1"), press(Key::Enter), text("2"), text("3"),
        ]);
        (0..8).for_each(|_| s.frame(vec![]));
        s.settle();
        let entries: Vec<_> = s.app.entries.iter().map(|e| e.input.as_str()).collect();
        assert_eq!((entries, s.last(), s.app.input.as_str()), (vec!["x = 7", "x + 1"], "8", "23"));
    }

    #[test]
    fn functions_go_around_what_is_selected() {
        let mut s = Screen::new(&[]);
        s.write("1 + 2 / 3");
        for _ in 0..3 {
            s.press(Modifiers::SHIFT, Key::ArrowLeft);
        }
        click(&mut s, "floor");
        assert_eq!(s.app.input, "1 + floor(2 / 3)");
        s.write(" + 1");
        assert_eq!(s.app.input, "1 + floor(2 / 3) + 1");
        s.press(Modifiers::COMMAND, Key::A);
        click(&mut s, "x^2");
        assert_eq!(s.app.input, "(1 + floor(2 / 3) + 1)²");
        s.press(Modifiers::COMMAND, Key::A);
        click(&mut s, "7");
        assert_eq!(s.app.input, "7");
    }

    #[test]
    fn clicking_keys() {
        for mode in [Mode::Simple, Mode::Advanced] {
            let mut s = Screen::reopened(Saved { mode, ..Saved::default() }, &[]);
            ["1", "2", "Del", "÷", "3", "="].iter().for_each(|key| click(&mut s, key));
            assert_eq!((s.app.entries[0].input.as_str(), s.last()), ("1/3", "1/3"));
            click(&mut s, "decimal");
            assert_eq!(s.last(), "0.333333333333…");
            click(&mut s, "decimal");
            assert_eq!(s.last(), "1/3");
            ["5", "÷", "2", "=", "decimal"].iter().for_each(|key| click(&mut s, key));
            assert_eq!(s.last(), "2 1/2");
            click(&mut s, "decimal");
            assert_eq!(s.last(), "2.5");
            ["7", "=", "decimal", "4", "AC"].iter().for_each(|key| click(&mut s, key));
            assert_eq!((s.last(), s.app.input.as_str()), ("7", ""));
        }
        let mut s = Screen::new(&[]);
        let right = |s: &mut Screen, key| click_with(s, key, PointerButton::Secondary, Modifiers::NONE);
        let shift = |s: &mut Screen, key| click_with(s, key, PointerButton::Primary, Modifiers::SHIFT);
        right(&mut s, "sin");
        click(&mut s, "1");
        s.press(Modifiers::NONE, Key::ArrowRight);
        ["+", "sin", "0", "="].iter().for_each(|key| click(&mut s, key));
        assert_eq!((s.app.entries[0].input.as_str(), s.last()), ("asin(1) + sin(0)", "(π/2) rad"));
        shift(&mut s, "x");
        choose(&mut s, "x");
        ["2", "×", "x"].iter().for_each(|key| click(&mut s, key));
        choose(&mut s, "x");
        click(&mut s, "=");
        assert_eq!((s.app.entries[1].input.as_str(), s.last()), ("x = ans", "π rad"));
        shift(&mut s, "cos");
        assert_eq!(s.app.input, "acos(□)");
        // Those with nothing above them do what they always do, or nothing.
        shift(&mut s, "7");
        right(&mut s, "8");
        assert_eq!(s.app.input, "acos(7)");
    }

    #[test]
    fn functions_are_one_item() {
        let mut s = Screen::new(&[]);
        for key in ["2", "×", "floor", "7", ".", "5"] {
            click(&mut s, key);
        }
        assert_eq!(s.app.input, "2 * floor(7.5)");
        let cursor = |s: &Screen| {
            let range = TextEditState::load(&s.ctx, input_id()).unwrap().cursor.char_range().unwrap();
            (range.primary.index.0, range.secondary.index.0)
        };
        for at in [12, 11, 10, 4, 1, 0, 0] {
            s.press(Modifiers::NONE, Key::ArrowLeft);
            assert_eq!(cursor(&s), (at, at));
        }
        for at in [1, 4, 10, 11] {
            s.press(Modifiers::NONE, Key::ArrowRight);
            assert_eq!(cursor(&s), (at, at));
        }
        s.press(Modifiers::NONE, Key::ArrowLeft);
        s.press(Modifiers::SHIFT, Key::ArrowLeft);
        assert_eq!(cursor(&s), (4, 10));
        s.press(Modifiers::NONE, Key::ArrowRight);
        // The bracket at the other end goes as well.
        s.press(Modifiers::NONE, Key::Backspace);
        assert_eq!((s.app.input.as_str(), cursor(&s)), ("2 * 7.5", (4, 4)));
        s.press(Modifiers::NONE, Key::Backspace);
        assert_eq!((s.app.input.as_str(), cursor(&s)), ("27.5", (1, 1)));
        s.press(Modifiers::NONE, Key::Backspace);
        assert_eq!(s.app.input, "7.5");
        // One that is only typed is the same, once it is finished.
        s.press(Modifiers::NONE, Key::Escape);
        s.write("flood");
        s.press(Modifiers::NONE, Key::Backspace);
        s.write("r(");
        assert_eq!(s.app.input, "floor(");
        s.press(Modifiers::NONE, Key::Backspace);
        assert_eq!(s.app.input, "");
        ["gcd", "Del"].iter().for_each(|key| click(&mut s, key));
        assert_eq!(s.app.input, "");
        s.app.insert(&s.ctx.clone(), "sin(□)");
        s.press(Modifiers::NONE, Key::ArrowLeft);
        s.press(Modifiers::NONE, Key::Delete);
        assert_eq!(s.app.input, "");
        ["π", "e", "2", "="].iter().for_each(|key| click(&mut s, key));
        assert_eq!((s.app.entries[0].input.as_str(), s.last()), ("π e 2", "2·e·π"));
    }

    #[test]
    fn the_window_makes_room_for_the_reference_panel() {
        let mut s = Screen::new(&["1/3"]);
        let wait = |s: &mut Screen| (0..5).for_each(|_| s.frame(vec![]));
        let keys = |s: &Screen| ["sin", "="].map(|k| s.ctx.read_response(keypad::key_id(k)).unwrap().rect);
        wait(&mut s);
        let before = keys(&s);
        s.app.reference = true;
        // Nothing else moves at any point.
        for _ in 0..5 {
            s.frame(vec![]);
            assert_eq!(keys(&s), before);
        }
        assert!(s.app.panel.shown && s.size.x > 700.0, "{:?}", s.size);
        // It goes away in the simple mode, and comes back.
        s.app.mode = Mode::Simple;
        wait(&mut s);
        assert_eq!((s.app.panel.shown, s.size.x), (false, 520.0));
        s.app.mode = Mode::Advanced;
        wait(&mut s);
        assert_eq!((s.app.panel.shown, keys(&s)), (true, before));
        s.app.reference = false;
        wait(&mut s);
        assert_eq!((s.app.panel.shown, s.size.x, keys(&s)), (false, 520.0, before));
        // A window that fills the screen stays as it is, even if it doesn't when it is closed.
        s.maximized = true;
        s.app.reference = true;
        wait(&mut s);
        assert_eq!((s.app.panel.shown, s.size.x), (true, 520.0));
        s.maximized = false;
        s.app.reference = false;
        wait(&mut s);
        assert_eq!((s.app.panel.shown, s.size.x), (false, 520.0));
    }

    #[test]
    fn every_function_has_a_key() {
        let typed = |mode| -> Vec<&str> {
            let faces = keypad::faces(mode).into_iter();
            faces.filter_map(|(_, press)| if let Press::Type(text) = press { Some(text) } else { None }).collect()
        };
        let keys = typed(Mode::Advanced);
        let has = |name: &str| keys.iter().any(|k| k.split('(').next().unwrap().trim() == name);
        for f in FUNCTIONS {
            assert!(has(f.name), "no key for {}", f.name);
        }
        for c in CONSTANTS {
            assert!(has(c.name) || c.aliases.iter().any(|a| has(a)), "no key for {}", c.name);
        }
        assert!(typed(Mode::Simple).iter().all(|k| !k.contains(char::is_alphabetic)));
        // Everything in the simple mode is in the other one too.
        assert!(typed(Mode::Simple).iter().all(|k| keys.contains(k)));
    }

    #[test]
    fn modes_change_only_what_is_shown() {
        let texts = ["x = 60 mph", "x * 30 min to km", "sin(pi/7)^2", "1/0", "20% * 5"];
        let run = |mode| {
            let mut s = Screen::reopened(Saved { mode, ..Saved::default() }, &texts);
            s.press(Modifiers::ALT, Key::U);
            s.press(Modifiers::NONE, Key::Tab);
            s.enter("ans + 1");
            let results: Vec<_> = s.app.entries.iter().map(|e| (e.result.clone(), e.exact.clone(), e.decimal.clone())).collect();
            (results, s.app.values.clone())
        };
        assert_eq!(run(Mode::Simple), run(Mode::Advanced));
        // Changing it keeps everything, including what is half typed.
        let mut s = Screen::new(&["1/3"]);
        s.app.reference = true;
        s.write("2 +");
        for mode in [Mode::Simple, Mode::Advanced] {
            s.app.mode = mode;
            // Right from the first frame, which is the one that the second can tell us about.
            s.frame(vec![]);
            s.frame(vec![]);
            assert_eq!((s.app.input.as_str(), s.last(), s.app.reference), ("2 +", "1/3", true));
            // The keys are at the bottom, whichever were there before.
            let enter = s.ctx.read_response(keypad::key_id("=")).unwrap().rect;
            assert!((700.0..720.0).contains(&enter.bottom()), "{mode:?}: {enter:?}");
            assert!(s.ctx.read_response(keypad::key_id("AC")).unwrap().rect.top() > 200.0);
        }
    }

    #[test]
    fn a_preview_changes_nothing() {
        let mut s = Screen::new(&["x = 2"]);
        s.write("x = 5");
        let start = Instant::now();
        while s.app.preview.is_none() {
            assert!(start.elapsed().as_secs() < 20, "no preview");
            s.frame(vec![]);
        }
        assert_eq!(s.app.preview.as_deref(), Some("5"));
        s.press(Modifiers::NONE, Key::Escape);
        s.enter("x");
        assert_eq!(s.last(), "2");
    }

    #[test]
    fn a_unit_that_does_not_fit_is_explained() {
        let mut s = Screen::new(&["0 W"]);
        let unit = s.app.state.units.iter().position(|u| u == "dBm").unwrap();
        s.app.send(Request::Unit(unit));
        s.settle();
        assert_eq!(s.last(), "0 W");
        assert_eq!(s.app.problem.as_deref(), Some("only something above zero can be converted to dBm"));
    }

    #[test]
    fn the_reference_panel_can_be_searched() {
        let mut s = Screen::new(&["pi"]);
        s.app.reference = true;
        for search in ["", "root", "celsius", "nothing like this"] {
            s.app.search = search.into();
            s.settle();
        }
    }

    /// Anything missing would be drawn as an empty box.
    #[test]
    fn the_fonts_have_every_symbol() {
        let s = Screen::new(&[]);
        let mut text = "□√∛πφτ·×÷−≈…⁰¹²³⁴⁵⁶⁷⁸⁹⁻".to_string();
        UNITS.iter().for_each(|u| text += u.symbol);
        engine::units::PREFIXES.iter().for_each(|p| text += p.symbol);
        keypad::faces(Mode::Advanced).iter().for_each(|k| text += k.0);
        for font in [FontId::monospace(14.0), FontId::proportional(14.0)] {
            let missing: String = text.chars().filter(|c| !s.ctx.fonts_mut(|f| f.has_glyph(&font, *c))).collect();
            assert_eq!(missing, "", "{font:?}");
        }
    }
}
