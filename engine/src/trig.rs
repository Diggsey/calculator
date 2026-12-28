//! Trigonometric identities, all from one rule:
//!
//!   cos a · cos b = ½(cos(a + b) + cos(a − b)),   with sin a = cos(a − π/2)
//!
//! Applied until no products are left, it turns any polynomial in sines and cosines into
//! a sum of single ones. Equal polynomials give the same sum, so the multiple-angle,
//! half-angle and addition formulas need no rules of their own.

use crate::Error;
use crate::algebraic;
use crate::canon::{Atom, Canon, Mono, merge, single};
use crate::expr::{Q, int, ratio};
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};
use std::collections::{BTreeMap, BTreeSet};

type Res<T> = Result<T, Error>;

/// Limits on the work done for one expression.
const MAX_DEGREE: i64 = 24;
const MAX_MULTIPLE: i64 = 24;
/// Factoring polynomials in a sine of a higher degree than this is slow.
const MAX_SINE_DEGREE: i64 = 8;

pub fn is_wave(a: &Atom) -> bool {
    matches!(a, Atom::Sin(_) | Atom::Cos(_))
}

/// The angle a such that this atom is cos(a).
pub fn as_cosine(a: &Atom) -> Option<Canon> {
    match a {
        Atom::Cos(x) => Some(x.clone()),
        Atom::Sin(x) => Some(x.add(&Canon::num_pi(ratio(-1, 2)))),
        _ => None,
    }
}

/// Rewrites products of waves as sums. Waves in denominators are left where they are.
pub fn product_to_sum(x: &Canon) -> Res<Canon> {
    let mut out = Canon::default();
    for (m, q) in &x.0 {
        let (waves, rest): (Mono, Mono) =
            m.clone().into_iter().partition(|(a, e)| is_wave(a) && e.is_positive() && e.is_integer());
        // Coefficient of cos(angle), starting from cos(0) = 1.
        let mut sum = BTreeMap::from([(Canon::default(), q.clone())]);
        for (atom, e) in &waves {
            let angle = as_cosine(atom).expect("filtered to waves");
            let times = e.to_i64().filter(|n| *n <= MAX_DEGREE).ok_or(Error::TooComplex)?;
            for _ in 0..times {
                let mut next: BTreeMap<Canon, Q> = BTreeMap::new();
                for (a, k) in sum {
                    for b in [angle.clone(), angle.scale(&int(-1))] {
                        *next.entry(a.add(&b)).or_insert_with(Q::zero) += &k * ratio(1, 2);
                    }
                }
                if next.len() > 200 {
                    return Err(Error::TooComplex);
                }
                sum = next;
            }
        }
        let rest = Canon(BTreeMap::from([(rest, Q::one())]));
        for (angle, k) in sum {
            out = out.add(&angle.cos()?.scale(&k).mul_plain(&rest)?);
        }
    }
    algebraic::resolve(join_shifts(&out)?)
}

/// Rewrites every angle as a multiple of a shared smaller one, so that common factors
/// can cancel: sin(2)/cos(1) becomes 2·sin(1).
fn common_angle(x: &Canon, halved: bool) -> Res<Canon> {
    let mut units: BTreeMap<Mono, Q> = BTreeMap::new();
    let angles = x.0.keys().flatten().filter_map(|(a, _)| match a {
        Atom::Sin(y) | Atom::Cos(y) => Some(y),
        _ => None,
    });
    for (m, q) in angles.flat_map(|y| &y.0) {
        let unit = units.entry(m.clone()).or_insert_with(|| q.abs());
        *unit = Q::new(unit.numer().gcd(q.numer()), unit.denom().lcm(q.denom()));
    }
    if halved {
        units.values_mut().for_each(|u| *u = &*u * ratio(1, 2));
    }
    let mut out = Canon::default();
    for (m, q) in &x.0 {
        let mut term = Canon::num(q.clone());
        for (atom, e) in m {
            let factor = match atom {
                Atom::Cos(y) => expand(y, &units)?.0.pow(e)?,
                Atom::Sin(y) => expand(y, &units)?.1.pow(e)?,
                _ => Canon(BTreeMap::from([(single(atom.clone(), e.clone()), Q::one())])),
            };
            term = term.mul(&factor)?;
        }
        out = out.add(&term);
    }
    algebraic::resolve(out.cancel()?)
}

/// The cosine and sine of an angle, in terms of those of its units.
fn expand(angle: &Canon, units: &BTreeMap<Mono, Q>) -> Res<(Canon, Canon)> {
    let turn = |(c, s): &(Canon, Canon), (d, t): &(Canon, Canon)| -> Res<(Canon, Canon)> {
        let minus = |x: Canon| x.scale(&int(-1));
        Ok((
            c.mul_plain(d)?.add(&minus(s.mul_plain(t)?)),
            s.mul_plain(d)?.add(&c.mul_plain(t)?),
        ))
    };
    let mut out = (Canon::num(Q::one()), Canon::default());
    for (m, q) in &angle.0 {
        let part = |q: &Q| Canon(BTreeMap::from([(m.clone(), q.clone())]));
        if *m == single(Atom::Pi, Q::one()) {
            out = turn(&out, &(part(q).cos()?, part(q).sin()?))?;
            continue;
        }
        let unit = &units[m];
        let times = (q / unit).to_i64().filter(|n| n.abs() <= MAX_MULTIPLE).ok_or(Error::TooComplex)?;
        let step = part(&(unit * int(times.signum())));
        let step = (step.cos()?, step.sin()?);
        for _ in 0..times.abs() {
            out = turn(&out, &step)?;
        }
    }
    Ok(out)
}

/// Everything that divides some term, to the power needed to clear it.
fn denominators(x: &Canon) -> Mono {
    let mut clear = Mono::new();
    for (atom, e) in x.0.keys().flatten().filter(|(_, e)| e.is_negative()) {
        let most = clear.entry(atom.clone()).or_insert_with(Q::zero);
        *most = (-e).ceil().max(most.clone());
    }
    clear
}

/// Merges before expanding, so that a denominator meets its own power and cancels.
fn times(x: &Canon, by: &Mono) -> Res<Canon> {
    let mut out = Canon::default();
    for (m, q) in &x.0 {
        out = out.add(&crate::canon::settle(q.clone(), merge(m, by, 1))?);
    }
    Ok(out)
}

/// Multiplies through by the denominators, which are already known not to be zero. The
/// result is zero exactly when `x` is.
pub fn clear_denominators(x: &Canon) -> Res<Canon> {
    let mut x = x.clone();
    // Multiplying out one denominator can bring up another nested inside it.
    for _ in 0..4 {
        let clear = denominators(&x);
        if clear.is_empty() {
            break;
        }
        x = times(&x, &clear)?;
    }
    Ok(x)
}

/// The number a fraction is equal to, if its top is a multiple of its bottom once both
/// are in standard form.
fn constant(x: &Canon) -> Option<Q> {
    let (top, bottom) = fraction(x)?;
    let (top, bottom) = (product_to_sum(&top).ok()?, product_to_sum(&bottom).ok()?);
    if top.0.is_empty() {
        return Some(Q::zero());
    }
    let (m, q) = bottom.0.iter().next()?;
    let ratio = top.0.get(m)? / q;
    (top == bottom.scale(&ratio)).then_some(ratio)
}

/// x as top/bottom, with no denominators left in either.
pub fn fraction(x: &Canon) -> Option<(Canon, Canon)> {
    let (mut top, mut bottom) = (x.clone(), Canon::num(Q::one()));
    for _ in 0..4 {
        let clear = denominators(&top);
        if clear.is_empty() {
            break;
        }
        top = times(&top, &clear).ok()?;
        bottom = bottom.mul_plain(&times(&Canon::num(Q::one()), &clear).ok()?).ok()?;
    }
    Some((top, bottom))
}

/// How complicated a form is: number of terms, then the powers in them.
fn weight(x: &Canon) -> (usize, Q) {
    let powers = x.0.keys().flatten().filter(|(a, _)| is_wave(a) || matches!(a, Atom::Sum(_)));
    (x.0.len(), powers.map(|(_, e)| e.abs()).sum())
}

/// Other ways to write `x` using the identities. Any that are too long are left out.
pub fn alternatives(x: &Canon) -> Vec<Canon> {
    if !x.0.keys().flatten().any(|(a, _)| is_wave(a)) {
        return vec![];
    }
    let mut out = standard_forms(x);
    // These read well but hide the angles that proofs need to compare, so they are only
    // ever offered for display.
    out.extend([common_angle(x, true), sum_to_product(x)].into_iter().flatten().filter(|y| y != x));
    out
}

/// x with every angle a multiple of a shared one.
pub fn with_common_angle(x: &Canon) -> Option<Canon> {
    x.0.keys().flatten().any(|(a, _)| is_wave(a)).then(|| common_angle(x, false).ok())?
}

/// Ways to write x as a polynomial in one sine, each with that sine. Its place is taken by
/// `Atom::Unknown`, as even powers of a sine itself always turn into cosines.
pub fn in_one_sine(x: &Canon) -> Vec<(Canon, Canon)> {
    let squared = x.0.keys().flatten().filter_map(|(a, e)| match a {
        Atom::Cos(u) if *e >= int(2) => Some(u.clone()),
        _ => None,
    });
    let angles: BTreeSet<Canon> = squared.collect();
    let degree = |m: &Mono| m.iter().filter(|(a, _)| is_wave(a)).map(|(_, e)| e.abs()).sum::<Q>();
    if x.0.keys().any(|m| degree(m) > int(MAX_SINE_DEGREE)) {
        return vec![];
    }
    let plain = |a: Atom, e: Q| Canon(BTreeMap::from([(single(a, e), Q::one())]));
    let write = |u: &Canon| -> Res<Canon> {
        let square = Canon::num(Q::one()).add(&plain(Atom::Unknown, int(2)).scale(&int(-1)));
        let mut out = Canon::default();
        for (m, q) in &x.0 {
            let mut term = Canon::num(q.clone());
            for (atom, e) in m {
                let factor = match atom {
                    Atom::Sin(v) if v == u => plain(Atom::Unknown, e.clone()),
                    Atom::Cos(v) if v == u && e.is_positive() && e.is_integer() => {
                        let pairs = (e / int(2)).floor();
                        let left = e - &pairs * int(2);
                        let rest = if left.is_zero() { Canon::num(Q::one()) } else { plain(atom.clone(), left) };
                        square.pow(&pairs)?.mul_plain(&rest)?
                    }
                    _ => plain(atom.clone(), e.clone()),
                };
                term = term.mul_plain(&factor)?;
            }
            out = out.add(&term);
        }
        Ok(out)
    };
    let sine = |u: &Canon| plain(Atom::Sin(u.clone()), Q::one());
    angles.iter().filter_map(|u| Some((write(u).ok()?, sine(u)))).collect()
}

/// Waves of one angle shifted by three or more different fractions of π depend on each
/// other, so they are all written using the plain angle.
fn join_shifts(x: &Canon) -> Res<Canon> {
    let shift = |m: &Mono| {
        let mut waves = m.iter().filter(|(a, e)| is_wave(a) && e.is_one());
        let (atom, _) = waves.next()?;
        let (r, angle) = as_cosine(atom)?.split_pi();
        waves.next().is_none().then(|| (merge(m, &single(atom.clone(), Q::one()), -1), angle, r))
    };
    let mut groups: BTreeMap<(Mono, Canon), Vec<(&Mono, Q)>> = BTreeMap::new();
    for m in x.0.keys() {
        if let Some((others, angle, r)) = shift(m)
            && !angle.0.is_empty()
        {
            groups.entry((others, angle)).or_default().push((m, r));
        }
    }
    let mut out = x.clone();
    for ((others, angle), terms) in groups.iter().filter(|(_, t)| t.len() > 2) {
        let others = Canon(BTreeMap::from([(others.clone(), Q::one())]));
        for (m, r) in terms {
            let q = out.0.remove(*m).unwrap_or_else(Q::zero);
            let r = Canon::num_pi(r.clone());
            let wave = angle.cos()?.mul(&r.cos()?)?.add(&angle.sin()?.mul(&r.sin()?)?.scale(&int(-1)));
            out = out.add(&wave.mul(&others)?.scale(&q));
        }
    }
    Ok(out)
}

/// The rewrites that are safe to build on.
fn standard_forms(x: &Canon) -> Vec<Canon> {
    [product_to_sum(x), common_angle(x, false)].into_iter().flatten().filter(|y| y != x).collect()
}

/// cos a + cos b = 2·cos((a + b)/2)·cos((a − b)/2), and the like for a difference.
fn sum_to_product(x: &Canon) -> Res<Canon> {
    let waves: Option<Vec<(Canon, Q)>> = x
        .0
        .iter()
        .map(|(m, q)| {
            let (atom, e) = m.iter().next()?;
            (m.len() == 1 && e.is_one()).then(|| Some((as_cosine(atom)?, q.clone())))?
        })
        .collect();
    let Some([(a, p), (b, q)]) = waves.as_deref() else { return Ok(x.clone()) };
    if p.abs() != q.abs() {
        return Ok(x.clone());
    }
    let mean = a.add(b).scale(&ratio(1, 2));
    let gap = a.add(&b.scale(&int(-1))).scale(&ratio(1, 2));
    let product = if p == q {
        mean.cos()?.mul_plain(&gap.cos()?)?
    } else {
        mean.sin()?.mul_plain(&gap.sin()?)?.scale(&int(-1))
    };
    Ok(product.scale(&(p * int(2))))
}

/// Writes a sum of fractions as one fraction, returned as its top and bottom.
pub fn single_fraction(x: &Canon) -> Option<(Canon, Vec<Canon>)> {
    let mut bottom = Mono::new();
    for (atom, e) in x.0.keys().flatten().filter(|(_, e)| e.is_negative()) {
        let most = bottom.entry(atom.clone()).or_insert_with(Q::zero);
        *most = (-e).max(most.clone());
    }
    if x.0.len() < 2 || bottom.is_empty() {
        return None;
    }
    let mut top = Canon::default();
    for (m, q) in &x.0 {
        top = top.add(&crate::canon::settle(q.clone(), merge(m, &bottom, 1)).ok()?);
    }
    let bottom = Canon(BTreeMap::from([(bottom, Q::one())]));
    let mut bottoms = vec![bottom.clone()];
    // sin(1)·cos(1) below the line is better as sin(2)/2.
    bottoms.extend(product_to_sum(&bottom).ok().filter(|y| *y != bottom && y.0.len() == 1));
    // Half angles below the line can cancel those of 1 − cos above it.
    bottoms.extend(common_angle(&bottom, true).ok().filter(|y| *y != bottom && y.0.len() == 1));
    Some((simplify(top), bottoms))
}

/// Replaces `x` by a simpler equal form if the identities give one.
pub fn simplify(x: Canon) -> Canon {
    let mut powers = x.0.keys().flatten();
    let worthwhile = powers.any(|(a, e)| is_wave(a) || (matches!(a, Atom::Sum(_)) && e.is_negative()));
    if !worthwhile || weight(&x) <= (1, Q::one()) {
        return x;
    }
    if let Some(q) = constant(&x) {
        return Canon::num(q);
    }
    let best = standard_forms(&x).into_iter().min_by_key(weight);
    match best {
        Some(y) if weight(&y) < weight(&x) => y,
        _ => x,
    }
}
