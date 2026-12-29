//! The window: past calculations, the answer and its other forms, and somewhere to type.

use crate::keypad::{self, Mode, Press};
use crate::theme;
use crate::typeset::{self, Style};
use crate::worker::{Reply, Request, Worker};
use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{
    Align, Button, CentralPanel, CollapsingHeader, ComboBox, Context, EventFilter, FontDefinitions, FontFamily, FontId,
    Frame, Id, Key, Label,
    Layout, Modifiers, Panel, RichText, ScrollArea, Stroke, TextEdit, TextStyle, ThemePreference, Ui, Vec2,
    ViewportCommand,
};
use engine::functions::{CONSTANTS, FUNCTIONS};
use engine::units::UNITS;
use engine::{DEFAULT_DIGITS, Math, Session, View};
use serde::{Deserialize, Serialize};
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
    fn show(&mut self, session: &Session) {
        let Some(view) = session.shown() else { return };
        self.result = Some(Ok(view.text.clone()));
        // The form shown, or the simplest if that one has been cut short.
        let exact = Some(view).filter(|v| v.is_exact()).or(session.views().iter().find(|v| v.is_exact()));
        self.exact = exact.map_or(String::new(), |v| v.input.clone());
        self.decimal = decimal(session.views()).unwrap_or_default();
    }
}

/// The digits of an answer, to type in. A whole number has no other form for them.
fn decimal(views: &[View]) -> Option<String> {
    let view = views.iter().find(|v| v.label == "decimal").or(views.first().filter(|v| is_decimal(&v.number)))?;
    Some(view.input.clone()).filter(|x| !x.is_empty())
}

/// The decimal, or if that is what is shown, the simplest of the others.
fn other_form(session: &Session) -> Option<usize> {
    let views = session.views();
    let decimal = views.iter().position(|v| v.label == "decimal");
    let decimal = decimal.or((is_decimal(&views.first()?.number)).then_some(0))?;
    let other = if session.form() != decimal { decimal } else { (decimal == 0) as usize };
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
            let fixed = ctx.input(|i| i.viewport().maximized == Some(true) || i.viewport().fullscreen == Some(true));
            if fixed || !(wanted || self.widened) {
                self.shown = wanted;
                self.widened = false;
                return;
            }
            let change = if wanted { self.width } else { -self.width };
            let target = (window.x + change).max(MIN_WIDTH);
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(target, window.y)));
            self.changing = Some((wanted, target, PATIENCE));
            ctx.request_repaint();
        }
    }
}

pub struct App {
    worker: Worker,
    /// A copy of the calculator's, as of the last reply.
    session: Session,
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
        let wake = ctx.clone();
        let mut app = App {
            worker: Worker::new(DEFAULT_DIGITS, move || wake.request_repaint()),
            session: Session::new(DEFAULT_DIGITS),
            values: saved.values.clone(),
            entries: saved.entries,
            waiting: 0,
            problem: None,
            input: String::new(),
            preview: None,
            previewed: String::new(),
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
            heights: Vec2::ZERO,
        };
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

    fn receive(&mut self) {
        while let Ok(Reply { entered, session, saved, error }) = self.worker.replies.try_recv() {
            self.waiting -= 1;
            self.session = session;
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
                    _ => entry.show(&self.session),
                }
            }
            self.problem = error.filter(|_| !entered);
            // Stored values may have changed.
            self.previewed.clear();
        }
        while let Ok(preview) = self.worker.previews.try_recv() {
            if preview.text == self.input {
                self.preview = preview.result;
            }
        }
        if self.previewed != self.input {
            self.previewed = self.input.clone();
            if self.input.trim().is_empty() {
                self.preview = None;
            } else {
                self.worker.preview(self.session.clone(), self.input.clone());
            }
        }
    }

    /// Types something in place of whatever is selected.
    fn insert(&mut self, ctx: &Context, text: &str) {
        let mut state = TextEditState::load(ctx, input_id()).unwrap_or_default();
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
        let (left, right) = text.split_once('|').unwrap_or((text, ""));
        self.input = format!("{before}{left}{right}{after}");
        let cursor = CCursor::new(from + left.chars().count());
        state.cursor.set_char_range(Some(CCursorRange::one(cursor)));
        state.store(ctx, input_id());
        ctx.memory_mut(|m| m.request_focus(input_id()));
    }

    /// Types a value, in brackets if it would otherwise mix with what is around it.
    fn insert_value(&mut self, ctx: &Context, value: &str) {
        let whole = self.input.trim().is_empty() || value.chars().all(|c| c.is_ascii_digit() || c == '.');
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
        let mut state = TextEditState::load(ctx, input_id()).unwrap_or_default();
        if let Some(range) = state.cursor.char_range().filter(CCursorRange::is_empty) {
            let at = range.primary.index.0;
            state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(at.saturating_sub(1)), CCursor::new(at))));
            state.store(ctx, input_id());
        }
        self.insert(ctx, "");
    }

    fn press(&mut self, ctx: &Context, press: Press) {
        match press {
            Press::Type(text) => self.insert(ctx, text),
            Press::Delete => self.delete(ctx),
            Press::Clear => self.replace(ctx, String::new()),
            Press::MoreDigits => self.send(Request::MoreDigits),
            Press::Enter => {
                let text = std::mem::take(&mut self.input);
                self.enter(text);
            }
            Press::Store => {
                let text = std::mem::take(&mut self.input);
                let text = if text.trim().is_empty() { "ans" } else { text.trim() };
                // It might be stored as something else already.
                self.enter(if text.contains('=') { text.into() } else { format!("x = {text}") });
            }
            Press::Decimal => {
                if let Some(form) = other_form(&self.session) {
                    self.send(Request::Form(form));
                }
            }
            Press::NextUnit => self.send(Request::NextUnit),
        }
        ctx.memory_mut(|m| m.request_focus(input_id()));
    }

    fn replace(&mut self, ctx: &Context, text: String) {
        let mut state = TextEditState::load(ctx, input_id()).unwrap_or_default();
        state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(text.chars().count()))));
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
        if !ctx.memory(|m| m.has_focus(input_id())) {
            return;
        }
        let pressed = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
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
            let text = std::mem::take(&mut self.input);
            self.enter(text);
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
            let examples = match self.mode {
                Mode::Simple => "Type a calculation, such as\n12.50 * 4 + 3",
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
            let units = self.session.units();
            if units.len() > 1 {
                let name = |unit: &str| if unit.is_empty() { "no unit".to_string() } else { unit.to_string() };
                let combo = ComboBox::from_id_salt("unit").selected_text(name(&units[self.session.unit()]));
                combo.show_ui(ui, |ui| {
                    for (i, unit) in units.iter().enumerate() {
                        if ui.selectable_label(i == self.session.unit(), name(unit)).clicked() {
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
            for (i, view) in self.session.views().iter().enumerate() {
                ui.horizontal(|ui| {
                    let left = Layout::left_to_right(Align::Center);
                    ui.allocate_ui_with_layout(Vec2::new(105.0, 18.0), left, |ui| {
                        ui.set_min_width(105.0);
                        ui.label(RichText::new(view.label).small().weak());
                    });
                    let hint = match view.is_exact() {
                        true => "Copy, to paste into a calculation",
                        false => "Copy the digits shown, to paste into a calculation",
                    };
                    let copy = ui.add_enabled(!view.input.is_empty(), Button::new(RichText::new("Copy").small()));
                    if copy.on_hover_text(hint).clicked() {
                        action = Some(Action::Copy(view.input.clone()));
                    }
                    let color = ui.visuals().text_color();
                    let style = Style { size: 14.0, color, selected: i == self.session.form(), one_line: true };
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
        if self.mode == Mode::Advanced && !self.session.views().is_empty() && room > 40.0 {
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
        if ui.add(edit).changed() {
            self.recalled = None;
        }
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
            .map(|f| (f.usage, f.about, format!("{}(|)", f.name)));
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

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let shown = self.panel.shown;
        self.draw(ui);
        if self.panel.shown && !shown {
            keep_on_screen(frame);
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
    use eframe::egui::{Event, PointerButton, RawInput, Rect, pos2};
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
            let mut output = self.ctx.run_ui(input, |ui| self.app.draw(ui));
            // There is nothing to upload them to.
            output.textures_delta.clear();
            for command in output.viewport_output.values().flat_map(|v| &v.commands) {
                if let ViewportCommand::InnerSize(size) = command {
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
        assert!(s.app.entries.is_empty() && s.app.session.views().is_empty());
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
        for text in ["sqrt(|)", "1", "6"] {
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
        s.frame(vec![event(false)]);
        s.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        s.settle();
    }

    #[test]
    fn clicking_keys() {
        for mode in [Mode::Simple, Mode::Advanced] {
            let mut s = Screen::reopened(Saved { mode, ..Saved::default() }, &[]);
            ["1", "2", "Del", "÷", "3", "="].iter().for_each(|key| click(&mut s, key));
            assert_eq!((s.app.entries[0].input.as_str(), s.last()), ("1 / 3", "1/3"));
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
        ["2", "×", "x", "="].iter().for_each(|key| click(&mut s, key));
        assert_eq!((s.app.entries[1].input.as_str(), s.last()), ("x = ans", "π rad"));
        shift(&mut s, "cos");
        assert_eq!(s.app.input, "acos()");
        // Those with nothing above them do what they always do, or nothing.
        shift(&mut s, "7");
        right(&mut s, "8");
        assert_eq!(s.app.input, "acos(7)");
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
        let unit = s.app.session.units().iter().position(|u| u == "dBm").unwrap();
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
        let mut text = "√∛πφτ·×÷−≈…⁰¹²³⁴⁵⁶⁷⁸⁹⁻".to_string();
        UNITS.iter().for_each(|u| text += u.symbol);
        engine::units::PREFIXES.iter().for_each(|p| text += p.symbol);
        keypad::faces(Mode::Advanced).iter().for_each(|k| text += k.0);
        for font in [FontId::monospace(14.0), FontId::proportional(14.0)] {
            let missing: String = text.chars().filter(|c| !s.ctx.fonts_mut(|f| f.has_glyph(&font, *c))).collect();
            assert_eq!(missing, "", "{font:?}");
        }
    }
}
