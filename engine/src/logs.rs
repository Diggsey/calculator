//! Proves relations between logarithms by undoing them.
//!
//! For positive a and b and whole m and n, m·ln(a) − n·ln(b) is zero exactly when
//! a^m − b^n is. The second form has one less layer of logarithms, so repeating the
//! step settles logarithms nested to any depth.

use crate::{Error, field, hyperbolic};
use crate::canon::{Atom, Canon, Mono, single};
use crate::expr::{Expr, Func, Q, int};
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

/// True only if `x` is proved to be zero. `is_zero` is asked about the values left once
/// a layer of logarithms is gone.
pub fn cancels(x: &Canon, is_zero: &dyn Fn(&Canon) -> bool) -> bool {
    let is_log = |a: &Atom| matches!(a, Atom::Ln(_));
    if !x.0.keys().flatten().any(|(a, _)| is_log(a)) {
        return false;
    }
    let Ok(x) = crate::trig::clear_denominators(x) else { return false };
    // Where terms multiply several logarithms, or have none, there is a choice of how to
    // group them. Any grouping in which every group is zero is a proof.
    [(false, false), (false, true), (true, false), (true, true)].into_iter().any(|(last, together)| {
        groups(&x, last, together).values().all(|g| group_is_zero(g, is_zero).unwrap_or(false))
    })
}

/// A sum of whole multiples of logarithms, written as a single one.
pub fn joined(x: &Canon) -> Option<Expr> {
    (x.0.len() > 1).then(|| Some(Expr::call(Func::Ln, inside(x)?.to_expr())))?
}

/// Logarithms with a plain number added, as a multiple of a single logarithm:
/// 2·ln(1 + e²) − 2 − 2·ln(2) is 2·ln(cosh(1)).
pub fn gathered(x: &Canon) -> Vec<Expr> {
    let is_log = |m: &Mono| m.len() == 1 && m.iter().all(|(a, e)| matches!(a, Atom::Ln(_)) && e.is_one());
    if x.0.len() < 2 || !x.0.keys().any(is_log) || !x.0.keys().all(|m| m.is_empty() || is_log(m)) {
        return vec![];
    }
    let k = x.content();
    let x = x.scale(&(Q::one() / &k));
    if x.0.values().any(|q| q.abs() > int(MAX_POWER as i64)) {
        return vec![];
    }
    let Ok(inside) = x.exp().and_then(|y| y.cancel()) else { return vec![] };
    let forms = [Some(inside.to_expr()), hyperbolic::rewrite(&inside)];
    let mut logs: Vec<Expr> = forms.into_iter().flatten().map(|y| Expr::call(Func::Ln, y)).collect();
    if inside.0.len() == 1 {
        // ln(cos(1)²) is 2·ln(cos(1)).
        logs.extend(inside.ln().map(|y| y.to_expr()));
    }
    logs.into_iter().map(|y| Expr::Mul(vec![Expr::Num(k.clone()), y]).tidy()).collect()
}

/// The fraction equal to a quotient of logarithms, when both are of powers of one number.
pub fn quotient(x: &Canon) -> Option<Q> {
    let has_log = |(a, e): (&Atom, &Q)| {
        e.is_negative() && matches!(a, Atom::Ln(_)) || matches!(a, Atom::Sum(s) if e.is_negative() && inside(s).is_some())
    };
    if !x.0.keys().flatten().any(has_log) {
        return None;
    }
    let (top, bottom) = crate::trig::fraction(x)?;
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
    let mut inside = Canon::num(Q::one());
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
            let cofactor = crate::canon::merge(m, &single(atom.clone(), Q::one()), -1);
            out.entry(cofactor).or_default().logs.push((arg.clone(), q.clone()));
        } else {
            let (cofactor, part) = if together { (Mono::new(), m.clone()) } else { (m.clone(), Mono::new()) };
            out.entry(cofactor).or_default().rest.0.insert(part, q.clone());
        }
    }
    out
}

fn group_is_zero(g: &Group, is_zero: &dyn Fn(&Canon) -> bool) -> Result<bool, Error> {
    if g.logs.is_empty() {
        return Ok(is_zero(&g.rest));
    }
    let scale = g.logs.iter().fold(BigInt::one(), |d, (_, q)| d.lcm(q.denom()));
    let scale = Q::from_integer(scale);
    let mut sides = [g.rest.scale(&scale).exp()?, Canon::num(Q::one())];
    for (arg, q) in &g.logs {
        let n = q * &scale;
        if n.abs() > int(MAX_POWER as i64) {
            return Ok(false);
        }
        let side = &mut sides[n.is_negative() as usize];
        *side = side.mul(&arg.pow(&n.abs())?)?;
    }
    let [left, right] = sides;
    let gap = left.add(&right.scale(&int(-1))).cancel()?;
    Ok(is_zero(&gap))
}
