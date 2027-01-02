//! Writes values as expressions.

use super::power::{absorb, is_long_power};
use super::{Atom, Canon, Mono, factor, single};
use crate::exact::expr::{Expr, Func, Q, int};
use crate::exact::rules::factor::factorize;
use num_bigint::BigInt;
use num_traits::{One, Signed, ToPrimitive};
use std::collections::BTreeSet;

/// The longest number written out as the base of a power that was left as one.
const MAX_BASE_BITS: u64 = 256;

impl Canon {
    pub(crate) fn to_expr(&self) -> Expr {
        let terms = self.0.iter().map(|(m, q)| {
            let (q, mut factors, m) = long_power(m, q);
            factors.push(Expr::Num(q));
            factors.extend(m.iter().map(|(a, e)| atom_expr(a, e)));
            Expr::product(factors)
        });
        Expr::sum(terms).arranged()
    }

    /// The same value written as products: with only its common factor pulled out, and
    /// fully factored.
    pub(crate) fn factored(&self) -> Vec<Expr> {
        if self.0.len() < 2 {
            return vec![];
        }
        let (outer, inner) = self.split_common();
        let mut out = vec![Expr::product(vec![outer.to_expr(), inner.to_expr()]).arranged()];
        if let Ok(Some(root)) = inner.half_angle_root() {
            out.push(Expr::product(vec![outer.to_expr(), root.square()]).arranged());
        }
        if let Ok(Some(factors)) = factorize(self) {
            let mut outer = factors.outer;
            let (mut product, mut halved) = (vec![], vec![]);
            for (sum, k) in factors.sums {
                // Write −(π − 1) as 1 − π.
                let flip = outer.0.values().any(|q| q.is_negative()) && k % 2 == 1 && sum.0.values().any(|q| q.is_negative());
                let sign = int(if flip { -1 } else { 1 });
                outer = outer.scale(&sign);
                // 1 − cos(2a) = 2·sin²(a), which can cancel where the sum can't.
                halved.push(match sum.half_angle_root() {
                    Ok(Some(root)) => Expr::Mul(vec![Expr::Num(sign.clone()), root.square().raised(k)]),
                    _ => sum.scale(&sign).to_expr().raised(k),
                });
                product.push(sum.scale(&sign).to_expr().raised(k));
            }
            for mut factors in [product, halved] {
                factors.push(outer.to_expr());
                out.push(Expr::product(factors).arranged());
            }
        }
        out
    }
}

/// Joins powers that are too long to multiply out into a power of one number, so that
/// 101^100000/100^100000 is written as (101/100)^100000. Returns the coefficient and the
/// product that are left as well.
fn long_power(m: &Mono, q: &Q) -> (Q, Vec<Expr>, Mono) {
    let unchanged = || (q.clone(), vec![], m.clone());
    if !m.iter().any(|(a, e)| is_long_power(a, e)) {
        return unchanged();
    }
    let (mut rest, mut q) = (m.clone(), q.clone());
    let mut primes: BTreeSet<BigInt> = BTreeSet::new();
    // A coefficient can hold part of the power, if it was only just short enough.
    if q.numer().bits().max(q.denom().bits()) > MAX_BASE_BITS {
        let factors = [factor(&q.numer().abs()), factor(q.denom())].concat();
        primes.extend(factors.into_iter().filter(|(_, k)| *k > 1).map(|(p, _)| p));
    }
    primes.extend(m.iter().filter(|(a, e)| is_long_power(a, e)).filter_map(|(a, _)| match a {
        Atom::Int(p) => Some(p.clone()),
        _ => None,
    }));
    for p in &primes {
        absorb(&mut rest, &mut q, p);
    }
    let powers: Vec<(BigInt, Q)> =
        primes.into_iter().filter_map(|p| rest.remove(&Atom::Int(p.clone())).map(|e| (p, e))).collect();
    let Some(shared) = powers.iter().map(|(_, e)| e.abs()).min() else { return unchanged() };
    let mut base = Q::one();
    for (p, e) in powers {
        let times = (&e / &shared).round();
        let left = e - &times * &shared;
        let bits = p.bits().saturating_mul(times.numer().abs().to_u64().unwrap_or(u64::MAX));
        if bits > MAX_BASE_BITS || left.abs() > int(64) {
            return unchanged();
        }
        base *= Q::from_integer(p.clone()).pow(times.to_integer().to_i32().expect("it was just checked"));
        let whole = left.floor();
        q *= Q::from_integer(p.clone()).pow(whole.to_integer().to_i32().expect("it was just checked"));
        rest.extend(single(Atom::Int(p), left - whole));
    }
    // 1/2^n rather than (1/2)^n
    let (base, shared) = if base.numer().is_one() { (base.recip(), -shared) } else { (base, shared) };
    (q, vec![Expr::Num(base).powq(shared)], rest)
}

pub(super) fn atom_expr(a: &Atom, e: &Q) -> Expr {
    let base = match a {
        Atom::Int(n) => Expr::Num(Q::from_integer(n.clone())),
        // Unknown is only used while solving, so never gets as far as being shown.
        Atom::Pi | Atom::Unknown => Expr::Pi,
        Atom::Ln(x) => Expr::call(Func::Ln, x.to_expr()),
        Atom::Sin(x) => Expr::call(Func::Sin, x.to_expr()),
        Atom::Cos(x) => Expr::call(Func::Cos, x.to_expr()),
        Atom::Atan(x) => Expr::call(Func::Atan, x.to_expr()),
        Atom::Call(f, x) => Expr::call(*f, x.to_expr()),
        Atom::Sum(x) => x.to_expr(),
        Atom::Exp(m) => {
            // e^(k·ln x) reads better as x^k.
            let log = m.iter().find_map(|(a, p)| match a {
                Atom::Ln(x) if p.is_one() => Some((a, x)),
                _ => None,
            });
            let (base, rest) = match log {
                Some((atom, x)) => {
                    let mut rest = m.clone();
                    rest.remove(atom);
                    (x.to_expr(), rest)
                }
                None => (Expr::E, m.clone()),
            };
            return base.pow(Canon::term(e.clone(), rest).to_expr());
        }
    };
    if e.is_one() { base } else { base.powq(e.clone()) }
}
