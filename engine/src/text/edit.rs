//! What a frontend needs to know about some text to help with editing it. The text needn't be
//! finished, or make sense.

use crate::Error;
use crate::quantity::functions;
use crate::quantity::units::{BEFORE, Unit};
use crate::session::ANSWER;
use crate::text::eval::{self, Vars};
use crate::text::lexer::{self, Lexeme};
use crate::text::parser;
use crate::text::syntax::{Join, Syntax};

/// What part of some text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// One or more spaces.
    Space,
    /// Digits, with any power of ten.
    Number,
    /// A power in raised digits.
    Raised,
    /// The name of a function, with a bracket after it.
    Function,
    /// A constant, or `ans`.
    Constant,
    /// A unit, with any prefix.
    Unit,
    /// Any other name, which might be of a stored value.
    Name,
    /// An operator, a bracket, or anything else.
    Symbol,
}

/// Part of some text that is read as one thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece<'a> {
    /// What it is.
    pub kind: Kind,
    /// How it is written.
    pub text: &'a str,
}

/// Splits up text just as it is when it is worked out. The pieces join up to all of it.
pub fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut out = vec![];
    let mut rest = text;
    while !rest.is_empty() {
        let (lexeme, length) = lexer::scan(rest);
        let (text, after) = rest.split_at(length);
        rest = after;
        let kind = match lexeme {
            Lexeme::Space => Kind::Space,
            Lexeme::Number => Kind::Number,
            Lexeme::Raised => Kind::Raised,
            Lexeme::Symbol => Kind::Symbol,
            Lexeme::Name if after.trim_start().starts_with('(') && functions::function(text).is_some() => Kind::Function,
            Lexeme::Name if Unit::named(text).is_some() => Kind::Unit,
            Lexeme::Name if text == ANSWER || functions::constant(text).is_some() => Kind::Constant,
            Lexeme::Name => Kind::Name,
        };
        out.push(Piece { kind, text });
    }
    out
}

/// Whether this is one value, which can have a power after it without needing brackets.
pub fn is_single(text: &str) -> bool {
    let single = |x| {
        matches!(
            x,
            Syntax::Number(_) | Syntax::Name(_) | Syntax::Call(..) | Syntax::Brackets(_) | Syntax::Bars(_) | Syntax::Unit(_)
        )
    };
    text.trim() == text && parser::read(text).is_ok_and(single)
}

/// Something that is divided by units, as in `60/s` or `5 J/(kg K)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Divided<'a> {
    /// Everything before the divisions.
    pub value: &'a str,
    /// The divisions, such as `/s`.
    pub units: &'a str,
    /// Whether a unit written between the two would multiply all of what is divided. In
    /// `1 / 2/s` it would only go with the 2.
    pub is_whole: bool,
}

/// Finds the units that the end of some text is divided by, if there are any.
pub fn divided(text: &str) -> Option<Divided<'_>> {
    let text = text.trim_end();
    let mut value = text;
    while let Some(slash) = last_outside(value, |c| matches!(c, '/' | '÷')) {
        let sign = value[slash..].chars().next().map_or(0, char::len_utf8);
        if !is_unit(&value[slash + sign..]) {
            break;
        }
        value = value[..slash].trim_end();
    }
    if value.is_empty() || value.len() == text.len() {
        return None;
    }
    // Any brackets around this aren't finished, so look at what is in them so far.
    let start = last_outside(value, |c| matches!(c, '(' | ',' | '=')).map_or(0, |i| i + 1);
    let with_unit: Result<Syntax, Error> = parser::read(&format!("{} m", &value[start..]));
    Some(Divided { value, units: &text[value.len()..], is_whole: with_unit.is_ok_and(|x| ends_in_unit(&x)) })
}

/// Whether the unit at the end goes with all that it is added to.
fn ends_in_unit(x: &Syntax) -> bool {
    match x {
        Syntax::Unit(_) | Syntax::Measured(..) | Syntax::Convert(..) => true,
        Syntax::Negative(_, x) => ends_in_unit(x),
        Syntax::Sum(terms) => terms.last().is_some_and(|(_, x)| ends_in_unit(x)),
        Syntax::Product(_, rest) => {
            !rest.iter().any(|(join, _)| matches!(join, Join::Over | Join::Mod))
                && rest.last().is_some_and(|(_, x)| ends_in_unit(x))
        }
        _ => false,
    }
}

/// The position of the last of these characters that isn't inside finished brackets.
fn last_outside(text: &str, wanted: impl Fn(char) -> bool) -> Option<usize> {
    let mut depth = 0;
    for (i, c) in text.char_indices().rev() {
        if depth == 0 && wanted(c) {
            return Some(i);
        }
        match c {
            ')' => depth += 1,
            // Whatever is before this isn't in the same brackets.
            '(' if depth == 0 => return None,
            '(' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// What to type to give a number this unit. Nearly all go after it.
pub fn typed(symbol: &str) -> String {
    if symbol == BEFORE { format!("{symbol} ") } else { format!(" {symbol}") }
}

/// What to type after a number to divide it by this unit. `None` if nothing can be.
pub fn divided_by(symbol: &str) -> Option<String> {
    let text = format!("/{}", if symbol.contains(['/', '·', ' ', '*']) { format!("({symbol})") } else { symbol.into() });
    eval::quantity(&format!("1{text}"), &Vars::new()).is_ok().then_some(text)
}

/// Whether all of this is a unit, such as `km` or `kg/(m s^2)`.
fn is_unit(text: &str) -> bool {
    eval::unit(text).is_ok_and(|unit| !unit.is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitting_text() {
        use Kind::*;
        for (text, want) in [
            ("2e3e", &[(Number, "2e3"), (Constant, "e")][..]),
            ("min (2 min", &[(Function, "min"), (Space, " "), (Symbol, "("), (Number, "2"), (Space, " "), (Unit, "min")]),
            ("xπ²⁻", &[(Name, "x"), (Constant, "π"), (Raised, "²"), (Raised, "⁻")]),
            ("20Δ°C**□", &[(Number, "20"), (Unit, "Δ°C"), (Symbol, "**"), (Symbol, "□")]),
            ("sin ans°", &[(Name, "sin"), (Space, " "), (Constant, "ans"), (Unit, "°")]),
        ] {
            let got = pieces(text);
            assert_eq!(got.iter().map(|p| (p.kind, p.text)).collect::<Vec<_>>(), want);
            assert_eq!(got.iter().map(|p| p.text).collect::<String>(), text);
        }
    }

    #[test]
    fn single_values() {
        for text in ["12.5", "x", "π", "sin(2)", "root(8, 3)", "(1 + 2)", "|x|", "km"] {
            assert!(is_single(text), "{text}");
        }
        for text in ["", "1 + 2", "(1) + (2)", "x²", "-5", "2x", " 2", "5 km", "sin(2", "1 2/3"] {
            assert!(!is_single(text), "{text}");
        }
    }

    #[test]
    fn what_is_divided() {
        for (text, value, units, is_whole) in [
            ("60/s", "60", "/s", true),
            ("60 km / h ", "60 km", " / h", true),
            ("6/s/s²", "6", "/s/s²", true),
            ("5÷(kg K)", "5", "÷(kg K)", true),
            ("1/2/s", "1/2", "/s", true),
            ("1 / 2/s", "1 / 2", "/s", false),
            ("10 kg/2/s", "10 kg/2", "/s", false),
            ("7 mod 2/s", "7 mod 2", "/s", false),
            ("2 * 3/s", "2 * 3", "/s", true),
            ("1 / 3 + 2/s", "1 / 3 + 2", "/s", true),
            ("1 / max(2, 60/s", "1 / max(2, 60", "/s", true),
            ("x = 60/s", "x = 60", "/s", true),
            // It would be an error to write another unit after `in`.
            ("5 in/s", "5 in", "/s", false),
        ] {
            assert_eq!(divided(text), Some(Divided { value, units, is_whole }), "{text}");
        }
        for text in ["", "60", "60 km", "60/2", "60 / ", "x/y", "60/s + 1", "/s", "sin(60/s)"] {
            assert_eq!(divided(text), None, "{text}");
        }
    }
}
