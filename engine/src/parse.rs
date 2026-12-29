//! Reads text such as `2√2 + sin(30 deg)` or `5 km / 2 s` into an exact quantity.

use crate::expr::{Expr, Q, int, ratio};
use crate::quantity::Quantity;
use crate::units::{self, Unit};
use crate::{Error, functions};
use num_bigint::BigInt;
use std::collections::BTreeMap;

pub type Vars = BTreeMap<String, Quantity>;

const MAX_DEPTH: usize = 200;

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Num(Q),
    Name(String),
    Op(char),
    /// A raised number, as in 3².
    Raised(i64),
}

/// Why a name can't be assigned to, if it can't.
pub fn reserved(name: &str) -> Option<String> {
    if let Some(unit) = units::describe(name) {
        return Some(format!("'{name}' is a unit, the {unit}"));
    }
    let words = ["ans", "to"];
    let taken = functions::function(name).is_some() || functions::constant(name).is_some() || words.contains(&name);
    taken.then(|| format!("'{name}' is already taken"))
}

fn error<T>(message: impl Into<String>) -> Result<T, Error> {
    Err(Error::Parse(message.into()))
}

fn raised_digit(c: char) -> Option<i64> {
    "⁰¹²³⁴⁵⁶⁷⁸⁹".chars().position(|d| d == c).map(|i| i as i64)
}

/// The tokens, and whether there is a space before each one.
fn tokens(text: &str) -> Result<(Vec<Token>, Vec<bool>), Error> {
    let chars: Vec<char> = text.chars().collect();
    let digit = |i: usize| chars.get(i).is_some_and(|c| c.is_ascii_digit());
    let mut out = vec![];
    let mut spaced = vec![];
    let mut space = false;
    let mut i = 0;
    while i < chars.len() {
        if out.len() > spaced.len() {
            spaced.push(std::mem::take(&mut space));
        }
        let c = chars[i];
        if c.is_whitespace() {
            space = true;
            i += 1;
        } else if digit(i) || (c == '.' && digit(i + 1)) {
            let mut digits = String::new();
            let mut scale = 0i64;
            while digit(i) {
                digits.push(chars[i]);
                i += 1;
            }
            if chars.get(i) == Some(&'.') {
                i += 1;
                while digit(i) {
                    digits.push(chars[i]);
                    scale -= 1;
                    i += 1;
                }
            }
            // `2e3` is 2000, but `2e` alone is 2 times e.
            let signed = matches!(chars.get(i + 1), Some('+' | '-')) && digit(i + 2);
            if matches!(chars.get(i), Some('e' | 'E')) && (digit(i + 1) || signed) {
                let negative = chars[i + 1] == '-';
                i += if signed { 2 } else { 1 };
                let from = i;
                while digit(i) {
                    i += 1;
                }
                let exponent: String = chars[from..i].iter().collect();
                match exponent.parse::<i64>() {
                    Ok(n) if n <= 10_000 => scale += if negative { -n } else { n },
                    _ if negative => return Err(Error::TooSmall),
                    _ => return Err(Error::TooLarge),
                }
            }
            let n: BigInt = digits.parse().map_err(|_| Error::Parse("bad number".into()))?;
            let ten = BigInt::from(10).pow(scale.unsigned_abs() as u32);
            out.push(Token::Num(if scale < 0 { Q::new(n, ten) } else { Q::from_integer(n * ten) }));
        } else if c == '⁻' || raised_digit(c).is_some() {
            let negative = c == '⁻';
            i += negative as usize;
            let from = i;
            let mut n = 0i64;
            while let Some(d) = chars.get(i).copied().and_then(raised_digit) {
                n = n.checked_mul(10).and_then(|n| n.checked_add(d)).ok_or(Error::TooLarge)?;
                i += 1;
            }
            if i == from {
                return error("unexpected '⁻'");
            }
            out.push(Token::Raised(if negative { -n } else { n }));
        } else if c == '*' && chars.get(i + 1) == Some(&'*') {
            out.push(Token::Op('^'));
            i += 2;
        } else if matches!(c, 'Δ' | '∆') && chars.get(i + 1) == Some(&'°') && matches!(chars.get(i + 2), Some('C' | 'F')) {
            out.push(Token::Name(format!("Δ°{}", chars[i + 2])));
            i += 3;
        } else if c == '°' {
            // °C is a unit of its own, not degrees times coulombs.
            let scale = chars.get(i + 1).filter(|c| matches!(c, 'C' | 'F'));
            out.push(Token::Name(format!("°{}", scale.map_or(String::new(), char::to_string))));
            i += 1 + scale.is_some() as usize;
        } else if c == 'π' {
            out.push(Token::Name("pi".into()));
            i += 1;
        } else if c.is_alphabetic() || c == '_' {
            let from = i;
            // Raised digits count as numeric, but x² is a power of x.
            let part = |c: char| (c.is_alphanumeric() || c == '_') && c != 'π' && raised_digit(c).is_none();
            while chars.get(i).is_some_and(|c| part(*c)) {
                i += 1;
            }
            out.push(Token::Name(chars[from..i].iter().collect()));
        } else {
            out.push(Token::Op(match c {
                '×' | '·' => '*',
                '÷' => '/',
                '−' => '-',
                '+' | '-' | '*' | '/' | '^' | '(' | ')' | ',' | '√' | '!' | '%' | '|' => c,
                _ => return error(format!("unexpected '{c}'")),
            }));
            i += 1;
        }
    }
    spaced.resize(out.len(), space);
    Ok((out, spaced))
}

struct Parser<'a> {
    tokens: Vec<Token>,
    /// Whether there is a space before each token.
    spaced: Vec<bool>,
    at: usize,
    depth: usize,
    /// Whether the next `|` closes a pair rather than opening one.
    in_bars: bool,
    /// Units don't belong to exponents: `2^3 m` is 8 m.
    in_exponent: bool,
    vars: &'a Vars,
}

/// Reads a unit as it is displayed. Nothing at all is the unit of a plain number.
pub(crate) fn unit(text: &str) -> Result<Unit, Error> {
    let vars = Vars::new();
    let (tokens, spaced) = tokens(text)?;
    let mut p = Parser { tokens, spaced, at: 0, depth: 0, in_bars: false, in_exponent: false, vars: &vars };
    if p.tokens.is_empty() {
        return Ok(Unit::none());
    }
    match p.target()? {
        Some(unit) if p.at == p.tokens.len() => unit.check(),
        _ => error("this isn't a unit"),
    }
}

pub fn parse(text: &str, vars: &Vars) -> Result<Quantity, Error> {
    let (tokens, spaced) = tokens(text)?;
    let mut p = Parser { tokens, spaced, at: 0, depth: 0, in_bars: false, in_exponent: false, vars };
    if p.tokens.is_empty() {
        return error("nothing to calculate");
    }
    let x = p.whole()?;
    match p.tokens.get(p.at) {
        None => Ok(x),
        Some(Token::Op(')')) => error("unmatched ')'"),
        Some(Token::Op(c)) => error(format!("unexpected '{c}'")),
        Some(_) => error("missing operator"),
    }
}

impl Parser<'_> {
    fn eat(&mut self, c: char) -> bool {
        let hit = self.tokens.get(self.at) == Some(&Token::Op(c));
        self.at += hit as usize;
        hit
    }

    fn expect(&mut self, c: char) -> Result<(), Error> {
        if self.eat(c) { Ok(()) } else { error(format!("expected '{c}'")) }
    }

    /// A sum, with any conversions after it: `2 km + 5 m to cm`.
    fn whole(&mut self) -> Result<Quantity, Error> {
        let mut x = self.sum()?;
        while self.tokens.get(self.at) == Some(&Token::Name("to".into())) {
            self.at += 1;
            let unit = self.target()?;
            match unit {
                Some(unit) => x = x.to(unit.check()?)?,
                None => return error("'to' needs a unit after it, as in 5 km to m"),
            }
        }
        Ok(x)
    }

    /// A unit on its own, if there is one here.
    fn target(&mut self) -> Result<Option<Unit>, Error> {
        // Units such as /s can also be written 1/s.
        if self.tokens.get(self.at) == Some(&Token::Num(int(1))) {
            self.at += 1;
        }
        if self.eat('%') {
            Ok(Unit::named("%"))
        } else if self.tokens.get(self.at) == Some(&Token::Op('/')) {
            let mut out = Unit::none();
            loop {
                let divide = self.eat('/');
                if !divide && !self.eat('*') {
                    return Ok(Some(out));
                }
                let Some(unit) = self.unit()? else { return Ok(None) };
                out = out.with(if divide { unit.power(&int(-1)) } else { unit });
            }
        } else {
            self.unit()
        }
    }

    /// Something in brackets, or an argument, where the state outside doesn't apply.
    fn inside(&mut self, bars: bool) -> Result<Quantity, Error> {
        let bars = std::mem::replace(&mut self.in_bars, bars);
        let exponent = std::mem::take(&mut self.in_exponent);
        let x = self.whole()?;
        self.in_bars = bars;
        self.in_exponent = exponent;
        Ok(x)
    }

    /// Units multiplied or divided together, if there are any here. Anything that follows
    /// but isn't a unit is left alone.
    fn unit(&mut self) -> Result<Option<Unit>, Error> {
        // Division goes from left to right, so 6/s/s is 6/s² and not 6/(s/s). Only units
        // that are written next to each other stay together after it, as in J/kg K.
        let divided = self.at > 0 && self.tokens[self.at - 1] == Token::Op('/');
        let Some(mut out) = self.unit_factor()? else { return Ok(None) };
        loop {
            if divided && matches!(self.tokens.get(self.at), Some(Token::Op('/' | '*'))) {
                return Ok(Some(out));
            }
            let from = self.at;
            let divide = self.eat('/');
            if !divide {
                self.eat('*');
            }
            match self.unit_factor()? {
                Some(u) => out = out.with(if divide { u.power(&int(-1)) } else { u }),
                None => {
                    self.at = from;
                    return Ok(Some(out));
                }
            }
        }
    }

    fn unit_factor(&mut self) -> Result<Option<Unit>, Error> {
        let from = self.at;
        let unit = match self.tokens.get(self.at) {
            // min is a function if there is a bracket after it.
            Some(Token::Name(name))
                if functions::function(name).is_some() && self.tokens.get(self.at + 1) == Some(&Token::Op('(')) =>
            {
                None
            }
            Some(Token::Name(name)) => Unit::named(name),
            Some(Token::Op('(')) => {
                self.at += 1;
                self.deeper()?;
                let unit = self.unit()?;
                self.depth -= 1;
                unit.filter(|_| self.tokens.get(self.at) == Some(&Token::Op(')')))
            }
            _ => None,
        };
        let Some(unit) = unit else {
            self.at = from;
            return Ok(None);
        };
        self.at += 1;
        let next = self.tokens.get(self.at);
        // Not an inch multiplied by a metre.
        if self.tokens.get(from) == Some(&Token::Name("in".into()))
            && matches!(next, Some(Token::Name(name)) if name != "to")
        {
            return error("'in' means inches; use 'to' to convert, as in 5 km to m");
        }
        if let Some(Token::Raised(n)) = next {
            let unit = unit.power(&int(*n));
            self.at += 1;
            return if unit.is_reasonable() { Ok(Some(unit)) } else { Err(Error::TooLarge) };
        }
        if !self.eat('^') {
            return Ok(Some(unit));
        }
        let k = self.exponent()?;
        let k = crate::canon::canon(k.plain("a power has to be a plain number")?)?;
        match k.as_num() {
            Some(k) => Some(unit.power(&k)).filter(Unit::is_reasonable).ok_or(Error::TooLarge).map(Some),
            None => Err(Error::Units("a unit can only be raised to a fraction or whole number".into())),
        }
    }

    fn deeper(&mut self) -> Result<(), Error> {
        self.depth += 1;
        if self.depth > MAX_DEPTH { error("too deeply nested") } else { Ok(()) }
    }

    fn exponent(&mut self) -> Result<Quantity, Error> {
        let outer = std::mem::replace(&mut self.in_exponent, true);
        let x = self.unary()?;
        self.in_exponent = outer;
        Ok(x)
    }

    fn sum(&mut self) -> Result<Quantity, Error> {
        self.deeper()?;
        let mut terms = vec![(self.product()?, false)];
        loop {
            if self.eat('+') {
                terms.push((self.product()?, false));
            } else if self.eat('-') {
                terms.push((self.product()?, true));
            } else {
                break;
            }
        }
        self.depth -= 1;
        Quantity::sum(terms)
    }

    fn product(&mut self) -> Result<Quantity, Error> {
        let start = self.at;
        let mut factors = vec![self.unary()?];
        // Where those after the last × start, and whether every division since is written
        // without spaces.
        let mut run = 0;
        let mut close = true;
        loop {
            if self.eat('*') {
                run = factors.len();
                close = true;
                factors.push(self.unary()?);
            } else if self.eat('/') {
                // Once there has been a unit, the next one goes with the number beside it, so
                // 10 m / 2 s is 5 m/s. Before that it goes by which is written closer: 1/2 m
                // is half a metre, and 1 / 2m is 1/(2 m).
                let first = factors.iter().all(|x| x.unit.is_none()) && !self.has_unit(start);
                let tight = !self.is_spaced(self.at - 1) && !self.is_spaced(self.at);
                close &= tight;
                let divisor = self.signed(first)?;
                let attached = !self.is_spaced(self.at);
                let unit = if !first {
                    None
                } else if self.eat('%') {
                    Some(self.percent()?)
                } else {
                    self.unit()?
                };
                let Some(unit) = unit else {
                    factors.push(divisor.inverse()?);
                    continue;
                };
                let unit = unit.check()?;
                if attached && !tight {
                    factors.push(divisor.measured_in(unit)?.inverse()?);
                } else if !attached && close {
                    factors.push(divisor.inverse()?);
                    let quotient = Quantity::product(factors.split_off(run))?;
                    factors.push(quotient.measured_in(unit)?);
                } else {
                    return error(format!(
                        "it isn't clear what {unit} applies to: write 1/2 {unit} for (1/2) {unit}, or 1 / 2{unit} for 1/(2 {unit})"
                    ));
                }
            } else if self.tokens.get(self.at) == Some(&Token::Name("mod".into())) {
                self.at += 1;
                let left = Quantity::product(std::mem::take(&mut factors))?;
                run = 0;
                close = true;
                factors.push(left.remainder(self.unary()?)?);
            } else if matches!(
                self.tokens.get(self.at),
                Some(Token::Name(name)) if name != "to"
            ) || matches!(self.tokens.get(self.at), Some(Token::Num(_) | Token::Op('(' | '√')))
                || (!self.in_bars && self.tokens.get(self.at) == Some(&Token::Op('|')))
            {
                if matches!(self.tokens[self.at], Token::Num(_)) && !self.after_value() {
                    return error("missing operator before a number");
                }
                factors.push(self.power(false, false)?);
            } else {
                break;
            }
        }
        Quantity::product(factors)
    }

    fn is_spaced(&self, at: usize) -> bool {
        self.spaced.get(at).is_some_and(|s| *s)
    }

    /// Whether a unit has been written since `start`, outside any brackets.
    fn has_unit(&self, start: usize) -> bool {
        let mut depth = 0;
        (start..self.at).any(|i| match &self.tokens[i] {
            Token::Op('(') => {
                depth += 1;
                false
            }
            Token::Op(')') => {
                depth -= 1;
                false
            }
            Token::Name(name) => {
                let call = functions::function(name).is_some() && self.tokens.get(i + 1) == Some(&Token::Op('('));
                depth == 0 && !call && Unit::named(name).is_some()
            }
            _ => false,
        })
    }

    /// Whether a number here multiplies what is before it, as in `pi 2` or `(1 + 2)3`. `2 3`
    /// is more likely a typo, and `6 ft 2 in` would be a sum.
    fn after_value(&self) -> bool {
        let mut before = self.tokens[..self.at].iter().rev().skip_while(|t| matches!(t, Token::Raised(_)));
        match before.next() {
            Some(Token::Name(name)) => Unit::named(name).is_none(),
            Some(Token::Op(c)) => matches!(c, ')' | '!' | '|'),
            Some(Token::Num(_)) => matches!(self.tokens[self.at - 1], Token::Raised(_)),
            _ => false,
        }
    }

    fn unary(&mut self) -> Result<Quantity, Error> {
        self.signed(false)
    }

    /// `bare` is whether to leave any unit after it alone.
    fn signed(&mut self, bare: bool) -> Result<Quantity, Error> {
        let mut negative = false;
        loop {
            if self.eat('-') {
                negative = !negative;
            } else if !self.eat('+') {
                break;
            }
        }
        self.power(negative, bare)
    }

    /// `negative` is whether there was a minus sign before this.
    fn power(&mut self, negative: bool, bare: bool) -> Result<Quantity, Error> {
        self.deeper()?;
        let base = self.postfix(bare)?;
        let mut x = if self.eat('^') { base.power(&self.exponent()?)? } else { base };
        if negative {
            // Before the unit, as -5 °C is five below zero and not the opposite of 5 °C.
            x = x.negated()?;
        }
        if !self.in_exponent
            && !bare
            && let Some(unit) = self.unit()?
        {
            x = x.measured_in(unit.check()?)?;
        }
        self.depth -= 1;
        Ok(x)
    }

    /// A value with any `!`, `%` or raised power after it.
    fn postfix(&mut self, bare: bool) -> Result<Quantity, Error> {
        let mut x = self.atom()?;
        loop {
            if self.eat('!') {
                if self.eat('!') {
                    return error("n!! has two meanings: write (n!)! for the factorial of a factorial");
                }
                x = functions::factorial(x.plain("factorials need a whole number")?)?.into();
            } else if !bare && self.eat('%') {
                x = x.measured_in(self.percent()?)?;
            } else if let Some(Token::Raised(n)) = self.tokens.get(self.at) {
                x = x.power(&Expr::int(*n).into())?;
                self.at += 1;
            } else {
                return Ok(x);
            }
        }
    }

    /// The unit for a % that has just been read.
    fn percent(&self) -> Result<Unit, Error> {
        // Someone writing 7 % (3) may well want a remainder.
        let next = self.tokens.get(self.at);
        let operator = matches!(next, Some(Token::Name(name)) if name == "to" || name == "mod");
        if !operator && matches!(next, Some(Token::Name(_) | Token::Num(_) | Token::Op('(' | '√'))) {
            return error("% means percent, as in 20% * 50; for a remainder, write 7 mod 3");
        }
        Ok(Unit::named("%").expect("% is in the table"))
    }

    fn atom(&mut self) -> Result<Quantity, Error> {
        let Some(token) = self.tokens.get(self.at).cloned() else {
            return error("the expression ends too early");
        };
        self.at += 1;
        match token {
            Token::Num(q) => Ok(Expr::Num(self.mixed(q)?).into()),
            Token::Op('(') => {
                let x = self.inside(false)?;
                self.expect(')')?;
                Ok(x)
            }
            Token::Op('|') => {
                let x = self.inside(true)?;
                self.expect('|')?;
                functions::function("abs").expect("abs is in the table").apply(&[x])
            }
            Token::Op('√') => {
                self.deeper()?;
                let x = self.postfix(false)?;
                self.depth -= 1;
                x.power(&Expr::Num(ratio(1, 2)).into())
            }
            Token::Op(c) => error(format!("unexpected '{c}'")),
            Token::Raised(_) => error("a raised power needs something before it"),
            Token::Name(name) => self.name(&name),
        }
    }

    /// The whole of a mixed number, such as 1 2/3, if that is what a number starts.
    fn mixed(&mut self, whole: Q) -> Result<Q, Error> {
        let [Token::Num(top), Token::Op('/'), Token::Num(bottom), ..] = &self.tokens[self.at..] else {
            return Ok(whole);
        };
        if ![&whole, top, bottom].iter().all(|q| q.is_integer()) || top >= bottom || self.in_exponent {
            return Ok(whole);
        }
        let value = whole + top / bottom;
        // It isn't clear how much of the number these would apply to.
        let before = self.at.checked_sub(2).map(|i| &self.tokens[i]);
        let after = self.tokens.get(self.at + 3);
        if matches!(before, Some(Token::Op('/' | '√'))) || matches!(after, Some(Token::Op('^' | '!') | Token::Raised(_))) {
            return error("put brackets around a mixed number here, as in (1 2/3)^2");
        }
        self.at += 3;
        Ok(value)
    }

    fn name(&mut self, name: &str) -> Result<Quantity, Error> {
        let is_call = self.tokens.get(self.at) == Some(&Token::Op('('));
        if let Some(f) = functions::function(name).filter(|_| is_call || Unit::named(name).is_none()) {
            if !self.eat('(') {
                return error(format!("{name} needs brackets, as in {}", f.usage));
            }
            let mut arguments = vec![self.inside(false)?];
            while self.eat(',') {
                arguments.push(self.inside(false)?);
            }
            self.expect(')')?;
            return f.apply(&arguments);
        }
        if let Some(c) = functions::constant(name) {
            return Ok((c.value)().into());
        }
        if Unit::named(name).is_some() {
            // This one is usually written first, as in pH 7.
            if let ("pH", Some(Token::Num(q))) = (name, self.tokens.get(self.at)) {
                let x = Quantity::from(Expr::Num(q.clone()));
                self.at += 1;
                return x.measured_in(Unit::named(name).expect("pH is in the table"));
            }
            // One of whatever unit starts here.
            self.at -= 1;
            let unit = self.unit()?.expect("there is a unit here").check()?;
            return Ok(Quantity::new(Expr::int(1), unit));
        }
        match self.vars.get(name) {
            Some(x) => Ok(x.clone()),
            None if name == "ans" => error("there is no previous answer yet"),
            None => error(format!("unknown name '{name}'")),
        }
    }
}
