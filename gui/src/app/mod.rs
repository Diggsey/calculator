//! The window: past calculations, the answer and its other forms, and somewhere to type.

mod editor;
mod history;
mod panel;
mod reference;
mod saved;
#[cfg(test)]
mod tests;

use crate::items::{BLANK, Insert};
use crate::keypad::{self, Mode, Press};
use crate::menu::{self, Choice, Menu, Offer, Outcome};
use crate::typeset::{self, Style};
use crate::worker::{Answer, Preview, Reply, Request, State, Worker};
use crate::{platform, theme};
use editor::{Editor, input_id};
use eframe::egui::{
    Align, Button, CentralPanel, ComboBox, Context, Event, FontDefinitions, FontFamily, FontId, Frame, Key, Label, Layout,
    Modifiers, Panel, Popup, RawInput, RichText, ScrollArea, Stroke, TextStyle, ThemePreference, Ui, Vec2,
};
use engine::ANSWER;
use history::{Action, Entry};
use panel::SidePanel;
use saved::{MAX_ENTRIES, Saved};
use std::collections::VecDeque;
use std::time::Duration;

/// The size of the window to begin with, without the reference panel. The page has the same.
#[cfg(any(not(target_arch = "wasm32"), test))]
pub const WINDOW: [f32; 2] = [480.0, 920.0];
pub const MIN_WIDTH: f32 = 360.0;
/// What the display needs besides the forms of the answer, with some of the history showing.
const DISPLAY_HEIGHT: f32 = 300.0;
const PREVIEW_HEIGHT: f32 = 34.0;
/// For the names of the forms.
const LABEL_WIDTH: f32 = 105.0;
/// How long to say that something was copied, in seconds.
const COPIED_FOR: f64 = 2.0;
/// What everything is saved under.
const SAVED: &str = "calculator";

/// Where Up and Down have got to.
struct Recalled {
    /// The position in `entries`.
    at: usize,
    /// What was typed before that.
    typed: String,
    /// What is in the input instead, unless it has been changed since.
    shown: String,
}

pub struct App {
    /// What this had when it was last saved.
    last_saved: Saved,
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
    editor: Editor,
    /// The last preview to be worked out, which might be of something typed before.
    preview: Option<Preview>,
    /// What a preview was last asked for.
    previewed: String,
    menu: Option<Menu>,
    recalled: Option<Recalled>,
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
            last_saved: saved.clone(),
            events: VecDeque::new(),
            worker: Worker::new(ctx),
            state: State::default(),
            values: saved.values.clone(),
            entries: saved.entries,
            waiting: 0,
            problem: None,
            editor: Editor::default(),
            preview: None,
            previewed: String::new(),
            menu: None,
            recalled: None,
            mode: saved.mode,
            keypad: !saved.hide_keypad,
            night: saved.night,
            reference: saved.reference,
            panel: SidePanel::new(saved.reference && saved.mode == Mode::Advanced, saved.widened, saved.reference_width),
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
        // Anything still being worked out would only come back afterwards.
        self.worker.reset();
        self.waiting = 0;
        self.send(Request::Restore(values));
    }

    fn send(&mut self, request: Request) {
        self.waiting += 1;
        self.worker.send(request);
    }

    fn input(&self) -> &str {
        &self.editor.text
    }

    /// What the current input would give, once that has been worked out.
    fn preview(&self) -> Option<&Preview> {
        self.preview.as_ref().filter(|p| p.text == self.editor.text)
    }

    fn enter(&mut self, text: String) {
        if text.trim().is_empty() {
            return;
        }
        self.send(Request::Enter(text.clone()));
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
                Answer::Preview(preview) => self.preview = Some(preview),
                Answer::Values(values) => {
                    if let Some(menu) = &mut self.menu {
                        menu.values = values;
                    }
                }
                Answer::Recovered => {}
            }
        }
        if self.previewed != self.editor.text {
            self.previewed = self.editor.text.clone();
            if !self.editor.text.trim().is_empty() {
                self.worker.preview(self.values.clone(), self.editor.text.clone());
            }
        }
    }

    fn act(&mut self, ctx: &Context, action: Action) {
        match action {
            Action::Copy(text) => {
                self.copied = Some((text.clone(), ctx.input(|i| i.time)));
                ctx.copy_text(text);
            }
            Action::Insert(text) => self.editor.insert_value(ctx, &text),
            Action::Edit(text) => self.editor.replace(ctx, text),
        }
    }

    /// Works out what has been typed, if it is all there.
    fn submit(&mut self, ctx: &Context) {
        if !self.editor.go_to_blank(ctx, true) {
            let text = std::mem::take(&mut self.editor.text);
            self.enter(text);
        }
    }

    fn press(&mut self, ctx: &Context, press: Press) {
        match press {
            Press::Type(insert) => self.editor.insert(ctx, insert),
            Press::Delete => self.editor.delete(ctx),
            Press::Clear => self.editor.replace(ctx, String::new()),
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
            Press::Decimal => self.send(Request::ToggleDecimal),
        }
        ctx.memory_mut(|m| m.request_focus(input_id()));
    }

    /// What is being typed without any name for it, or else the last answer.
    fn to_store(&self) -> Option<&str> {
        let text = self.input();
        let text = text.split_once('=').map_or(text, |(_, value)| value).trim();
        if text.is_empty() { self.state.has_answer.then_some(ANSWER) } else { Some(text) }
    }

    /// What the menu has to choose from, unless it is one that offers every unit.
    fn offer(&self, menu: &Menu) -> Option<Offer> {
        let offer = |title: &str, choices, otherwise| Offer { title: title.into(), choices, otherwise, new_name: false };
        Some(match menu.kind {
            menu::Kind::Unit | menu::Kind::Per => return None,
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
                    let otherwise = "Nothing is stored yet.\nShift-click or right-click to store something.";
                    return Some(offer("Use a stored value", choices, otherwise));
                }
                if self.editor.text.contains(BLANK) {
                    return Some(offer("", vec![], "Fill in each □ first"));
                }
                let Some(text) = self.to_store() else {
                    return Some(offer("", vec![], "There is nothing to store yet"));
                };
                let free =
                    ["x", "y", "z"].into_iter().filter(|n| !names.iter().any(|name| name == n) && engine::check_name(n).is_ok());
                choices.extend(free.map(|name| choice(name, "new".into())));
                Offer { new_name: true, ..offer(&format!("Store {text} as"), choices, "") }
            }
        })
    }

    /// The units that the input, or if there is none the last answer, can be converted to.
    fn targets(&self) -> Result<&[String], &'static str> {
        let units =
            if self.input().trim().is_empty() { &self.state.conversions } else { &self.preview().ok_or("Working…")?.units };
        if units.is_empty() { Err("Finish the calculation first, to see\nwhat it can be converted to") } else { Ok(units) }
    }

    fn show_menu(&mut self, ctx: &Context) {
        let Some(mut menu) = self.menu.take() else { return };
        let offer = self.offer(&menu);
        match menu.show(ctx, offer.as_ref()) {
            Outcome::Open => {
                self.menu = Some(menu);
                return;
            }
            Outcome::Closed => {}
            Outcome::Chose(text) => match menu.kind {
                menu::Kind::Unit => self.editor.insert(ctx, Insert::Unit(&text)),
                menu::Kind::Per => self.editor.insert(ctx, Insert::Per(&text)),
                menu::Kind::Convert => self.convert(ctx, &text),
                menu::Kind::Recall => self.editor.insert(ctx, Insert::Text(&text)),
                menu::Kind::Store => self.store(&text),
            },
        }
        ctx.memory_mut(|m| m.request_focus(input_id()));
    }

    fn store(&mut self, name: &str) {
        if let Some(text) = self.to_store() {
            let text = format!("{name} = {text}");
            self.editor.text.clear();
            self.enter(text);
        }
    }

    /// Adds a conversion to the input, in place of any it ends with.
    fn convert(&mut self, ctx: &Context, unit: &str) {
        let units = self.targets().unwrap_or_default();
        let text = self.editor.text.trim();
        let text = match text.rsplit_once(" to ") {
            Some((value, old)) if units.iter().any(|u| u == old.trim()) => value,
            _ if text.is_empty() => ANSWER,
            _ => text,
        };
        let text = format!("{} to {unit}", text.trim_end());
        self.editor.replace(ctx, text);
    }

    /// Goes back or forwards through what was entered before.
    fn recall(&mut self, ctx: &Context, back: bool) {
        // Once that has been changed, it is something new.
        let recalled = self.recalled.take().filter(|r| r.shown == self.editor.text);
        let (at, typed) = recalled.map_or((self.entries.len(), None), |r| (r.at, Some(r.typed)));
        if typed.is_none() && !back {
            return;
        }
        let at = if back { at.saturating_sub(1) } else { at + 1 };
        let typed = typed.unwrap_or_else(|| self.editor.text.clone());
        let Some(entry) = self.entries.get(at) else { return self.editor.replace(ctx, typed) };
        let shown = entry.input.clone();
        self.recalled = Some(Recalled { at, typed, shown: shown.clone() });
        self.editor.replace(ctx, shown);
    }

    /// The keys that do something other than type, taken before the input can use them.
    fn shortcuts(&mut self, ctx: &Context) {
        // Any menu goes before the input does.
        if (self.menu.is_some() || Popup::is_any_open(ctx)) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.menu = None;
            Popup::close_all(ctx);
        }
        if !ctx.memory(|m| m.has_focus(input_id())) {
            return;
        }
        let pressed = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        if self.editor.text.contains(BLANK) {
            for (modifiers, forwards) in [(Modifiers::SHIFT, false), (Modifiers::NONE, true)] {
                if pressed(modifiers, Key::Tab) {
                    self.editor.go_to_blank(ctx, forwards);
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
            if ctx.input(|i| i.key_pressed(key) && i.modifiers.is_none()) && self.editor.delete_item(ctx, forwards) {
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
            self.editor.replace(ctx, String::new());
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
            let panel = Panel::right("reference").default_size(panel::DEFAULT_WIDTH).show(ui, |ui| self.reference(ui));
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
            ui.menu_button("Clear", |ui| {
                if ui.button("History").clicked() {
                    self.clear(true);
                }
                if ui.button("History and stored values").clicked() {
                    self.clear(false);
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.menu_button("View", |ui| {
                    ui.checkbox(&mut self.keypad, "Keypad");
                    ui.checkbox(&mut self.night, "Dark display");
                });
                if self.waiting > 0 {
                    if ui.button("Stop").on_hover_text("Give up on this calculation").clicked() {
                        self.worker.stop();
                    }
                    ui.spinner();
                }
                let now = ui.input(|i| i.time);
                self.copied.take_if(|(_, at)| now - *at > COPIED_FOR);
                if let Some((text, at)) = &self.copied {
                    ui.add(Label::new(RichText::new(format!("Copied {text}")).small().weak()).truncate());
                    ui.ctx().request_repaint_after(Duration::from_secs_f64((at + COPIED_FOR + 0.1 - now).max(0.0)));
                }
            });
        });
        ui.add_space(4.0);
    }

    fn history(&mut self, ui: &mut Ui) {
        if self.entries.is_empty() {
            let examples = match self.mode {
                Mode::Simple => "Type a calculation, such as\n12.50 * 4 + 3".to_string(),
                Mode::Advanced => {
                    let hold = if platform::is_touched() { "Hold a key down" } else { "Right-click a key, or hold Shift," };
                    let examples = "sqrt(8) + 1/2\n60 mph * 30 min to km\n20 °C to °F";
                    format!("Type a calculation, such as\n{examples}\n\n{hold}\nto do what is written above it")
                }
            };
            ui.centered_and_justified(|ui| ui.weak(examples));
            return;
        }
        let largest = if self.mode == Mode::Simple { 32.0 } else { 23.0 };
        if let Some(action) = history::show(ui, &self.entries, largest) {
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
                    ui.allocate_ui_with_layout(Vec2::new(LABEL_WIDTH, 18.0), left, |ui| {
                        ui.set_min_width(LABEL_WIDTH);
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
                    if typeset::show(ui, &view.layout, &view.text, style).clicked() {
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
        let room = ui.ctx().content_rect().height() - keys - DISPLAY_HEIGHT;
        if self.mode == Mode::Advanced && !self.state.views.is_empty() && room > 40.0 {
            ui.separator();
            self.choices(ui, room.min(190.0));
            ui.separator();
        }
        // Always as tall as a fraction, so that the input doesn't move while typing.
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), PREVIEW_HEIGHT), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_height(PREVIEW_HEIGHT);
            if let Some(result) = self.preview().and_then(|p| p.result.as_ref()) {
                let layout = engine::Layout::Row(vec![engine::Layout::Text("= ".into()), result.layout.clone()]);
                let color = ui.visuals().weak_text_color();
                typeset::show(
                    ui,
                    &layout,
                    &format!("= {}", result.text),
                    Style { size: 14.0, color, selected: false, one_line: true },
                );
            }
        });
        self.editor.show(ui, if self.mode == Mode::Simple { 24.0 } else { 18.0 });
    }

    fn keys(&mut self, ui: &mut Ui) {
        let window = ui.ctx().content_rect().height();
        if let Some(press) = keypad::show(ui, self.mode, window) {
            self.press(&ui.ctx().clone(), press);
        }
        ui.add_space(6.0);
    }

    fn reference(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        reference::show(ui, &mut self.search, |insert| self.editor.insert(&ctx, insert));
    }

    /// Adds to what is saved now, which another window may have changed.
    fn save_over(&mut self, storage: &mut dyn eframe::Storage, stored: Option<Saved>) {
        let ours = self.saved();
        let all = match stored {
            Some(stored) => ours.clone().merge(&self.last_saved, stored),
            None => ours.clone(),
        };
        eframe::set_value(storage, SAVED, &all);
        self.last_saved = ours;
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
fn click_away() -> Vec<Event> {
    let pos = eframe::egui::pos2(-1000.0, -1000.0);
    let button =
        |pressed| Event::PointerButton { pos, button: eframe::egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    vec![Event::PointerMoved(pos), button(true), button(false), Event::PointerGone]
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        if platform::clicked_away() {
            input.events.extend(click_away());
        }
        // Whatever is being typed stays there.
        platform::examples().into_iter().for_each(|text| self.enter(text));
        self.events.extend(input.events.drain(..));
        input.events = take_events(&mut self.events);
        if !self.events.is_empty() {
            ctx.request_repaint();
        }
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let shown = self.panel.shown;
        self.draw(ui);
        if self.panel.shown && !shown {
            platform::keep_on_screen(frame);
        }
        // The keypad is enough for the input, but nothing else can be typed with it.
        let elsewhere = ui.memory(|m| m.focused().is_some_and(|id| id != input_id()));
        platform::allow_keyboard(!self.keypad || elsewhere);
    }

    /// Called every so often as well as on closing.
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        let stored = platform::saved(storage, SAVED);
        self.save_over(storage, stored);
    }
}
