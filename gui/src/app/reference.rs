//! A list of everything that can be used by name.

use crate::items::Insert;
use eframe::egui::{Button, CollapsingHeader, FontId, Label, RichText, ScrollArea, TextEdit, Ui};
use engine::functions::{CONSTANTS, FUNCTIONS};
use engine::units::UNITS;

struct Item {
    name: &'static str,
    about: &'static str,
    types: Types,
}

enum Types {
    Text(String),
    /// The name, which is a unit.
    Unit,
}

impl Item {
    fn text(name: &'static str, about: &'static str, text: String) -> Item {
        Item { name, about, types: Types::Text(text) }
    }

    fn insert(&self) -> Insert<'_> {
        match &self.types {
            Types::Text(text) => Insert::Text(text),
            Types::Unit => Insert::Unit(self.name),
        }
    }
}

/// Draws the list, and calls `choose` with whichever is clicked.
pub fn show(ui: &mut Ui, search: &mut String, choose: impl FnOnce(Insert)) {
    let mut chosen = None;
    ui.add_space(6.0);
    ui.add(TextEdit::singleline(search).hint_text("Search").desired_width(f32::INFINITY));
    let wanted = search.to_lowercase();
    let found = |texts: &[&str]| texts.iter().any(|t| t.to_lowercase().contains(&wanted));
    let functions = FUNCTIONS
        .iter()
        .filter(|f| found(&[f.usage, f.about]) || found(f.aliases))
        .map(|f| Item::text(f.usage, f.about, format!("{}({})", f.name, vec!["□"; f.arguments.0].join(", "))));
    let constants = CONSTANTS
        .iter()
        .filter(|c| found(&[c.name, c.about]) || found(c.aliases))
        .map(|c| Item::text(c.name, c.about, c.name.into()));
    let units = UNITS.iter().filter(|u| found(&[u.symbol, u.name]) || found(u.aliases)).map(|u| Item {
        name: u.symbol,
        about: u.name,
        types: Types::Unit,
    });
    let sections: [(&str, Vec<Item>); 3] =
        [("Functions", functions.collect()), ("Constants", constants.collect()), ("Units", units.collect())];
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        for (heading, rows) in &sections {
            if rows.is_empty() {
                continue;
            }
            // A search opens every section with something in it.
            let open = (!wanted.is_empty()).then_some(true);
            CollapsingHeader::new(*heading).default_open(true).open(open).show(ui, |ui| {
                for item in rows {
                    let row = ui.add(Button::new(RichText::new(item.name).font(FontId::monospace(13.0))).frame(false));
                    if row.clicked() {
                        chosen = Some(item.insert());
                    }
                    ui.add(Label::new(RichText::new(item.about).small().weak()).wrap());
                }
            });
        }
    });
    if let Some(insert) = chosen {
        choose(insert);
    }
}
