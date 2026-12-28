//! Exact arithmetic with cosines of fractions of π.
//!
//! These cosines, and square roots of whole numbers, are all combinations of powers of
//! one root of unity ζ = e^(2πi/n). The average of such a number over all its conjugates
//! is a fraction that can be read off, and that is enough to tell whether it is really a
//! sum of square roots: averaging x·√d gives the coefficient of √d, and the sum found is
//! x exactly when the average of the square of their difference is zero, since every
//! conjugate is real.

use crate::Error;
use crate::canon::{Atom, Canon, Mono, factor, merge, rational_power, single};
use crate::expr::{Q, int, ratio};
use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

/// The largest n worked with.
const MAX_ORDER: usize = 600;
const MAX_POWER: i64 = 50;
const MAX_KNOWN: usize = 1_000;

/// The denominator q of cos(p/q·π).
pub fn cosine_denominator(x: &Canon) -> Option<BigInt> {
    let (m, r) = x.0.iter().next()?;
    (x.0.len() == 1 && *m == single(Atom::Pi, Q::one())).then(|| r.denom().clone())
}

fn is_cosine(a: &Atom) -> bool {
    matches!(a, Atom::Cos(y) if cosine_denominator(y).is_some())
}

/// The order of a root of unity that this power of an atom can be written with.
fn order(a: &Atom, e: &Q) -> Option<usize> {
    match a {
        Atom::Cos(x) if e.is_integer() => cosine_denominator(x)?.to_usize()?.checked_mul(2),
        Atom::Int(p) if *e == ratio(1, 2) => {
            let p = p.to_usize().filter(|p| *p <= MAX_ORDER)?;
            Some(match p % 4 {
                1 => p,
                3 => 4 * p,
                _ => 8,
            })
        }
        _ => None,
    }
}

/// Σ coefficient · ζ^power, with powers from 0 to n − 1.
type Element = BTreeMap<usize, Q>;

struct Field {
    n: usize,
}

impl Field {
    fn sum(&self, terms: impl IntoIterator<Item = (i64, Q)>) -> Element {
        let mut out = Element::new();
        for (e, q) in terms {
            *out.entry(e.rem_euclid(self.n as i64) as usize).or_insert_with(Q::zero) += q;
        }
        out.retain(|_, q| !q.is_zero());
        out
    }

    fn mul(&self, a: &Element, b: &Element) -> Element {
        self.sum(a.iter().flat_map(|(i, x)| b.iter().map(move |(j, y)| ((i + j) as i64, x * y))))
    }

    /// cos(r·π) = (ζ^k + ζ^−k)/2, with k = r·n/2
    fn cosine(&self, r: &Q) -> Option<Element> {
        let k = (r * ratio(self.n as i64, 2)).to_integer().to_i64()?;
        Some(self.sum([(k, ratio(1, 2)), (-k, ratio(1, 2))]))
    }

    /// 1/cos(r·π) = 2·ζ^k/(1 − u), with u = −ζ^2k. If u has order m then
    /// (1 − u)·(u + 2u² + … + (m − 1)·u^(m−1)) = −m.
    fn secant(&self, r: &Q) -> Option<Element> {
        let n = self.n as i64;
        let k = (r * ratio(n, 2)).to_integer().to_i64()?;
        let u = (2 * k + n / 2).rem_euclid(n);
        let m = n / u.gcd(&n);
        (m > 1).then(|| self.sum((1..m).map(|i| (k + i * u, ratio(-2 * i, m)))))
    }

    /// √p for a prime p, by Gauss's sum.
    fn root(&self, p: usize) -> Element {
        let n = self.n as i64;
        if p == 2 {
            return self.sum([(n / 8, int(1)), (-n / 8, int(1))]);
        }
        let step = n / p as i64;
        let squares: BTreeSet<usize> = (1..p).map(|b| b * b % p).collect();
        // For p = 3 mod 4 the sum is i·√p, so also multiply by −i.
        let turn = if p % 4 == 3 { -n / 4 } else { 0 };
        self.sum((1..p).map(|a| (a as i64 * step + turn, int(if squares.contains(&a) { 1 } else { -1 }))))
    }

    /// The average of all conjugates.
    fn mean(&self, x: &Element) -> Q {
        // ζ^j has order m = n/gcd(j, n), and the roots of order m add up to 0 or ±1.
        let mut by_order: BTreeMap<usize, Q> = BTreeMap::new();
        for (j, q) in x {
            *by_order.entry(self.n / j.gcd(&self.n)).or_insert_with(Q::zero) += q;
        }
        let average = |m: usize| {
            factor(&m.into()).into_iter().fold(Q::one(), |out, (p, k)| {
                if k > 1 { Q::zero() } else { out / Q::from_integer(BigInt::one() - p) }
            })
        };
        by_order.into_iter().map(|(m, q)| q * average(m)).sum()
    }
}

type Terms = Vec<(Mono, Q)>;

thread_local! {
    /// Results already worked out, as the same sums come up many times in a search.
    static KNOWN: RefCell<BTreeMap<Terms, Option<Canon>>> = const { RefCell::new(BTreeMap::new()) };
}

fn without_cosines(terms: &Terms) -> Result<Option<Canon>, Error> {
    if let Some(known) = KNOWN.with_borrow(|k| k.get(terms).cloned()) {
        return Ok(known);
    }
    let out = remove_cosines(terms)?;
    KNOWN.with_borrow_mut(|known| {
        if known.len() >= MAX_KNOWN {
            known.clear();
        }
        known.insert(terms.clone(), out.clone());
    });
    Ok(out)
}

/// Rewrites terms made of cosines and square roots without the cosines, if possible.
fn remove_cosines(terms: &[(Mono, Q)]) -> Result<Option<Canon>, Error> {
    if !terms.iter().flat_map(|(m, _)| m.keys()).any(is_cosine) {
        return Ok(Some(Canon(terms.iter().cloned().collect())));
    }
    let mut n = 1usize;
    for (a, e) in terms.iter().flat_map(|(m, _)| m) {
        let Some(k) = order(a, e) else { return Ok(None) };
        n = n.lcm(&k);
        if n > MAX_ORDER {
            return Ok(None);
        }
    }
    let field = Field { n };
    let mut x = Element::new();
    for (m, q) in terms {
        let mut term = Element::from([(0, q.clone())]);
        for (a, e) in m {
            let (base, times) = match a {
                Atom::Cos(angle) => {
                    let r = angle.0.values().next().expect("checked by order()");
                    let base = if e.is_negative() { field.secant(r) } else { field.cosine(r) };
                    let Some(base) = base else { return Ok(None) };
                    (base, e.to_i64().filter(|e| e.abs() <= MAX_POWER))
                }
                Atom::Int(p) => (field.root(p.to_usize().unwrap_or(0)), Some(1)),
                _ => return Ok(None),
            };
            let Some(times) = times else { return Ok(None) };
            for _ in 0..times.abs() {
                term = field.mul(&term, &base);
            }
        }
        x = field.sum(x.into_iter().chain(term).map(|(e, q)| (e as i64, q)));
    }
    // √d for each d whose square root lies in the field. These are independent, with
    // averages of products zero, so each coefficient is found separately.
    let mut roots = vec![(BigInt::one(), Element::from([(0, Q::one())]))];
    for (p, _) in factor(&n.into()) {
        let p = p.to_usize().unwrap_or(0);
        if order(&Atom::Int(p.into()), &ratio(1, 2)).is_some_and(|k| n.is_multiple_of(k)) {
            let root = field.root(p);
            let more: Vec<_> = roots.iter().map(|(d, r)| (d * p, field.mul(r, &root))).collect();
            roots.extend(more);
        }
    }
    let (mut out, mut squares) = (Canon::default(), Q::zero());
    for (d, root) in roots {
        let d = Q::from_integer(d);
        let k = field.mean(&field.mul(&x, &root)) / &d;
        squares += &k * &k * &d;
        out = out.add(&rational_power(&d, &ratio(1, 2))?.scale(&k));
    }
    // The average of (x − out)² is that of x² less these squares.
    Ok((field.mean(&field.mul(&x, &x)) == squares).then_some(out))
}

/// Removes the cosines of fractions of π from `x` wherever they cancel out.
pub fn simplify(x: &Canon) -> Result<Canon, Error> {
    if !x.0.keys().flatten().any(|(a, _)| is_cosine(a)) {
        return Ok(x.clone());
    }
    // Collect the terms that multiply the same other atoms.
    let mut groups: BTreeMap<Mono, Terms> = BTreeMap::new();
    for (m, q) in &x.0 {
        let (inside, outside): (Mono, Mono) = m.clone().into_iter().partition(|(a, e)| order(a, e).is_some());
        groups.entry(outside).or_default().push((inside, q.clone()));
    }
    let mut out = Canon::default();
    for (outside, terms) in groups {
        let mut sum = Canon::default();
        if let Some(y) = without_cosines(&terms)? {
            sum = y;
        } else {
            // One stray cosine shouldn't stop the others from cancelling.
            let mut by_order: BTreeMap<Option<usize>, Terms> = BTreeMap::new();
            for (m, q) in terms {
                let cosines = m.iter().filter(|(a, _)| is_cosine(a)).filter_map(|(a, e)| order(a, e));
                by_order.entry(cosines.reduce(|a, b| a.lcm(&b))).or_default().push((m, q));
            }
            for terms in by_order.into_values() {
                let plain = || Canon(terms.iter().cloned().collect());
                sum = sum.add(&without_cosines(&terms)?.unwrap_or_else(plain));
            }
        }
        out = out.add(&Canon(sum.0.iter().map(|(m, q)| (merge(m, &outside, 1), q.clone())).collect()));
    }
    Ok(out)
}
