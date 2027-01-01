//! Proves relations between logarithms by undoing them.
//!
//! For positive a and b and whole m and n, m·ln(a) − n·ln(b) is zero exactly when
//! a^m − b^n is. The second form has one less layer of logarithms, so repeating the
//! step settles logarithms nested to any depth.

use super::field;
use crate::exact::canon::{Atom, Canon, Mono, single};
use crate::exact::expr::{Q, int};
use crate::numeric;
use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed};
use std::collections::BTreeMap;

const MAX_POWER: u32 = 40;

/// Terms that share a cofactor: cofactor · (rest + Σ coefficient·ln(argument)).
#[derive(Default)]
struct Group {
    logs: Vec<(Canon, Q)>,
    rest: Canon,
}

/// What `x` is zero because of, if it is, with one less layer of logarithms.
pub(crate) fn undo(x: &Canon) -> Vec<Canon> {
    if !x.atoms().any(|(a, _)| matches!(a, Atom::Ln(_))) {
        return vec![];
    }
    let Ok(x) = super::trig::clear_denominators(x) else { return vec![] };
    // Where terms multiply several logarithms, or have none, there is a choice of how to
    // group them. Any grouping in which every group is zero is a proof.
    let mut out: Vec<Canon> = [(false, false), (false, true), (true, false), (true, true)]
        .into_iter()
        .filter_map(|(last, together)| {
            let mut gaps = groups(&x, last, together).values().map(gap).collect::<Option<Vec<_>>>()?;
            gaps.retain(|g| !g.0.is_empty());
            let open = |g: &Canon| numeric::sign_within(&g.to_expr(), 256).is_none();
            gaps.iter().all(open).then(|| together_zero(&gaps))?
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Something that is only zero if all of these are, as none of their squares is negative.
fn together_zero(gaps: &[Canon]) -> Option<Canon> {
    match gaps {
        [gap] => Some(gap.clone()),
        gaps => gaps.iter().try_fold(Canon::default(), |sum, x| Some(sum.add(&x.mul(x).ok()?))),
    }
}

/// The fraction equal to a quotient of logarithms, when both are of powers of one number.
pub(crate) fn quotient(x: &Canon) -> Option<Q> {
    let has_log = |(a, e): (&Atom, &Q)| {
        e.is_negative() && matches!(a, Atom::Ln(_)) || matches!(a, Atom::Sum(s) if e.is_negative() && inside(s).is_some())
    };
    if !x.atoms().any(has_log) {
        return None;
    }
    let (top, bottom) = super::trig::fraction(x)?;
    let whole = |y: &Canon| {
        let d = y.0.values().fold(BigInt::one(), |d, q| d.lcm(q.denom()));
        let d = Q::from_integer(d);
        Some((inside(&y.scale(&d))?, d))
    };
    let ((a, i), (b, j)) = (whole(&top)?, whole(&bottom)?);
    let ((c, m), (d, n)) = (field::primitive(&a, &b), field::primitive(&b, &a));
    let ratio = Q::new(m.into(), n.into()) * j / i;
    if c == d {
        return Some(ratio);
    }
    c.mul(&d).ok()?.as_num().filter(|q| q.is_one()).map(|_| -ratio)
}

/// The number whose logarithm is this sum of whole multiples of logarithms.
fn inside(x: &Canon) -> Option<Canon> {
    let mut inside = Canon::one();
    for (m, q) in &x.0 {
        let Some((Atom::Ln(arg), e)) = m.iter().next().filter(|_| m.len() == 1) else { return None };
        if !e.is_one() || !q.is_integer() || q.abs() > int(MAX_POWER as i64) {
            return None;
        }
        inside = inside.mul(&arg.pow(q).ok()?).ok()?;
    }
    (!x.0.is_empty()).then_some(inside)
}

fn groups(x: &Canon, last: bool, together: bool) -> BTreeMap<Mono, Group> {
    let mut out: BTreeMap<Mono, Group> = BTreeMap::new();
    for (m, q) in &x.0 {
        let mut logs = m.iter().filter_map(|(a, e)| match a {
            Atom::Ln(arg) if e.is_integer() && e.is_positive() => Some((a, arg)),
            _ => None,
        });
        if let Some((atom, arg)) = if last { logs.next_back() } else { logs.next() } {
            let cofactor = crate::exact::canon::merge(m, &single(atom.clone(), Q::one()), -1);
            out.entry(cofactor).or_default().logs.push((arg.clone(), q.clone()));
        } else {
            let (cofactor, part) = if together { (Mono::new(), m.clone()) } else { (m.clone(), Mono::new()) };
            out.entry(cofactor).or_default().rest.0.insert(part, q.clone());
        }
    }
    out
}

/// What is zero exactly when this group is.
fn gap(g: &Group) -> Option<Canon> {
    if g.logs.is_empty() {
        return Some(g.rest.clone());
    }
    let scale = g.logs.iter().fold(BigInt::one(), |d, (_, q)| d.lcm(q.denom()));
    let scale = Q::from_integer(scale);
    let mut sides = [g.rest.scale(&scale).exp().ok()?, Canon::one()];
    for (arg, q) in &g.logs {
        let n = q * &scale;
        if n.abs() > int(MAX_POWER as i64) {
            return None;
        }
        let side = &mut sides[n.is_negative() as usize];
        *side = side.mul(&arg.pow(&n.abs()).ok()?).ok()?;
    }
    let [left, right] = sides;
    left.sub(&right).cancel().ok()
}
