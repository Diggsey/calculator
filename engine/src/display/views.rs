//! The different ways one number can be shown.

use crate::exact::canon::{Canon, factor};
use crate::exact::expr::{Expr, Func, Q};
use crate::numeric;
use crate::numeric::Decimal;
use crate::quantity::units::Unit;
use crate::syntax::{Join, Syntax, UnitSyntax};
use crate::text::layout::{Layout, layout};
use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, Zero};

/// A way of writing a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Form {
    /// The shortest of the exact forms, or a decimal if that is as short.
    Simplest,
    /// One whole number over another.
    Fraction,
    /// A whole number and a fraction, such as 2 1/2.
    MixedNumber,
    /// With everything multiplied out.
    Expanded,
    /// As a product of sums.
    Factored,
    /// As a product without any sums in it.
    Product,
    /// All over one denominator.
    SingleFraction,
    /// Any other short way of writing it.
    Compact,
    /// With the digits that repeat in brackets.
    RepeatingDecimal,
    /// A whole number or a fraction as powers of primes.
    PrimeFactors,
    /// To some number of digits.
    Decimal,
}

impl Form {
    /// What to call this form.
    pub fn label(self) -> &'static str {
        match self {
            Form::Simplest => "simplest",
            Form::Fraction => "fraction",
            Form::MixedNumber => "mixed number",
            Form::Expanded => "expanded",
            Form::Factored => "factored",
            Form::Product => "product",
            Form::SingleFraction => "single fraction",
            Form::Compact => "compact",
            Form::RepeatingDecimal => "repeating decimal",
            Form::PrimeFactors => "prime factors",
            Form::Decimal => "decimal",
        }
    }

    /// Whether it is written in digits, so that a unit after it can only apply to all of it.
    fn is_digits(self) -> bool {
        matches!(self, Form::Decimal | Form::RepeatingDecimal)
    }
}

/// How much of a number is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Digits {
    /// All of it.
    Exact,
    /// There are more digits than these.
    CutShort,
    /// There is only an explanation of why there are none.
    Unavailable,
}

/// An answer written in one form and one unit.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    /// Which form this is.
    pub form: Form,
    /// Whether this is all of the number.
    pub digits: Digits,
    /// The number with its unit, as it would be written.
    pub text: String,
    /// The same thing, arranged to be drawn.
    pub layout: Layout,
    /// Only the number.
    pub number: String,
    /// Empty for a plain number.
    pub unit: String,
    /// What to type to get this back. It is the same value, unless `text` was cut short,
    /// when it is just the digits shown. Empty if there is nothing that would do.
    pub input: String,
}

impl View {
    /// What to call this form.
    pub fn label(&self) -> &'static str {
        self.form.label()
    }

    /// Whether `input` is exactly this value and not only the digits shown.
    pub fn is_exact(&self) -> bool {
        self.digits == Digits::Exact
    }
}

/// A number written in some form, before it has a unit.
struct Written {
    form: Form,
    digits: Digits,
    number: Syntax,
    /// What to type to get it back, if there is anything.
    input: Option<Syntax>,
    /// Whether it is written with a function that gives an angle.
    is_angle: bool,
}

impl Written {
    fn new(form: Form, number: Syntax, digits: Digits) -> Written {
        let input = match digits {
            Digits::Exact => Some(number.clone()),
            Digits::CutShort => Some(only_digits(&number)),
            Digits::Unavailable => None,
        };
        Written { form, digits, number, input, is_angle: false }
    }

    fn exact(form: Form, number: Syntax) -> Written {
        Written::new(form, number, Digits::Exact)
    }

    fn in_unit(mut self, unit: &Unit) -> View {
        let Some(name) = unit.syntax() else {
            return self.view(None);
        };
        let exact = !self.form.is_digits();
        // The unit goes with the last factor, and asin(x)·(2 rad) would be in rad².
        if self.is_angle && exact && has_dot(&self.number) {
            self.number = self.number.brackets();
            self.input = self.input.map(Syntax::brackets);
        }
        // asin(x) /s would be an angle divided by a time, so in radians per second.
        let starts_with_division = matches!(&name, UnitSyntax::Product(parts) if parts[0].0);
        let typed = if self.is_angle && starts_with_division { unit.without_division() } else { name.clone() };
        self.input = self.input.map(|x| measured(x, unit, typed, true));
        let whole = measured(self.number.clone(), unit, name.clone(), exact);
        self.view(Some((whole, name)))
    }

    /// `whole` is this with its unit, and the unit.
    fn view(self, whole: Option<(Syntax, UnitSyntax)>) -> View {
        let (whole, unit) = whole.map_or_else(|| (self.number.clone(), String::new()), |(x, unit)| (x, unit.to_string()));
        View {
            form: self.form,
            digits: self.digits,
            text: whole.to_string(),
            layout: layout(&whole),
            number: self.number.to_string(),
            unit,
            input: self.input.map_or(String::new(), |x| x.to_string()),
        }
    }
}

/// The digits of a decimal that has been cut short, without the signs that say so.
fn only_digits(x: &Syntax) -> Syntax {
    let inside = |x: &Syntax| Box::new(only_digits(x));
    match x {
        Syntax::Number(n) => Syntax::Number(n.replace('…', "")),
        Syntax::About(x) => only_digits(x),
        Syntax::Brackets(x) => Syntax::Brackets(inside(x)),
        Syntax::Negative(signs, x) => Syntax::Negative(*signs, inside(x)),
        Syntax::Power(x, n) => Syntax::Power(inside(x), inside(n)),
        Syntax::Product(first, rest) => {
            Syntax::Product(inside(first), rest.iter().map(|(join, x)| (*join, only_digits(x))).collect())
        }
        x => x.clone(),
    }
}

/// Whether an inverse trigonometric function is used in writing x.
fn is_angle(x: &Expr) -> bool {
    matches!(x, Expr::Call(Func::Asin | Func::Acos | Func::Atan, _)) || x.children().into_iter().any(is_angle)
}

/// Every view of `value`, given its exact forms, in cycle order. The decimal comes last,
/// unless it is short enough to be the simplest.
pub(crate) fn list(value: &Canon, exact: &[(Form, Expr)], unit: &Unit, digits: usize) -> Vec<View> {
    let written = |(form, x): &(Form, Expr)| Written { is_angle: is_angle(x), ..Written::exact(*form, x.syntax()) };
    let mut out: Vec<Written> = exact.iter().map(written).collect();
    if let Some(q) = value.as_num() {
        let simplest = out[0].number.to_string();
        // Not every way of writing it can be typed in, but the fraction can.
        let fraction = |x: Written| Written { input: Some((&q).into()), ..x };
        out.extend(rational(&q).into_iter().filter(|x| x.number.to_string() != simplest).map(fraction));
        // 96 1/2 says more than 193/2.
        let mixed = mixed(&q);
        let has_mixed = mixed.is_some();
        if let Some(mixed) = mixed {
            out[0].form = Form::Fraction;
            out.insert(0, Written::exact(Form::Simplest, mixed));
        }
        // And 96.5 is plainer still.
        if let Some(short) = short_decimal(&q) {
            out[0].form = if has_mixed { Form::MixedNumber } else { Form::Fraction };
            out.insert(0, Written::exact(Form::Simplest, short));
        }
    }
    let (decimal, digits) = decimal(value, digits);
    let text = decimal.to_string();
    if !out.iter().any(|x| x.number.to_string() == text) {
        out.push(Written::new(Form::Decimal, decimal, digits));
    }
    out.into_iter().map(|x| x.in_unit(unit)).collect()
}

/// A number and a unit, with the brackets needed for all of the number to be in that unit.
/// `written` is how to write the unit, and `exact` is whether this has to be read back.
fn measured(number: Syntax, unit: &Unit, written: UnitSyntax, exact: bool) -> Syntax {
    let size = if let Syntax::Negative(_, x) | Syntax::About(x) = &number { &**x } else { &number };
    // A mixed number is all one number, though it has a division in it.
    let single = matches!(size, Syntax::Number(_) | Syntax::Mixed(..));
    // % binds more tightly than powers and roots.
    let percent = matches!(&written, UnitSyntax::Named(name) if name == "%");
    let loose = percent && number.has(|x| matches!(x, Syntax::Power(..) | Syntax::Root(..)));
    // In 2π °C it is only the π that has the unit, and a reading can't be doubled.
    let times = |x: &Syntax| matches!(x, Syntax::Product(_, rest) if rest.iter().any(|(join, _)| *join == Join::Times('×')));
    let product = unit.reading().is_some() && !single && (exact || number.has(times));
    let brackets = loose || product || (exact && is_split(&number));
    Syntax::Measured(Box::new(if brackets { number.brackets() } else { number }), written)
}

/// Whether a unit after this would only go with the last part of it.
fn is_split(x: &Syntax) -> bool {
    match x {
        Syntax::Sum(_) => true,
        Syntax::Product(_, rest) if rest.iter().any(|(join, _)| *join == Join::Over) => true,
        Syntax::Power(_, n) if matches!(**n, Syntax::Negative(..)) => true,
        x => x.parts().into_iter().any(is_split),
    }
}

/// Whether anything is multiplied with a dot, outside brackets.
fn has_dot(x: &Syntax) -> bool {
    let here = matches!(x, Syntax::Product(_, rest) if rest.iter().any(|(join, _)| *join == Join::Times('·')));
    here || x.parts().into_iter().any(has_dot)
}

/// A whole number and a fraction, for a fraction that is more than one.
fn mixed(q: &Q) -> Option<Syntax> {
    let (whole, rest) = q.numer().abs().div_rem(q.denom());
    let split = !rest.is_zero() && !whole.is_zero();
    split.then(|| Syntax::Mixed(whole.to_string(), rest.to_string(), q.denom().to_string()).signed(q.is_negative()))
}

/// The most decimal places for a decimal to be simpler than a fraction.
const SHORT_PLACES: usize = 2;

/// All of a decimal, if it isn't a whole number and ends after a place or two.
fn short_decimal(q: &Q) -> Option<Syntax> {
    let scaled = q.abs() * Q::from_integer(BigInt::from(10).pow(SHORT_PLACES as u32));
    if q.is_integer() || !scaled.is_integer() {
        return None;
    }
    let digits = format!("{:0>1$}", scaled.to_integer().to_string(), SHORT_PLACES + 1);
    let (whole, part) = digits.split_at(digits.len() - SHORT_PLACES);
    Some(Syntax::Number(format!("{whole}.{}", part.trim_end_matches('0'))).signed(q.is_negative()))
}

/// Forms that only make sense for a rational number.
fn rational(q: &Q) -> Vec<Written> {
    let mut out = vec![];
    let (n, d) = (q.numer().abs(), q.denom().clone());
    if let Some(x) = repeating(&n, &d) {
        out.push(Written::exact(Form::RepeatingDecimal, x.signed(q.is_negative())));
    }
    if let Some(x) = prime_factors(&n, &d) {
        out.push(Written::exact(Form::PrimeFactors, x.signed(q.is_negative())));
    }
    out
}

/// The longest group of digits that is shown repeating.
const MAX_PERIOD: usize = 30;

fn repeating(n: &BigInt, d: &BigInt) -> Option<Syntax> {
    let mut odd = d.clone();
    let mut lead = 0;
    for p in [2u32, 5] {
        let mut k = 0;
        while (&odd % p).is_zero() {
            odd /= p;
            k += 1;
        }
        lead = lead.max(k);
    }
    if odd.is_one() || lead > MAX_PERIOD {
        return None; // terminating, or too long to read
    }
    let (whole, mut rest) = n.div_rem(d);
    let mut digit = || {
        let (q, r) = (&rest * 10u32).div_rem(d);
        rest = r;
        (q.to_string(), rest.clone())
    };
    let start: String = (0..lead).map(|_| digit().0).collect();
    let mut cycle = String::new();
    let mut first = None;
    for _ in 0..=MAX_PERIOD {
        let (text, state) = digit();
        if first.as_ref() == Some(&state) {
            return Some(Syntax::Repeating(format!("{whole}.{start}"), cycle));
        }
        first.get_or_insert(state);
        cycle.push_str(&text);
    }
    None
}

fn prime_factors(n: &BigInt, d: &BigInt) -> Option<Syntax> {
    let limit = BigInt::from(10_000_000_000u64); // factor() is complete below this
    if n.is_zero() || *n >= limit || *d >= limit {
        return None;
    }
    let (top, bottom) = (factor(n), factor(d));
    if top.iter().chain(&bottom).map(|f| f.1).sum::<u32>() < 2 || top.len() + bottom.len() == 0 {
        return None;
    }
    let side = |factors: &[(BigInt, u32)]| {
        let power = |(p, k): &(BigInt, u32)| if *k == 1 { Syntax::number(p) } else { Syntax::number(p).power(Syntax::number(k)) };
        factors.iter().map(power).reduce(|out, x| out.joined(Join::Times('·'), x)).unwrap_or_else(|| Syntax::number(1))
    };
    Some(match bottom.len() {
        0 => side(&top),
        1 => side(&top).joined(Join::Over, side(&bottom)),
        _ => side(&top).joined(Join::Over, side(&bottom).brackets()),
    })
}

/// The decimal to `significant` digits. A trailing `…` means more digits follow.
fn decimal(value: &Canon, significant: usize) -> (Syntax, Digits) {
    let x = value.to_expr();
    let significant = significant.max(1);
    if let Expr::Num(q) = &x {
        if q.is_integer() && q.numer().bits() < 70 {
            return (q.into(), Digits::Exact);
        }
        if let Some(x) = terminating(q, significant) {
            return (x, Digits::Exact);
        }
    }
    let mut d = numeric::decimal(&x, significant);
    // Show the whole part in full, plus two places, unless it needs scientific notation.
    if let Decimal::Digits { exponent, .. } = d
        && exponent < MAX_PLAIN
        && exponent + 1 >= significant as i64
    {
        d = numeric::decimal(&x, exponent as usize + 3);
    }
    let shown = match d {
        Decimal::Digits { .. } | Decimal::Power { .. } => Digits::CutShort,
        Decimal::NearZero { .. } | Decimal::Unknown => Digits::Unavailable,
    };
    (decimal_syntax(&d), shown)
}

/// Numbers from 10^21 up, or below 10^-6, use scientific notation.
const MAX_PLAIN: i64 = 21;

/// One digit before the point, times a power of ten.
fn times_ten(digits: &str, more: &str, exponent: i64) -> Syntax {
    let (first, rest) = digits.split_at(1);
    let point = if rest.is_empty() && more.is_empty() { "" } else { "." };
    let exponent = Syntax::number(exponent.abs()).signed(exponent < 0);
    Syntax::Number(format!("{first}{point}{rest}{more}")).joined(Join::Times('×'), Syntax::number(10).power(exponent))
}

fn decimal_syntax(d: &Decimal) -> Syntax {
    match d {
        Decimal::Digits { negative, digits, exponent, certain } => {
            let size = if *exponent >= MAX_PLAIN || *exponent < -6 {
                times_ten(digits, "…", *exponent)
            } else if *exponent < 0 {
                Syntax::Number(format!("0.{}{digits}…", "0".repeat((-exponent - 1) as usize)))
            } else if digits.len() > *exponent as usize + 1 {
                let (whole, part) = digits.split_at(*exponent as usize + 1);
                Syntax::Number(format!("{whole}.{part}…"))
            } else {
                // Only an exponent that was cut short: 123… × a power of ten.
                times_ten(digits, "…", *exponent)
            };
            let number = size.signed(*negative);
            if *certain { number } else { Syntax::About(Box::new(number)) }
        }
        Decimal::Power { negative, exponent } => Syntax::number(10).power(decimal_syntax(exponent).brackets()).signed(*negative),
        Decimal::NearZero { places } => {
            Syntax::Words(format!("0.000… (zero to at least {places} places, but not proved to be exactly zero)"))
        }
        Decimal::Unknown => Syntax::Words("can't be worked out: it would need too many digits of precision".into()),
    }
}

/// Exactly digits × 10^−places, if that is long but has few enough significant digits.
fn scientific(digits: &str, places: u32, significant: usize) -> Option<Syntax> {
    let exponent = digits.len() as i64 - 1 - places as i64;
    let digits = digits.trim_end_matches('0');
    if digits.is_empty() || digits.len() > significant || (-6..MAX_PLAIN).contains(&exponent) {
        return None;
    }
    Some(times_ten(digits, "", exponent))
}

/// The most places looked at to see whether a decimal ends.
const MAX_ENDING_PLACES: u32 = 1_000;

fn terminating(q: &Q, significant: usize) -> Option<Syntax> {
    let mut d = q.denom().clone();
    let mut places = 0u32;
    while !d.is_one() {
        let g = d.gcd(&BigInt::from(10));
        if g.is_one() {
            return None;
        }
        d /= g;
        places += 1;
        if places > MAX_ENDING_PLACES {
            return None;
        }
    }
    let scaled = (q * Q::from_integer(BigInt::from(10).pow(places))).to_integer().abs().to_string();
    let short = scientific(&scaled, places, significant).map(|x| x.signed(q.is_negative()));
    // The whole part is always shown in full, with two places after it.
    let whole = scaled.len().saturating_sub(places as usize);
    let room = if whole <= MAX_PLAIN as usize { significant.max(whole + 2) } else { significant };
    if short.is_some() || places == 0 || scaled.len() > room || places as usize > significant + 6 {
        return short;
    }
    let padded = format!("{scaled:0>width$}", width = places as usize + 1);
    let (whole, part) = padded.split_at(padded.len() - places as usize);
    Some(Syntax::Number(format!("{whole}.{part}")).signed(q.is_negative()))
}
