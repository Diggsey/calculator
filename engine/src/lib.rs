//! An exact calculator. Numbers are kept as expressions and never rounded;
//! decimals are produced only for display.

mod cache;
mod canon;
mod eval;
mod expr;
mod forms;
pub mod functions;
mod math;
mod numeric;
mod quantity;
mod rules;
mod search;
mod session;
mod stop;
mod syntax;
pub mod units;
mod views;

pub use eval::{Vars, check_name, reserved};
use expr::Expr;
pub use math::Math;
pub use quantity::Quantity;
use search::Forms;
pub use session::{ANSWER, MAX_DIGITS, Session};
use std::fmt;
use std::sync::OnceLock;
pub use stop::stop_when;
pub use syntax::{in_name, is_raised, number_length};
use units::Unit;
pub use views::{Digits, Form, View};

pub const DEFAULT_DIGITS: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Parse(String),
    /// This is written straight after a division, so it could go with all of it or with only
    /// the last part.
    Unclear(String),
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
            Error::Unclear(x) => {
                write!(f, "it isn't clear what {x} applies to: write 1/2 {x} for (1/2) {x}, or 1 / 2{x} for 1/(2 {x})")
            }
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
    exact: Vec<(Form, Expr)>,
}

impl Shown {
    fn new(x: &Expr) -> Result<Shown, Error> {
        let value = canon::canon(x)?;
        Ok(match search::exact(x, &value)? {
            Forms::Listed(exact) => Shown { value, exact },
            Forms::Number(q) => Shown { value: canon::Canon::num(q.clone()), exact: vec![(Form::Simplest, Expr::Num(q))] },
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

    /// The units this can be converted to, as they are typed.
    pub fn conversions(&self) -> Vec<String> {
        let plain = self.units().all(Unit::is_none);
        let fractions = plain.then_some(units::FRACTIONS).into_iter().flatten().map(|u| u.to_string());
        self.units().filter(|u| !u.is_none()).map(ToString::to_string).chain(fractions).collect()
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
        Ok(views::list(&forms.value, &forms.exact, &self.units[unit].0, digits))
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
    let quantity = eval::quantity(text, vars)?;
    let units = quantity.unit.alternatives().into_iter().map(|u| (u, OnceLock::new())).collect();
    let answer = Answer { quantity, units };
    answer.forms(0)?;
    Ok(answer)
}

/// The names in a list of stored values, as `Session::save` writes them.
pub fn saved_names(saved: &str) -> impl Iterator<Item = &str> {
    saved.lines().filter_map(|line| line.split('\t').next())
}

/// Splits `name = expression`. Returns `None` for a plain expression.
pub fn assignment(text: &str) -> Option<Result<(&str, &str), Error>> {
    let (name, rest) = text.split_once('=')?;
    let name = name.trim();
    Some(check_name(name).map(|()| (name, rest)))
}
