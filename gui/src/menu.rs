//! What pops up from the keys that need something chosen: a unit, or the name of a stored value.

use crate::keypad;
use engine::units::Group;
use std::sync::OnceLock;
use eframe::egui::{
    Button, Context, Id, Key, Label, LayerId, Popup, PopupCloseBehavior, RectAlign, RichText, ScrollArea, TextEdit, Ui, vec2,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// A unit for what is being typed.
    Unit,
    /// A unit to divide what is being typed by.
    Per,
    /// A unit to convert what is being typed to.
    Convert,
    /// A stored value to use.
    Recall,
    /// A name to store something as.
    Store,
}

impl Kind {
    /// What is written on the key that it comes from.
    fn key(self) -> &'static str {
        match self {
            Kind::Unit | Kind::Per => "unit",
            Kind::Convert => "to",
            Kind::Recall | Kind::Store => "x",
        }
    }
}

pub struct Menu {
    pub kind: Kind,
    /// The frame it was opened in, when the click that opened it isn't one to close it.
    opened: u64,
    /// A new name being typed, or what to look for.
    name: String,
    focused: bool,
    /// The text of each stored value, once that has been worked out.
    pub values: Vec<(String, String)>,
}

/// One thing to choose.
pub struct Choice {
    pub text: String,
    pub about: String,
}

impl Choice {
    pub fn unit(symbol: &str) -> Choice {
        Choice { text: symbol.into(), about: engine::units::describe(symbol).unwrap_or_default() }
    }
}

/// What there is to choose from.
pub struct Offer {
    pub title: String,
    pub choices: Vec<Choice>,
    /// Shown if there are no choices.
    pub otherwise: &'static str,
    /// Whether another name can be typed.
    pub new_name: bool,
}

pub enum Outcome {
    Open,
    Closed,
    Chose(usize),
    Named(String),
    Unit(String),
}

/// Why a value can't be stored under this name, if it can't.
fn problem(name: &str) -> Option<String> {
    match engine::assignment(&format!("{name} = 0")) {
        Some(Err(e)) => Some(e.to_string()),
        _ => None,
    }
}

/// How to divide by a unit.
pub fn per(unit: &str) -> String {
    if unit.contains(['/', '·']) { format!("/({unit})") } else { format!("/{unit}") }
}

/// The units that can be divided by, which readings such as those in °C can't be.
fn divisors() -> &'static [String] {
    static UNITS: OnceLock<Vec<String>> = OnceLock::new();
    UNITS.get_or_init(|| {
        let units = engine::units::groups().into_iter().flat_map(|g| g.units);
        units.filter(|u| engine::evaluate(&format!("1{}", per(u)), &Default::default()).is_ok()).collect()
    })
}

/// Those with a symbol, a name or a use like this, with an exact symbol first.
pub fn find_units(search: &str, dividing: bool) -> Vec<Group> {
    let search = search.trim();
    let lower = search.to_lowercase();
    let mut groups = engine::units::groups();
    for group in &mut groups {
        if dividing {
            group.units.retain(|u| divisors().contains(u));
        }
        if !group.measures.contains(&lower) {
            let name = |unit: &str| engine::units::describe(unit).unwrap_or_default().to_lowercase();
            group.units.retain(|u| u.to_lowercase().contains(&lower) || name(u).contains(&lower));
        }
        // Those that are written like this, then those that start like it.
        group.units.sort_by_key(|u| (u != search, !lower.is_empty() && !u.to_lowercase().starts_with(&lower)));
    }
    groups.retain(|g| !g.units.is_empty());
    groups.sort_by_key(|g| g.units[0] != search);
    groups
}

impl Menu {
    pub fn new(ctx: &Context, kind: Kind) -> Menu {
        Menu { kind, opened: ctx.cumulative_frame_nr(), name: String::new(), focused: false, values: vec![] }
    }

    pub fn show(&mut self, ctx: &Context, offer: &Offer) -> Outcome {
        if ctx.cumulative_frame_nr() <= self.opened {
            ctx.request_repaint();
            return Outcome::Open;
        }
        let Some(key) = ctx.read_response(keypad::key_id(self.kind.key())) else { return Outcome::Closed };
        let mut open = true;
        let mut outcome = Outcome::Open;
        let popup = Popup::new(Id::unique("menu"), ctx.clone(), key.rect, LayerId::background())
            .open_bool(&mut open)
            .align(RectAlign::BOTTOM_START)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .gap(4.0);
        popup.show(|ui| {
            ui.set_min_width(150.0);
            ui.set_max_width(280.0);
            match self.kind {
                Kind::Unit | Kind::Per => self.units(ui, &mut outcome),
                _ => self.contents(ui, offer, &mut outcome),
            }
        });
        if open || !matches!(outcome, Outcome::Open) { outcome } else { Outcome::Closed }
    }

    /// Every unit, by what it measures.
    fn units(&mut self, ui: &mut Ui, outcome: &mut Outcome) {
        ui.set_width(280.0);
        let per = self.kind == Kind::Per;
        let hint = if per { "Divide by a unit" } else { "Search units" };
        let search = ui.add(TextEdit::singleline(&mut self.name).hint_text(hint).desired_width(f32::INFINITY));
        let entered = search.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        // Ready to be typed in as soon as it opens.
        if !std::mem::replace(&mut self.focused, true) {
            search.request_focus();
        }
        let groups = find_units(&self.name, per);
        if entered && let Some(first) = groups.first().and_then(|g| g.units.first()) {
            *outcome = Outcome::Unit(first.clone());
        }
        if groups.is_empty() {
            ui.label("There is no unit like that");
        }
        ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
            for group in groups {
                let mut heading = group.measures.to_string();
                heading[..1].make_ascii_uppercase();
                ui.label(RichText::new(heading).small().weak());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    for unit in group.units {
                        let button = ui.add(Button::new(RichText::new(&unit).monospace()));
                        let button = match engine::units::describe(&unit) {
                            Some(name) => button.on_hover_text(name),
                            None => button,
                        };
                        if button.clicked() {
                            *outcome = Outcome::Unit(unit);
                        }
                    }
                });
            }
        });
    }

    fn contents(&mut self, ui: &mut Ui, offer: &Offer, outcome: &mut Outcome) {
        if !offer.title.is_empty() {
            ui.add(Label::new(RichText::new(&offer.title).small().weak()).truncate());
        }
        if offer.choices.is_empty() && !offer.otherwise.is_empty() {
            ui.label(offer.otherwise);
        }
        ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
            for (i, choice) in offer.choices.iter().enumerate() {
                let about = RichText::new(&choice.about).small().weak();
                let text = RichText::new(&choice.text).monospace();
                let button = Button::selectable(false, text).right_text(about).truncate();
                let response = ui.add_sized(vec2(ui.available_width(), 22.0), button);
                if response.clicked() {
                    *outcome = Outcome::Chose(i);
                }
            }
        });
        if !offer.new_name {
            return;
        }
        ui.horizontal(|ui| {
            let field = TextEdit::singleline(&mut self.name).hint_text("Another name").desired_width(120.0);
            let field = ui.add(field);
            let name = self.name.trim();
            let good = !name.is_empty() && problem(name).is_none();
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if (ui.add_enabled(good, Button::new("Store")).clicked() || entered) && good {
                *outcome = Outcome::Named(name.into());
            }
        });
        if let Some(problem) = Some(self.name.trim()).filter(|n| !n.is_empty()).and_then(problem) {
            ui.add(Label::new(RichText::new(problem).small().color(ui.visuals().error_fg_color)).wrap());
        }
    }
}
