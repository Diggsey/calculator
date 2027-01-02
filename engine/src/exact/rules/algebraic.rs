//! Proves that combinations of roots, and of cosines of fractions of π, are zero.
//!
//! If L·x is an algebraic integer in a field of degree at most d, and every conjugate of
//! x is at most B in size, then the norm of L·x is a whole number. So either x is exactly
//! zero, or |L·x| ≥ (L·B)^-(d−1). Evaluating x to below that limit settles which.

use super::cyclotomic::{self, cosine_denominator};
use super::denest::join_roots;
use super::trig;
use crate::Error;
use crate::exact::canon::{Atom, Canon, Mono, merge};
use crate::exact::expr::Q;
use crate::numeric;
use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};
use std::collections::BTreeMap;

/// Proofs needing more bits than this are given up on.
const MAX_PROOF_BITS: u64 = 20_000;

fn is_algebraic(a: &Atom) -> bool {
    match a {
        Atom::Int(_) => true,
        Atom::Cos(x) => cosine_denominator(x).is_some(),
        Atom::Sum(x) => x.0.keys().all(|m| m.keys().all(is_algebraic)),
        _ => false,
    }
}

/// The generators of a field containing the number, with the degree each one adds.
#[derive(Default)]
struct Field {
    roots: BTreeMap<Atom, BigInt>,
    cosines: Option<BigInt>,
}

impl Field {
    /// Adds everything in `x`, and returns integers (L, B) such that L·x is an algebraic
    /// integer and no conjugate of x exceeds B. Fails if any power is negative.
    fn include(&mut self, x: &Canon) -> Option<(BigInt, BigInt)> {
        let (mut scale, mut bound) = (BigInt::one(), BigInt::one());
        for (m, q) in &x.0 {
            let (mut l, mut b) = (q.denom().clone(), q.abs().ceil().to_integer());
            for (atom, e) in m {
                if e.is_negative() {
                    return None;
                }
                let up = e.ceil().numer().to_u32().filter(|n| *n <= 1000)?;
                if let Atom::Cos(arg) = atom {
                    // 2·cos(p/q·π) is an algebraic integer, and so are its roots. No
                    // conjugate of the cosine is larger than 1.
                    if !e.is_integer() {
                        let order = self.roots.entry(atom.clone()).or_insert_with(BigInt::one);
                        *order = order.lcm(e.denom());
                    }
                    let q = cosine_denominator(arg)?;
                    self.cosines = Some(self.cosines.take().map_or(q.clone(), |old| old.lcm(&q)));
                    l <<= up;
                    continue;
                }
                let order = self.roots.entry(atom.clone()).or_insert_with(BigInt::one);
                *order = order.lcm(e.denom());
                match atom {
                    Atom::Int(n) => b *= n.pow(up),
                    Atom::Sum(inner) => {
                        let (il, ib) = self.include(inner)?;
                        l *= il.pow(e.numer().to_u32().filter(|n| *n <= 1000)?);
                        b *= ib.pow(up);
                    }
                    _ => return None,
                }
            }
            scale = scale.lcm(&l);
            bound += b;
        }
        Some((scale, bound))
    }

    fn degree(&self) -> Option<u64> {
        let mut d = 1u64;
        for order in self.roots.values() {
            d = d.checked_mul(order.to_u64()?)?;
        }
        if let Some(q) = &self.cosines {
            // The cosines lie in the real part of the field of 2q-th roots of unity.
            let n = q.to_u64().filter(|q| *q <= 100_000)? * 2;
            let totient = (1..=n).filter(|k| k.gcd(&n) == 1).count() as u64;
            d = d.checked_mul((totient / 2).max(1))?;
        }
        Some(d)
    }
}

/// The degree of a field that contains all of these numbers, treating π, e and other
/// functions as independent unknowns. Not the least such degree. `None` if it's enormous.
pub(crate) fn degree_bound<'a>(xs: impl IntoIterator<Item = &'a Canon>) -> Option<u64> {
    fn collect(x: &Canon, orders: &mut BTreeMap<Atom, BigInt>, cosines: &mut BigInt) {
        for (atom, e) in x.atoms() {
            let order = orders.entry(atom.clone()).or_insert_with(BigInt::one);
            *order = order.lcm(e.denom());
            match atom {
                Atom::Sum(inner) => collect(inner, orders, cosines),
                Atom::Cos(y) if is_algebraic(atom) => {
                    *cosines = cosines.lcm(&cosine_denominator(y).unwrap_or_default());
                }
                // The sine and cosine of one angle are tied by a quadratic.
                Atom::Sin(_) => *order = order.lcm(&2.into()),
                _ => {}
            }
        }
    }
    let (mut orders, mut cosines) = (BTreeMap::new(), BigInt::one());
    xs.into_iter().for_each(|x| collect(x, &mut orders, &mut cosines));
    orders.values().product::<BigInt>().to_u64()?.checked_mul(cosines.to_u64()?)
}

/// True only if `x`, made of algebraic atoms, is proved to be exactly zero.
fn is_zero(x: &Canon) -> bool {
    // Multiplying by nonzero atoms clears negative powers without affecting the answer.
    let mut clear = Mono::new();
    for (atom, e) in x.atoms() {
        let least = clear.entry(atom.clone()).or_insert_with(Q::zero);
        if -e > *least {
            *least = (-e).ceil();
        }
    }
    clear.retain(|_, e| !e.is_zero());
    let x = Canon(x.0.iter().map(|(m, q)| (merge(m, &clear, 1), q.clone())).collect());

    let mut field = Field::default();
    let Some((scale, bound)) = field.include(&x) else { return false };
    let Some(degree) = field.degree() else { return false };
    let bits = (&scale * &bound).bits().saturating_mul(degree - 1).saturating_add(scale.bits());
    if bits > MAX_PROOF_BITS {
        return false;
    }
    let x = x.to_expr();
    for extra in [64, 512, 4096] {
        let p = bits + extra;
        if let Some(b) = numeric::enclose(&x, p) {
            if b.lo().is_positive() || b.hi().is_negative() {
                return false;
            }
            if b.hi().max(-b.lo()) < BigInt::one() << (p - bits) {
                return true;
            }
        }
    }
    false
}

/// Splits each term into its algebraic part and the rest, and collects by the rest.
fn by_transcendental(x: &Canon) -> BTreeMap<Mono, Canon> {
    let mut groups: BTreeMap<Mono, Canon> = BTreeMap::new();
    for (m, q) in &x.0 {
        let (inside, outside): (Mono, Mono) = m.clone().into_iter().partition(|(a, _)| is_algebraic(a));
        groups.entry(outside).or_default().0.insert(inside, q.clone());
    }
    groups
}

/// True only if `x` is proved to be zero because every algebraic coefficient in it is.
pub(crate) fn vanishes(x: &Canon) -> bool {
    by_transcendental(x).values().all(is_zero)
}

/// The same value with simpler algebraic numbers in it, if there are any.
pub(crate) fn simplify(x: &Canon) -> Option<Canon> {
    resolve(x.clone()).ok().filter(|y| y != x)
}

/// Simplifies the algebraic numbers in `x`, and squares of sines, which are made of cosines.
pub(crate) fn resolve(x: Canon) -> Result<Canon, Error> {
    cyclotomic::simplify(&join_roots(&trig::settle_waves(&x)?)?)
}
