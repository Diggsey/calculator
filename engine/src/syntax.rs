//! How a calculation or an answer is written, as a tree. It keeps everything that affects how
//! it looks, such as brackets and which signs are used.
//!
//! `text::parser` makes one from what is typed, and an answer makes one from its value, its unit
//! or its digits. Printing one gives the text of an answer, and `text::layout` arranges one to be
//! drawn, so nothing has to look through text to find out what is in it.

use std::fmt;

/// The signs for roots that there are: square, cube and fourth.
pub(crate) const ROOTS: [char; 3] = ['√', '∛', '∜'];

/// Any calculation or answer, or part of one.
#[derive(Clone, Debug)]
pub(crate) enum Syntax {
    /// Its digits, which end in … if there are more of them.
    Number(String),
    /// Such as 1 2/3.
    Mixed(String, String, String),
    /// The start of a decimal, and the digits that repeat after it.
    Repeating(String, String),
    /// A constant or a stored value.
    Name(String),
    /// A function by its name, which is always one that there is.
    Call(String, Vec<Syntax>),
    Brackets(Box<Syntax>),
    /// The size of something, between upright lines.
    Bars(Box<Syntax>),
    /// Written with the sign at this position in `ROOTS`. Any other root is a `Call`.
    Root(usize, Box<Syntax>),
    Factorial(Box<Syntax>),
    Percent(Box<Syntax>),
    Power(Box<Syntax>, Box<Syntax>),
    /// To a power that is written with raised digits.
    Raised(Box<Syntax>, i64),
    /// With this many minus signs before it.
    Negative(usize, Box<Syntax>),
    /// One of a unit.
    Unit(UnitSyntax),
    Measured(Box<Syntax>, UnitSyntax),
    /// A number with its unit first.
    Before(String),
    /// Done from left to right.
    Product(Box<Syntax>, Vec<(Join, Syntax)>),
    /// Each with whether it is taken away.
    Sum(Vec<(bool, Syntax)>),
    Convert(Box<Syntax>, Vec<Target>),
    /// After ≈, as its last digits aren't certain.
    About(Box<Syntax>),
    /// An explanation of why there is no number.
    Words(String),
}

/// How something in a product is joined to what is before it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Join {
    /// The sign it was written with.
    Times(char),
    Beside,
    Over,
    Mod,
}

#[derive(Clone, Debug)]
pub(crate) enum UnitSyntax {
    Named(String),
    Brackets(Box<UnitSyntax>),
    Power(Box<UnitSyntax>, Box<Syntax>),
    Raised(Box<UnitSyntax>, i64),
    /// Each with whether it is divided by. The first only is in something such as `/s`.
    Product(Vec<(bool, UnitSyntax)>),
}

/// What to convert to.
#[derive(Clone, Debug)]
pub(crate) struct Target {
    /// Whether it was written as 1/s rather than /s.
    pub one: bool,
    pub unit: UnitSyntax,
}

/// A calculation or an answer, as it might be shown.
pub(crate) struct Line {
    /// What the value is to be stored as.
    pub name: Option<String>,
    pub value: Syntax,
}

impl Syntax {
    pub(crate) fn number(n: impl ToString) -> Syntax {
        Syntax::Number(n.to_string())
    }

    pub(crate) fn brackets(self) -> Syntax {
        Syntax::Brackets(Box::new(self))
    }

    pub(crate) fn power(self, exponent: Syntax) -> Syntax {
        Syntax::Power(Box::new(self), Box::new(exponent))
    }

    /// With a minus sign before it, if it is `negative`.
    pub(crate) fn signed(self, negative: bool) -> Syntax {
        if negative { Syntax::Negative(1, Box::new(self)) } else { self }
    }

    /// Multiplied or divided by one more thing.
    pub(crate) fn joined(self, join: Join, x: Syntax) -> Syntax {
        match self {
            Syntax::Product(first, mut rest) => {
                rest.push((join, x));
                Syntax::Product(first, rest)
            }
            first => Syntax::Product(Box::new(first), vec![(join, x)]),
        }
    }

    /// The parts of this, apart from any that are in brackets.
    pub(crate) fn parts(&self) -> Vec<&Syntax> {
        match self {
            Syntax::Root(_, x)
            | Syntax::Factorial(x)
            | Syntax::Percent(x)
            | Syntax::Raised(x, _)
            | Syntax::Negative(_, x)
            | Syntax::Measured(x, _)
            | Syntax::Convert(x, _)
            | Syntax::About(x) => vec![x],
            Syntax::Power(x, n) => vec![x, n],
            Syntax::Product(first, rest) => std::iter::once(&**first).chain(rest.iter().map(|(_, x)| x)).collect(),
            Syntax::Sum(terms) => terms.iter().map(|(_, x)| x).collect(),
            _ => vec![],
        }
    }

    /// Whether this or any part of it is what is wanted, even in brackets.
    pub(crate) fn has(&self, wanted: fn(&Syntax) -> bool) -> bool {
        let inside = match self {
            Syntax::Brackets(x) | Syntax::Bars(x) => vec![&**x],
            Syntax::Call(_, arguments) => arguments.iter().collect(),
            x => x.parts(),
        };
        wanted(self) || inside.into_iter().any(|x| x.has(wanted))
    }
}

impl UnitSyntax {
    /// Whether it goes straight after a number, without a space.
    pub(crate) fn is_attached(&self) -> bool {
        match self {
            UnitSyntax::Named(name) => name == "°" || name == "%",
            UnitSyntax::Brackets(_) => false,
            UnitSyntax::Power(x, _) | UnitSyntax::Raised(x, _) => x.is_attached(),
            UnitSyntax::Product(parts) => matches!(&parts[0], (false, x) if x.is_attached()),
        }
    }
}

fn raised(n: i64) -> String {
    let digit = |c: char| c.to_digit(10).and_then(|d| "⁰¹²³⁴⁵⁶⁷⁸⁹".chars().nth(d as usize)).unwrap_or('⁻');
    n.to_string().chars().map(digit).collect()
}

impl fmt::Display for Syntax {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Syntax::Number(text) | Syntax::Name(text) | Syntax::Words(text) => write!(f, "{text}"),
            Syntax::Mixed(whole, top, bottom) => write!(f, "{whole} {top}/{bottom}"),
            Syntax::Repeating(start, cycle) => write!(f, "{start}({cycle})"),
            Syntax::Call(name, arguments) => {
                let arguments: Vec<String> = arguments.iter().map(ToString::to_string).collect();
                write!(f, "{name}({})", arguments.join(", "))
            }
            Syntax::Brackets(x) => write!(f, "({x})"),
            Syntax::Bars(x) => write!(f, "|{x}|"),
            Syntax::Root(sign, x) => write!(f, "{}{x}", ROOTS[*sign]),
            Syntax::Factorial(x) => write!(f, "{x}!"),
            Syntax::Percent(x) => write!(f, "{x}%"),
            Syntax::Power(x, n) => write!(f, "{x}^{n}"),
            Syntax::Raised(x, n) => write!(f, "{x}{}", raised(*n)),
            Syntax::Negative(signs, x) => write!(f, "{}{x}", "-".repeat(*signs)),
            Syntax::Unit(unit) => write!(f, "{unit}"),
            Syntax::Measured(x, unit) => write!(f, "{x}{}{unit}", if unit.is_attached() { "" } else { " " }),
            Syntax::Before(n) => write!(f, "pH {n}"),
            Syntax::Product(first, rest) => {
                write!(f, "{first}")?;
                let mut before = &**first;
                for (join, x) in rest {
                    match join {
                        Join::Times('*') => write!(f, " * {x}")?,
                        Join::Times(sign) => write!(f, "{sign}{x}")?,
                        // Two names would run together.
                        Join::Beside if matches!(before, Syntax::Number(_)) => write!(f, "{x}")?,
                        Join::Beside => write!(f, " {x}")?,
                        Join::Over => write!(f, "/{x}")?,
                        Join::Mod => write!(f, " mod {x}")?,
                    }
                    before = x;
                }
                Ok(())
            }
            Syntax::Sum(terms) => {
                for (i, (minus, x)) in terms.iter().enumerate() {
                    let sign = if *minus { " - " } else { " + " };
                    write!(f, "{}{x}", if i > 0 { sign } else { "" })?;
                }
                Ok(())
            }
            Syntax::Convert(x, targets) => {
                write!(f, "{x}")?;
                targets.iter().try_for_each(|t| write!(f, " to {}{}", if t.one { "1" } else { "" }, t.unit))
            }
            Syntax::About(x) => write!(f, "≈ {x}"),
        }
    }
}

impl fmt::Display for UnitSyntax {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UnitSyntax::Named(name) => write!(f, "{name}"),
            UnitSyntax::Brackets(x) => write!(f, "({x})"),
            UnitSyntax::Power(x, n) => write!(f, "{x}^{n}"),
            UnitSyntax::Raised(x, n) => write!(f, "{x}{}", raised(*n)),
            UnitSyntax::Product(parts) => parts.iter().enumerate().try_for_each(|(i, (divide, x))| {
                let sign = if *divide { "/" } else { "·" };
                write!(f, "{}{x}", if *divide || i > 0 { sign } else { "" })
            }),
        }
    }
}
