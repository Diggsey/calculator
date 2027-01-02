//! Single steps of working something out, each for one kind of sum, product or function.

use super::powers;
use crate::exact::canon::{Atom, Canon, Mono, Res, gather_powers};
use crate::exact::expr::{Q, int, ratio};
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

/// (e^x ± e^−x)/2
pub(crate) fn hyperbolic(x: &Canon, sign: i64) -> Option<Canon> {
    Some(x.exp().ok()?.add(&x.neg().exp().ok()?.scale(&int(sign))).scale(&ratio(1, 2)))
}

pub(crate) fn hyperbolic_tangent(x: &Canon) -> Option<Canon> {
    let square = x.scale(&int(2)).exp().ok()?;
    let one = Canon::num(Q::one());
    square.sub(&one).mul(&square.add(&one).pow(&int(-1)).ok()?).ok()
}
