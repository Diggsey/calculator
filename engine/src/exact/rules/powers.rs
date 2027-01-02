//! Finds simpler ways to write roots, quotients and logarithms of sums.
//!
//! A sum can be a power of something that isn't obvious from its terms:
//! 3 + 2√2 = (1 + √2)², 1 + cos(2a) = 2·cos²(a) and sin⁴(a) + 4cos²(a) = (1 + cos²(a))².

use super::denest::denest;
use super::factor::{Factors, factorize, factorize_in};
use super::{field, trig};
use crate::exact::cache::{Cache, cached};
use crate::exact::canon::{Atom, Canon, Res, factor, single};
use crate::exact::expr::{Q, int};
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive};

thread_local! {
    static POWERS: Cache<(Canon, Q), Option<Canon>> = const { Cache::new() };
    static LOGS: Cache<Canon, Option<Canon>> = const { Cache::new() };
}

/// x^q, written as simply as these can.
pub(crate) fn power(x: &Canon, q: &Q) -> Res<Canon> {
    let y = x.pow(q)?;
    Ok(simplify(&y).unwrap_or(y))
}

/// ln(x), written as simply as these can.
pub(crate) fn log(x: &Canon) -> Res<Canon> {
    let y = x.ln()?;
    Ok(simplify(&y).unwrap_or(y))
}

/// The same value with simpler roots, quotients and logarithms, if there are any.
pub(crate) fn simplify(x: &Canon) -> Option<Canon> {
    let can_change = |(a, e): (&Atom, &Q)| match a {
        Atom::Sum(_) => !e.is_integer() || e.is_negative(),
        Atom::Ln(s) => s.0.len() > 1,
        _ => false,
    };
    if !x.atoms().any(can_change) {
        return None;
    }
    let mut changed = false;
    let mut out = Canon::default();
    for (m, q) in &x.0 {
        let mut term = Canon::num(q.clone());
        for (a, e) in m {
            let found = match a {
                _ if !can_change((a, e)) => None,
                Atom::Sum(s) => sum_power(s, e).ok()?,
                Atom::Ln(s) => sum_log(s).ok()?.and_then(|y| y.pow(e).ok()),
                _ => None,
            };
            changed |= found.is_some();
            let factor = found.unwrap_or_else(|| Canon::term(Q::one(), single(a.clone(), e.clone())));
            term = term.mul(&factor).ok()?;
        }
        out = out.add(&term);
    }
    changed.then(|| out.cancel().ok())?.filter(|y| y != x)
}

/// s^q for a positive sum, if there is a simpler way to write it.
fn sum_power(s: &Canon, q: &Q) -> Res<Option<Canon>> {
    cached(&POWERS, (s.clone(), q.clone()), |(s, q)| find_power(s, q))
}

fn find_power(s: &Canon, q: &Q) -> Res<Option<Canon>> {
    // Anything inside comes first, as that can be what hides a power.
    if let Some(inner) = simplify(s) {
        return power(&inner, q).map(Some);
    }
    let whole = q.floor();
    if whole.is_negative()
        && let Some(inverse) = field::inverse(s)?
    {
        return Ok(Some(power(&inverse, &-&whole)?.mul(&power(s, &(q - whole))?)?));
    }
    if let Some(root) = s.half_angle_root()? {
        return power(&root.size()?, &(q * int(2))).map(Some);
    }
    for k in [2, 3, 5, 7] {
        if q.denom().is_multiple_of(&k.into())
            && let Some(root) = denest(s, k)?
        {
            // The root of a positive number is positive for even k, so take its size.
            // This tends to give (√6 + √2)/2, which is √2·(1 + √3)/2, and the √2 can cancel.
            let (outer, inner) = root.size()?.split_common();
            let e = q * int(k);
            return Ok(Some(power(&outer, &e)?.mul(&power(&inner, &e)?)?));
        }
    }
    for (k, _) in factor(q.denom()) {
        if let Some(k) = k.to_i64()
            && let Some(root) = field::root(s, k)
        {
            return power(&root, &(q * int(k))).map(Some);
        }
    }
    let Some(found) = factors(s)? else { return Ok(None) };
    let mut out = power(&found.outer, q)?;
    for (part, k) in found.sums {
        out = out.mul(&power(&part, &(q * int(k)))?)?;
    }
    Ok(Some(out))
}

/// ln(s) for a positive sum, if there is a simpler way to write it.
fn sum_log(s: &Canon) -> Res<Option<Canon>> {
    cached(&LOGS, s.clone(), find_log)
}

fn find_log(s: &Canon) -> Res<Option<Canon>> {
    if let Some(inner) = simplify(s) {
        return log(&inner).map(Some);
    }
    let (base, n) = field::primitive(s, &Canon::default());
    if n > 1 {
        return Ok(Some(log(&base)?.scale(&int(n))));
    }
    if let Some(root) = s.half_angle_root()? {
        return Ok(Some(log(&root.size()?)?.scale(&int(2))));
    }
    let Some(found) = factors(s)? else { return Ok(None) };
    let mut out = log(&found.outer)?;
    for (part, k) in found.sums {
        out = out.add(&log(&part)?.scale(&int(k)));
    }
    Ok(Some(out))
}

/// The factors of a sum, including powers of sums that multiple angles hide.
fn factors(s: &Canon) -> Res<Option<Factors>> {
    let plain = factorize(s)?;
    if plain.as_ref().is_some_and(has_power) {
        return Ok(plain);
    }
    Ok(hidden_powers(s)?.or(plain))
}

fn has_power(f: &Factors) -> bool {
    f.sums.iter().any(|(_, k)| *k > 1)
}

/// The factors of a sum if some are repeated, which multiple angles can hide.
fn hidden_powers(s: &Canon) -> Res<Option<Factors>> {
    let Some(y) = trig::with_common_angle(s) else { return Ok(None) };
    if y != *s
        && let Some(found) = factorize(&y)?.filter(has_power)
    {
        return Ok(Some(found));
    }
    for (polynomial, sine) in trig::in_one_sine(&y) {
        if let Some(found) = factorize_in(&polynomial, &sine)?.filter(has_power) {
            return Ok(Some(found));
        }
    }
    Ok(None)
}
