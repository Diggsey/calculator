//! Splits text into numbers, names and signs.

use crate::Error;
use crate::exact::expr::Q;
use crate::syntax::ROOTS;
use num_bigint::BigInt;

/// Powers of ten past this aren't worth writing out.
const MAX_EXPONENT: i64 = 10_000;

/// Part of some text, as the grammar has it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Token {
    Number(String),
    Name(String),
    Times(char),
    Op(char),
    /// A sign for a root, by its position in `ROOTS`.
    Root(usize),
    /// A raised number, as in 3².
    Raised(i64),
}

pub(crate) fn error<T>(message: impl Into<String>) -> Result<T, Error> {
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
pub(crate) fn tokens(text: &str, shown: bool) -> Result<(Vec<Token>, Vec<bool>), Error> {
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
                c @ ('+' | '-' | '/' | '^' | '(' | ')' | ',' | '!' | '%' | '|') => Token::Op(c),
                c @ ('=' | '≈') if shown => Token::Op(c),
                c if ROOTS.contains(&c) => Token::Root(ROOTS.iter().position(|r| *r == c).unwrap_or_default()),
                c => return error(format!("unexpected '{c}'")),
            },
        };
        out.push(token);
        spaced.push(std::mem::take(&mut space));
    }
    Ok((out, spaced))
}
