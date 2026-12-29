//! An exact calculator. Numbers are kept as expressions and never rounded;
//! decimals are produced only for display.

mod algebraic;
mod arctan;
mod canon;
mod congruence;
mod cyclotomic;
mod denest;
pub mod expr;
mod factor;
mod field;
mod forms;
pub mod functions;
mod hyperbolic;
mod logs;
mod math;
mod numeric;
mod parse;
mod quantity;
mod real;
mod roots;
mod session;
mod trig;
pub mod units;
mod views;
mod waves;

use expr::Expr;
use std::fmt;
use std::sync::OnceLock;
use units::Unit;
use views::Forms;
pub use math::Math;
pub use parse::{Vars, reserved};
pub use quantity::Quantity;
pub use session::Session;
pub use views::View;

pub const DEFAULT_DIGITS: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Parse(String),
    DivisionByZero,
    Domain(&'static str),
    /// Quantities that can't be combined, or a unit where there shouldn't be one.
    Units(String),
    /// A value is too close to zero to prove it is or isn't zero.
    Undetermined,
    TooLarge,
    TooSmall,
    TooComplex,
    /// Two independent calculations disagreed.
    Internal,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Parse(m) | Error::Units(m) => write!(f, "{m}"),
            Error::DivisionByZero => write!(f, "division by zero"),
            Error::Domain(m) => write!(f, "{m}"),
            Error::Undetermined => write!(f, "can't determine whether part of this is exactly zero"),
            Error::TooLarge => write!(f, "part of this is too large to work out exactly"),
            Error::TooSmall => write!(f, "part of this is too close to zero to work out exactly"),
            Error::TooComplex => write!(f, "this has too many terms to work out exactly"),
            Error::Internal => write!(f, "internal error: the exact and numeric results disagree"),
        }
    }
}

impl std::error::Error for Error {}

/// The exact forms of the number of some unit.
#[derive(Clone, Debug)]
struct Shown {
    value: canon::Canon,
    exact: Vec<(&'static str, Expr)>,
}

impl Shown {
    fn new(x: &Expr) -> Result<Shown, Error> {
        let value = canon::canon(x)?;
        Ok(match views::exact(x, &value)? {
            Forms::Listed(exact) => Shown { value, exact },
            Forms::Number(q) => {
                Shown { value: canon::Canon::num(q.clone()), exact: vec![("simplest", Expr::Num(q))] }
            }
        })
    }
}

/// An evaluated expression. How it is written and which unit it is in are separate choices.
#[derive(Clone, Debug)]
pub struct Answer {
    quantity: Quantity,
    /// Each unit it can be shown in, with its forms once they have been asked for.
    units: Vec<(Unit, OnceLock<Shown>)>,
}

impl Answer {
    fn forms(&self, unit: usize) -> Result<&Shown, Error> {
        let (unit, forms) = &self.units[unit];
        if let Some(forms) = forms.get() {
            return Ok(forms);
        }
        let new = Shown::new(&self.quantity.clone().to(unit.clone())?.number(unit))?;
        Ok(forms.get_or_init(|| new))
    }

    /// The units this can be shown in, best first. A plain number has one, which is empty.
    pub fn units(&self) -> impl ExactSizeIterator<Item = &Unit> {
        self.units.iter().map(|(u, _)| u)
    }

    /// The simplest exact form, in the best unit.
    pub fn simplest(&self) -> String {
        self.views(DEFAULT_DIGITS).swap_remove(0).text
    }

    /// Every view in the best unit, in cycle order. The decimal comes last, unless it is short
    /// enough to be the simplest.
    pub fn views(&self, digits: usize) -> Vec<View> {
        self.views_in(0, digits).expect("the best unit was tried first")
    }

    /// As `views`, for any of `units` by its position.
    pub fn views_in(&self, unit: usize, digits: usize) -> Result<Vec<View>, Error> {
        let forms = self.forms(unit)?;
        let mut out: Vec<View> = forms.exact.iter().map(|(label, x)| View::new(label, x.to_string())).collect();
        if let Some(q) = forms.value.as_num() {
            let simplest = out[0].number.clone();
            // Not every way of writing it can be typed in, but the fraction can.
            let fraction = |v: View| View { input: q.to_string(), ..v };
            out.extend(views::rational(&q).into_iter().filter(|v| v.number != simplest).map(fraction));
            // 96 1/2 says more than 193/2.
            if let Some(mixed) = views::mixed(&q) {
                out[0].label = "fraction";
                out.insert(0, View::new("simplest", mixed));
            }
            // And 96.5 is plainer still.
            if let Some(short) = views::short_decimal(&q) {
                let mixed = out.iter().any(|v| v.label == "fraction");
                out[0].label = if mixed { "mixed number" } else { "fraction" };
                out.insert(0, View::new("simplest", short));
            }
        }
        let decimal = views::decimal(&forms.value, digits);
        if !out.iter().any(|v| v.number == decimal) {
            out.push(View::new("decimal", decimal));
        }
        Ok(out.into_iter().map(|v| v.with_unit(&self.units[unit].0)).collect())
    }

    /// The value as shown in one of `units`, for use in later calculations.
    pub fn quantity(&self, unit: usize) -> Result<Quantity, Error> {
        let simplest = self.forms(unit)?.exact[0].1.clone();
        let out = Quantity::new(simplest, self.units[unit].0.clone());
        // Unless the unit has been changed, it is still of the kind it was.
        Ok(if unit == 0 { self.quantity.clone().holding(out) } else { out })
    }
}

pub fn evaluate(text: &str, vars: &Vars) -> Result<Answer, Error> {
    let quantity = parse::parse(text, vars)?;
    let units = quantity.unit.alternatives().into_iter().map(|u| (u, OnceLock::new())).collect();
    let answer = Answer { quantity, units };
    answer.forms(0)?;
    Ok(answer)
}

/// Splits `name = expression`. Returns `None` for a plain expression.
pub fn assignment(text: &str) -> Option<Result<(&str, &str), Error>> {
    let (name, rest) = text.split_once('=')?;
    let name = name.trim();
    let valid = name.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    Some(if !valid {
        Err(Error::Parse("only a name can go before '='".into()))
    } else if let Some(reason) = reserved(name) {
        Err(Error::Parse(reason))
    } else {
        Ok((name, rest))
    })
}
