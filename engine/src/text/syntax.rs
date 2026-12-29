//! What some text says, as a tree. It keeps everything that affects how it looks, such as
//! brackets and which signs were used. `eval` works out what one comes to, and `layout`
//! arranges it, so what is drawn is always what is calculated.

use crate::quantity::functions::Function;

/// Any calculation, or part of one.
pub(crate) enum Syntax {
    /// As it was typed.
    Number(String),
    /// Such as 1 2/3.
    Mixed(String, String, String),
    /// A constant or a stored value.
    Name(String),
    Call(&'static Function, String, Vec<Syntax>),
    Brackets(Box<Syntax>),
    /// The size of something, between upright lines.
    Bars(Box<Syntax>),
    Root(Box<Syntax>),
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

pub(crate) enum UnitSyntax {
    Named(String),
    Brackets(Box<UnitSyntax>),
    Power(Box<UnitSyntax>, Box<Syntax>),
    Raised(Box<UnitSyntax>, i64),
    /// The first is only divided by in something such as `to /s`.
    Product(Vec<(bool, UnitSyntax)>),
}

/// What to convert to.
pub(crate) struct Target {
    /// Whether it was written as 1/s rather than /s.
    pub one: bool,
    pub unit: UnitSyntax,
}

/// A calculation or an answer, as it might be shown.
pub(crate) struct Line {
    /// What the value is to be stored as.
    pub name: Option<String>,
    /// Whether it starts with ≈.
    pub about: bool,
    pub value: Syntax,
}
