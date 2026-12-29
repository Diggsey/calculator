//! The different ways one number can be shown.

use crate::exact::canon::{Canon, factor};
use crate::exact::expr::{Expr, Func, Q};
use crate::numeric;
use crate::numeric::Decimal;
use crate::quantity::units::Unit;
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
    /// Only the number.
    pub number: String,
    /// Empty for a plain number.
    pub unit: String,
    /// What to type to get this back. It is the same value, unless `text` was cut short,
    /// when it is just the digits shown. Empty if there is nothing that would do.
    pub input: String,
}

impl View {
    fn new(form: Form, number: String, digits: Digits) -> View {
        let input = match digits {
            Digits::Exact => number.clone(),
            Digits::CutShort => number.replace("≈ ", "").replace('…', ""),
            Digits::Unavailable => String::new(),
        };
        View { form, digits, text: number.clone(), number, unit: String::new(), input }
    }

    fn exact(form: Form, number: String) -> View {
        View::new(form, number, Digits::Exact)
    }

    /// What to call this form.
    pub fn label(&self) -> &'static str {
        self.form.label()
    }

    /// Whether `input` is exactly this value and not only the digits shown.
    pub fn is_exact(&self) -> bool {
        self.digits == Digits::Exact
    }

    /// `is_angle` is whether the number is written with a function that gives an angle.
    fn with_unit(mut self, unit: &Unit, is_angle: bool) -> View {
        if unit.is_none() {
            return self;
        }
        let name = unit.to_string();
        let exact = !self.form.is_digits();
        // The unit goes with the last factor, and asin(x)·(2 rad) would be in rad².
        if is_angle && exact && has_outside(&self.number, |c, _| c == '·') {
            self.number = format!("({})", self.number);
            self.input = format!("({})", self.input);
        }
        self.text = join(&self.number, unit, &name, exact);
        if !self.input.is_empty() {
            // asin(x) /s would be an angle divided by a time, so in radians per second.
            let written = if is_angle && name.starts_with('/') { unit.without_division() } else { name.clone() };
            self.input = join(&self.input, unit, &written, true);
        }
        self.unit = name;
        self
    }
}

/// Whether an inverse trigonometric function is used in writing x.
fn is_angle(x: &Expr) -> bool {
    matches!(x, Expr::Call(Func::Asin | Func::Acos | Func::Atan, _)) || x.children().into_iter().any(is_angle)
}

/// Every view of `value`, given its exact forms, in cycle order. The decimal comes last,
/// unless it is short enough to be the simplest.
pub(crate) fn list(value: &Canon, exact: &[(Form, Expr)], unit: &Unit, digits: usize) -> Vec<View> {
    let mut out: Vec<(View, bool)> = exact.iter().map(|(form, x)| (View::exact(*form, x.to_string()), is_angle(x))).collect();
    if let Some(q) = value.as_num() {
        let simplest = out[0].0.number.clone();
        // Not every way of writing it can be typed in, but the fraction can.
        let fraction = |v: View| (View { input: q.to_string(), ..v }, false);
        out.extend(rational(&q).into_iter().filter(|v| v.number != simplest).map(fraction));
        // 96 1/2 says more than 193/2.
        let mixed = mixed(&q);
        let has_mixed = mixed.is_some();
        if let Some(mixed) = mixed {
            out[0].0.form = Form::Fraction;
            out.insert(0, (View::exact(Form::Simplest, mixed), false));
        }
        // And 96.5 is plainer still.
        if let Some(short) = short_decimal(&q) {
            out[0].0.form = if has_mixed { Form::MixedNumber } else { Form::Fraction };
            out.insert(0, (View::exact(Form::Simplest, short), false));
        }
    }
    let (decimal, digits) = decimal(value, digits);
    if !out.iter().any(|(v, _)| v.number == decimal) {
        out.push((View::new(Form::Decimal, decimal, digits), false));
    }
    out.into_iter().map(|(v, is_angle)| v.with_unit(unit, is_angle)).collect()
}

/// A number and a unit, with the brackets needed for all of the number to be in that unit.
/// `written` is how to write the unit, and `exact` is whether this has to be read back.
fn join(number: &str, unit: &Unit, written: &str, exact: bool) -> String {
    // % binds more tightly than powers and roots.
    let loose = written.starts_with('%') && number.contains(['^', '√']);
    // A mixed number is all one number, though.
    let whole = is_mixed(number);
    // A sum or a division would only have the unit on its last part.
    let split = exact && !whole && has_outside(number, |c, i| matches!(c, '+' | '/') || (c == '-' && i > 0));
    // In 2π °C it is only the π that has the unit, and a reading can't be doubled.
    let simple = whole || number.chars().all(|c| c.is_ascii_digit() || "-.…≈ ".contains(c));
    let product = unit.reading().is_some() && !simple && (exact || number.contains('×'));
    let number = if split || loose || product { format!("({number})") } else { number.into() };
    let attached = written.starts_with(['°', '%']) && !written.starts_with("°C") && !written.starts_with("°F");
    format!("{number}{}{written}", if attached { "" } else { " " })
}

/// Whether any character outside brackets is one of these, given its position as well.
fn has_outside(text: &str, wanted: impl Fn(char, usize) -> bool) -> bool {
    let mut depth = 0;
    text.char_indices().any(|(i, c)| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        depth == 0 && wanted(c, i)
    })
}

/// A whole number and a fraction, for a fraction that is more than one.
fn mixed(q: &Q) -> Option<String> {
    let (whole, rest) = q.numer().abs().div_rem(q.denom());
    let sign = if q.is_negative() { "-" } else { "" };
    let split = !rest.is_zero() && !whole.is_zero();
    split.then(|| format!("{sign}{whole} {rest}/{}", q.denom()))
}

/// The most decimal places for a decimal to be simpler than a fraction.
const SHORT_PLACES: usize = 2;

/// All of a decimal, if it isn't a whole number and ends after a place or two.
fn short_decimal(q: &Q) -> Option<String> {
    let scaled = q.abs() * Q::from_integer(BigInt::from(10).pow(SHORT_PLACES as u32));
    if q.is_integer() || !scaled.is_integer() {
        return None;
    }
    let digits = format!("{:0>1$}", scaled.to_integer().to_string(), SHORT_PLACES + 1);
    let (whole, part) = digits.split_at(digits.len() - SHORT_PLACES);
    let sign = if q.is_negative() { "-" } else { "" };
    Some(format!("{sign}{whole}.{}", part.trim_end_matches('0')))
}

/// Whether this is a number written by `mixed`, which has nothing else with a space in it.
fn is_mixed(number: &str) -> bool {
    number.contains(' ') && number.chars().all(|c| c.is_ascii_digit() || " -/".contains(c)) && !number.contains(" -")
}

/// Forms that only make sense for a rational number.
fn rational(q: &Q) -> Vec<View> {
    let mut out = vec![];
    let sign = if q.is_negative() { "-" } else { "" };
    let (n, d) = (q.numer().abs(), q.denom().clone());
    if let Some(text) = repeating(&n, &d) {
        out.push(View::exact(Form::RepeatingDecimal, format!("{sign}{text}")));
    }
    if let Some(text) = prime_factors(&n, &d) {
        out.push(View::exact(Form::PrimeFactors, format!("{sign}{text}")));
    }
    out
}

/// The longest group of digits that is shown repeating.
const MAX_PERIOD: usize = 30;

fn repeating(n: &BigInt, d: &BigInt) -> Option<String> {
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
            return Some(format!("{whole}.{start}({cycle})"));
        }
        first.get_or_insert(state);
        cycle.push_str(&text);
    }
    None
}

fn prime_factors(n: &BigInt, d: &BigInt) -> Option<String> {
    let limit = BigInt::from(10_000_000_000u64); // factor() is complete below this
    if n.is_zero() || *n >= limit || *d >= limit {
        return None;
    }
    let (top, bottom) = (factor(n), factor(d));
    if top.iter().chain(&bottom).map(|f| f.1).sum::<u32>() < 2 || top.len() + bottom.len() == 0 {
        return None;
    }
    let side = |fs: &[(BigInt, u32)]| {
        let parts: Vec<String> = fs.iter().map(|(p, k)| if *k == 1 { p.to_string() } else { format!("{p}^{k}") }).collect();
        if parts.is_empty() { "1".into() } else { parts.join("·") }
    };
    Some(match bottom.len() {
        0 => side(&top),
        1 => format!("{}/{}", side(&top), side(&bottom)),
        _ => format!("{}/({})", side(&top), side(&bottom)),
    })
}

/// Decimal text to `significant` digits. A trailing `…` means more digits follow.
fn decimal(value: &Canon, significant: usize) -> (String, Digits) {
    let x = value.to_expr();
    let significant = significant.max(1);
    if let Expr::Num(q) = &x {
        if q.is_integer() && q.numer().bits() < 70 {
            return (q.to_string(), Digits::Exact);
        }
        if let Some(text) = terminating(q, significant) {
            return (text, Digits::Exact);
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
    (decimal_text(&d), shown)
}

/// Numbers from 10^21 up, or below 10^-6, use scientific notation.
const MAX_PLAIN: i64 = 21;

fn decimal_text(d: &Decimal) -> String {
    match d {
        Decimal::Digits { negative, digits, exponent, certain } => {
            let sign = if *negative { "-" } else { "" };
            let about = if *certain { "" } else { "≈ " };
            let body = if *exponent >= MAX_PLAIN || *exponent < -6 {
                format!("{}.{}…×10^{exponent}", &digits[..1], &digits[1..])
            } else if *exponent < 0 {
                format!("0.{}{digits}…", "0".repeat((-exponent - 1) as usize))
            } else if digits.len() > *exponent as usize + 1 {
                let (whole, part) = digits.split_at(*exponent as usize + 1);
                format!("{whole}.{part}…")
            } else {
                // Only an exponent that was cut short: 123… × a power of ten.
                format!("{}.{}…×10^{exponent}", &digits[..1], &digits[1..])
            };
            format!("{about}{sign}{body}")
        }
        Decimal::Power { negative, exponent } => {
            format!("{}10^({})", if *negative { "-" } else { "" }, decimal_text(exponent))
        }
        Decimal::NearZero { places } => {
            format!("0.000… (zero to at least {places} places, but not proved to be exactly zero)")
        }
        Decimal::Unknown => "can't be worked out: it would need too many digits of precision".into(),
    }
}

/// Exactly digits × 10^−places, if that is long but has few enough significant digits.
fn scientific(digits: &str, places: u32, significant: usize, negative: bool) -> Option<String> {
    let exponent = digits.len() as i64 - 1 - places as i64;
    let digits = digits.trim_end_matches('0');
    if digits.is_empty() || digits.len() > significant || (-6..MAX_PLAIN).contains(&exponent) {
        return None;
    }
    let (sign, (first, rest)) = (if negative { "-" } else { "" }, digits.split_at(1));
    let point = if rest.is_empty() { "" } else { "." };
    Some(format!("{sign}{first}{point}{rest}×10^{exponent}"))
}

/// The most places looked at to see whether a decimal ends.
const MAX_ENDING_PLACES: u32 = 1_000;

fn terminating(q: &Q, significant: usize) -> Option<String> {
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
    let short = scientific(&scaled, places, significant, q.is_negative());
    // The whole part is always shown in full, with two places after it.
    let whole = scaled.len().saturating_sub(places as usize);
    let room = if whole <= MAX_PLAIN as usize { significant.max(whole + 2) } else { significant };
    if short.is_some() || places == 0 || scaled.len() > room || places as usize > significant + 6 {
        return short;
    }
    let padded = format!("{scaled:0>width$}", width = places as usize + 1);
    let (whole, part) = padded.split_at(padded.len() - places as usize);
    Some(format!("{}{whole}.{part}", if q.is_negative() { "-" } else { "" }))
}
