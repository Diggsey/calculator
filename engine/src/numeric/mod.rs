//! Evaluates expressions to any precision with a proven error bound.
//!
//! `real` has the numbers, which are intervals. `ball` has the arithmetic below them.

mod ball;
mod real;

pub(crate) use ball::Ball;

use crate::Error;
use crate::exact::expr::{Expr, Func, Q};
use ball::{pi, quarter_turn};
use num_bigint::BigInt;
use num_traits::{One, Signed, ToPrimitive, Zero};
use real::Real;

/// The precision limit for deciding a sign, in bits, for expressions without long numbers.
pub(crate) const MAX_SIGN_BITS: u64 = 8_192;
/// The limit whatever is in the expression.
const MAX_BITS: u64 = 100_000;
/// Longer whole numbers than this aren't worked out by rounding.
const MAX_WHOLE_BITS: u64 = 100_000;

/// The most bits worth using. Long numbers in an expression, such as 10^-3000, can cancel
/// that many digits of each other, and then some.
fn limit(x: &Expr) -> u64 {
    (MAX_SIGN_BITS + 4 * x.number_bits()).min(MAX_BITS)
}

/// Evaluates to about `w` significant bits. `None` means that is not enough to finish.
pub(crate) fn real(x: &Expr, w: u64) -> Option<Real> {
    crate::stop::check();
    match x {
        Expr::Num(q) => Some(Real::rational(q, w)),
        Expr::Pi => Some(Real::fixed(pi(w), w)),
        Expr::E => Real::int(1).exp(w),
        Expr::Add(xs) => xs.iter().try_fold(Real::int(0), |a, x| a.add(&real(x, w)?, w)),
        Expr::Mul(xs) => xs.iter().try_fold(Real::int(1), |a, x| a.mul(&real(x, w)?, w)),
        Expr::Pow(b, e) => {
            let base = real(b, w)?;
            if let Expr::Num(q) = &**e
                && let (Some(n), Some(k)) = (q.numer().abs().to_u64(), q.denom().to_u32())
                && k <= 64
            {
                let root = if k == 1 { base } else { base.root(k, w)? };
                let y = root.powi(n, w)?;
                return if q.is_negative() { y.inv(w) } else { Some(y) };
            }
            real(e, w)?.mul(&base.ln(w)?, w)?.exp(w)
        }
        Expr::Call(f, a) => {
            let a = real(a, w)?;
            match f {
                Func::Ln => a.ln(w),
                Func::Sin => a.sin(w),
                Func::Cos => a.cos(w),
                Func::Tan => a.sin(w)?.mul(&a.cos(w)?.inv(w)?, w),
                Func::Atan => a.atan(w),
                Func::Sinh => a.hyperbolic(-1, w),
                Func::Cosh => a.hyperbolic(1, w),
                Func::Tanh => a.hyperbolic(-1, w)?.mul(&a.hyperbolic(1, w)?.inv(w)?, w),
                Func::Asin => a.asin(w),
                Func::Acos => Real::fixed(quarter_turn(w), w).add(&a.asin(w)?.neg(), w),
            }
        }
    }
}

/// The value in units of 2^-p.
pub(crate) fn enclose(x: &Expr, p: u64) -> Option<Ball> {
    real(x, p)?.to_fixed(p)
}

/// The proven sign, or `None` if the value is too close to zero to tell.
pub(crate) fn sign(x: &Expr) -> Option<i32> {
    sign_within(x, limit(x))
}

pub(crate) fn sign_within(x: &Expr, max_bits: u64) -> Option<i32> {
    precisions(64, max_bits).find_map(|w| real(x, w)?.sign())
}

/// Doubles from `least` up to `most`.
fn precisions(least: u64, most: u64) -> impl Iterator<Item = u64> {
    std::iter::successors(Some(least), |w| Some(w * 2)).take_while(move |w| w / 2 < most).map(move |w| w.min(most.max(least)))
}

/// The largest whole number that is no more than x. If this many bits aren't enough to tell
/// which one it is, then it gives the two that it is between.
pub(crate) fn floor(x: &Expr, max_bits: u64) -> Result<(BigInt, BigInt), Error> {
    let size = [64, 512, 4096].into_iter().find_map(|w| real(x, w)?.top()).and_then(|top| top.max(0.into()).to_u64());
    let size = size.filter(|n| *n <= MAX_WHOLE_BITS).ok_or(Error::TooLarge)?;
    let mut found = None;
    for bits in precisions(64, max_bits) {
        let p = size + bits;
        if let Some(t) = enclose(x, p) {
            let (least, most): (BigInt, BigInt) = (t.lo() >> p, t.hi() >> p);
            let settled = least == most;
            found = Some((least, most));
            if settled {
                break;
            }
        }
    }
    found.ok_or(Error::Undetermined)
}

/// The only fraction that x might be equal to, going by this many bits, if it is a fraction
/// of a reasonable length. Nothing else that short would be anywhere near as close.
pub(crate) fn nearby_fraction(x: &Expr, bits: u64) -> Option<Q> {
    let x = enclose(x, bits)?;
    let unit = BigInt::from(1) << bits;
    let (mut lo, mut hi) = (Q::new(x.lo(), unit.clone()), Q::new(x.hi(), unit));
    // Its continued fraction, as far as both ends agree.
    let mut wholes = vec![];
    while lo.ceil() > hi {
        if wholes.len() as u64 > bits / 2 {
            return None;
        }
        let whole = lo.floor();
        (lo, hi) = ((&hi - &whole).recip(), (&lo - &whole).recip());
        wholes.push(whole);
    }
    let found = wholes.into_iter().rev().fold(lo.ceil(), |x, whole| whole + x.recip());
    (found.denom().bits() <= bits / 4).then_some(found)
}

/// Compares two expressions to about 50 digits. `None` if that can't be settled.
pub(crate) fn agree(a: &Expr, b: &Expr) -> Option<bool> {
    const MATCH: u64 = 166;
    for w in precisions(192, MAX_SIGN_BITS) {
        if let (Some(x), Some(y)) = (real(a, w), real(b, w))
            && let Some(gap) = x.add(&y.neg(), w)
        {
            match gap.sign() {
                Some(0) => return Some(true),
                Some(_) => return Some(false),
                None => {}
            }
            // The gap may be zero; accept once it is tiny next to the values themselves.
            if let (Some(gap), Some(size)) = (gap.top(), x.top())
                && gap <= size.max(0.into()) - MATCH
            {
                return Some(true);
            }
        }
    }
    None
}

/// A value written in base ten.
pub(crate) enum Decimal {
    /// digits[0].digits[1..] × 10^exponent, truncated. If not `certain`, the last digit
    /// may be one out.
    Digits { negative: bool, digits: String, exponent: i64, certain: bool },
    /// ±10^exponent, when the exponent is itself too long to write out.
    Power { negative: bool, exponent: Box<Decimal> },
    /// Not zero to any precision tried, but known to be smaller than 10^-places.
    NearZero { places: u64 },
    /// The precision needed is out of reach, as for the sine of an enormous number.
    Unknown,
}

/// The digits of a fraction, which are certain without having to round anything.
fn fraction(q: &Q, significant: usize) -> Decimal {
    let (digits, exponent) = leading(q.numer().abs(), q.denom().clone(), significant);
    Decimal::Digits { negative: q.is_negative(), digits, exponent, certain: true }
}

pub(crate) fn decimal(x: &Expr, significant: usize) -> Decimal {
    if let Expr::Num(q) = x
        && !q.is_zero()
    {
        return fraction(q, significant);
    }
    let least = 64 + significant as u64 * 4;
    let most = (least.max(1024) * 8).max(limit(x));
    let mut last = Decimal::Unknown;
    for w in precisions(least, most) {
        if let Some(r) = real(x, w) {
            if let Some(d) = in_base_ten(&r, significant, w) {
                if is_certain(&d) {
                    return d;
                }
                last = d;
            } else if let Some(top) = r.top()
                && let Some(bits) = (-top).to_u64()
                && bits >= 64
            {
                last = Decimal::NearZero { places: bits * 30102 / 100_000 };
            }
        }
    }
    last
}

fn is_certain(d: &Decimal) -> bool {
    match d {
        Decimal::Digits { certain, .. } => *certain,
        Decimal::Power { exponent, .. } => is_certain(exponent),
        _ => false,
    }
}

/// `None` if the sign isn't settled at this precision.
fn in_base_ten(r: &Real, significant: usize, w: u64) -> Option<Decimal> {
    let negative = match r.sign()? {
        0 => return None,
        s => s < 0,
    };
    if let Real::Near { ball, exp } = r
        && let Some(p) = (-exp).to_i64().filter(|p| p.abs() < 40_000)
    {
        let (a, z) = (ball.lo().abs(), ball.hi().abs());
        let first = truncated(&a, p, significant);
        let second = truncated(&z, p, significant);
        let certain = first == second;
        return Some(Decimal::Digits { negative, digits: second.0, exponent: second.1, certain });
    }
    let ln10 = Real::int(10).ln(w)?;
    let log = r.log_size(w)?.mul(&ln10.inv(w)?, w)?;
    // Exponents up to 15 digits are written out; the rest become a power of a power.
    if log.top().is_some_and(|t| t < 50.into()) {
        let fixed = log.to_fixed(w)?;
        let whole = fixed.lo() >> w;
        if whole != fixed.hi() >> w {
            return None;
        }
        let part = Ball::new(&fixed.mid - (&whole << w), fixed.rad);
        let lead = Real::fixed(part, w).mul(&ln10, w)?.exp(w)?;
        return match in_base_ten(&lead, significant, w)? {
            Decimal::Digits { digits, exponent: 0, certain, .. } => {
                Some(Decimal::Digits { negative, digits, exponent: whole.to_i64()?, certain })
            }
            _ => None,
        };
    }
    Some(Decimal::Power { negative, exponent: Box::new(in_base_ten(&log, significant, w)?) })
}

/// Leading decimal digits of m·2^-p, and the power of ten of the first.
fn truncated(m: &BigInt, p: i64, significant: usize) -> (String, i64) {
    let one = BigInt::one();
    if p >= 0 { leading(m.clone(), one << p, significant) } else { leading(m << -p, one, significant) }
}

/// Leading decimal digits of top/bottom, and the power of ten of the first.
fn leading(mut top: BigInt, mut bottom: BigInt, significant: usize) -> (String, i64) {
    // log10(2) as a fraction gives an estimate that is at most a few places out.
    let guess = (top.bits() as i64 - bottom.bits() as i64) * 30103 / 100_000;
    let places = significant as i64 + 2 - guess;
    if places >= 0 {
        top *= BigInt::from(10).pow(places as u32)
    } else {
        bottom *= BigInt::from(10).pow(-places as u32)
    }
    let mut text = (top / bottom).to_string();
    let exponent = text.len() as i64 - 1 - places;
    text.truncate(significant);
    (text, exponent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exact::expr::{int, ratio};

    #[test]
    fn nearby_fractions() {
        let root = Expr::int(2).powq(ratio(1, 2));
        for q in [ratio(-7, 3), ratio(0, 1), ratio(5, 1), ratio(1, 1_000_003), ratio(-355, 113)] {
            // √2·√2 isn't a fraction as far as its digits can say.
            let x = Expr::Mul(vec![Expr::Num(&q / int(2)), root.clone(), root.clone()]);
            assert_eq!(nearby_fraction(&x, 256), Some(q));
        }
        for x in [root, Expr::Pi, Expr::E.negated()] {
            assert_eq!(nearby_fraction(&x, 256), None, "{x}");
        }
    }
}
