//! Exact expression trees and their text form.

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

    pub fn from_head(head: &str) -> Option<Func> {
        Func::ALL.into_iter().find(|f| f.head() == head)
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

    /// Flattens nested sums and products, folds their rational parts, and puts
    /// terms in display order, so forms that differ only in layout become equal.
    pub fn tidy(&self) -> Expr {
        match self {
            Expr::Num(_) | Expr::Pi | Expr::E => self.clone(),
            Expr::Call(f, a) => Expr::call(*f, a.tidy()),
            Expr::Pow(a, b) => {
                let (a, b) = (a.tidy(), b.tidy());
                match (&a, &b) {
                    (_, Expr::Num(q)) if q.is_one() => a,
                    (Expr::Num(n), Expr::Num(q)) if !q.is_integer() => whole_root(n, q).map_or(a.pow(b), Expr::Num),
                    // Dividing by a number is part of writing a fraction.
                    (Expr::Num(n), Expr::Num(q)) if *q == int(-1) && !n.is_zero() => Expr::Num(n.recip()),
                    // 1/(x/2) is 2/x.
                    (Expr::Mul(xs), Expr::Num(q)) if *q == int(-1) && matches!(&xs[0], Expr::Num(_)) => {
                        let rest = Expr::Mul(xs[1..].to_vec()).tidy();
                        Expr::Mul(vec![xs[0].clone().pow(b.clone()), rest.pow(b)]).tidy()
                    }
                    _ => a.pow(b),
                }
            }
            Expr::Add(xs) => {
                let mut total = Q::zero();
                let mut rest = vec![];
                for x in xs.iter().map(Expr::tidy) {
                    let parts = match x {
                        Expr::Add(ys) => ys,
                        // a − (b + c) reads better as a − b − c.
                        Expr::Mul(ref ys) => match &ys[..] {
                            [Expr::Num(q), Expr::Add(zs)] if *q == int(-1) => {
                                zs.iter().map(|z| z.clone().negated().tidy()).collect()
                            }
                            _ => vec![x],
                        },
                        _ => vec![x],
                    };
                    for p in parts {
                        if let Expr::Num(q) = p { total += q } else { rest.push(p) }
                    }
                }
                let mut rest = like_terms(rest);
                if !total.is_zero() || rest.is_empty() {
                    rest.push(Expr::Num(total));
                }
                if rest.len() == 1 {
                    return rest.remove(0);
                }
                rest.sort_by_cached_key(|x| {
                    let text = x.to_string();
                    (text.starts_with('-'), !matches!(x, Expr::Num(_)), text.chars().count(), text)
                });
                Expr::Add(rest)
            }
            Expr::Mul(xs) => {
                let mut coef = Q::one();
                let mut rest = vec![];
                for x in xs.iter().map(Expr::tidy) {
                    let parts = if let Expr::Mul(ys) = x { ys } else { vec![x] };
                    for p in parts {
                        if let Expr::Num(q) = p { coef *= q } else { rest.push(p) }
                    }
                }
                let mut rest = like_factors(rest, &mut coef);
                if coef.is_zero() {
                    return Expr::Num(coef);
                }
                rest.sort_by_cached_key(|x| {
                    let text = x.to_string();
                    (matches!(x, Expr::Add(_)), text.chars().count(), text)
                });
                if !coef.is_one() || rest.is_empty() {
                    rest.insert(0, Expr::Num(coef));
                }
                if rest.len() == 1 { rest.remove(0) } else { Expr::Mul(rest) }
            }
        }
    }
}

/// n^q, if n is a small number whose root is exact, as in √9.
fn whole_root(n: &Q, q: &Q) -> Option<Q> {
    let (k, power) = (q.denom().to_u32()?, q.numer().to_i32().filter(|p| p.abs() <= 8)?);
    if !n.is_positive() || n.numer().bits().max(n.denom().bits()) > 64 {
        return None;
    }
    let root = Q::new(n.numer().nth_root(k), n.denom().nth_root(k));
    (root.pow(k as i32) == *n).then(|| root.pow(power))
}

/// Merges terms that differ only in their coefficient. They must be tidy already.
fn like_terms(terms: Vec<Expr>) -> Vec<Expr> {
    let mut seen: Vec<(Expr, Q)> = vec![];
    for t in terms {
        let (body, q) = match &t {
            Expr::Mul(xs) => match &xs[0] {
                Expr::Num(q) if xs.len() == 2 => (xs[1].clone(), q.clone()),
                Expr::Num(q) => (Expr::Mul(xs[1..].to_vec()), q.clone()),
                _ => (t, Q::one()),
            },
            _ => (t, Q::one()),
        };
        match seen.iter_mut().find(|(b, _)| *b == body) {
            Some((_, total)) => *total += q,
            None => seen.push((body, q)),
        }
    }
    let kept = seen.into_iter().filter(|(_, q)| !q.is_zero());
    kept.map(|(b, q)| if q.is_one() { b } else { Expr::Mul(vec![Expr::Num(q), b]).tidy() }).collect()
}

/// Merges powers of the same base. Any that come to plain numbers go into `coef`.
fn like_factors(factors: Vec<Expr>, coef: &mut Q) -> Vec<Expr> {
    let mut seen: Vec<(Expr, Q, Vec<Expr>)> = vec![];
    for f in factors {
        let (base, e) = match &f {
            Expr::Pow(b, e) => match &**e {
                Expr::Num(q) => ((**b).clone(), q.clone()),
                _ => (f.clone(), Q::one()),
            },
            _ => (f.clone(), Q::one()),
        };
        match seen.iter_mut().find(|(b, ..)| *b == base) {
            Some((_, total, parts)) => {
                *total += e;
                parts.push(f);
            }
            None => seen.push((base, e, vec![f])),
        }
    }
    let mut out = vec![];
    for (base, e, parts) in seen {
        // √π/π is kept, rather than having a root in the denominator.
        if parts.len() == 1 || (e.is_negative() && !e.is_integer()) {
            out.extend(parts);
        } else if !e.is_zero() {
            match base.powq(e).tidy() {
                Expr::Num(q) => *coef *= q,
                Expr::Mul(xs) => out.extend(xs),
                x => out.push(x),
            }
        }
    }
    out
}

/// How tightly printed text holds together.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Prec {
    Sum,
    Product,
    Power,
    Atom,
}

fn negative_exponent(e: &Expr) -> Option<Expr> {
    match e {
        Expr::Num(q) if q.is_negative() => Some(Expr::Num(-q)),
        _ => None,
    }
}

fn wrap(x: &Expr, min: Prec) -> String {
    let (text, prec) = render(x);
    if prec < min { format!("({text})") } else { text }
}

/// Joins factors, leaving out the dot after a number where that reads well.
fn join_factors(parts: &[String]) -> String {
    let mut out = String::new();
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            let after_number = i == 1 && parts[0].chars().all(|c| c.is_ascii_digit());
            // `2e5` would read back as a power of ten, and `2·3` as 23.
            let ambiguous = part.starts_with(|c: char| c.is_ascii_digit() || c == 'e');
            if !after_number || ambiguous {
                out.push('·');
            }
        }
        out.push_str(part);
    }
    out
}

fn render_product(xs: &[Expr]) -> (String, Prec) {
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
            parts.push(n.to_string());
        }
        // A lone sum needs no brackets above or below a bar unless it is a denominator.
        parts.extend(factors.iter().map(|f| wrap(f, Prec::Power)));
        (join_factors(&parts), parts.len())
    };
    let sign = if coef.is_negative() { "-" } else { "" };
    let (top, _) = build(coef.numer().abs(), &top);
    let (bottom, count) = build(coef.denom().clone(), &bottom);
    let text = match (bottom.as_str(), count) {
        ("1", _) => format!("{sign}{top}"),
        (_, 1) => format!("{sign}{top}/{bottom}"),
        _ => format!("{sign}{top}/({bottom})"),
    };
    (text, Prec::Product)
}

fn render(x: &Expr) -> (String, Prec) {
    match x {
        Expr::Num(q) if q.is_integer() && !q.is_negative() => (q.to_string(), Prec::Atom),
        Expr::Num(q) => (q.to_string(), Prec::Product),
        Expr::Pi => ("π".into(), Prec::Atom),
        Expr::E => ("e".into(), Prec::Atom),
        Expr::Call(f, a) => (format!("{}({})", f.name(), render(a).0), Prec::Atom),
        Expr::Add(xs) => {
            let mut out = String::new();
            for (i, x) in xs.iter().enumerate() {
                let text = wrap(x, Prec::Product);
                match (i, text.strip_prefix('-')) {
                    (0, _) => out.push_str(&text),
                    (_, Some(rest)) => out.push_str(&format!(" - {rest}")),
                    (_, None) => out.push_str(&format!(" + {text}")),
                }
            }
            (out, Prec::Sum)
        }
        Expr::Mul(xs) => render_product(xs),
        Expr::Pow(b, e) => {
            if negative_exponent(e).is_some() {
                return render_product(std::slice::from_ref(x));
            }
            if matches!(&**e, Expr::Num(q) if *q == ratio(1, 2)) {
                return (format!("√{}", wrap(b, Prec::Atom)), Prec::Power);
            }
            let base = wrap(b, Prec::Atom);
            (format!("{base}^{}", wrap(e, Prec::Atom)), Prec::Power)
        }
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&render(self).0)
    }
}
