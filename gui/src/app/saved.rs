//! What is kept while the window is closed.

use super::history::Entry;
use crate::keypad::Mode;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The most calculations kept, as all of them are drawn each time.
pub const MAX_ENTRIES: usize = 500;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub entries: Vec<Entry>,
    /// Stored values, as the engine writes them.
    pub values: String,
    pub mode: Mode,
    pub hide_keypad: bool,
    /// Whether the display is light on dark.
    pub night: bool,
    pub reference: bool,
    /// Whether the window was made wider for the reference panel, and how wide that is.
    pub widened: bool,
    pub reference_width: f32,
}

/// Each stored value as it is written, by its name.
fn lines(values: &str) -> BTreeMap<&str, &str> {
    engine::saved_names(values).zip(values.lines()).collect()
}

impl Saved {
    /// Adds what another window has saved, given what this one had when it last saved. If both
    /// have changed something, it stays as it is here. A value that is missing there is kept,
    /// as it might only not have been written yet.
    pub fn merge(mut self, before: &Saved, stored: Saved) -> Saved {
        let same = |a: &Entry, b: &Entry| a.at == b.at && a.input == b.input;
        let known = |e: &Entry| before.entries.iter().chain(&self.entries).any(|x| same(x, e));
        let new: Vec<Entry> = stored.entries.into_iter().filter(|e| !known(e)).collect();
        if !new.is_empty() {
            self.entries.extend(new);
            self.entries.sort_by(|a, b| a.at.total_cmp(&b.at));
            self.entries.drain(..self.entries.len().saturating_sub(MAX_ENTRIES));
        }
        let (old, ours, theirs) = (lines(&before.values), lines(&self.values), lines(&stored.values));
        let names: BTreeSet<&str> = ours.keys().chain(theirs.keys()).copied().collect();
        let line = |name| match (ours.get(name), theirs.get(name)) {
            (mine, Some(line)) if old.get(name) == mine => Some(line),
            (mine, _) => mine,
        };
        self.values = names.into_iter().filter_map(line).map(|line| format!("{line}\n")).collect();
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(entries: &[(f64, &str)], values: &str) -> Saved {
        let entry = |(at, input): &(f64, &str)| Entry { at: *at, ..Entry::new(input.to_string()) };
        Saved { entries: entries.iter().map(entry).collect(), values: values.into(), ..Saved::default() }
    }

    #[test]
    fn two_windows_keep_what_both_do() {
        let before = saved(&[(1.0, "1"), (2.0, "2")], "x\t1\ny\t1\nz\t1\n");
        // This one has forgotten the first calculation and z, and the other has changed y.
        let ours = saved(&[(2.0, "2"), (5.0, "5")], "a\t1\nx\t2\ny\t1\n");
        let theirs = saved(&[(1.0, "1"), (2.0, "2"), (4.0, "4")], "b\t1\nx\t3\ny\t2\nz\t1\n");
        let both = ours.clone().merge(&before, theirs);
        assert_eq!(both.entries.iter().map(|e| e.input.as_str()).collect::<Vec<_>>(), ["2", "4", "5"]);
        assert_eq!(both.values, "a\t1\nb\t1\nx\t2\ny\t2\n");
        // Nothing changes by saving it again.
        let again = ours.clone().merge(&ours, both.clone());
        assert_eq!((again.values, again.entries.len()), (both.values, 3));
    }

    #[test]
    fn clearing_is_not_undone() {
        let before = saved(&[(0.0, "1")], "x\t1\n");
        let both = saved(&[], "").merge(&before, before.clone());
        assert!(both.entries.is_empty() && both.values.is_empty());
    }
}
