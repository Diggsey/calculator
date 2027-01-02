//! Single steps of working something out, each for one kind of sum, product or function.

use super::powers;
use crate::exact::canon::{Atom, Canon, Mono, Res, canon_direct, gather_powers};
use crate::exact::expr::{Expr, Func, Q, int, ratio};
use num_traits::One;

/// Something to a power or under a root: √8 = 2√2, 1/(1 + √2) = √2 − 1 and
/// √(π² + π³) = π·√(1 + π).
pub(crate) fn power(x: &Canon, q: &Q) -> Option<Canon> {
    powers::power(x, q).ok()
}

/// Something to a power that isn't a plain number.
pub(crate) fn exponential(x: &Canon, y: &Canon) -> Option<Canon> {
    let whole = || -> Res<Canon> {
        match y.as_num() {
            Some(q) => powers::power(x, &q),
            None => powers::log(x)?.mul(y)?.exp(),
        }
    };
    whole().ok()
}

/// One sum over another that divides it, or the other way up.
pub(crate) fn quotient(x: &Canon, by: &Canon) -> Option<Canon> {
    if x.0.len() < 2 || by.0.len() < 2 {
        return None;
    }
    if let Some(y) = x.divide(by).ok()? {
        return Some(y);
    }
    by.divide(x).ok()??.pow(&int(-1)).ok()
}

/// The sum of two values, where some of their terms join or cancel:
/// sinh(1) + cosh(1) = e.
pub(crate) fn sum(x: &Canon, y: &Canon) -> Option<Canon> {
    let sum = gather_powers(x.add(y));
    (sum.0.len() <= x.0.len().max(y.0.len())).then_some(sum)
}

/// A number times a value, or the product of two powers of whole numbers, which can be too
/// long to multiply out.
pub(crate) fn number_product(x: &Canon, y: &Canon) -> Option<Canon> {
    let is_number = |x: &Canon| x.only_term().is_some_and(|(m, _): (&Mono, &Q)| m.keys().all(|a| matches!(a, Atom::Int(_))));
    let one = |x: &Canon| x.as_num().is_some_and(|q| q.is_one());
    let scaled = (x.as_num().is_some() || y.as_num().is_some()) && !one(x) && !one(y);
    (scaled || is_number(x) && is_number(y)).then(|| x.mul(y).ok())?
}

pub(crate) fn sine(x: &Canon) -> Option<Canon> {
    x.sin().ok()
}

pub(crate) fn cosine(x: &Canon) -> Option<Canon> {
    x.cos().ok()
}

pub(crate) fn log(x: &Canon) -> Option<Canon> {
    powers::log(x).ok()
}

/// The same value with every function written in terms of ln, sin, cos, atan and powers of e.
pub(crate) fn define(x: &Canon) -> Option<Canon> {
    has_call(x).then(|| canon_direct(&defined(&x.to_expr())).ok())?
}

fn has_call(x: &Canon) -> bool {
    x.atoms().any(|(a, _)| match a {
        Atom::Call(..) => true,
        Atom::Ln(y) | Atom::Sin(y) | Atom::Cos(y) | Atom::Atan(y) | Atom::Sum(y) => has_call(y),
        Atom::Exp(m) => has_call(&Canon::term(Q::one(), m.clone())),
        Atom::Int(_) | Atom::Pi | Atom::Unknown => false,
    })
}

fn defined(x: &Expr) -> Expr {
    let (f, a) = match x {
        Expr::Num(_) | Expr::Pi | Expr::E => return x.clone(),
        Expr::Add(xs) => return Expr::Add(xs.iter().map(defined).collect()),
        Expr::Mul(xs) => return Expr::Mul(xs.iter().map(defined).collect()),
        Expr::Pow(b, e) => return Expr::Pow(Box::new(defined(b)), Box::new(defined(e))),
        Expr::Call(f, a) => (*f, defined(a)),
    };
    let half = |x: Expr| Expr::Mul(vec![Expr::Num(ratio(1, 2)), x]);
    let over = |x: Expr, y: Expr| Expr::Mul(vec![x, y.powq(int(-1))]);
    let exp = |k: i64| Expr::E.pow(Expr::Mul(vec![Expr::int(k), a.clone()]));
    let asin = || {
        let square = Expr::Mul(vec![Expr::int(-1), a.clone(), a.clone()]);
        let root = Expr::Add(vec![Expr::int(1), square]).powq(ratio(1, 2));
        Expr::call(Func::Atan, over(a.clone(), root))
    };
    match f {
        Func::Sinh => half(Expr::Add(vec![exp(1), exp(-1).negated()])),
        Func::Cosh => half(Expr::Add(vec![exp(1), exp(-1)])),
        Func::Tanh => over(Expr::Add(vec![exp(2), Expr::int(-1)]), Expr::Add(vec![exp(2), Expr::int(1)])),
        Func::Tan => over(Expr::call(Func::Sin, a.clone()), Expr::call(Func::Cos, a)),
        Func::Asin => asin(),
        Func::Acos => Expr::Add(vec![half(Expr::Pi), asin().negated()]),
        Func::Ln | Func::Sin | Func::Cos | Func::Atan => Expr::call(f, a),
    }
}
