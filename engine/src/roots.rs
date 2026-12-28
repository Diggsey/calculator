//! Proves relations between roots by raising both sides to a power.
//!
//! With one root moved to its own side, the question is whether A = B, where A^k has one
//! root fewer. If A^k = B^k then A = B when k is odd. When k is even A could also be −B,
//! which is ruled out numerically: A − B would then be −2B, and that is not close to zero.
//!
//! A root r that appears in several powers can't be moved to one side. Instead, x is
//! multiplied by its conjugates, which swap r for the other complex roots of the same
//! number. That product is free of r. If it is zero then one of the factors is, and if
//! the conjugates are certainly not, it must be x.

use crate::Error;
use crate::canon::{Atom, Canon, Mono, single};
use crate::expr::{Expr, Func, Q, int, ratio};
use crate::{numeric, trig};
use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, ToPrimitive, Zero};
use std::collections::{BTreeMap, BTreeSet};

const MAX_ROOT: i64 = 8;
const MAX_CONJUGATES: usize = 4;

/// True only if `x` is proved to be zero. `is_zero` is asked about the value left once
/// a root is gone.
pub fn cancels(x: &Canon, is_zero: &dyn Fn(&Canon) -> bool) -> bool {
    let is_root = |(a, e): &(&Atom, &Q)| matches!(a, Atom::Sum(_)) && !e.is_integer();
    if !x.0.keys().flatten().any(|f| is_root(&f)) {
        return false;
    }
    let Ok(x) = trig::clear_denominators(x) else { return false };
    let mut roots: Vec<Atom> = x.0.keys().flatten().filter(is_root).map(|(a, _)| a.clone()).collect();
    // Outermost first, since removing an inner root would leave the outer one behind.
    roots.sort_by_cached_key(|a| match a {
        Atom::Sum(s) => std::cmp::Reverse(s.to_expr().size()),
        _ => std::cmp::Reverse(0),
    });
    roots.dedup();
    // Removing any one root gives an equivalent question, so there is no need to try more.
    if let Some((a, b, k)) = roots.iter().find_map(|root| isolate(&x, root)) {
        return equal_powers(&a, &b, k, is_zero).unwrap_or(false) && (k.is_odd() || !opposite(&a, &b));
    }
    let Some(powers) = roots.iter().find_map(|root| by_power(&x, root)) else { return false };
    norm(&powers).is_ok_and(|n| is_zero(&n)) && conjugates_are_not_zero(&powers)
}

/// x = Σ coefficients[j] · root^j, where root^k is `radicand`.
struct Powers {
    root: Canon,
    radicand: Canon,
    coefficients: Vec<Canon>,
}

fn by_power(x: &Canon, root: &Atom) -> Option<Powers> {
    let Atom::Sum(radicand) = root else { return None };
    let k = x.0.keys().filter_map(|m| m.get(root)).fold(BigInt::one(), |k, e| k.lcm(e.denom()));
    let k = k.to_usize().filter(|k| *k <= MAX_CONJUGATES)?;
    let mut coefficients = vec![Canon::default(); k];
    for (m, q) in &x.0 {
        let mut m = m.clone();
        let steps = m.remove(root).map_or(Some(0), |e| (e * int(k as i64)).to_usize())?;
        let whole = Canon(BTreeMap::from([(m, q.clone())]));
        let extra = radicand.pow(&int((steps / k) as i64)).ok()?;
        coefficients[steps % k] = coefficients[steps % k].add(&whole.mul(&extra).ok()?);
    }
    let root = Canon(BTreeMap::from([(single(root.clone(), ratio(1, k as i64)), Q::one())]));
    Some(Powers { root, radicand: radicand.clone(), coefficients })
}

/// The product of x and its conjugates: the determinant of multiplication by x.
fn norm(x: &Powers) -> Result<Canon, Error> {
    let k = x.coefficients.len();
    let mut rows = vec![vec![Canon::default(); k]; k];
    for (i, row) in rows.iter_mut().enumerate() {
        for (j, c) in x.coefficients.iter().enumerate() {
            row[(i + j) % k] = if i + j >= k { c.mul(&x.radicand)? } else { c.clone() };
        }
    }
    determinant(&rows)
}

fn determinant(rows: &[Vec<Canon>]) -> Result<Canon, Error> {
    let Some((first, rest)) = rows.split_first() else { return Ok(Canon::num(Q::one())) };
    let mut out = Canon::default();
    for (j, c) in first.iter().enumerate().filter(|(_, c)| !c.0.is_empty()) {
        let minor: Vec<Vec<Canon>> = rest
            .iter()
            .map(|r| r.iter().enumerate().filter(|(i, _)| *i != j).map(|(_, x)| x.clone()).collect())
            .collect();
        let sign = int(if j % 2 == 0 { 1 } else { -1 });
        out = out.add(&c.mul(&determinant(&minor)?)?.scale(&sign));
    }
    out.cancel()
}

/// Checks each conjugate by its real and imaginary parts.
fn conjugates_are_not_zero(x: &Powers) -> bool {
    let k = x.coefficients.len();
    (1..k).all(|i| {
        [Func::Cos, Func::Sin].into_iter().any(|f| {
            let terms = x.coefficients.iter().enumerate().map(|(j, c)| {
                let turn = Expr::Mul(vec![Expr::Num(ratio((2 * i * j) as i64, k as i64)), Expr::Pi]);
                Expr::Mul(vec![c.to_expr(), x.root.to_expr().powq(int(j as i64)), Expr::call(f, turn)])
            });
            numeric::sign_within(&Expr::Add(terms.collect()), 256).is_some_and(|s| s != 0)
        })
    })
}

/// Splits x into A − B, where all of A and none of B has the root, and A^k is free of it.
fn isolate(x: &Canon, root: &Atom) -> Option<(Canon, Canon, i64)> {
    let fraction = |m: &Mono| m.get(root).map(|e| e - e.floor()).filter(|f| *f != int(0));
    let powers: BTreeSet<Q> = x.0.keys().filter_map(fraction).collect();
    // A mix such as s^(1/3) + s^(2/3) can't be cleared in one step.
    let power = powers.first().filter(|_| powers.len() == 1)?;
    let k = power.denom().to_i64().filter(|k| *k <= MAX_ROOT)?;
    let (a, b): (BTreeMap<_, _>, BTreeMap<_, _>) =
        x.0.iter().map(|(m, q)| (m.clone(), q.clone())).partition(|(m, _)| fraction(m).is_some());
    Some((Canon(a), Canon(b).scale(&int(-1)), k))
}

fn equal_powers(a: &Canon, b: &Canon, k: i64, is_zero: &dyn Fn(&Canon) -> bool) -> Result<bool, Error> {
    let power = |x: &Canon| (0..k).try_fold(Canon::num(Q::one()), |y, _| y.mul(x));
    Ok(is_zero(&power(a)?.add(&power(b)?.scale(&int(-1)))))
}

/// False only if a + b is certainly not zero.
fn opposite(a: &Canon, b: &Canon) -> bool {
    numeric::sign_within(&a.add(b).to_expr(), 256).is_none()
}

/// Adds up three cube roots when the numbers under them are the roots of one cubic with
/// rational coefficients, as in ∛cos(2π/7) + ∛cos(4π/7) + ∛cos(8π/7).
///
/// With e₁, e₂, e₃ the symmetric sums of those numbers and s = ∛e₃, the sum p of the cube
/// roots and the sum q of their products in pairs satisfy
///   p³ = e₁ + 3pq − 3s,   q³ = e₂ + 3spq − 3s²
/// so u = pq is a root of a cubic of its own.
pub fn three_cube_roots(x: &Canon) -> Option<Canon> {
    let has_cube_root = |m: &Mono| m.values().any(|e| *e.denom() == BigInt::from(3));
    let (roots, rest): (BTreeMap<_, _>, BTreeMap<_, _>) = x.0.clone().into_iter().partition(|(m, _)| has_cube_root(m));
    if roots.len() != 3 {
        return None;
    }
    let sum = |a: &Canon, b: &Canon| crate::algebraic::resolve(a.add(b)).ok();
    let times = |a: &Canon, b: &Canon| crate::algebraic::resolve(a.mul(b).ok()?).ok();
    let mut cubes = vec![];
    for (m, q) in roots {
        let cube = m.into_iter().map(|(a, e)| (a, e * int(3))).collect();
        cubes.push(crate::canon::settle(&q * &q * &q, cube).ok()?);
    }
    let [a, b, c] = &cubes[..] else { return None };
    let e1 = sum(&sum(a, b)?, c)?.as_num()?;
    let e2 = sum(&sum(&times(a, b)?, &times(b, c)?)?, &times(c, a)?)?.as_num()?;
    let e3 = times(&times(a, b)?, c)?.as_num()?;
    let third = ratio(1, 3);
    let s = Canon::num(e3).pow(&third).ok()?.as_num()?;
    let three = int(3);
    let (f, g) = (&e1 - &three * &s, &e2 - &three * &s * &s);
    // u³ − 9s·u² − 3(g + s·f)·u − f·g = 0, and with u = v + 3s, v³ + l·v + n = 0.
    let linear = -&three * (&g + &s * &f);
    let l = &linear - int(27) * &s * &s;
    let n = &linear * &three * &s - int(54) * &s * &s * &s - &f * &g;
    if !l.is_zero() {
        return None;
    }
    let v = Canon::num(-n).pow(&third).ok()?;
    let u = v.add(&Canon::num(&three * &s));
    let total = u.scale(&three).add(&Canon::num(f)).pow(&third).ok()?;
    Some(Canon(rest).add(&total))
}
