//! Reads text such as `2√2 + sin(30 deg)` into an exact expression.

use crate::Error;
use crate::expr::{Expr, Func, Q, ratio};
use num_bigint::BigInt;
use std::collections::BTreeMap;

pub type Vars = BTreeMap<String, Expr>;

const MAX_DEPTH: usize = 200;

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Num(Q),
    Name(String),
    Op(char),
}

const FUNCTIONS: &[&str] = &[
    "sqrt", "cbrt", "root", "exp", "ln", "log10", "log2", "sin", "cos", "tan", "asin", "acos", "atan", "arcsin",
    "arccos", "arctan", "sinh", "cosh", "tanh", "abs",
];
const CONSTANTS: &[&str] = &["pi", "π", "e", "deg"];

/// Names that can't be assigned to.
pub fn is_reserved(name: &str) -> bool {
    FUNCTIONS.contains(&name) || CONSTANTS.contains(&name) || name == "ans"
}

fn error<T>(message: impl Into<String>) -> Result<T, Error> {
    Err(Error::Parse(message.into()))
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
                '+' | '-' | '*' | '/' | '^' | '(' | ')' | ',' | '√' => c,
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
    vars: &'a Vars,
}

pub fn parse(text: &str, vars: &Vars) -> Result<Expr, Error> {
    let mut p = Parser { tokens: tokens(text)?, at: 0, depth: 0, vars };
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
                factors.push(self.unary()?.powq(crate::expr::int(-1)));
            } else if matches!(
                self.tokens.get(self.at),
                Some(Token::Name(_) | Token::Num(_) | Token::Op('(' | '√'))
            ) {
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
        let base = self.atom()?;
        let x = if self.eat('^') { base.pow(self.unary()?) } else { base };
        self.depth -= 1;
        Ok(x)
    }

    fn atom(&mut self) -> Result<Expr, Error> {
        let Some(token) = self.tokens.get(self.at).cloned() else {
            return error("the expression ends too early");
        };
        self.at += 1;
        match token {
            Token::Num(q) => Ok(Expr::Num(q)),
            Token::Op('(') => {
                let x = self.sum()?;
                self.expect(')')?;
                Ok(x)
            }
            Token::Op('√') => {
                self.depth += 1;
                if self.depth > MAX_DEPTH {
                    return error("too deeply nested");
                }
                let x = self.atom()?.powq(ratio(1, 2));
                self.depth -= 1;
                Ok(x)
            }
            Token::Op(c) => error(format!("unexpected '{c}'")),
            Token::Name(name) => self.name(&name),
        }
    }

    fn name(&mut self, name: &str) -> Result<Expr, Error> {
        if FUNCTIONS.contains(&name) {
            if !self.eat('(') {
                return error(format!("{name} needs brackets, as in {name}(2)"));
            }
            let x = self.sum()?;
            let second = if self.eat(',') { Some(self.sum()?) } else { None };
            self.expect(')')?;
            return match (name, second) {
                ("root", Some(n)) => Ok(x.pow(n.powq(crate::expr::int(-1)))),
                ("root", None) => error("root needs two values: root(8, 3) is the cube root of 8"),
                (_, Some(_)) => error(format!("{name} takes one value")),
                (_, None) => Ok(apply(name, x)),
            };
        }
        match name {
            "pi" => Ok(Expr::Pi),
            "e" => Ok(Expr::E),
            "deg" => Ok(Expr::Mul(vec![Expr::Num(ratio(1, 180)), Expr::Pi])),
            _ => match self.vars.get(name) {
                Some(x) => Ok(x.clone()),
                None if name == "ans" => error("there is no previous answer yet"),
                None => error(format!("unknown name '{name}'")),
            },
        }
    }
}

fn apply(name: &str, x: Expr) -> Expr {
    let log = |x: Expr, base: i64| {
        let below = Expr::call(Func::Ln, Expr::int(base)).powq(crate::expr::int(-1));
        Expr::Mul(vec![Expr::call(Func::Ln, x), below])
    };
    match name {
        "sqrt" => x.powq(ratio(1, 2)),
        "cbrt" => x.powq(ratio(1, 3)),
        "exp" => Expr::E.pow(x),
        "ln" => Expr::call(Func::Ln, x),
        "log10" => log(x, 10),
        "log2" => log(x, 2),
        "sin" => Expr::call(Func::Sin, x),
        "cos" => Expr::call(Func::Cos, x),
        "tan" => Expr::call(Func::Tan, x),
        "asin" | "arcsin" => Expr::call(Func::Asin, x),
        "acos" | "arccos" => Expr::call(Func::Acos, x),
        "atan" | "arctan" => Expr::call(Func::Atan, x),
        "sinh" => Expr::call(Func::Sinh, x),
        "cosh" => Expr::call(Func::Cosh, x),
        "tanh" => Expr::call(Func::Tanh, x),
        _ => x.powq(crate::expr::int(2)).powq(ratio(1, 2)), // abs
    }
}
