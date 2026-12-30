//! Past calculations.

use crate::platform;
use crate::typeset::{self, Style};
use crate::worker::{Request, State};
use eframe::egui::{Button, ComboBox, Label, RichText, ScrollArea, TextStyle, Ui, Vec2};
use engine::Layout;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// The sizes of the text, other than for the last result.
const CALCULATION: f32 = 14.0;
const RESULT: f32 = 17.0;

/// A calculation that has been entered.
#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub input: String,
    /// `None` until it has been worked out.
    pub result: Option<Result<String, String>>,
    /// How to draw the result. History from before this was kept doesn't have it.
    #[serde(default)]
    pub layout: Option<Layout>,
    /// What to type to get the result back, and its decimal. Empty if there is nothing.
    #[serde(default)]
    pub exact: String,
    #[serde(default)]
    pub decimal: String,
    /// When it was entered, in milliseconds since 1970.
    #[serde(default)]
    pub at: f64,
}

impl Entry {
    pub fn new(input: String) -> Entry {
        Entry { input, result: None, layout: None, exact: String::new(), decimal: String::new(), at: platform::now() }
    }

    /// The exact result, as something to type.
    pub fn copy(&self) -> Option<String> {
        // History from before this was kept has only what was shown.
        let shown = self.result.as_ref().and_then(|r| r.as_ref().ok()).filter(|t| !t.contains(['…', '≈']));
        Some(&self.exact).filter(|x| !x.is_empty()).or(shown).cloned()
    }

    /// Takes on what the session is showing.
    pub fn show(&mut self, state: &State) {
        let Some(view) = state.shown() else { return };
        self.result = Some(Ok(view.text.clone()));
        self.layout = Some(view.layout.clone());
        // The form shown, or the simplest if that one has been cut short.
        let exact = Some(view).filter(|v| v.exact).or(state.views.iter().find(|v| v.exact));
        self.exact = exact.map_or(String::new(), |v| v.input.clone());
        self.decimal = state.decimal.clone().unwrap_or_default();
    }
}

/// What was chosen from the menu of a calculation or an answer.
pub enum Action {
    Copy(String),
    /// Puts it in the input, with whatever is there already.
    Insert(String),
    /// Puts it in place of the input.
    Edit(String),
    /// Shows the last answer differently.
    Change(Request),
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

/// Whether a result says only what was typed.
pub fn is_same(typed: &str, result: &str, layout: Option<&Layout>) -> bool {
    let typed = typed.trim();
    let letters = |text: &str| text.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    letters(typed) == letters(result) || layout.is_some_and(|l| *l == Layout::read(typed))
}

/// Ways to change how the last answer is shown.
fn choices(ui: &mut Ui, state: &State) -> Option<Request> {
    let mut request = None;
    let cut_short = state.shown().is_some_and(|v| !v.exact);
    if state.units.len() < 2 && state.views.len() < 2 && !cut_short {
        return None;
    }
    ui.horizontal_wrapped(|ui| {
        let style = ui.style_mut();
        style.override_text_style = Some(TextStyle::Small);
        style.spacing.button_padding = Vec2::new(6.0, 1.0);
        style.spacing.item_spacing = Vec2::new(3.0, 3.0);
        // Fingers need more to aim at.
        style.spacing.interact_size.y = if platform::is_touched() { 26.0 } else { 18.0 };
        if state.units.len() > 1 {
            let name = |unit: &str| if unit.is_empty() { "no unit".to_string() } else { unit.to_string() };
            let combo = ComboBox::from_id_salt("unit").width(0.0).selected_text(name(&state.units[state.unit]));
            combo.show_ui(ui, |ui| {
                for (i, unit) in state.units.iter().enumerate() {
                    if ui.selectable_label(i == state.unit, name(unit)).clicked() {
                        request = Some(Request::Unit(i));
                    }
                }
            });
        }
        if state.views.len() > 1 {
            for (i, view) in state.views.iter().enumerate() {
                let label = ui.selectable_label(i == state.form, &view.label);
                let label = if i == state.form { label } else { label.on_hover_text(&view.text) };
                if label.clicked() {
                    request = Some(Request::Form(i));
                }
            }
        }
        if cut_short && ui.add(Button::new("More digits")).on_hover_text("Alt+M").clicked() {
            request = Some(Request::MoreDigits);
        }
    });
    request
}

/// Draws them, the last one with its result this large and ways to change it from `state`.
pub fn show(ui: &mut Ui, entries: &[Entry], largest: f32, state: Option<&State>) -> Option<Action> {
    let mut action = None;
    ScrollArea::vertical().auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
        let last = entries.len() - 1;
        for (i, entry) in entries.iter().enumerate() {
            let (weak, strong) = (ui.visuals().weak_text_color(), ui.visuals().strong_text_color());
            let style = |size, color| Style { size, color, selected: false, one_line: false };
            let menu = |ui: &mut Ui| entry_menu(ui, entry);
            let value = entry.input.split_once('=').map_or(&*entry.input, |(_, value)| value);
            // What was typed is enough if the result is no different.
            let same = matches!(&entry.result, Some(Ok(text)) if is_same(value, text, entry.layout.as_ref()));
            if !same {
                let input = typeset::show(ui, &Layout::read(&entry.input), &entry.input, style(CALCULATION, weak));
                input.context_menu(|ui| action = menu(ui).or(action.take()));
                if input.on_hover_text("Click to edit, right-click for more").clicked() {
                    action = Some(Action::Edit(entry.input.clone()));
                }
            }
            let size = if i == last { largest } else { RESULT };
            match &entry.result {
                None => {
                    ui.weak("Working…");
                }
                Some(Err(e)) => {
                    ui.add(Label::new(RichText::new(e).color(ui.visuals().error_fg_color)).wrap());
                }
                Some(Ok(text)) => {
                    let text = if same { &entry.input } else { text };
                    let layout = entry.layout.as_ref().filter(|_| !same);
                    let layout = layout.map_or_else(|| Cow::Owned(Layout::read(text)), Cow::Borrowed);
                    let result = typeset::show(ui, &layout, text, style(size, strong));
                    result.context_menu(|ui| action = menu(ui).or(action.take()));
                    if result.on_hover_text("Click to copy, right-click for more").clicked() {
                        action = entry.copy().map(Action::Copy);
                    }
                    // It is about the answer before while there is another being worked out.
                    let state =
                        state.filter(|s| i == last && s.shown().is_some_and(|v| entry.result == Some(Ok(v.text.clone()))));
                    if let Some(request) = state.and_then(|s| choices(ui, s)) {
                        action = Some(Action::Change(request));
                    }
                }
            }
            if i < last {
                ui.separator();
            }
        }
    });
    action
}
