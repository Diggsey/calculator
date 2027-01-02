//! Exact expression trees and their text form.

use crate::syntax::{Join, ROOTS, Syntax};
use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::{One, Signed, ToPrimitive, Zero};
use std::fmt;

pub(crate) type Q = BigRational;

pub(crate) fn int(n: i64) -> Q {
    Q::from_integer(BigInt::from(n))
}

pub(crate) fn ratio(n: i64, d: i64) -> Q {
    Q::new(BigInt::from(n), BigInt::from(d))
}

/// In order of preference, for when there is nothing else to choose between two forms:
/// asin(3/5) rather than acos(4/5) or atan(3/4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Func {
    Ln,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Sinh,
    Cosh,
    Tanh,
}

impl Func {
    pub const ALL: [Func; 10] =
        [Func::Ln, Func::Sin, Func::Cos, Func::Tan, Func::Asin, Func::Acos, Func::Atan, Func::Sinh, Func::Cosh, Func::Tanh];

    /// How it is written, and what it is called in the rules that search for forms.
    const fn names(self) -> (&'static str, &'static str) {
        match self {
            Func::Ln => ("ln", "Ln"),
            Func::Sin => ("sin", "Sin"),
            Func::Cos => ("cos", "Cos"),
            Func::Tan => ("tan", "Tan"),
            Func::Asin => ("asin", "Asin"),
            Func::Acos => ("acos", "Acos"),
            Func::Atan => ("atan", "Atan"),
            Func::Sinh => ("sinh", "Sinh"),
            Func::Cosh => ("cosh", "Cosh"),
            Func::Tanh => ("tanh", "Tanh"),
        }
    }

    pub fn name(self) -> &'static str {
        self.names().0
    }

    pub fn head(self) -> &'static str {
        self.names().1
    }
}

/// Division is multiplication by a power of -1, and roots are fractional powers.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Expr {
    Num(Q),
    Pi,
    E,
    Add(Vec<Expr>),
    Mul(Vec<Expr>),
    Pow(Box<Expr>, Box<Expr>),
    Call(Func, Box<Expr>),
}

impl Expr {
    pub fn int(n: i64) -> Expr {
        Expr::Num(int(n))
    }

    pub fn pow(self, exponent: Expr) -> Expr {
        Expr::Pow(Box::new(self), Box::new(exponent))
    }

    /// As `powq`, but leaves out a power of one.
    pub fn raised(self, exponent: i64) -> Expr {
        if exponent == 1 { self } else { self.powq(int(exponent)) }
    }

    pub fn powq(self, exponent: Q) -> Expr {
        self.pow(Expr::Num(exponent))
    }

    pub fn negated(self) -> Expr {
        Expr::Mul(vec![Expr::int(-1), self])
    }

    pub fn call(f: Func, arg: Expr) -> Expr {
        Expr::Call(f, Box::new(arg))
    }

    pub fn children(&self) -> Vec<&Expr> {
        match self {
            Expr::Num(_) | Expr::Pi | Expr::E => vec![],
            Expr::Add(xs) | Expr::Mul(xs) => xs.iter().collect(),
            Expr::Pow(a, b) => vec![a, b],
            Expr::Call(_, a) => vec![a],
        }
    }

    pub fn size(&self) -> usize {
        1 + self.children().iter().map(|c| c.size()).sum::<usize>()
    }

    /// How many functions are in it.
    pub fn calls(&self) -> usize {
        self.functions().len()
    }

    /// Every function in it, in order of preference.
    pub fn functions(&self) -> Vec<Func> {
        let mut out: Vec<Func> = self.children().iter().flat_map(|c| c.functions()).collect();
        if let Expr::Call(f, _) = self {
            out.push(*f);
        }
        out.sort();
        out
    }

    /// How many sums are in a product or a power.
    pub fn brackets(&self) -> usize {
        let children = self.children();
        let own = match self {
            Expr::Mul(_) | Expr::Pow(..) => children.iter().filter(|c| matches!(c, Expr::Add(_))).count(),
            _ => 0,
        };
        own + children.iter().map(|c| c.brackets()).sum::<usize>()
    }

    /// The bits in the longest number in it.
    pub fn longest_number(&self) -> u64 {
        let own = if let Expr::Num(q) = self { q.numer().bits().max(q.denom().bits()) } else { 0 };
        self.children().iter().map(|c| c.longest_number()).fold(own, u64::max)
    }

    /// The bits in all of the numbers in it.
    pub fn number_bits(&self) -> u64 {
        let own = if let Expr::Num(q) = self { q.numer().bits() + q.denom().bits() } else { 0 };
        own + self.children().iter().map(|c| c.number_bits()).sum::<u64>()
    }

    /// False if there is something in it that a rule would have simplified, given the chance:
    /// 1 + π − 1, x·x, x/x, x^1 or 1/(x/2). It must be arranged.
    pub fn is_worked_out(&self) -> bool {
        let differ = |xs: Vec<&[Expr]>| xs.iter().enumerate().all(|(i, x)| !xs[..i].contains(x));
        let own = match self {
            Expr::Add(xs) => {
                // Terms can't differ only in the number in front.
                let bodies = xs.iter().map(|x| match x {
                    Expr::Num(_) => &[][..],
                    Expr::Mul(ys) if matches!(ys[0], Expr::Num(_)) => &ys[1..],
                    x => std::slice::from_ref(x),
                });
                differ(bodies.collect()) && !xs.iter().any(|x| matches!(x, Expr::Num(q) if q.is_zero()))
            }
            Expr::Mul(xs) => {
                // √π/π is fine, rather than having a root below the line.
                let bases = xs.iter().flat_map(|x| match x {
                    Expr::Pow(b, e) if matches!(&**e, Expr::Num(q) if q.is_integer()) => match &**b {
                        Expr::Mul(ys) => ys.iter().collect(),
                        b => vec![b],
                    },
                    x => vec![x],
                });
                let bases: Vec<&[Expr]> = bases.filter(|x| !matches!(x, Expr::Num(_))).map(std::slice::from_ref).collect();
                let numbers: Vec<&Expr> = xs.iter().filter(|x| matches!(x, Expr::Num(_))).collect();
                let pointless = |x: &Expr| matches!(x, Expr::Num(q) if q.is_zero() || q.is_one());
                differ(bases) && numbers.len() < 2 && !numbers.into_iter().any(pointless)
            }
            Expr::Pow(b, e) => match (&**b, &**e) {
                (_, Expr::Num(q)) if q.is_one() => false,
                (Expr::Num(n), _) if n.is_one() => false,
                // 2/x rather than 1/(x/2)
                (Expr::Mul(xs), Expr::Num(q)) if q.is_negative() => !matches!(&xs[0], Expr::Num(n) if !n.is_integer()),
                (Expr::Num(_), Expr::Num(q)) => !q.is_integer() || q.abs() > int(8),
                _ => true,
            },
            _ => true,
        };
        own && self.children().into_iter().all(Expr::is_worked_out)
    }

    /// The sum of these, leaving out any zeros.
    pub fn sum(xs: impl IntoIterator<Item = Expr>) -> Expr {
        let mut xs: Vec<Expr> = xs.into_iter().filter(|x| !matches!(x, Expr::Num(q) if q.is_zero())).collect();
        match xs.len() {
            0 => Expr::int(0),
            1 => xs.remove(0),
            _ => Expr::Add(xs),
        }
    }

    /// The product of these, leaving out any ones.
    pub fn product(xs: impl IntoIterator<Item = Expr>) -> Expr {
        let mut xs: Vec<Expr> = xs.into_iter().filter(|x| !matches!(x, Expr::Num(q) if q.is_one())).collect();
        match xs.len() {
            0 => Expr::int(1),
            1 => xs.remove(0),
            _ => Expr::Mul(xs),
        }
    }

    /// The same thing laid out for reading: without sums in sums or products in products, and
    /// with the parts in display order, so that forms which differ only in layout become
    /// equal. This never works anything out, as that is for the rules to do.
    pub fn arranged(&self) -> Expr {
        match self {
            Expr::Num(_) | Expr::Pi | Expr::E => self.clone(),
            Expr::Call(f, a) => Expr::call(*f, a.arranged()),
            Expr::Pow(a, b) => a.arranged().pow(b.arranged()),
            Expr::Add(xs) => {
                let mut terms: Vec<Expr> = xs.iter().flat_map(|x| x.arranged().into_terms()).collect();
                terms.sort_by_cached_key(|x| {
                    let text = x.to_string();
                    (text.starts_with('-'), !matches!(x, Expr::Num(_)), text.chars().count(), text)
                });
                match terms.len() {
                    0 => Expr::int(0),
                    1 => terms.remove(0),
                    _ => Expr::Add(terms),
                }
            }
            Expr::Mul(xs) => {
                let factors = xs.iter().map(Expr::arranged).flat_map(|x| if let Expr::Mul(ys) = x { ys } else { vec![x] });
                let mut factors: Vec<Expr> = factors.collect();
                factors.sort_by_cached_key(|x| {
                    let text = x.to_string();
                    (!matches!(x, Expr::Num(_)), matches!(x, Expr::Add(_)), text.chars().count(), text)
                });
                match factors.len() {
                    0 => Expr::int(1),
                    1 => factors.remove(0),
                    _ => Expr::Mul(factors),
                }
            }
        }
    }

    /// What this adds up. a − (b + c) reads better as a − b − c.
    fn into_terms(self) -> Vec<Expr> {
        match self {
            Expr::Add(xs) => xs,
            Expr::Mul(xs) if matches!(&xs[..], [Expr::Num(q), Expr::Add(_)] if *q == int(-1)) => {
                xs[1].children().into_iter().flat_map(|x| x.with_sign_flipped().into_terms()).collect()
            }
            x => vec![x],
        }
    }

    /// −x, by changing the sign that is in front. It must be arranged, and stays so.
    fn with_sign_flipped(&self) -> Expr {
        let (number, rest) = match self {
            Expr::Num(q) => return Expr::Num(-q),
            Expr::Mul(xs) => match &xs[0] {
                Expr::Num(q) => (-q, &xs[1..]),
                _ => (int(-1), &xs[..]),
            },
            x => (int(-1), std::slice::from_ref(x)),
        };
        Expr::product([Expr::Num(number)].into_iter().chain(rest.iter().cloned()))
    }
}

/// How tightly something written holds together.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Prec {
    Sum,
    Product,
    Power,
    Atom,
}

fn prec(x: &Syntax) -> Prec {
    match x {
        Syntax::Sum(_) => Prec::Sum,
        Syntax::Product(..) | Syntax::Negative(..) => Prec::Product,
        Syntax::Power(..) | Syntax::Root(..) => Prec::Power,
        _ => Prec::Atom,
    }
}

/// −e, if e would be written with a minus sign in front of all of it.
fn negative_exponent(e: &Expr) -> Option<Expr> {
    let is_negative = |x: &Expr| match x {
        Expr::Num(q) => q.is_negative(),
        Expr::Mul(xs) => matches!(&xs[0], Expr::Num(q) if q.is_negative()),
        _ => false,
    };
    match e {
        Expr::Add(xs) if xs.iter().all(is_negative) => Some(Expr::Add(xs.iter().map(Expr::with_sign_flipped).collect())),
        e => is_negative(e).then(|| e.with_sign_flipped()),
    }
}

/// The n for which something to the power of e is an nth root. What was typed can have 1/3 as
/// a division rather than as one number.
fn root_degree(e: &Expr) -> Option<BigInt> {
    let degree = match e {
        Expr::Num(q) if q.numer().is_one() => q.denom(),
        Expr::Pow(b, e) => match (&**b, &**e) {
            (Expr::Num(n), Expr::Num(q)) if n.is_integer() && *q == int(-1) => n.numer(),
            _ => return None,
        },
        Expr::Mul(xs) => match &xs[..] {
            [Expr::Num(one), x] if one.is_one() => return root_degree(x),
            _ => return None,
        },
        _ => return None,
    };
    (*degree > BigInt::one()).then(|| degree.clone())
}

/// The nth root of x, with a sign if there is one for it.
fn root_syntax(x: &Expr, n: BigInt) -> Syntax {
    match n.to_usize() {
        Some(n) if n < ROOTS.len() + 2 => Syntax::Root(n - 2, Box::new(wrap(x, Prec::Atom))),
        _ => Syntax::Call("root".into(), vec![x.syntax(), Syntax::number(n)]),
    }
}

/// How x is written, in brackets if it is any looser than this.
fn wrap(x: &Expr, min: Prec) -> Syntax {
    let x = x.syntax();
    if prec(&x) < min { x.brackets() } else { x }
}

/// Joins factors, leaving out the dot after a number where that reads well.
fn join_factors(factors: Vec<Syntax>) -> Syntax {
    let mut factors = factors.into_iter();
    let first = factors.next().expect("products are never empty");
    let after_number = matches!(first, Syntax::Number(_));
    factors.enumerate().fold(first, |out, (i, x)| {
        // `2e5` would read back as a power of ten, and `2·3` as 23.
        let start = if let Syntax::Power(base, _) = &x { &**base } else { &x };
        let ambiguous = matches!(start, Syntax::Number(_)) || matches!(start, Syntax::Name(name) if name == "e");
        out.joined(if i == 0 && after_number && !ambiguous { Join::Beside } else { Join::Times('·') }, x)
    })
}

fn product_syntax(xs: &[Expr]) -> Syntax {
    let mut coef = Q::one();
    let (mut top, mut bottom) = (vec![], vec![]);
    for x in xs {
        match x {
            Expr::Num(q) => coef *= q,
            Expr::Pow(b, e) => match negative_exponent(e) {
                Some(flipped) => bottom.push(if matches!(&flipped, Expr::Num(q) if q.is_one()) {
                    (**b).clone()
                } else {
                    (**b).clone().pow(flipped)
                }),
                None => top.push(x.clone()),
            },
            _ => top.push(x.clone()),
        }
    }
    let build = |n: BigInt, factors: &[Expr]| {
        let mut parts = vec![];
        if !n.is_one() || factors.is_empty() {
            parts.push(Syntax::number(n));
        }
        parts.extend(factors.iter().map(|f| wrap(f, Prec::Power)));
        parts
    };
    let mut out = join_factors(build(coef.numer().abs(), &top));
    if !coef.denom().is_one() || !bottom.is_empty() {
        let factors = build(coef.denom().clone(), &bottom);
        let single = factors.len() == 1;
        let bottom = join_factors(factors);
        out = out.joined(Join::Over, if single { bottom } else { bottom.brackets() });
    }
    out.signed(coef.is_negative())
}

impl From<&Q> for Syntax {
    fn from(q: &Q) -> Syntax {
        let top = Syntax::number(q.numer().abs());
        let size = if q.is_integer() { top } else { top.joined(Join::Over, Syntax::number(q.denom())) };
        size.signed(q.is_negative())
    }
}

impl Expr {
    /// How this is written.
    pub(crate) fn syntax(&self) -> Syntax {
        match self {
            Expr::Num(q) => q.into(),
            Expr::Pi => Syntax::Name("π".into()),
            Expr::E => Syntax::Name("e".into()),
            Expr::Call(f, a) => Syntax::Call(f.name().into(), vec![a.syntax()]),
            Expr::Add(xs) => {
                let term = |(i, x)| match wrap(x, Prec::Product) {
                    Syntax::Negative(1, x) if i > 0 => (true, *x),
                    x => (false, x),
                };
                Syntax::Sum(xs.iter().enumerate().map(term).collect())
            }
            Expr::Mul(xs) => product_syntax(xs),
            Expr::Pow(_, e) if negative_exponent(e).is_some() => product_syntax(std::slice::from_ref(self)),
            Expr::Pow(b, e) => match root_degree(e) {
                Some(n) => root_syntax(b, n),
                None => wrap(b, Prec::Atom).power(wrap(e, Prec::Atom)),
            },
        }
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.syntax())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arranging_only_changes_the_layout() {
        let (pi, e, two) = (Expr::Pi, Expr::E, Expr::int(2));
        let nested = Expr::Add(vec![pi.clone(), Expr::Add(vec![e.clone(), two.clone()]).negated()]);
        assert_eq!(nested.arranged().to_string(), "π - 2 - e");
        for (x, text) in [
            (Expr::Add(vec![pi.clone(), pi.clone()]), "π + π"),
            (Expr::Mul(vec![pi.clone(), pi.clone()]), "π·π"),
            (Expr::Mul(vec![pi.clone(), pi.clone().powq(int(-1))]), "π/π"),
            (Expr::Mul(vec![two.clone(), Expr::Mul(vec![two.clone(), pi.clone()])]), "4π"),
            (Expr::Add(vec![two.clone(), pi.clone(), two.clone().negated()]), "2 + π - 2"),
        ] {
            assert_eq!(x.arranged().to_string(), text);
            assert!(!x.arranged().is_worked_out(), "{text}");
        }
        for x in [nested, Expr::Mul(vec![pi.clone().powq(ratio(1, 2)), pi.powq(int(-1))]), e.powq(int(2))] {
            assert!(x.arranged().is_worked_out(), "{x}");
        }
    }
}
