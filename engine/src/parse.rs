//! Reads text such as `2√2 + sin(30 deg)` into an exact expression.

use crate::expr::{Expr, Q, int, ratio};
use crate::{Error, functions};
use num_bigint::BigInt;
use std::collections::BTreeMap;

pub type Vars = BTreeMap<String, Expr>;

const MAX_DEPTH: usize = 200;

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Num(Q),
    Name(String),
    Op(char),
    /// A raised number, as in 3².
    Raised(i64),
}

/// Names that can't be assigned to.
pub fn is_reserved(name: &str) -> bool {
    functions::function(name).is_some() || functions::constant(name).is_some() || name == "ans"
}

fn error<T>(message: impl Into<String>) -> Result<T, Error> {
    Err(Error::Parse(message.into()))
}

fn raised_digit(c: char) -> Option<i64> {
    "⁰¹²³⁴⁵⁶⁷⁸⁹".chars().position(|d| d == c).map(|i| i as i64)
}

fn tokens(text: &str) -> Result<Vec<Token>, Error> {
    let chars: Vec<char> = text.chars().collect();
    let digit = |i: usize| chars.get(i).is_some_and(|c| c.is_ascii_digit());
    let mut out = vec![];
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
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
        } else if c == 'π' {
            out.push(Token::Name("pi".into()));
            i += 1;
        } else if c.is_alphabetic() || c == '_' {
            let from = i;
            while chars.get(i).is_some_and(|c| (c.is_alphanumeric() || *c == '_') && *c != 'π') {
                i += 1;
            }
            out.push(Token::Name(chars[from..i].iter().collect()));
        } else {
            out.push(Token::Op(match c {
                '×' | '·' => '*',
                '÷' => '/',
                '−' => '-',
                '+' | '-' | '*' | '/' | '^' | '(' | ')' | ',' | '√' | '!' | '%' | '°' | '|' => c,
                _ => return error(format!("unexpected '{c}'")),
            }));
            i += 1;
        }
    }
    Ok(out)
}

struct Parser<'a> {
    tokens: Vec<Token>,
    at: usize,
    depth: usize,
    /// Whether the next `|` closes a pair rather than opening one.
    in_bars: bool,
    vars: &'a Vars,
}

pub fn parse(text: &str, vars: &Vars) -> Result<Expr, Error> {
    let mut p = Parser { tokens: tokens(text)?, at: 0, depth: 0, in_bars: false, vars };
    if p.tokens.is_empty() {
        return error("nothing to calculate");
    }
    let x = p.sum()?;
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

    fn sum(&mut self) -> Result<Expr, Error> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return error("too deeply nested");
        }
        let mut terms = vec![self.product()?];
        loop {
            if self.eat('+') {
                terms.push(self.product()?);
            } else if self.eat('-') {
                terms.push(self.product()?.negated());
            } else {
                break;
            }
        }
        self.depth -= 1;
        Ok(if terms.len() == 1 { terms.remove(0) } else { Expr::Add(terms) })
    }

    fn product(&mut self) -> Result<Expr, Error> {
        let mut factors = vec![self.unary()?];
        loop {
            if self.eat('*') {
                factors.push(self.unary()?);
            } else if self.eat('/') {
                factors.push(self.unary()?.powq(int(-1)));
            } else if self.tokens.get(self.at) == Some(&Token::Name("mod".into())) {
                self.at += 1;
                let left = Expr::Mul(std::mem::take(&mut factors));
                factors.push(functions::remainder(&left, &self.unary()?)?);
            } else if matches!(
                self.tokens.get(self.at),
                Some(Token::Name(_) | Token::Num(_) | Token::Op('(' | '√'))
            ) || (!self.in_bars && self.tokens.get(self.at) == Some(&Token::Op('|')))
            {
                // `2 3` is more likely a typo than a product.
                if matches!(self.tokens[self.at], Token::Num(_)) {
                    return error("missing operator before a number");
                }
                factors.push(self.power()?);
            } else {
                break;
            }
        }
        Ok(if factors.len() == 1 { factors.remove(0) } else { Expr::Mul(factors) })
    }

    fn unary(&mut self) -> Result<Expr, Error> {
        let mut negative = false;
        loop {
            if self.eat('-') {
                negative = !negative;
            } else if !self.eat('+') {
                break;
            }
        }
        let x = self.power()?;
        Ok(if negative { x.negated() } else { x })
    }

    fn power(&mut self) -> Result<Expr, Error> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return error("too deeply nested");
        }
        let base = self.postfix()?;
        let x = if self.eat('^') { base.pow(self.unary()?) } else { base };
        self.depth -= 1;
        Ok(x)
    }

    /// A value with any `!`, `%`, `°` or raised power after it.
    fn postfix(&mut self) -> Result<Expr, Error> {
        let mut x = self.atom()?;
        loop {
            if self.eat('!') {
                if self.eat('!') {
                    return error("n!! has two meanings: write (n!)! for the factorial of a factorial");
                }
                x = functions::factorial(&x)?;
            } else if self.eat('%') {
                // Someone writing 7 % (3) may well want a remainder.
                if matches!(self.tokens.get(self.at), Some(Token::Name(_) | Token::Num(_) | Token::Op('(' | '√'))) {
                    return error("% means percent, as in 20% * 50; for a remainder, write 7 mod 3");
                }
                x = Expr::Mul(vec![Expr::Num(ratio(1, 100)), x]);
            } else if self.eat('°') {
                x = Expr::Mul(vec![x, functions::degree()]);
            } else if let Some(Token::Raised(n)) = self.tokens.get(self.at) {
                x = x.powq(int(*n));
                self.at += 1;
            } else {
                return Ok(x);
            }
        }
    }

    fn atom(&mut self) -> Result<Expr, Error> {
        let Some(token) = self.tokens.get(self.at).cloned() else {
            return error("the expression ends too early");
        };
        self.at += 1;
        match token {
            Token::Num(q) => Ok(Expr::Num(q)),
            Token::Op('(') => {
                let bars = std::mem::take(&mut self.in_bars);
                let x = self.sum()?;
                self.expect(')')?;
                self.in_bars = bars;
                Ok(x)
            }
            Token::Op('|') => {
                let bars = std::mem::replace(&mut self.in_bars, true);
                let x = self.sum()?;
                self.expect('|')?;
                self.in_bars = bars;
                Ok(x.powq(int(2)).powq(ratio(1, 2)))
            }
            Token::Op('√') => {
                self.depth += 1;
                if self.depth > MAX_DEPTH {
                    return error("too deeply nested");
                }
                let x = self.postfix()?.powq(ratio(1, 2));
                self.depth -= 1;
                Ok(x)
            }
            Token::Op(c) => error(format!("unexpected '{c}'")),
            Token::Raised(_) => error("a raised power needs something before it"),
            Token::Name(name) => self.name(&name),
        }
    }

    fn name(&mut self, name: &str) -> Result<Expr, Error> {
        if let Some(f) = functions::function(name) {
            if !self.eat('(') {
                return error(format!("{name} needs brackets, as in {}", f.usage));
            }
            let bars = std::mem::take(&mut self.in_bars);
            let mut arguments = vec![self.sum()?];
            while self.eat(',') {
                arguments.push(self.sum()?);
            }
            self.expect(')')?;
            self.in_bars = bars;
            return f.apply(&arguments);
        }
        if let Some(c) = functions::constant(name) {
            return Ok((c.value)());
        }
        match self.vars.get(name) {
            Some(x) => Ok(x.clone()),
            None if name == "ans" => error("there is no previous answer yet"),
            None => error(format!("unknown name '{name}'")),
        }
    }
}
