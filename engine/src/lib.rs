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
mod numeric;
mod parse;
mod real;
mod roots;
mod trig;
mod views;
mod waves;

use expr::Expr;
use views::Forms;
use std::fmt;
pub use parse::Vars;
pub use views::View;

pub const DEFAULT_DIGITS: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Parse(String),
    DivisionByZero,
    Domain(&'static str),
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
            Error::Parse(m) => write!(f, "{m}"),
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

/// An evaluated expression.
#[derive(Clone, Debug)]
pub struct Answer {
    value: canon::Canon,
    exact: Vec<(&'static str, Expr)>,
}

impl Answer {
    /// The simplest exact form.
    pub fn simplest(&self) -> &Expr {
        &self.exact[0].1
    }

    /// Every view in cycle order, ending with the decimal.
    pub fn views(&self, digits: usize) -> Vec<View> {
        let mut out: Vec<View> =
            self.exact.iter().map(|(label, x)| View { label, text: x.to_string() }).collect();
        if let Some(q) = self.value.as_num() {
            let simplest = out[0].text.clone();
            out.extend(views::rational(&q).into_iter().filter(|v| v.text != simplest));
        }
        let decimal = views::decimal(&self.value, digits);
        if !out.iter().any(|v| v.text == decimal) {
            out.push(View { label: "decimal", text: decimal });
        }
        out
    }
}

pub fn evaluate(text: &str, vars: &Vars) -> Result<Answer, Error> {
    let x = parse::parse(text, vars)?;
    let value = canon::canon(&x)?;
    match views::exact(&x, &value)? {
        Forms::Listed(exact) => Ok(Answer { value, exact }),
        Forms::Number(q) => {
            Ok(Answer { value: canon::Canon::num(q.clone()), exact: vec![("simplest", Expr::Num(q))] })
        }
    }
}

/// Splits `name = expression`. Returns `None` for a plain expression.
pub fn assignment(text: &str) -> Option<Result<(&str, &str), Error>> {
    let (name, rest) = text.split_once('=')?;
    let name = name.trim();
    let valid = name.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    Some(if !valid {
        Err(Error::Parse("only a name can go before '='".into()))
    } else if parse::is_reserved(name) {
        Err(Error::Parse(format!("'{name}' is already taken")))
    } else {
        Ok((name, rest))
    })
}
