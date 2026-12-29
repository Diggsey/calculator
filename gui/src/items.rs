//! Treats what is typed as items rather than characters, so that `floor(` is one step for the
//! cursor and is deleted at once. Positions are in characters.

use engine::edit::{Kind, divided, is_single, pieces};
use engine::units;
use std::ops::Range;

/// Stands for something that hasn't been typed yet.
pub const BLANK: char = '□';

/// Something to type. How it is written depends on what is around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Insert<'a> {
    /// Each `□` is something to fill in. Something selected goes in the first.
    Text(&'a str),
    /// Goes after a value, such as `!`.
    After(&'a str),
    /// Makes a value the power of this, such as `10^`.
    Raise(&'a str),
    /// ×10 to a power, straight after a number.
    Exponent,
    /// A unit for a value.
    Unit(&'a str),
    /// A unit to divide a value by.
    Per(&'a str),
}

/// The next blank after a position, or the one before it, going around from the end.
pub fn next_blank(text: &str, at: usize, forwards: bool) -> Option<usize> {
    let blanks: Vec<usize> = text.chars().enumerate().filter(|x| x.1 == BLANK).map(|x| x.0).collect();
    if forwards {
        blanks.iter().find(|i| **i > at).or(blanks.first()).copied()
    } else {
        blanks.iter().rfind(|i| **i < at).or(blanks.last()).copied()
    }
}

/// Deletes back from a blank: all of what it belongs to if that has nothing else in it, or
/// otherwise just as far as what is before it. Returns the text and the cursor.
pub fn remove_blank(text: &str, at: usize) -> Option<(String, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let before: String = chars[..at].iter().collect();
    if let Some(item) = beside(text, at, false).filter(|_| before.ends_with('(')) {
        let after = remove(text, item.clone());
        return Some((after, item.start));
    }
    if before.ends_with('^') {
        // All of 10^, but not the end of 210^ or 3.10^.
        let ten = before.strip_suffix("10^").is_some_and(|x| !x.ends_with(|c: char| c.is_ascii_digit() || c == '.'));
        let start = if ten { at - 3 } else { at - 1 };
        return Some((chars[..start].iter().chain(&chars[at + 1..]).collect(), start));
    }
    before.ends_with(", ").then(|| (text.into(), at - 2))
}

/// Everything of more than one character that is a single item.
fn items(text: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = vec![];
    let pieces = pieces(text);
    let mut start = 0;
    for (i, piece) in pieces.iter().enumerate() {
        let end = start + piece.text.chars().count();
        let next = pieces.get(i + 1).map_or("", |p| p.text);
        let space_before = i > 0 && pieces[i - 1].text.ends_with(' ');
        let item = match piece.kind {
            Kind::Symbol if piece.text == "," && next.starts_with(' ') => start..end + 1,
            _ if ["+", "-", "*", "/", "=", "to", "mod"].contains(&piece.text) && space_before && next.starts_with(' ') => {
                start - 1..end + 1
            }
            Kind::Function if next == "(" => start..end + 1,
            // With the space before it, unless that goes with an operator.
            Kind::Unit if space_before && out.last().is_none_or(|x| x.end < start) => start - 1..end,
            Kind::Unit | Kind::Constant => start..end,
            _ => start..start,
        };
        if item.len() > 1 {
            out.push(item);
        }
        start = end;
    }
    out
}

/// The item that ends at the cursor, or starts there if `forwards`.
pub fn beside(text: &str, at: usize, forwards: bool) -> Option<Range<usize>> {
    items(text).into_iter().find(|x| if forwards { x.start == at } else { x.end == at })
}

/// Where the cursor should go instead of the middle of an item: on past it if it was moving
/// from `before`, or else to the nearest end.
pub fn snap(text: &str, at: usize, before: Option<usize>) -> usize {
    let Some(item) = items(text).into_iter().find(|x| x.start < at && at < x.end) else { return at };
    let right = match before {
        Some(before) => before < at,
        None => at - item.start >= item.end - at,
    };
    if right { item.end } else { item.start }
}

/// Takes out an item. The other bracket of a function goes too, and so do any commas and
/// blanks if there is nothing else inside.
pub fn remove(text: &str, item: Range<usize>) -> String {
    let mut chars: Vec<char> = text.chars().collect();
    let mut end = item.end;
    if chars[item.end - 1] == '(' {
        let mut depth = 1;
        let close = chars[item.end..].iter().position(|c| {
            depth += (*c == '(') as i32 - (*c == ')') as i32;
            depth == 0
        });
        if let Some(close) = close.map(|n| item.end + n) {
            if chars[item.end..close].iter().all(|c| ", ".contains(*c) || *c == BLANK) {
                end = close + 1;
            } else {
                chars.remove(close);
            }
        }
    }
    chars.drain(item.start..end);
    chars.into_iter().collect()
}

#[derive(PartialEq)]
enum End {
    Number,
    /// Waiting for a power of ten.
    Exponent,
    Name,
    Raised,
    Other,
}

fn end(text: &str) -> End {
    match &pieces(text)[..] {
        [.., number, last] if number.kind == Kind::Number && last.text == "E" => End::Exponent,
        [.., last] => match last.kind {
            Kind::Number => End::Number,
            Kind::Raised => End::Raised,
            // Nothing after ° would be read as more of it.
            Kind::Function | Kind::Constant | Kind::Unit | Kind::Name if last.text != "°" => End::Name,
            _ => End::Other,
        },
        [] => End::Other,
    }
}

/// What to put between two things so that they stay apart.
fn between(left: &str, right: &str) -> &'static str {
    let Some(first) = right.chars().next() else { return "" };
    let word = first == '.' || !matches!(pieces(right)[0].kind, Kind::Space | Kind::Raised | Kind::Symbol) && first != '°';
    match end(left) {
        End::Name if word => " ",
        // 2e and then 3 would be 2000.
        End::Number if matches!(first, 'e' | 'E') => " ",
        _ => "",
    }
}

/// What to have the engine look at, as it doesn't know about blanks. It is just as long.
fn filled(text: &str) -> String {
    text.replace(BLANK, "1")
}

/// Multiplies by a unit when what is there already is divided by one, so that adding m to 60/s
/// makes 60 m/s and not 60/(s m). A 1 that is only there to be divided goes, if it is `implied`.
pub fn multiply(before: &str, insert: Insert, implied: bool) -> Option<String> {
    let Insert::Unit(unit) = insert else { return None };
    let (value, units, is_whole) = {
        let filled = filled(before);
        let found = divided(&filled)?;
        let at = |n: usize| before.char_indices().nth(n).map_or(before.len(), |(i, _)| i);
        let start = found.value.chars().count();
        let end = start + found.units.chars().count();
        (&before[..at(start)], &before[at(start)..at(end)], found.is_whole)
    };
    if let Some(rest) = value.strip_suffix('1').filter(|_| implied) {
        return Some(format!("{rest}{}{units}", typed(rest, insert, "")));
    }
    if !is_whole {
        return Some(format!("{value}{units} *{}", units::typed(unit)));
    }
    Some(format!("{value}{}{units}", typed(value, insert, "")))
}

/// What to type, so that it is an item of its own wherever the cursor is.
pub fn typed(before: &str, insert: Insert, after: &str) -> String {
    let left = end(before);
    let text = match insert {
        Insert::Exponent if left == End::Number => return "E".into(),
        Insert::Exponent => "10^".into(),
        // The sign of the power.
        Insert::Text(" - ") if left == End::Exponent => return "-".into(),
        Insert::Text(" + ") if left == End::Exponent => return "+".into(),
        Insert::Text(text) => text.into(),
        Insert::Raise(text) => format!("{text}{BLANK}"),
        Insert::After(power) => match (power, &left) {
            ("²", End::Raised) => "^(2)".into(),
            ("³", End::Raised) => "^(3)".into(),
            ("⁻¹", End::Raised) => "^(-1)".into(),
            _ => power.into(),
        },
        // The space is only wanted after a number or the like.
        Insert::Unit(unit) if before.is_empty() || before.ends_with([' ', '(', '/']) => units::typed(unit).trim_start().into(),
        Insert::Unit(unit) => units::typed(unit),
        Insert::Per(unit) => {
            let something = before.trim_end().chars().last().is_some_and(|c| !"+-−*×·/÷^(,=".contains(c));
            format!("{}{}", if something { "" } else { "1" }, per(unit))
        }
    };
    let digit = text.len() == 1 && text.starts_with(|c: char| c.is_ascii_digit() || c == '.');
    let apart = if left == End::Number && !digit && text.starts_with(|c: char| c.is_ascii_digit()) {
        " * "
    } else {
        between(before, &text)
    };
    // Digits go into the number they are next to.
    let then = if digit { "" } else { between(&text, after) };
    format!("{apart}{text}{then}")
}

fn per(unit: &str) -> String {
    units::divided_by(unit).unwrap_or_else(|| format!("/{unit}"))
}

/// What goes on either side of the selection for something that works on it. `None` for what
/// replaces it.
pub fn wrap(before: &str, selected: &str, insert: Insert, after: &str) -> Option<(String, String)> {
    let bracket = |left: &str, right: &str| {
        if is_single(&filled(selected)) { (left.into(), right.into()) } else { (format!("{left}("), format!("){right}")) }
    };
    let (left, right): (String, String) = match insert {
        Insert::Text("(") => ("(".into(), ")".into()),
        Insert::After(text) => bracket("", text),
        Insert::Raise(text) => bracket(text, ""),
        Insert::Unit(unit) => match units::typed(unit) {
            text if text.starts_with(' ') => bracket("", &text),
            text => bracket(&text, ""),
        },
        Insert::Per(unit) => bracket("", &per(unit)),
        Insert::Text(text) => text.split_once(BLANK).map(|(left, right)| (left.into(), right.into()))?,
        Insert::Exponent => return None,
    };
    let apart =
        if end(before) == End::Number && left.starts_with(|c: char| c.is_ascii_digit()) { " * " } else { between(before, &left) };
    let then = between(&right, after);
    Some((format!("{apart}{left}"), right + then))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a key types, going by how it is written here.
    fn key(text: &str) -> Insert<'_> {
        match text {
            "E" => Insert::Exponent,
            "10^□" => Insert::Raise("10^"),
            "²" | "³" | "⁻¹" | "!" | "%" | "^□" => Insert::After(text),
            _ => match (text.strip_prefix(' '), text.strip_prefix('/')) {
                (Some(unit), _) if !unit.ends_with(' ') => Insert::Unit(unit),
                (_, Some(unit)) if !unit.is_empty() => Insert::Per(unit.trim_matches(['(', ')'])),
                _ => Insert::Text(text),
            },
        }
    }

    fn press(keys: &[&str]) -> String {
        keys.iter().fold(String::new(), |text, k| {
            let new = typed(&text, key(k), "").replace(BLANK, "");
            text + &new
        })
    }

    #[test]
    fn keys_stay_apart() {
        for (keys, want) in [
            (&["π", "e"][..], "π e"),
            (&["e", "e", "3"], "e e 3"),
            (&["2", "e", "3"], "2 e 3"),
            (&["2", "E", "3", "4"], "2E34"),
            (&["2", "E", " - ", "3", " - ", "1"], "2E-3 - 1"),
            (&["π", "E", "3"], "π 10^3"),
            (&["2", "10^□", "3"], "2 * 10^3"),
            (&["1", "2", ".", "5", "π"], "12.5π"),
            (&["ans", "2"], "ans 2"),
            (&["6", "0", " km", " / ", " h"], "60 km / h"),
            (&[" km"], "km"),
            (&["6", "0", " km", "/h"], "60 km/h"),
            (&["6", " m", "/s", "/s"], "6 m/s/s"),
            (&["/h"], "1/h"),
            (&["6", "0", " km", "/", " h"], "60 km/h"),
            (&["1", "/", "2", " m"], "1/2 m"),
            (&["ans", "/", "2"], "ans/2"),
            (&["2", " + ", "/(m/s)"], "2 + 1/(m/s)"),
            (&["ans", "/h"], "ans/h"),
            (&["2", " m", "²", " + ", "1"], "2 m² + 1"),
            (&["x", "x", "²", "3"], "x x²3"),
            (&["x", "²", "²"], "x²^(2)"),
            (&["3", "sin(□)", "cos(□)"], "3sin()cos()"),
            (&["2", " * ", "3", " to ", "x"], "2 * 3 to x"),
        ] {
            assert_eq!(press(keys), want);
        }
        assert_eq!(typed("", key("e"), "5"), "e ");
        assert_eq!(typed("1", key("2"), "3"), "2");
        assert_eq!(typed("", key("3"), "π"), "3");
        assert_eq!(typed("2 * ", key("sin(□)"), "π"), "sin(□)");
    }

    #[test]
    fn wrapping() {
        for (before, selected, insert, after, want) in [
            ("1 + ", "2 / 3", "floor(□)", " * 4", "1 + floor(2 / 3) * 4"),
            ("", "8", "root(□, □)", "", "root(8, □)"),
            ("", "1 + 2", "²", "", "(1 + 2)²"),
            ("", "12.5", "²", "", "12.5²"),
            ("", "sin(2)", "⁻¹", " + 1", "sin(2)⁻¹ + 1"),
            ("", "(1) + (2)", "!", "", "((1) + (2))!"),
            ("", "x²", "³", "", "(x²)³"),
            ("2 * ", "π", "^□", "", "2 * π^□"),
            ("2", "x", "10^□", "", "2 * 10^x"),
            ("", "1 - 2", "10^□", "", "10^(1 - 2)"),
            ("π ", "e", "sin(□)", "", "π sin(e)"),
            ("", "1 + 2", "(", "", "(1 + 2)"),
            ("", "1 + 2", " km", "", "(1 + 2) km"),
            ("", "12", " km", "", "12 km"),
            ("", "12", "/h", "", "12/h"),
            ("", "1 + 2", "/h", "", "(1 + 2)/h"),
            ("", "|2|", "sqrt(□)", "", "sqrt(|2|)"),
        ] {
            let (left, right) = wrap(before, selected, key(insert), after).unwrap();
            let got = format!("{before}{left}{selected}{right}{after}");
            assert_eq!(got, want, "{insert}");
        }
        for text in ["7", " + ", "π", "ans", "", ")"] {
            assert_eq!(wrap("", "1 + 2", key(text), ""), None, "{text}");
        }
    }

    #[test]
    fn deleting_items() {
        for (text, at, want) in [
            ("2 * floor(2.5)", 10, "2 * 2.5"),
            ("floor()", 6, ""),
            ("root(, )", 5, ""),
            ("root(□, □)", 5, ""),
            ("1 + sin((2) + 3) * 4", 8, "1 + (2) + 3 * 4"),
            ("sin(2", 4, "2"),
            ("1 + 2", 4, "12"),
            ("2 ans", 5, "2 "),
            ("60 mph to km", 10, "60 mphkm"),
            ("60 mph", 6, "60"),
            ("5 m", 3, "5"),
            ("20 °C", 5, "20"),
            ("60 km / h", 5, "60 / h"),
            ("5mm", 3, "5"),
        ] {
            let item = beside(text, at, false).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(remove(text, item), want, "{text}");
        }
        // What isn't finished, or isn't anything, is still just characters.
        for (text, at) in [("floo", 4), ("floor", 5), ("mea", 3), ("123", 3), ("2e3", 3), ("xsin(", 5), ("(", 1), ("", 0)] {
            assert_eq!(beside(text, at, false), None, "{text}");
        }
        assert_eq!(beside("1 + floor(2)", 4, true), Some(4..10));
    }

    #[test]
    fn multiplying_what_is_divided() {
        for (before, unit, want) in [
            ("60/s", " m", "60 m/s"),
            ("1/s", " m", "1 m/s"),
            ("60 km / h", " s", "60 km s / h"),
            ("5/(kg K)", " J", "5 J/(kg K)"),
            ("6/s/s", " m", "6 m/s/s"),
            ("6/s²", " m", "6 m/s²"),
            ("2 + sin(1/2)/s", " m", "2 + sin(1/2) m/s"),
            ("1/2/s", " m", "1/2 m/s"),
            ("10 kg/2/s", " m", "10 kg/2/s * m"),
            ("1 / 2/s", " mol", "1 / 2/s * mol"),
            ("pi/2/s", " m", "pi/2 m/s"),
            ("1 / 2/s", " m", "1 / 2/s * m"),
            ("1/3 + 2/s", " m", "1/3 + 2 m/s"),
            ("(1/2)/s", " m", "(1/2) m/s"),
        ] {
            let got = multiply(before, key(unit), false).unwrap();
            assert_eq!(got, want);
            // It is what multiplying by it comes to.
            let value = |text: &str| engine::evaluate(text, &Default::default()).unwrap().simplest();
            if !before.contains(" + ") {
                assert_eq!(value(&format!("({got}) / (({before}) * (1{unit}))")), "1", "{got}");
            }
        }
        for (before, want) in [("1/s", "m/s"), ("2 + 1/s", "2 + m/s"), ("1/s/s", "m/s/s")] {
            assert_eq!(multiply(before, key(" m"), true).unwrap(), want);
        }
        for before in ["", "60", "60 km", "60/2", "60 / ", "x/y", "60/s + 1"] {
            assert_eq!(multiply(before, key(" m"), false), None, "{before}");
        }
        assert_eq!(multiply("60/s", key("/h"), false), None);
    }

    #[test]
    fn blanks() {
        let text = "root(□, 1) + □";
        assert_eq!([0, 5, 13].map(|at| next_blank(text, at, true)), [Some(5), Some(13), Some(5)]);
        assert_eq!([0, 5, 13].map(|at| next_blank(text, at, false)), [Some(13), Some(13), Some(5)]);
        assert_eq!(next_blank("1 + 2", 0, true), None);
        for (text, at, want) in [
            ("1 + root(□, □)", 9, Some(("1 + ", 4))),
            ("root(8, □)", 8, Some(("root(8, □)", 6))),
            ("root(□, 3)", 5, Some(("□, 3", 0))),
            ("x^□ + 1", 2, Some(("x + 1", 1))),
            ("2 * 10^□", 7, Some(("2 * ", 4))),
            ("210^□", 4, Some(("210", 3))),
            ("3.10^□", 5, Some(("3.10", 4))),
            ("1 + □", 4, None),
        ] {
            assert_eq!(remove_blank(text, at), want.map(|(text, at)| (text.to_string(), at)), "{text}");
        }
    }

    #[test]
    fn the_cursor_goes_around_items() {
        let text = "1 + floor(2)";
        assert_eq!((snap(text, 5, Some(4)), snap(text, 9, Some(10))), (10, 4));
        assert_eq!((snap(text, 5, None), snap(text, 9, None), snap(text, 7, None)), (4, 10, 10));
        assert_eq!((snap(text, 2, Some(1)), snap(text, 10, Some(9)), snap(text, 11, None)), (4, 10, 11));
    }
}
