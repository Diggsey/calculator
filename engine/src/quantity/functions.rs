//! Every function and constant that can be used by name, in one table that frontends can
//! also read. Each function builds an expression from its arguments, so only the few in
//! `Func` mean anything to the rest of the engine.
//!
//! Functions such as floor and gcd need to know what their arguments come to. They work it
//! out exactly, and give an error rather than guess if it can't be settled.

use crate::Error;
use crate::exact::decide::canon;
use crate::exact::expr::{Expr, Func, Q, int, ratio};
use crate::numeric;
use crate::quantity::Quantity;
use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};

type Res<T> = Result<T, Error>;

/// The most numbers multiplied together for a factorial or the like.
const MAX_FACTORS: u64 = 3_000;
/// The longest that such a product can be, in bits.
const MAX_PRODUCT_BITS: u64 = 200_000;
/// The most decimal places to round to, on either side of the point.
const MAX_PLACES: i64 = 1_000;

/// A function that can be used in a calculation.
pub struct Function {
    /// What it is called.
    pub name: &'static str,
    /// Other names for the same function.
    pub aliases: &'static [&'static str],
    /// How to write it, such as `root(x, n)`.
    pub usage: &'static str,
    /// What it does, in a few words.
    pub about: &'static str,
    /// The fewest and the most arguments.
    pub arguments: (usize, usize),
    build: fn(&[Expr]) -> Res<Expr>,
    units: Units,
    pub(crate) drawn: Drawn,
}

/// What a function makes of the units of its arguments.
#[derive(Clone, Copy)]
enum Units {
    /// It only works on plain numbers.
    Plain,
    TakesAngle,
    GivesAngle,
    /// A root of the first argument: this one, or as given by the second argument.
    Root(Option<i64>),
    /// All of its arguments have to match, and it gives something like them. `verb` is what
    /// it does to them. Readings such as 20 °C may be allowed as well as amounts.
    Same {
        verb: &'static str,
        readings: bool,
    },
    /// It gives a plain number whatever the units are.
    Ignored,
    Remainder,
    /// The result would depend on which unit was used.
    Unclear,
}

/// How a function is written in mathematics.
#[derive(Clone, Copy)]
pub(crate) enum Drawn {
    /// By its name, with brackets.
    Call,
    /// A root sign, with this in the crook of it.
    Root(Option<&'static str>),
    /// A root sign, with the second argument in the crook of it.
    NthRoot,
    Bars,
}

/// A number with a name of its own.
pub struct Constant {
    /// What it is called.
    pub name: &'static str,
    /// Other names for the same number.
    pub aliases: &'static [&'static str],
    /// What it is, in a few words.
    pub about: &'static str,
    pub(crate) value: fn() -> Expr,
}

const ANY: usize = usize::MAX;

macro_rules! function {
    ($usage:literal, $about:literal, $name:literal $(| $alias:literal)*, $least:expr, $most:expr, $build:expr) => {
        Function {
            name: $name,
            aliases: &[$($alias),*],
            usage: $usage,
            about: $about,
            arguments: ($least, $most),
            build: $build,
            units: Units::Plain,
            drawn: Drawn::Call,
        }
    };
}

/// Every function.
#[rustfmt::skip]
pub const FUNCTIONS: &[Function] = &[
    function!("sqrt(x)", "square root", "sqrt", 1, 1, |a| Ok(a[0].clone().powq(ratio(1, 2)))).units(Units::Root(Some(2))).drawn(Drawn::Root(None)),
    function!("cbrt(x)", "cube root", "cbrt", 1, 1, |a| Ok(a[0].clone().powq(ratio(1, 3)))).units(Units::Root(Some(3))).drawn(Drawn::Root(Some("3"))),
    function!("root(x, n)", "nth root", "root", 2, 2, |a| Ok(a[0].clone().pow(inverse(&a[1])))).units(Units::Root(None)).drawn(Drawn::NthRoot),
    function!("exp(x)", "e to the power x", "exp", 1, 1, |a| Ok(Expr::E.pow(a[0].clone()))),
    function!("ln(x)", "natural logarithm", "ln", 1, 1, |a| call(Func::Ln, a)),
    function!("log(x, base)", "logarithm to any base", "log", 2, 2, log),
    function!("log2(x)", "logarithm to base 2", "log2", 1, 1, |a| log(&[a[0].clone(), Expr::int(2)])),
    function!("log10(x)", "logarithm to base 10", "log10", 1, 1, |a| log(&[a[0].clone(), Expr::int(10)])),
    function!("sin(x)", "sine", "sin", 1, 1, |a| call(Func::Sin, a)).units(Units::TakesAngle),
    function!("cos(x)", "cosine", "cos", 1, 1, |a| call(Func::Cos, a)).units(Units::TakesAngle),
    function!("tan(x)", "tangent", "tan", 1, 1, |a| call(Func::Tan, a)).units(Units::TakesAngle),
    function!("asin(x)", "inverse sine", "asin" | "arcsin", 1, 1, |a| call(Func::Asin, a)).units(Units::GivesAngle),
    function!("acos(x)", "inverse cosine", "acos" | "arccos", 1, 1, |a| call(Func::Acos, a)).units(Units::GivesAngle),
    function!("atan(x)", "inverse tangent", "atan" | "arctan", 1, 1, |a| call(Func::Atan, a)).units(Units::GivesAngle),
    function!("sinh(x)", "hyperbolic sine", "sinh", 1, 1, |a| call(Func::Sinh, a)),
    function!("cosh(x)", "hyperbolic cosine", "cosh", 1, 1, |a| call(Func::Cosh, a)),
    function!("tanh(x)", "hyperbolic tangent", "tanh", 1, 1, |a| call(Func::Tanh, a)),
    function!("asinh(x)", "inverse hyperbolic sine", "asinh" | "arsinh" | "arcsinh", 1, 1, |a| Ok(ln_with_root(&a[0], 1))),
    function!("acosh(x)", "inverse hyperbolic cosine", "acosh" | "arcosh" | "arccosh", 1, 1, acosh),
    function!("atanh(x)", "inverse hyperbolic tangent", "atanh" | "artanh" | "arctanh", 1, 1, atanh),
    function!("abs(x)", "size, ignoring the sign", "abs", 1, 1, |a| Ok(a[0].clone().powq(int(2)).powq(ratio(1, 2)))).units(Units::Same { verb: "compare", readings: false }).drawn(Drawn::Bars),
    function!("sign(x)", "-1, 0 or 1", "sign", 1, 1, |a| Ok(Expr::int(canon(&a[0])?.sign()? as i64))).units(Units::Ignored),
    function!("floor(x)", "round down", "floor", 1, 1, |a| Ok(whole(floor(&a[0])?))).units(Units::Unclear),
    function!("ceil(x)", "round up", "ceil", 1, 1, |a| Ok(whole(ceil(&a[0])?))).units(Units::Unclear),
    function!("trunc(x)", "round towards zero", "trunc", 1, 1, trunc).units(Units::Unclear),
    function!("round(x, places)", "round to the nearest, with halves away from zero", "round", 1, 2, round).units(Units::Unclear),
    function!("mod(x, n)", "remainder, with the sign of n", "mod", 2, 2, |a| remainder(&a[0], &a[1])).units(Units::Remainder),
    function!("gcd(a, b, ...)", "greatest common divisor", "gcd", 2, ANY, |a| combine("gcd needs whole numbers", a, |x, y| x.gcd(y))),
    function!("lcm(a, b, ...)", "least common multiple", "lcm", 2, ANY, |a| combine("lcm needs whole numbers", a, |x, y| x.lcm(y))),
    function!("min(a, b, ...)", "smallest", "min", 1, ANY, |a| extreme(a, -1)).units(Units::Same { verb: "compare", readings: true }),
    function!("max(a, b, ...)", "largest", "max", 1, ANY, |a| extreme(a, 1)).units(Units::Same { verb: "compare", readings: true }),
    function!("mean(a, b, ...)", "average", "mean", 1, ANY, |a| Ok(mean(a))).units(Units::Same { verb: "average", readings: true }),
    function!("nCr(n, r)", "ways to choose r of n things", "nCr" | "ncr", 2, 2, choices),
    function!("nPr(n, r)", "ways to arrange r of n things", "nPr" | "npr", 2, 2, arrangements),
];

/// Every constant.
pub const CONSTANTS: &[Constant] = &[
    Constant { name: "pi", aliases: &["π"], about: "circumference / diameter", value: || Expr::Pi },
    Constant { name: "tau", aliases: &["τ"], about: "2 pi", value: || Expr::Mul(vec![Expr::int(2), Expr::Pi]) },
    Constant { name: "e", aliases: &[], about: "base of natural logarithms", value: || Expr::E },
    Constant { name: "phi", aliases: &["φ"], about: "golden ratio, (1 + sqrt(5))/2", value: golden_ratio },
];

pub(crate) fn function(name: &str) -> Option<&'static Function> {
    FUNCTIONS.iter().find(|f| f.name == name || f.aliases.contains(&name))
}

pub(crate) fn constant(name: &str) -> Option<&'static Constant> {
    CONSTANTS.iter().find(|c| c.name == name || c.aliases.contains(&name))
}

impl Function {
    const fn units(self, units: Units) -> Function {
        Function { units, ..self }
    }

    const fn drawn(self, drawn: Drawn) -> Function {
        Function { drawn, ..self }
    }

    /// Applies it to quantities, working out what the result measures.
    pub(crate) fn apply(&self, arguments: &[Quantity]) -> Res<Quantity> {
        let (least, most) = self.arguments;
        if !(least..=most).contains(&arguments.len()) {
            let hint = if self.name == "log" { "; or use ln or log10" } else { "" };
            return Err(Error::Parse(format!("wrong number of values: write {}{hint}", self.usage)));
        }
        let build = || {
            let values: Vec<Expr> = arguments.iter().map(|x| x.value.clone()).collect();
            (self.build)(&values)
        };
        if arguments.iter().all(|x| x.is_plain() && x.unit.is_none()) && !matches!(self.units, Units::GivesAngle) {
            return Ok(build()?.into());
        }
        if !matches!(self.units, Units::Same { readings: true, .. }) {
            arguments.iter().try_for_each(|x| x.amount(&format!("use {} on", self.name)))?;
        }
        let first = arguments[0].clone();
        let plain = |accepts: &str| {
            let message = format!("{} needs a plain number{accepts}", self.name);
            arguments.iter().try_for_each(|x| x.plain(&message).map(drop))
        };
        match self.units {
            Units::Root(Some(n)) => first.power(&Expr::Num(ratio(1, n)).into()),
            Units::Root(None) => first.power(&arguments[1].clone().inverse()?),
            Units::Same { verb, .. } => Quantity::alike(arguments, verb, build()?),
            Units::Ignored => Ok(build()?.into()),
            Units::Remainder => first.remainder(arguments[1].clone()),
            Units::Unclear => {
                let message = format!("{0} would depend on the unit, so write {0}(x / (1 {1})) * 1 {1}", self.name, first.unit);
                Err(Error::Units(message))
            }
            Units::Plain => plain("").and_then(|()| Ok(build()?.into())),
            Units::TakesAngle => plain(" or an angle").and_then(|()| Ok(build()?.into())),
            Units::GivesAngle => plain("").and_then(|()| Ok(Quantity::angle(build()?))),
        }
    }
}

fn whole(n: BigInt) -> Expr {
    Expr::Num(Q::from_integer(n))
}

fn call(f: Func, a: &[Expr]) -> Res<Expr> {
    Ok(Expr::call(f, a[0].clone()))
}

fn inverse(x: &Expr) -> Expr {
    x.clone().powq(int(-1))
}

fn golden_ratio() -> Expr {
    let sum = Expr::Add(vec![Expr::int(1), Expr::int(5).powq(ratio(1, 2))]);
    Expr::Mul(vec![Expr::Num(ratio(1, 2)), sum])
}

fn log(a: &[Expr]) -> Res<Expr> {
    let base = canon(&a[1])?;
    if base.sign()? <= 0 || base.as_num().is_some_and(|q| q.is_one()) {
        return Err(Error::Domain("the base of a logarithm has to be positive, and not 1"));
    }
    Ok(Expr::Mul(vec![Expr::call(Func::Ln, a[0].clone()), inverse(&Expr::call(Func::Ln, a[1].clone()))]))
}

/// ln(x + √(x² + k)), which is asinh(x) for k = 1 and acosh(x) for k = −1.
fn ln_with_root(x: &Expr, k: i64) -> Expr {
    let root = Expr::Add(vec![x.clone().powq(int(2)), Expr::int(k)]).powq(ratio(1, 2));
    Expr::call(Func::Ln, Expr::Add(vec![x.clone(), root]))
}

fn acosh(a: &[Expr]) -> Res<Expr> {
    // Checked here because an error about roots or logarithms would be puzzling.
    if canon(&Expr::Add(vec![a[0].clone(), Expr::int(-1)]))?.sign()? < 0 {
        return Err(Error::Domain("acosh needs a number from 1 up"));
    }
    Ok(ln_with_root(&a[0], -1))
}

/// ln((1 + x)/(1 − x))/2
fn atanh(a: &[Expr]) -> Res<Expr> {
    let x = &a[0];
    if canon(&Expr::Add(vec![Expr::int(1), x.clone().powq(int(2)).negated()]))?.sign()? <= 0 {
        return Err(Error::Domain("atanh needs a number between -1 and 1"));
    }
    let (top, bottom) = (vec![Expr::int(1), x.clone()], vec![Expr::int(1), x.clone().negated()]);
    let inside = Expr::Mul(vec![Expr::Add(top), inverse(&Expr::Add(bottom))]);
    Ok(Expr::Mul(vec![Expr::Num(ratio(1, 2)), Expr::call(Func::Ln, inside)]))
}

/// The largest whole number that is no more than x.
fn floor(x: &Expr) -> Res<BigInt> {
    let x = canon(x)?;
    if let Some(q) = x.as_num() {
        return Ok(q.floor().to_integer());
    }
    // Not known to be a whole number, so enough digits should show which two it is between.
    numeric::floor(&x.to_expr())
}

fn ceil(x: &Expr) -> Res<BigInt> {
    Ok(-floor(&x.clone().negated())?)
}

fn trunc(a: &[Expr]) -> Res<Expr> {
    let down = floor(&a[0])?;
    Ok(whole(if down.is_negative() { ceil(&a[0])? } else { down }))
}

fn round(a: &[Expr]) -> Res<Expr> {
    let places = match a.get(1) {
        Some(n) => integer(n, "the number of places has to be a whole number")?,
        None => BigInt::zero(),
    };
    let places = places.to_i64().filter(|n| n.abs() <= MAX_PLACES).ok_or(Error::TooLarge)?;
    let power = Q::from_integer(BigInt::from(10).pow(places.unsigned_abs() as u32));
    let unit = if places < 0 { power } else { power.recip() };
    let moved = Expr::Add(vec![Expr::Mul(vec![a[0].clone(), Expr::Num(unit.recip())]), Expr::Num(ratio(1, 2))]);
    let mut n = floor(&moved)?;
    // That takes halves up, but those below zero should go down.
    let half = canon(&moved)?.as_num().is_some_and(|q| q.is_integer());
    if half && !n.is_positive() {
        n -= 1;
    }
    Ok(Expr::Num(unit * Q::from_integer(n)))
}

/// a − b·⌊a/b⌋, which is zero or has the same sign as b.
pub(crate) fn remainder(a: &Expr, b: &Expr) -> Res<Expr> {
    let times = floor(&Expr::Mul(vec![a.clone(), inverse(b)]))?;
    Ok(Expr::Add(vec![a.clone(), Expr::Mul(vec![whole(-times), b.clone()])]))
}

fn integer(x: &Expr, message: &'static str) -> Res<BigInt> {
    let n = canon(x)?.as_num().filter(|q| q.is_integer());
    n.map(|q| q.to_integer()).ok_or(Error::Domain(message))
}

fn combine(message: &'static str, a: &[Expr], f: fn(&BigInt, &BigInt) -> BigInt) -> Res<Expr> {
    let numbers = a.iter().map(|x| integer(x, message)).collect::<Res<Vec<_>>>()?;
    Ok(whole(numbers[1..].iter().fold(numbers[0].abs(), |x, y| f(&x, y))))
}

/// The largest for sign = 1, or the smallest for sign = −1.
fn extreme(a: &[Expr], sign: i32) -> Res<Expr> {
    let mut best = &a[0];
    canon(best)?;
    for x in &a[1..] {
        if canon(&Expr::Add(vec![x.clone(), best.clone().negated()]))?.sign()? == sign {
            best = x;
        }
    }
    Ok(best.clone())
}

fn mean(a: &[Expr]) -> Expr {
    Expr::Mul(vec![Expr::Num(ratio(1, a.len() as i64)), Expr::Add(a.to_vec())])
}

/// n·(n − 1)·…, with r factors.
fn falling(n: &BigInt, r: &BigInt) -> Res<BigInt> {
    let r = r.to_u64().filter(|r| *r <= MAX_FACTORS).ok_or(Error::TooLarge)?;
    if n.bits() * r > MAX_PRODUCT_BITS {
        return Err(Error::TooLarge);
    }
    Ok((0..r).fold(BigInt::one(), |a, k| a * (n - k)))
}

fn n_and_r(a: &[Expr]) -> Res<(BigInt, BigInt)> {
    let message = "nCr and nPr need whole numbers, 0 or more";
    let (n, r) = (integer(&a[0], message)?, integer(&a[1], message)?);
    if n.is_negative() || r.is_negative() { Err(Error::Domain(message)) } else { Ok((n, r)) }
}

fn arrangements(a: &[Expr]) -> Res<Expr> {
    let (n, r) = n_and_r(a)?;
    Ok(whole(if r > n { BigInt::zero() } else { falling(&n, &r)? }))
}

fn choices(a: &[Expr]) -> Res<Expr> {
    let (n, r) = n_and_r(a)?;
    if r > n {
        return Ok(Expr::int(0));
    }
    let r = r.clone().min(&n - r);
    Ok(whole(falling(&n, &r)? / falling(&r, &r)?))
}

pub(crate) fn factorial(x: &Expr) -> Res<Expr> {
    let message = "factorials need a whole number, 0 or more";
    let n = integer(x, message)?;
    if n.is_negative() {
        return Err(Error::Domain(message));
    }
    Ok(whole(falling(&n, &n)?))
}
