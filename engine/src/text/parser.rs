//! Reads text into a tree. This is all there is of the grammar: `eval` works out what a tree
//! comes to, and `layout` arranges it, so what is drawn is always what is calculated.
//!
//! Spaces matter in one way, which is that things written together belong together:
//!
//! - A number can be a division without spaces, so `1/2 m` is half a metre.
//! - A unit goes with the number before it, so `10 m / 2 s` is 10 m over 2 s.
//! - Other things multiplied without spaces come before dividing, so `1 / 2pi` is 1/(2π).
//! - `1/2m` and `1/2pi` do both at once, which could mean either, so they are refused.

use crate::Error;
use crate::exact::expr::Q;
use crate::quantity::functions::{self, Function};
use crate::quantity::units::Unit;
use num_bigint::BigInt;
use std::collections::HashSet;

/// Enough for anything written by hand. Whatever goes through a tree does so recursively.
const MAX_DEPTH: usize = 100;
/// Powers of ten past this aren't worth writing out.
const MAX_EXPONENT: i64 = 10_000;

/// The unit that is written before its number, as in pH 7.
pub(crate) const BEFORE: &str = "pH";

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

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(String),
    Name(String),
    Times(char),
    Op(char),
    /// A raised number, as in 3².
    Raised(i64),
}

fn error<T>(message: impl Into<String>) -> Result<T, Error> {
    Err(Error::Parse(message.into()))
}

fn raised_digit(c: char) -> Option<i64> {
    "⁰¹²³⁴⁵⁶⁷⁸⁹".chars().position(|d| d == c).map(|i| i as i64)
}

fn is_raised(c: char) -> bool {
    c == '⁻' || raised_digit(c).is_some()
}

/// Whether this can be part of a name. π is always a name of its own, and raised digits are
/// a power of what is before them.
fn in_name(c: char) -> bool {
    (c.is_alphanumeric() || c == '_') && c != 'π' && !is_raised(c)
}

/// The length of the number that this starts with, or 0.
fn number_length(text: &[u8]) -> usize {
    let digits = |from: usize| text.iter().skip(from).take_while(|c| c.is_ascii_digit()).count();
    let mut n = digits(0);
    if text.get(n) == Some(&b'.') && (n > 0 || digits(1) > 0) {
        n += 1 + digits(n + 1);
    }
    // `2e3` is 2000, but `2e` alone is 2 times e.
    if n > 0 && matches!(text.get(n), Some(b'e' | b'E')) {
        let start = n + 1 + matches!(text.get(n + 1), Some(b'+' | b'-')) as usize;
        if digits(start) > 0 {
            n = start + digits(start);
        }
    }
    n
}

/// The value of a number token.
pub(crate) fn number(text: &str) -> Result<Q, Error> {
    let (body, exponent) = text.split_once(['e', 'E']).unwrap_or((text, "0"));
    let (whole, part) = body.split_once('.').unwrap_or((body, ""));
    let n: BigInt = format!("{whole}{part}").parse().map_err(|_| Error::Parse(format!("'{text}' isn't a number")))?;
    let exponent = match exponent.parse::<i64>() {
        Ok(k) if k.abs() <= MAX_EXPONENT => k,
        _ if exponent.starts_with('-') => return Err(Error::TooSmall),
        _ => return Err(Error::TooLarge),
    };
    let scale = exponent - part.len() as i64;
    let ten = BigInt::from(10).pow(scale.unsigned_abs() as u32);
    Ok(if scale < 0 { Q::new(n, ten) } else { Q::from_integer(n * ten) })
}

/// What the characters at the start of some text make up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Lexeme {
    Space,
    Number,
    /// Raised digits, or only the sign of a power that isn't finished.
    Raised,
    Name,
    Symbol,
}

/// What some text starts with, and its length in bytes. The text can't be empty.
pub(crate) fn scan(text: &str) -> (Lexeme, usize) {
    let length = |wanted: fn(char) -> bool| text.find(|c| !wanted(c)).unwrap_or(text.len());
    let c = text.chars().next().unwrap_or_default();
    let number = number_length(text.as_bytes());
    if number > 0 {
        (Lexeme::Number, number)
    } else if c.is_whitespace() {
        (Lexeme::Space, length(char::is_whitespace))
    } else if is_raised(c) {
        let digits = &text[c.len_utf8()..];
        (Lexeme::Raised, c.len_utf8() + digits.find(|c| raised_digit(c).is_none()).unwrap_or(digits.len()))
    } else if let Some(rest) = text.strip_prefix(['Δ', '∆']).filter(|rest| rest.starts_with('°')) {
        // Only a difference between two temperatures.
        let scale = rest.starts_with("°C") || rest.starts_with("°F");
        if scale { (Lexeme::Name, c.len_utf8() + "°C".len()) } else { (Lexeme::Symbol, c.len_utf8()) }
    } else if c == '°' {
        // °C is a unit of its own, not degrees times coulombs.
        let scale = text.starts_with("°C") || text.starts_with("°F");
        (Lexeme::Name, c.len_utf8() + scale as usize)
    } else if c == 'π' {
        (Lexeme::Name, c.len_utf8())
    } else if in_name(c) {
        (Lexeme::Name, length(in_name))
    } else if text.starts_with("**") {
        (Lexeme::Symbol, 2)
    } else {
        (Lexeme::Symbol, c.len_utf8())
    }
}

/// The value of raised digits.
fn raised(text: &str) -> Result<i64, Error> {
    let digits = text.trim_start_matches('⁻');
    if digits.is_empty() {
        return error("unexpected '⁻'");
    }
    let n = digits.chars().filter_map(raised_digit).try_fold(0i64, |n, d| n.checked_mul(10)?.checked_add(d));
    n.map(|n| if text.starts_with('⁻') { -n } else { n }).ok_or(Error::TooLarge)
}

/// The tokens, and whether there is a space before each one. What is only ever shown and not
/// typed, such as the … after digits that go on, is refused unless `shown`.
fn tokens(text: &str, shown: bool) -> Result<(Vec<Token>, Vec<bool>), Error> {
    let (mut out, mut spaced) = (vec![], vec![]);
    let mut space = false;
    let mut rest = text;
    while !rest.is_empty() {
        let (lexeme, length) = scan(rest);
        let (text, after) = rest.split_at(length);
        rest = after;
        let token = match lexeme {
            Lexeme::Space => {
                space = true;
                continue;
            }
            Lexeme::Number => match rest.strip_prefix('…').filter(|_| shown) {
                Some(after) => {
                    rest = after;
                    Token::Number(format!("{text}…"))
                }
                None => Token::Number(text.into()),
            },
            Lexeme::Raised => Token::Raised(raised(text)?),
            // The two look the same.
            Lexeme::Name => Token::Name(text.replace('∆', "Δ")),
            Lexeme::Symbol if text == "**" => Token::Op('^'),
            Lexeme::Symbol => match text.chars().next().unwrap_or_default() {
                c @ ('*' | '×' | '·') => Token::Times(c),
                '÷' => Token::Op('/'),
                '−' => Token::Op('-'),
                c @ ('+' | '-' | '/' | '^' | '(' | ')' | ',' | '√' | '!' | '%' | '|') => Token::Op(c),
                c @ ('=' | '≈') if shown => Token::Op(c),
                c => return error(format!("unexpected '{c}'")),
            },
        };
        out.push(token);
        spaced.push(std::mem::take(&mut space));
    }
    Ok((out, spaced))
}

/// Whether this could be the name of something, if nothing else has it.
pub(crate) fn is_name(text: &str) -> bool {
    tokens(text, false).is_ok_and(|(tokens, _)| tokens == [Token::Name(text.into())]) && text != "π"
}

struct Parser {
    tokens: Vec<Token>,
    /// Whether there is a space before each token.
    spaced: Vec<bool>,
    at: usize,
    depth: usize,
    /// Whether the next `|` closes a pair rather than opening one.
    in_bars: bool,
    /// Brackets that turned out not to be around a unit, so as not to look again.
    not_units: HashSet<usize>,
}

/// Reads a calculation.
pub(crate) fn read(text: &str) -> Result<Syntax, Error> {
    let mut p = Parser::new(text, false)?;
    if p.tokens.is_empty() {
        return error("nothing to calculate");
    }
    let x = p.whole()?;
    p.end()?;
    Ok(x)
}

/// Reads anything that might be shown: an answer, or a calculation that may store its value.
pub(crate) fn line(text: &str) -> Result<Line, Error> {
    let mut p = Parser::new(text, true)?;
    let name = match &p.tokens[..] {
        [Token::Name(name), Token::Op('='), ..] => Some(name.clone()),
        _ => None,
    };
    p.at = if name.is_some() { 2 } else { 0 };
    let about = p.eat('≈');
    let value = p.whole()?;
    p.end()?;
    Ok(Line { name, about, value })
}

/// Reads a unit as it is displayed. Nothing at all is the unit of a plain number.
pub(crate) fn unit(text: &str) -> Result<Option<UnitSyntax>, Error> {
    let mut p = Parser::new(text, false)?;
    if p.tokens.is_empty() {
        return Ok(None);
    }
    match p.target()? {
        Some(target) if p.at == p.tokens.len() => Ok(Some(target.unit)),
        _ => error("this isn't a unit"),
    }
}

impl Parser {
    fn new(text: &str, shown: bool) -> Result<Parser, Error> {
        let (tokens, spaced) = tokens(text, shown)?;
        Ok(Parser { tokens, spaced, at: 0, depth: 0, in_bars: false, not_units: HashSet::new() })
    }

    fn end(&self) -> Result<(), Error> {
        match self.next() {
            None => Ok(()),
            Some(Token::Op(')')) => error("unmatched ')'"),
            Some(Token::Op(c) | Token::Times(c)) => error(format!("unexpected '{c}'")),
            Some(_) => error("missing operator"),
        }
    }

    fn next(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn is(&self, at: usize, c: char) -> bool {
        self.tokens.get(at) == Some(&Token::Op(c))
    }

    fn is_word(&self, word: &str) -> bool {
        matches!(self.next(), Some(Token::Name(name)) if name == word)
    }

    fn eat(&mut self, c: char) -> bool {
        let hit = self.is(self.at, c);
        self.at += hit as usize;
        hit
    }

    fn expect(&mut self, c: char) -> Result<(), Error> {
        if self.eat(c) { Ok(()) } else { error(format!("expected '{c}'")) }
    }

    /// Whether the next token is written straight after the one before it.
    fn is_attached(&self) -> bool {
        self.at < self.tokens.len() && !self.spaced[self.at]
    }

    /// Whether there is an operator here with no space on either side.
    fn is_tight(&self) -> bool {
        self.is_attached() && self.spaced.get(self.at + 1) == Some(&false)
    }

    /// Reads something that can have more of the same inside it.
    fn nested<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T, Error>) -> Result<T, Error> {
        if self.depth >= MAX_DEPTH {
            return error("too deeply nested");
        }
        self.depth += 1;
        let out = read(self);
        self.depth -= 1;
        out
    }

    /// Something in brackets, or an argument, where bars outside don't matter.
    fn inside(&mut self, bars: bool) -> Result<Syntax, Error> {
        let outer = std::mem::replace(&mut self.in_bars, bars);
        let x = self.nested(Self::whole);
        self.in_bars = outer;
        x
    }

    /// A sum, with any conversions after it: `2 km + 5 m to cm`.
    fn whole(&mut self) -> Result<Syntax, Error> {
        let x = self.sum()?;
        let mut targets = vec![];
        while self.is_word("to") {
            self.at += 1;
            match self.target()? {
                Some(target) => targets.push(target),
                None => return error("'to' needs a unit after it, as in 5 km to m"),
            }
        }
        Ok(if targets.is_empty() { x } else { Syntax::Convert(Box::new(x), targets) })
    }

    fn sum(&mut self) -> Result<Syntax, Error> {
        let mut terms = vec![(false, self.product()?)];
        loop {
            let minus = self.is(self.at, '-');
            if !minus && !self.is(self.at, '+') {
                break;
            }
            self.at += 1;
            terms.push((minus, self.product()?));
        }
        Ok(if terms.len() == 1 { terms.remove(0).1 } else { Syntax::Sum(terms) })
    }

    fn product(&mut self) -> Result<Syntax, Error> {
        let depth = self.depth;
        let first = self.term(false)?;
        let mut rest = vec![];
        loop {
            let join = match self.next() {
                Some(Token::Times(c)) => Join::Times(*c),
                Some(Token::Op('/')) => Join::Over,
                _ if self.is_word("mod") => Join::Mod,
                _ if self.is_factor()? => {
                    let factor = self.quotient(false)?;
                    rest.push((Join::Beside, factor));
                    continue;
                }
                _ => break,
            };
            self.at += 1;
            if join == Join::Mod {
                // Each has the one before it inside it.
                self.depth += 1;
                if self.depth > MAX_DEPTH {
                    return error("too deeply nested");
                }
            }
            let divisor = matches!(join, Join::Over | Join::Mod);
            match self.term(divisor)? {
                // Dividing goes from left to right, however it is spaced.
                Syntax::Product(x, more) if divisor && more.iter().all(|(join, _)| *join == Join::Over) => {
                    rest.push((join, *x));
                    rest.extend(more);
                }
                x => rest.push((join, x)),
            }
        }
        self.depth = depth;
        Ok(if rest.is_empty() { first } else { Syntax::Product(Box::new(first), rest) })
    }

    fn signs(&mut self) -> usize {
        let mut count = 0;
        loop {
            if self.eat('-') {
                count += 1;
            } else if !self.eat('+') {
                return count;
            }
        }
    }

    /// `divisor` is whether something is divided by this.
    fn term(&mut self, divisor: bool) -> Result<Syntax, Error> {
        let signs = self.signs();
        let x = self.quotient(divisor)?;
        if signs == 0 {
            return Ok(x);
        }
        Ok(match x {
            // Before the unit, as -5 °C is five below zero and not the opposite of 5 °C.
            Syntax::Measured(x, unit) => Syntax::Measured(Box::new(Syntax::Negative(signs, x)), unit),
            x => Syntax::Negative(signs, Box::new(x)),
        })
    }

    /// A number, which may be a division written without spaces, and its unit.
    fn quotient(&mut self, divisor: bool) -> Result<Syntax, Error> {
        let first = self.factors()?;
        let mut bottoms = vec![];
        if !matches!(first, Syntax::Unit(_)) && !self.at_unit()? {
            while self.is(self.at, '/') && self.is_tight() {
                self.at += 1;
                // Units divide by themselves, so in 6/s/2 m the metres go with the 2.
                if self.at_unit()? {
                    self.at -= 1;
                    break;
                }
                let signs = self.signs();
                let bottom = self.power(true, true)?;
                let bottom = if signs > 0 { Syntax::Negative(signs, Box::new(bottom)) } else { bottom };
                bottoms.push((Join::Over, bottom));
            }
        }
        if !bottoms.is_empty() {
            let measured = self.at_unit()? || self.is(self.at, '%');
            if self.is_attached() && (measured || self.is_factor()?) {
                return self.unclear(measured);
            }
            if measured && divisor {
                return error("it isn't clear what is divided by what: put brackets around part of it");
            }
        }
        let x = if bottoms.is_empty() { first } else { Syntax::Product(Box::new(first), bottoms) };
        if self.is(self.at, '%') {
            self.at += 1;
            self.check_percent()?;
            return Ok(Syntax::Measured(Box::new(x), UnitSyntax::Named("%".into())));
        }
        Ok(match self.unit(false)? {
            Some(unit) => Syntax::Measured(Box::new(x), unit),
            None => x,
        })
    }

    /// `measured` is whether it is a unit that could apply to more than one thing.
    fn unclear<T>(&mut self, measured: bool) -> Result<T, Error> {
        let what = match self.next() {
            Some(Token::Op('%')) => "%".to_string(),
            Some(Token::Name(name)) if !measured => name.clone(),
            Some(Token::Name(_)) => {
                let start = self.at;
                self.unit(false)?;
                let part = |t: &Token| match t {
                    Token::Name(x) | Token::Number(x) => x.clone(),
                    Token::Op(c) | Token::Times(c) => c.to_string(),
                    Token::Raised(n) => format!("^{n}"),
                };
                self.tokens[start..self.at].iter().map(part).collect()
            }
            _ => return error("it isn't clear what is divided by what: put brackets around part of it"),
        };
        Err(Error::Unclear(what))
    }

    /// Things multiplied by being written together, as in 2pi.
    fn factors(&mut self) -> Result<Syntax, Error> {
        let first = self.power(false, true)?;
        let mut rest = vec![];
        while self.is_attached() && self.is_factor()? && !self.at_unit()? {
            rest.push((Join::Beside, self.power(false, true)?));
        }
        Ok(if rest.is_empty() { first } else { Syntax::Product(Box::new(first), rest) })
    }

    /// Whether something that multiplies what is before it starts here.
    fn is_factor(&self) -> Result<bool, Error> {
        Ok(match self.next() {
            Some(Token::Name(name)) => name != "to" && name != "mod",
            Some(Token::Op('(' | '√')) => true,
            Some(Token::Op('|')) => !self.in_bars,
            Some(Token::Number(_)) if !self.is_after_value() => return error("missing operator before a number"),
            Some(Token::Number(_)) => true,
            _ => false,
        })
    }

    /// Whether a number here multiplies what is before it, as in `pi 2` or `(1 + 2)3`. `2 3`
    /// is more likely a typo, and `6 ft 2 in` would be a sum.
    fn is_after_value(&self) -> bool {
        let mut before = self.tokens[..self.at].iter().rev().skip_while(|t| matches!(t, Token::Raised(_)));
        match before.next() {
            Some(Token::Name(name)) => Unit::named(name).is_none(),
            Some(Token::Op(c)) => matches!(c, ')' | '!' | '|'),
            Some(Token::Number(_)) => matches!(self.tokens[self.at - 1], Token::Raised(_)),
            _ => false,
        }
    }

    /// `bare` is whether to leave any % alone, as it might not go with this, and `mixed` is
    /// whether a number here can be a mixed one.
    fn power(&mut self, bare: bool, mixed: bool) -> Result<Syntax, Error> {
        let base = self.postfix(bare, mixed)?;
        if !self.eat('^') {
            return Ok(base);
        }
        Ok(Syntax::Power(Box::new(base), Box::new(self.exponent()?)))
    }

    /// Units don't belong to exponents: `2^3 m` is 8 m.
    fn exponent(&mut self) -> Result<Syntax, Error> {
        self.nested(|p| {
            let signs = p.signs();
            let x = p.power(false, false)?;
            Ok(if signs > 0 { Syntax::Negative(signs, Box::new(x)) } else { x })
        })
    }

    /// A value with any `!`, `%` or raised power after it.
    fn postfix(&mut self, bare: bool, mixed: bool) -> Result<Syntax, Error> {
        let mut x = self.atom(mixed)?;
        let mut count = 0;
        loop {
            if self.eat('!') {
                if self.eat('!') {
                    return error("n!! has two meanings: write (n!)! for the factorial of a factorial");
                }
                x = Syntax::Factorial(Box::new(x));
            } else if !bare && self.eat('%') {
                self.check_percent()?;
                x = Syntax::Percent(Box::new(x));
            } else if let Some(Token::Raised(n)) = self.next() {
                x = Syntax::Raised(Box::new(x), *n);
                self.at += 1;
            } else {
                return Ok(x);
            }
            count += 1;
            if self.depth + count > MAX_DEPTH {
                return error("too deeply nested");
            }
        }
    }

    /// Checks what is after a %. Someone writing 7 % (3) may well want a remainder.
    fn check_percent(&self) -> Result<(), Error> {
        let operator = self.is_word("to") || self.is_word("mod");
        if !operator && matches!(self.next(), Some(Token::Name(_) | Token::Number(_) | Token::Op('(' | '√'))) {
            return error("% means percent, as in 20% * 50; for a remainder, write 7 mod 3");
        }
        Ok(())
    }

    fn atom(&mut self, mixed: bool) -> Result<Syntax, Error> {
        let Some(token) = self.next().cloned() else {
            return error("the expression ends too early");
        };
        self.at += 1;
        match token {
            Token::Number(n) if mixed => self.mixed(n),
            Token::Number(n) => Ok(Syntax::Number(n)),
            Token::Op('(') => {
                let x = self.inside(false)?;
                self.expect(')')?;
                Ok(Syntax::Brackets(Box::new(x)))
            }
            Token::Op('|') => {
                let x = self.inside(true)?;
                self.expect('|')?;
                Ok(Syntax::Bars(Box::new(x)))
            }
            Token::Op('√') => Ok(Syntax::Root(Box::new(self.nested(|p| p.postfix(false, true))?))),
            Token::Op(c) | Token::Times(c) => error(format!("unexpected '{c}'")),
            Token::Raised(_) => error("a raised power needs something before it"),
            Token::Name(name) => self.name(name),
        }
    }

    /// A number, or all of a mixed number such as 1 2/3 if that is what it starts.
    fn mixed(&mut self, whole: String) -> Result<Syntax, Error> {
        let digits = |t: &str| t.chars().all(|c| c.is_ascii_digit());
        let [Token::Number(top), Token::Op('/'), Token::Number(bottom), ..] = &self.tokens[self.at..] else {
            return Ok(Syntax::Number(whole));
        };
        let tight = !self.spaced[self.at + 1] && !self.spaced[self.at + 2];
        if !tight || ![&whole, top, bottom].iter().all(|t| digits(t)) || number(top)? >= number(bottom)? {
            return Ok(Syntax::Number(whole));
        }
        // It isn't clear how much of the number these would apply to.
        let before = self.at.checked_sub(2).map(|i| &self.tokens[i]);
        let after = self.tokens.get(self.at + 3);
        if matches!(before, Some(Token::Op('/' | '√'))) || matches!(after, Some(Token::Op('^' | '!') | Token::Raised(_))) {
            return error("put brackets around a mixed number here, as in (1 2/3)^2");
        }
        let node = Syntax::Mixed(whole, top.clone(), bottom.clone());
        self.at += 3;
        Ok(node)
    }

    fn name(&mut self, name: String) -> Result<Syntax, Error> {
        let is_call = self.is(self.at, '(');
        let is_unit = Unit::named(&name).is_some();
        if let Some(f) = functions::function(&name).filter(|_| is_call || !is_unit) {
            if !self.eat('(') {
                return error(format!("{name} needs brackets, as in {}", f.usage));
            }
            let mut arguments = vec![self.inside(false)?];
            while self.eat(',') {
                arguments.push(self.inside(false)?);
            }
            self.expect(')')?;
            return Ok(Syntax::Call(f, name, arguments));
        }
        if !is_unit {
            return Ok(Syntax::Name(name));
        }
        if let (BEFORE, Some(Token::Number(n))) = (name.as_str(), self.next()) {
            let node = Syntax::Before(n.clone());
            self.at += 1;
            return Ok(node);
        }
        self.at -= 1;
        // After a division only those written next to each other stay together, as it goes
        // from left to right: 6/s/s is 6/s² and not 6/(s/s).
        let beside = self.at > 0 && self.is(self.at - 1, '/');
        let unit = if beside { self.units(|_| false)? } else { self.unit(false)? };
        Ok(Syntax::Unit(unit.expect("there is a unit here")))
    }

    /// Whether there is a unit here.
    fn at_unit(&mut self) -> Result<bool, Error> {
        let from = self.at;
        let found = self.unit_factor()?.is_some();
        self.at = from;
        Ok(found)
    }

    /// What to convert to, if there is a unit here.
    fn target(&mut self) -> Result<Option<Target>, Error> {
        if self.eat('%') {
            return Ok(Some(Target { one: false, unit: UnitSyntax::Named("%".into()) }));
        }
        // Units such as /s can also be written 1/s.
        let one = self.next() == Some(&Token::Number("1".into()));
        self.at += one as usize;
        if !self.eat('/') {
            return Ok(self.unit(true)?.map(|unit| Target { one, unit }));
        }
        let Some(first) = self.unit_factor()? else { return Ok(None) };
        let unit = self.more_units((true, first), |_| true)?;
        Ok(Some(Target { one, unit }))
    }

    /// Units multiplied or divided together, if there are any here. Anything that follows but
    /// isn't a unit is left alone. `loose` is whether there can be spaces around a division.
    fn unit(&mut self, loose: bool) -> Result<Option<UnitSyntax>, Error> {
        self.units(|p| loose || p.is_tight())
    }

    /// `goes_on` is whether an operator here can join two units.
    fn units(&mut self, goes_on: impl Fn(&Self) -> bool) -> Result<Option<UnitSyntax>, Error> {
        match self.unit_factor()? {
            Some(first) => self.more_units((false, first), goes_on).map(Some),
            None => Ok(None),
        }
    }

    fn more_units(&mut self, first: (bool, UnitSyntax), goes_on: impl Fn(&Self) -> bool) -> Result<UnitSyntax, Error> {
        let mut parts = vec![first];
        loop {
            let from = self.at;
            let divide = self.is(self.at, '/');
            if divide || matches!(self.next(), Some(Token::Times(_))) {
                if !goes_on(self) {
                    break;
                }
                self.at += 1;
            }
            match self.unit_factor()? {
                Some(unit) => parts.push((divide, unit)),
                None => {
                    self.at = from;
                    break;
                }
            }
        }
        Ok(if parts.len() == 1 && !parts[0].0 { parts.remove(0).1 } else { UnitSyntax::Product(parts) })
    }

    fn unit_factor(&mut self) -> Result<Option<UnitSyntax>, Error> {
        let from = self.at;
        let unit = match self.next() {
            // min is a function if there is a bracket after it.
            Some(Token::Name(name)) if functions::function(name).is_some() && self.is(self.at + 1, '(') => None,
            Some(Token::Name(name)) => Unit::named(name).map(|_| UnitSyntax::Named(name.clone())),
            Some(Token::Op('(')) if !self.not_units.contains(&from) => {
                self.at += 1;
                let unit = self.nested(|p| p.unit(true))?.filter(|_| self.is(self.at, ')'));
                if unit.is_none() {
                    self.not_units.insert(from);
                }
                unit.map(|unit| UnitSyntax::Brackets(Box::new(unit)))
            }
            _ => None,
        };
        let Some(unit) = unit else {
            self.at = from;
            return Ok(None);
        };
        self.at += 1;
        // Not an inch multiplied by a metre.
        if self.tokens[from] == Token::Name("in".into()) && matches!(self.next(), Some(Token::Name(name)) if name != "to") {
            return error("'in' means inches; use 'to' to convert, as in 5 km to m");
        }
        if let Some(&Token::Raised(n)) = self.next() {
            self.at += 1;
            return Ok(Some(UnitSyntax::Raised(Box::new(unit), n)));
        }
        if !self.eat('^') {
            return Ok(Some(unit));
        }
        Ok(Some(UnitSyntax::Power(Box::new(unit), Box::new(self.exponent()?))))
    }
}
