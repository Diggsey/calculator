//! Equal inputs give equal results: when two sines, logarithms, powers and so on are of
//! values proved to be related, rewrites one in terms of the other so they can combine.

use crate::canon::{Atom, Canon, Mono, settle, single};
use crate::expr::{Q, int, ratio};
use crate::{Error, field, logs, trig};
use num_traits::One;
use std::collections::{BTreeMap, BTreeSet};

/// Comparing every pair is quadratic, so expressions with more atoms are left alone.
const MAX_ATOMS: usize = 12;

type IsZero<'a> = &'a dyn Fn(&Canon) -> bool;

/// `None` if nothing in `x` could be combined.
pub fn unify(x: &Canon, is_zero: IsZero) -> Option<Canon> {
    let joined = join_exponents(x);
    let mut changed = joined.is_some();
    let mut x = joined.unwrap_or_else(|| x.clone());
    // Each round removes an atom, so this ends.
    for _ in 0..MAX_ATOMS {
        let atoms: BTreeSet<&Atom> = x.0.keys().flatten().map(|(a, _)| a).collect();
        if atoms.len() > MAX_ATOMS {
            break;
        }
        // Rewrite longer atoms in terms of shorter ones.
        let mut atoms: Vec<&Atom> = atoms.into_iter().filter(|a| !matches!(a, Atom::Int(_) | Atom::Pi)).collect();
        atoms.sort_by_cached_key(|a| input(a).to_expr().size());
        let pairs = (1..atoms.len()).rev().flat_map(|i| (0..i).map(move |j| (i, j)));
        let next = pairs
            .filter_map(|(i, j)| Some((atoms[i], relate(atoms[i], atoms[j], is_zero)?)))
            .find_map(|(atom, new)| substitute(&x, atom, &new).ok());
        let Some(next) = next else { break };
        x = next;
        changed = true;
    }
    changed.then_some(x)
}

/// Adds up the exponents within each term, in case the total is simpler than its parts:
/// e^(sin² 1) · e^(cos² 1) = e.
fn join_exponents(x: &Canon) -> Option<Canon> {
    let mut out = Canon::default();
    let mut changed = false;
    for (m, q) in &x.0 {
        let (powers, rest): (Mono, Mono) = m.clone().into_iter().partition(|(a, _)| matches!(a, Atom::Exp(_)));
        let mut total = Canon::default();
        for (atom, e) in &powers {
            total = total.add(&input(atom).scale(e));
        }
        let simpler = trig::simplify(total.clone());
        if powers.len() > 1 && simpler.0.len() < total.0.len() {
            changed = true;
            out = out.add(&term(rest).scale(q).mul(&simpler.exp().ok()?).ok()?);
        } else {
            out = out.add(&term(m.clone()).scale(q));
        }
    }
    changed.then_some(out)
}

fn term(m: Mono) -> Canon {
    Canon(BTreeMap::from([(m, Q::one())]))
}

/// What the atom is a function of.
fn input(a: &Atom) -> Canon {
    match a {
        Atom::Exp(m) => term(m.clone()),
        Atom::Ln(x) | Atom::Sin(x) | Atom::Cos(x) | Atom::Atan(x) | Atom::Sum(x) => x.clone(),
        Atom::Int(_) | Atom::Pi | Atom::Unknown => term(single(a.clone(), Q::one())),
    }
}

/// How to write one atom in terms of another.
enum Rewrite {
    /// This atom to the given power.
    Power(Atom, Q),
    /// This value.
    Value(Canon),
}

fn relate(a: &Atom, b: &Atom, is_zero: IsZero) -> Option<Rewrite> {
    let same = |x: &Canon, y: &Canon| is_zero(&x.add(&y.scale(&int(-1))));
    let value = |x: &Atom| term(single(x.clone(), Q::one()));
    match (a, b) {
        (Atom::Ln(x), Atom::Ln(y)) => {
            // ln(x) = ±ln(y)
            if x != y {
                // Powers of the same number, such as 7 + 4√3 = (2 + √3)².
                let ((c, m), (d, n)) = (field::primitive(x, y), field::primitive(y, x));
                let inverse = || c.mul(&d).ok().and_then(|p| p.as_num()).is_some_and(|q| q.is_one());
                let sign = if c == d { 1 } else if inverse() { -1 } else { 0 };
                if sign != 0 {
                    return Some(Rewrite::Value(value(b).scale(&ratio(sign * m, n))));
                }
            }
            let gap = |s: i64| value(a).add(&value(b).scale(&int(-s)));
            [1, -1].into_iter().find(|s| x != y && logs::cancels(&gap(*s), is_zero)).map(|s| Rewrite::Value(value(b).scale(&int(s))))
        }
        (Atom::Sum(x), Atom::Sum(y)) | (Atom::Atan(x), Atom::Atan(y)) => same(x, y).then(|| Rewrite::Power(b.clone(), Q::one())),
        (Atom::Exp(m), Atom::Exp(n)) => {
            let (x, y) = (term(m.clone()), term(n.clone()));
            [1, -1].into_iter().find(|s| same(&x, &y.scale(&int(*s)))).map(|s| Rewrite::Power(b.clone(), int(s)))
        }
        (Atom::Sin(x) | Atom::Cos(x), Atom::Sin(y) | Atom::Cos(y)) if x != y => {
            // Angles that match, or are opposite, apart from their multiples of π.
            let ((r, x), (_, y)) = (x.split_pi(), y.split_pi());
            let s = [1, -1].into_iter().find(|s| same(&x, &y.scale(&int(*s))))?;
            let angle = y.scale(&int(s)).add(&Canon::num_pi(r));
            let new = if matches!(a, Atom::Sin(_)) { angle.sin() } else { angle.cos() }.ok()?;
            (new != value(a)).then_some(Rewrite::Value(new))
        }
        _ => None,
    }
}

fn substitute(x: &Canon, atom: &Atom, new: &Rewrite) -> Result<Canon, Error> {
    let mut out = Canon::default();
    for (m, q) in &x.0 {
        let mut m = m.clone();
        let part = match (m.remove(atom), new) {
            (None, _) => Canon::num(Q::one()),
            (Some(e), Rewrite::Power(b, k)) => settle(Q::one(), single(b.clone(), e * k))?,
            (Some(e), Rewrite::Value(v)) => v.pow(&e)?,
        };
        out = out.add(&term(m).scale(q).mul(&part)?);
    }
    out.cancel()
}
