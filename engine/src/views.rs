//! The different ways one number can be shown.

use crate::canon::{Canon, canon_direct, factor};
use crate::expr::{Expr, Q, int};
use crate::numeric::Decimal;
use crate::units::Unit;
use crate::{Error, arctan, denest, forms, hyperbolic, logs, numeric, trig, waves};
use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, Zero};
use std::collections::{HashSet, VecDeque};

#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub label: &'static str,
    /// The number with its unit, as it would be written.
    pub text: String,
    pub number: String,
    /// Empty for a plain number.
    pub unit: String,
    /// What to type to get this back. It is the same value, unless `text` was cut short,
    /// when it is just the digits shown. Empty if there is nothing that would do.
    pub input: String,
}

impl View {
    pub(crate) fn new(label: &'static str, number: String) -> View {
        // Explanations of why there is no decimal have words in them.
        let explained = label == "decimal" && number.contains(' ') && !number.starts_with('≈');
        let input = if explained { String::new() } else { number.replace("≈ ", "").replace('…', "") };
        View { label, text: number.clone(), number, unit: String::new(), input }
    }

    /// Whether `input` is exactly this value and not only the digits shown.
    pub fn is_exact(&self) -> bool {
        !self.input.is_empty() && !self.number.contains(['…', '≈'])
    }

    pub(crate) fn with_unit(mut self, unit: &Unit) -> View {
        if unit.is_none() {
            return self;
        }
        let name = unit.to_string();
        let exact = !["decimal", "repeating decimal"].contains(&self.label);
        self.text = join(&self.number, unit, &name, exact);
        if !self.input.is_empty() {
            // asin(x) /s would be an angle divided by a time, so in radians per second.
            let angle = ["asin(", "acos(", "atan("].iter().any(|f| self.input.contains(f));
            let written = if angle && name.starts_with('/') { unit.without_division() } else { name.clone() };
            self.input = join(&self.input, unit, &written, true);
        }
        self.unit = name;
        self
    }
}

/// A number and a unit, with the brackets needed for all of the number to be in that unit.
/// `written` is how to write the unit, and `exact` is whether this has to be read back.
fn join(number: &str, unit: &Unit, written: &str, exact: bool) -> String {
    // A unit binds to the number before it, so 1/2 m would be 1/(2 m).
    // And % binds more tightly than powers and roots.
    let loose = written.starts_with('%') && number.contains(['^', '√']);
    // A mixed number is all one number, though.
    let whole = is_mixed(number);
    let split = exact && !whole && splits(number);
    // In 2π °C it is only the π that has the unit, and a reading can't be doubled.
    let simple = whole || number.chars().all(|c| c.is_ascii_digit() || "-.…≈ ".contains(c));
    let product = unit.reading().is_some() && !simple && (exact || number.contains('×'));
    let number = if split || loose || product { format!("({number})") } else { number.into() };
    let attached = written.starts_with(['°', '%']) && !written.starts_with("°C") && !written.starts_with("°F");
    format!("{number}{}{written}", if attached { "" } else { " " })
}

/// Whether there is a sum or a division outside any brackets.
fn splits(text: &str) -> bool {
    let mut depth = 0;
    text.char_indices().any(|(i, c)| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        depth == 0 && (matches!(c, '+' | '/') || (c == '-' && i > 0))
    })
}

pub enum Forms {
    Listed(Vec<(&'static str, Expr)>),
    Number(Q),
}

/// Past this size the search is skipped and only the direct forms are shown.
const MAX_SEARCH_SIZE: usize = 60;
const MAX_PERIOD: usize = 30;
/// The most sub-expressions that rules are applied to.
const MAX_PARTS: usize = 16;
/// How many of the simplest forms are checked for being a plain number.
const MAX_CHECKED: usize = 4;

/// The kind of form, judged by its outermost shape.
fn shape(x: &Expr) -> &'static str {
    match x {
        Expr::Add(xs) => {
            let bracketed = |x: &Expr| matches!(x, Expr::Mul(ys) if ys.iter().any(|y| matches!(y, Expr::Add(_))));
            if xs.iter().any(bracketed) { "partly expanded" } else { "expanded" }
        }
        Expr::Mul(xs) => {
            if matches!(&xs[0], Expr::Num(q) if !q.is_integer()) {
                "single fraction"
            } else if matches!(&xs[..], [Expr::Num(q), Expr::Add(_)] if *q == int(-1)) {
                "partly expanded"
            } else if xs.iter().any(|x| matches!(x, Expr::Add(_))) {
                "factored"
            } else {
                "product"
            }
        }
        _ => "compact",
    }
}

fn positive_parts(x: &Expr, out: &mut Vec<Expr>) {
    if !matches!(x, Expr::Num(_) | Expr::Pi | Expr::E)
        && !out.contains(x)
        && numeric::sign_within(x, 128) == Some(1)
    {
        out.push(x.clone());
    }
    for c in x.children() {
        positive_parts(c, out);
    }
}

/// Other ways to write one value, from every rule that can rewrite rather than only prove.
fn rewrites(value: &Canon) -> Vec<Expr> {
    let mut out = vec![value.to_expr()];
    out.extend(value.factored());
    for other in trig::alternatives(value) {
        out.push(other.to_expr());
        out.extend(other.factored());
    }
    if let Some((top, bottoms)) = trig::single_fraction(value) {
        let mut tops = vec![top.to_expr()];
        tops.extend(top.factored());
        for top in tops {
            for bottom in &bottoms {
                out.push(Expr::Mul(vec![top.clone(), bottom.to_expr().powq(int(-1))]).tidy());
                // Also with each factor under its own power, so they can cancel separately.
                if let Ok(inverse) = bottom.pow(&int(-1)) {
                    out.push(Expr::Mul(vec![top.clone(), inverse.to_expr()]).tidy());
                }
            }
        }
    }
    out.extend(value.sine_root());
    out.extend(arctan::single_calls(value));
    out.extend(waves::rewrites(value));
    out.extend(logs::joined(value));
    out.extend(logs::gathered(value));
    out.extend(hyperbolic::rewrite(value));
    out.extend(denest::add_roots(value).map(|x| x.to_expr()));
    out.retain(|x| x.size() <= MAX_SEARCH_SIZE);
    out
}

/// Applies the rules to each part of the expressions as well as to the whole, so that
/// the search can combine a rewrite in one place with a different one elsewhere. The
/// pieces of what the rules produce are left alone, as they are in simplest terms already.
fn part_rewrites(whole: &Expr) -> Vec<Vec<Expr>> {
    let mut seen = HashSet::new();
    let mut queue: VecDeque<Expr> = whole.children().into_iter().cloned().collect();
    let mut out = vec![];
    while let Some(x) = queue.pop_front() {
        if out.len() >= MAX_PARTS || x.children().is_empty() || !seen.insert(x.clone()) {
            continue;
        }
        queue.extend(x.children().into_iter().cloned());
        let Ok(value) = canon_direct(&x) else { continue };
        let mut equal = rewrites(&value);
        equal.retain(|y| *y != x);
        equal.dedup();
        if !equal.is_empty() {
            equal.insert(0, x);
            out.push(equal);
        }
    }
    out
}

/// Every way found of writing `value`.
fn search(value: &Canon) -> Vec<Expr> {
    let expanded = value.to_expr();
    if expanded.size() > MAX_SEARCH_SIZE {
        let mut seeds = vec![expanded];
        seeds.extend(value.factored());
        return seeds;
    }
    let seeds = rewrites(value);
    let parts = part_rewrites(&expanded);
    let mut positive = vec![];
    seeds.iter().chain(parts.iter().flatten()).for_each(|s| positive_parts(s, &mut positive));
    forms::equal_forms(&seeds, &parts, &positive)
}

/// The plain number that one of these forms works out to, such as 0 for ln(1).
fn number_among<'a>(value: &Canon, forms: impl IntoIterator<Item = &'a Expr>) -> Option<Q> {
    let q = forms.into_iter().take(MAX_CHECKED).find_map(|x| canon_direct(x).ok()?.as_num())?;
    let agrees = numeric::agree(&value.to_expr(), &Expr::Num(q.clone())) != Some(false);
    agrees.then_some(q)
}

/// Whether the search shows that `value` is zero.
pub fn hidden_zero(value: &Canon) -> bool {
    number_among(value, &search(value)).is_some_and(|q| q.is_zero())
}

/// Exact forms with their labels, simplest first. Also returns a plain number equal to
/// `value` if the search exposed one that `value` itself doesn't show.
pub fn exact(original: &Expr, value: &Canon) -> Result<Forms, Error> {
    let expanded = value.to_expr();
    // The exact core and this check share no code beyond the expression type.
    if numeric::agree(original, &expanded) == Some(false) {
        return Err(Error::Internal);
    }
    if matches!(expanded, Expr::Num(_)) {
        return Ok(Forms::Listed(vec![("simplest", expanded)]));
    }
    let mut found = search(value);
    if let Some(q) = number_among(value, &found) {
        return Ok(Forms::Number(q));
    }
    found.sort_by_cached_key(|x| (forms::cost(x), x.to_string()));
    // What was typed is only worth showing if nothing found is as simple.
    let entered = original.tidy();
    if forms::cost(&entered) < forms::cost(&found[0]) {
        found.insert(0, entered);
    }

    let mut out: Vec<(&'static str, Expr)> = vec![];
    let mut shapes = vec![];
    // How much longer than the simplest a form can be and still be worth offering.
    let least = forms::cost(&found[0]);
    let ceiling = |shape| match shape {
        "expanded" => u64::MAX,
        "factored" | "product" => 2 * least + 6,
        _ => 3 * least / 2 + 5,
    };
    for x in found {
        let s = shape(&x);
        let useful = s != "partly expanded" && forms::cost(&x) <= ceiling(s);
        let wanted = out.is_empty() || (useful && !shapes.contains(&s));
        if !wanted || numeric::agree(&expanded, &x) == Some(false) {
            continue;
        }
        let label = if out.is_empty() { "simplest" } else { s };
        shapes.push(s);
        out.push((label, x));
    }
    Ok(Forms::Listed(out))
}

/// Forms that only make sense for a rational number.
/// A whole number and a fraction, for a fraction that is more than one.
pub fn mixed(q: &Q) -> Option<String> {
    let (whole, rest) = q.numer().abs().div_rem(q.denom());
    let sign = if q.is_negative() { "-" } else { "" };
    let split = !rest.is_zero() && !whole.is_zero();
    split.then(|| format!("{sign}{whole} {rest}/{}", q.denom()))
}

/// The most decimal places for a decimal to be simpler than a fraction.
const SHORT_PLACES: usize = 2;

/// All of a decimal, if it isn't a whole number and ends after a place or two.
pub fn short_decimal(q: &Q) -> Option<String> {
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

pub fn rational(q: &Q) -> Vec<View> {
    let mut out = vec![];
    let sign = if q.is_negative() { "-" } else { "" };
    let (n, d) = (q.numer().abs(), q.denom().clone());
    if let Some(text) = repeating(&n, &d) {
        out.push(View::new("repeating decimal", format!("{sign}{text}")));
    }
    if let Some(text) = prime_factors(&n, &d) {
        out.push(View::new("prime factors", format!("{sign}{text}")));
    }
    out
}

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
        let parts: Vec<String> =
            fs.iter().map(|(p, k)| if *k == 1 { p.to_string() } else { format!("{p}^{k}") }).collect();
        if parts.is_empty() { "1".into() } else { parts.join("·") }
    };
    Some(match bottom.len() {
        0 => side(&top),
        1 => format!("{}/{}", side(&top), side(&bottom)),
        _ => format!("{}/({})", side(&top), side(&bottom)),
    })
}

/// Decimal text to `significant` digits. A trailing `…` means more digits follow.
pub fn decimal(value: &Canon, significant: usize) -> String {
    let x = value.to_expr();
    let significant = significant.max(1);
    if let Expr::Num(q) = &x {
        if q.is_integer() && q.numer().bits() < 70 {
            return q.to_string();
        }
        if let Some(text) = terminating(q, significant) {
            return text;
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
    decimal_text(&d)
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
    if short.is_some() || places == 0 || scaled.len() > significant || places as usize > significant + 6 {
        return short;
    }
    let padded = format!("{scaled:0>width$}", width = places as usize + 1);
    let (whole, part) = padded.split_at(padded.len() - places as usize);
    Some(format!("{}{whole}.{part}", if q.is_negative() { "-" } else { "" }))
}

