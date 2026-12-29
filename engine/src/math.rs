//! The layout of a calculation or an answer: what goes over what, and what is raised. It is
//! read from the text, following the same rules as `parse`, so that whatever is drawn shows
//! how the calculator understands it: `10 m / 2 s` has the second below the line,
//! and `1/2 m` has the metre beside it.

use crate::functions;
use crate::units::Unit;

/// Something to draw. Brackets that the layout makes unnecessary have been left out.
#[derive(Clone, Debug, PartialEq)]
pub enum Math {
    Text(String),
    /// Side by side.
    Row(Vec<Math>),
    Fraction(Box<Math>, Box<Math>),
    /// A base, and what is raised.
    Power(Box<Math>, Box<Math>),
    /// The degree, unless it is a square root, and what is inside.
    Root(Option<Box<Math>>, Box<Math>),
    Brackets(Box<Math>),
    /// The size of something, between upright lines.
    Bars(Box<Math>),
}

const MAX_DEPTH: usize = 100;

/// Whether something has a unit, as far as can be told without working it out.
#[derive(Clone, Copy, PartialEq)]
enum Measured {
    Yes,
    No,
    /// It has a stored value in it, or units inside brackets that might cancel.
    Maybe,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(String),
    Name(String),
    Op(char),
    Raised(String),
}

fn raised_digit(c: char) -> Option<char> {
    "⁰¹²³⁴⁵⁶⁷⁸⁹".chars().position(|d| d == c).and_then(|i| char::from_digit(i as u32, 10))
}

/// The tokens, and whether there is a space before each one.
fn tokens(text: &str) -> Option<(Vec<Token>, Vec<bool>)> {
    let chars: Vec<char> = text.chars().collect();
    let digit = |i: usize| chars.get(i).is_some_and(char::is_ascii_digit);
    let is = |i: usize, c: char| chars.get(i) == Some(&c);
    let mut out = vec![];
    let mut spaced = vec![];
    let mut space = false;
    let mut i = 0;
    while i < chars.len() {
        if out.len() > spaced.len() {
            spaced.push(std::mem::take(&mut space));
        }
        let (c, from) = (chars[i], i);
        let since = |i: usize| chars[from..i].iter().collect::<String>();
        if c.is_whitespace() {
            space = true;
            i += 1;
        } else if digit(i) || (c == '.' && digit(i + 1)) {
            while digit(i) {
                i += 1;
            }
            if is(i, '.') {
                i += 1;
                while digit(i) {
                    i += 1;
                }
            }
            let signed = (is(i + 1, '+') || is(i + 1, '-')) && digit(i + 2);
            if (is(i, 'e') || is(i, 'E')) && (digit(i + 1) || signed) {
                i += 2;
                while digit(i) {
                    i += 1;
                }
            }
            i += is(i, '…') as usize;
            out.push(Token::Number(since(i)));
        } else if c == '⁻' || raised_digit(c).is_some() {
            i += 1;
            while chars.get(i).copied().and_then(raised_digit).is_some() {
                i += 1;
            }
            let plain = since(i).chars().map(|c| raised_digit(c).unwrap_or('−')).collect();
            out.push(Token::Raised(plain));
        } else if c == '*' && is(i + 1, '*') {
            out.push(Token::Op('^'));
            i += 2;
        } else if c == '°' || (matches!(c, 'Δ' | '∆') && is(i + 1, '°')) {
            i += 1 + (c != '°') as usize;
            i += (is(i, 'C') || is(i, 'F')) as usize;
            out.push(Token::Name(since(i).replace('∆', "Δ")));
        } else if c == 'π' {
            out.push(Token::Name("π".into()));
            i += 1;
        } else if c.is_alphabetic() || c == '_' {
            let part = |c: char| (c.is_alphanumeric() || c == '_') && c != 'π' && raised_digit(c).is_none();
            while chars.get(i).is_some_and(|c| part(*c)) {
                i += 1;
            }
            out.push(Token::Name(since(i)));
        } else {
            out.push(Token::Op(match c {
                '÷' => '/',
                '−' => '-',
                '+' | '-' | '*' | '×' | '·' | '/' | '^' | '(' | ')' | ',' | '√' | '!' | '%' | '|' | '=' | '≈' => c,
                _ => return None,
            }));
            i += 1;
        }
    }
    spaced.resize(out.len(), space);
    Some((out, spaced))
}

fn text(s: &str) -> Math {
    Math::Text(s.into())
}

fn row(parts: Vec<Math>) -> Math {
    let mut out = vec![];
    for part in parts {
        match part {
            Math::Row(xs) => out.extend(xs),
            x => out.push(x),
        }
    }
    if out.len() == 1 { out.remove(0) } else { Math::Row(out) }
}

impl Math {
    /// Reads a calculation, an answer, or part of one. Anything that isn't understood comes
    /// back as it was.
    pub fn read(from: &str) -> Math {
        let read = || {
            let (tokens, spaced) = tokens(from)?;
            let mut r = Reader { tokens, spaced, at: 0, depth: 0, in_bars: false, in_exponent: false };
            let math = r.line()?;
            (r.at == r.tokens.len()).then_some(math)
        };
        read().unwrap_or_else(|| text(from))
    }

    /// Without brackets around all of it, for where the layout does their job.
    fn bare(self) -> Math {
        match self {
            Math::Brackets(x) => *x,
            x => x,
        }
    }
}

/// Follows `Parser` a step at a time. `None` is for anything it wouldn't accept.
struct Reader {
    tokens: Vec<Token>,
    spaced: Vec<bool>,
    at: usize,
    depth: usize,
    in_bars: bool,
    in_exponent: bool,
}

impl Reader {
    fn next(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn eat(&mut self, c: char) -> bool {
        let hit = self.next() == Some(&Token::Op(c));
        self.at += hit as usize;
        hit
    }

    fn eat_name(&mut self, name: &str) -> bool {
        let hit = matches!(self.next(), Some(Token::Name(n)) if n == name);
        self.at += hit as usize;
        hit
    }

    fn deeper(&mut self) -> Option<()> {
        self.depth += 1;
        (self.depth <= MAX_DEPTH).then_some(())
    }

    fn line(&mut self) -> Option<Math> {
        if let [Token::Name(name), Token::Op('='), ..] = &self.tokens[..] {
            let start = text(&format!("{name} = "));
            self.at = 2;
            return Some(row(vec![start, self.whole()?]));
        }
        self.whole()
    }

    fn whole(&mut self) -> Option<Math> {
        let mut parts = vec![];
        if self.eat('≈') {
            parts.push(text("≈ "));
        }
        parts.push(self.sum()?);
        while self.eat_name("to") {
            parts.push(text(" to "));
            if self.next() == Some(&Token::Number("1".into())) {
                self.at += 1;
                parts.push(text("1"));
            }
            if self.eat('%') {
                parts.push(text("%"));
                continue;
            }
            if self.next() != Some(&Token::Op('/')) {
                parts.push(self.unit()?);
                continue;
            }
            loop {
                if self.eat('/') {
                    parts.push(text("/"));
                } else if self.eat('*') || self.eat('·') || self.eat('×') {
                    parts.push(text("·"));
                } else {
                    break;
                }
                parts.push(self.unit()?);
            }
        }
        Some(row(parts))
    }

    fn inside(&mut self, bars: bool) -> Option<Math> {
        let bars = std::mem::replace(&mut self.in_bars, bars);
        let exponent = std::mem::take(&mut self.in_exponent);
        let x = self.whole()?;
        (self.in_bars, self.in_exponent) = (bars, exponent);
        Some(x)
    }

    fn sum(&mut self) -> Option<Math> {
        self.deeper()?;
        let mut parts = vec![self.product()?];
        loop {
            if self.eat('+') {
                parts.push(text(" + "));
            } else if self.eat('-') {
                parts.push(text(" − "));
            } else {
                break;
            }
            parts.push(self.product()?);
        }
        self.depth -= 1;
        Some(row(parts))
    }

    fn product(&mut self) -> Option<Math> {
        // The sign of a fraction goes beside it and not on top.
        let start = self.at;
        let sign = self.signs();
        let mut parts = vec![self.power(true, false)?];
        // Whether every division since the last × is written without spaces.
        let mut close = true;
        loop {
            if matches!(self.next(), Some(Token::Op('*' | '×' | '·'))) {
                close = true;
            }
            if self.eat('*') {
                parts.extend([text(" × "), self.unary()?]);
            } else if self.eat('×') {
                parts.extend([text("×"), self.unary()?]);
            } else if self.eat('·') {
                parts.extend([text("·"), self.unary()?]);
            } else if self.eat('/') {
                let measured = self.measured(start);
                let from = self.at;
                let mut bottom = self.signed(measured != Measured::Yes)?;
                let tight = !self.is_spaced(from - 1) && !self.is_spaced(from);
                close &= tight;
                let attached = !self.is_spaced(self.at);
                let mut suffix = if measured == Measured::Yes {
                    None
                } else if self.eat('%') {
                    Some(text("%"))
                } else {
                    self.suffix()
                };
                if attached && !tight {
                    // It goes with the number below the line.
                    if let Some(unit) = suffix.take() {
                        bottom = row(vec![bottom, unit]);
                    }
                } else if measured == Measured::Maybe
                    && let Some(unit) = suffix
                {
                    // It isn't known whether the unit would go below the line.
                    parts.extend([text(if tight { "/" } else { " / " }), bottom, unit]);
                    continue;
                } else if suffix.is_some() && (attached || !close) {
                    return None;
                }
                let top = row(parts).bare();
                parts = vec![Math::Fraction(Box::new(top), Box::new(bottom.bare()))];
                parts.extend(suffix);
            } else if self.eat_name("mod") {
                close = true;
                parts.extend([text(" mod "), self.unary()?]);
            } else if matches!(self.next(), Some(Token::Name(name)) if name != "to")
                || matches!(self.next(), Some(Token::Op('(' | '√')))
                || (matches!(self.next(), Some(Token::Number(_))) && self.after_value())
                || (!self.in_bars && self.next() == Some(&Token::Op('|')))
            {
                let number = matches!(parts.last(), Some(Math::Text(t)) if t.ends_with(|c: char| c.is_ascii_digit()));
                let brackets = self.next() == Some(&Token::Op('('));
                if !number && !brackets {
                    parts.push(text(" "));
                }
                parts.push(self.power(false, false)?);
            } else {
                break;
            }
        }
        Some(row(sign.into_iter().chain(parts).collect()))
    }

    fn is_spaced(&self, at: usize) -> bool {
        self.spaced.get(at).is_some_and(|s| *s)
    }

    fn measured(&self, start: usize) -> Measured {
        let mut depth = 0;
        let mut out = Measured::No;
        // Without the division sign.
        for i in start..self.at - 1 {
            match &self.tokens[i] {
                Token::Op('(') => depth += 1,
                Token::Op(')') => depth -= 1,
                Token::Op('%') => out = Measured::Maybe,
                Token::Name(name) => {
                    let call = functions::function(name).filter(|_| self.tokens[i + 1] == Token::Op('('));
                    if let Some(f) = call {
                        // These give an angle.
                        if ["asin", "acos", "atan"].contains(&f.name) {
                            out = Measured::Maybe;
                        }
                    } else if Unit::named(name).is_some() {
                        if depth == 0 {
                            return Measured::Yes;
                        }
                        out = Measured::Maybe;
                    } else if name != "mod" && functions::constant(name).is_none() {
                        out = Measured::Maybe;
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// Whether a number here multiplies what is before it.
    fn after_value(&self) -> bool {
        let mut before = self.tokens[..self.at].iter().rev().skip_while(|t| matches!(t, Token::Raised(_)));
        match before.next() {
            Some(Token::Name(name)) => Unit::named(name).is_none(),
            Some(Token::Op(c)) => matches!(c, ')' | '!' | '|'),
            Some(Token::Number(_)) => matches!(self.tokens[self.at - 1], Token::Raised(_)),
            _ => false,
        }
    }

    fn signs(&mut self) -> Option<Math> {
        let mut signs = String::new();
        loop {
            if self.eat('-') {
                signs.push('−');
            } else if !self.eat('+') {
                return (!signs.is_empty()).then_some(Math::Text(signs));
            }
        }
    }

    fn unary(&mut self) -> Option<Math> {
        self.signed(false)
    }

    /// `bare` is whether to leave any unit after it alone.
    fn signed(&mut self, bare: bool) -> Option<Math> {
        let sign = self.signs();
        let x = self.power(false, bare)?;
        Some(match sign {
            Some(sign) => row(vec![sign, x]),
            None => x,
        })
    }

    /// `first` is whether nothing is multiplied by this from the left.
    fn power(&mut self, first: bool, bare: bool) -> Option<Math> {
        self.deeper()?;
        let mut x = self.postfix(bare)?;
        if self.eat('^') {
            x = Math::Power(Box::new(x), Box::new(self.exponent()?));
        }
        if !self.in_exponent
            && !bare
            && let Some(unit) = self.suffix()
        {
            // The line of a fraction shows where it ends. After another number, though, it
            // would look like a mixed number.
            if first && matches!(&x, Math::Brackets(inside) if matches!(**inside, Math::Fraction(..))) {
                x = x.bare();
            }
            x = row(vec![x, unit]);
        }
        self.depth -= 1;
        Some(x)
    }

    fn exponent(&mut self) -> Option<Math> {
        let outer = std::mem::replace(&mut self.in_exponent, true);
        let x = self.unary()?;
        self.in_exponent = outer;
        Some(x.bare())
    }

    fn postfix(&mut self, bare: bool) -> Option<Math> {
        let mut x = self.atom()?;
        loop {
            if self.eat('!') {
                x = row(vec![x, text("!")]);
            } else if !bare && self.eat('%') {
                x = row(vec![x, text("%")]);
            } else if let Some(Token::Raised(n)) = self.next().cloned() {
                self.at += 1;
                x = Math::Power(Box::new(x), Box::new(Math::Text(n)));
            } else {
                return Some(x);
            }
        }
    }

    fn atom(&mut self) -> Option<Math> {
        let token = self.next()?.clone();
        self.at += 1;
        match token {
            Token::Number(n) => Some(self.mixed(n)),
            Token::Op('(') => {
                let x = self.inside(false)?;
                self.eat(')').then(|| Math::Brackets(Box::new(x)))
            }
            Token::Op('|') => {
                let x = self.inside(true)?;
                self.eat('|').then(|| Math::Bars(Box::new(x)))
            }
            Token::Op('√') => {
                self.deeper()?;
                let x = self.postfix(false)?.bare();
                self.depth -= 1;
                Some(Math::Root(None, Box::new(x)))
            }
            Token::Name(name) => self.name(&name),
            _ => None,
        }
    }

    /// The fraction goes straight after the whole part of a mixed number, such as 1 2/3.
    fn mixed(&mut self, whole: String) -> Math {
        let digits = |t: &str| t.chars().all(|c| c.is_ascii_digit());
        if let [Token::Number(top), Token::Op('/'), Token::Number(bottom), ..] = &self.tokens[self.at..]
            && [&whole, top, bottom].iter().all(|t| digits(t))
        {
            let fraction = Math::Fraction(Box::new(text(top)), Box::new(text(bottom)));
            self.at += 3;
            return Math::Row(vec![Math::Text(whole), fraction]);
        }
        Math::Text(whole)
    }

    fn name(&mut self, name: &str) -> Option<Math> {
        let is_call = self.next() == Some(&Token::Op('('));
        if let Some(f) = functions::function(name).filter(|_| is_call || Unit::named(name).is_none()) {
            if !self.eat('(') {
                return None;
            }
            let mut arguments = vec![self.inside(false)?];
            while self.eat(',') {
                arguments.push(self.inside(false)?);
            }
            if !self.eat(')') {
                return None;
            }
            if arguments.len() == 1 && ["sqrt", "cbrt", "abs"].contains(&f.name) {
                let x = Box::new(arguments.remove(0));
                return Some(match f.name {
                    "sqrt" => Math::Root(None, x),
                    "cbrt" => Math::Root(Some(Box::new(text("3"))), x),
                    _ => Math::Bars(x),
                });
            }
            if arguments.len() == 2 && f.name == "root" {
                let degree = Box::new(arguments.remove(1));
                return Some(Math::Root(Some(degree), Box::new(arguments.remove(0))));
            }
            let mut inside = vec![];
            for (i, x) in arguments.into_iter().enumerate() {
                if i > 0 {
                    inside.push(text(", "));
                }
                inside.push(x);
            }
            return Some(row(vec![text(name), Math::Brackets(Box::new(row(inside)))]));
        }
        if functions::constant(name).is_some() {
            let symbol = match name {
                "pi" => "π",
                "tau" => "τ",
                "phi" => "φ",
                name => name,
            };
            return Some(text(symbol));
        }
        if let ("pH", Some(Token::Number(n))) = (name, self.next().cloned()) {
            self.at += 1;
            return Some(Math::Text(format!("pH {n}")));
        }
        if Unit::named(name).is_some() {
            self.at -= 1;
            return self.unit();
        }
        Some(text(name))
    }

    /// A unit after a number, with the space between them.
    fn suffix(&mut self) -> Option<Math> {
        let attached = matches!(self.next(), Some(Token::Name(name)) if name == "°");
        let unit = self.unit()?;
        Some(if attached { unit } else { row(vec![text(" "), unit]) })
    }

    fn unit(&mut self) -> Option<Math> {
        // After a division only those written next to each other stay together.
        let divided = self.at > 0 && self.tokens[self.at - 1] == Token::Op('/');
        let mut parts = vec![self.unit_factor()?];
        loop {
            if divided && matches!(self.next(), Some(Token::Op('/' | '*' | '·' | '×'))) {
                return Some(row(parts));
            }
            let from = self.at;
            let sign = if self.eat('/') {
                "/"
            } else {
                let _ = self.eat('*') || self.eat('·') || self.eat('×');
                "·"
            };
            match self.unit_factor() {
                Some(unit) => parts.extend([text(sign), unit]),
                None => {
                    self.at = from;
                    return Some(row(parts));
                }
            }
        }
    }

    /// Leaves everything as it was if there is no unit here.
    fn unit_factor(&mut self) -> Option<Math> {
        let (from, depth) = (self.at, self.depth);
        let unit = self.unit_atom();
        if unit.is_none() {
            (self.at, self.depth) = (from, depth);
        }
        let unit = unit?;
        if let Some(Token::Raised(n)) = self.next().cloned() {
            self.at += 1;
            return Some(Math::Power(Box::new(unit), Box::new(Math::Text(n))));
        }
        if !self.eat('^') {
            return Some(unit);
        }
        let exponent = self.exponent()?;
        Some(Math::Power(Box::new(unit), Box::new(exponent)))
    }

    fn unit_atom(&mut self) -> Option<Math> {
        let token = self.next()?.clone();
        self.at += 1;
        match token {
            Token::Name(name) => {
                let call = functions::function(&name).is_some() && self.next() == Some(&Token::Op('('));
                (!call && Unit::named(&name).is_some()).then_some(Math::Text(name))
            }
            Token::Op('(') => {
                self.deeper()?;
                let unit = self.unit()?;
                self.depth -= 1;
                self.eat(')').then(|| Math::Brackets(Box::new(unit)))
            }
            _ => None,
        }
    }
}
