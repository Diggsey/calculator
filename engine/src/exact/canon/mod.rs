//! The exact core: turns an expression into a sum of rational multiples of
//! products of atoms, which decides most equalities without any search.

mod elementary;
mod power;
mod reduce;
mod write;

use crate::Error;
use crate::exact::cache::{Cache, cached_value};
use crate::exact::expr::{Q, int};
use crate::numeric;
use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, Zero};
use power::num_pow;
use std::cmp::Ordering;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};

pub(crate) use power::{factor, gather_powers, rational_power};
pub(crate) use reduce::canon_direct;

pub(crate) type Res<T> = Result<T, Error>;

/// Something that can't be broken down further. `Int` holds a prime (or a factor too
/// large to split) under a fractional exponent, or one too large to multiply out; `Sum`
/// always holds a positive sum.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Atom {
    Int(BigInt),
    Pi,
    /// e raised to this product; plain e is `Exp` of the empty product.
    Exp(Mono),
    Ln(Canon),
    Sin(Canon),
    Cos(Canon),
    Atan(Canon),
    Sum(Canon),
    /// Stands for the number being solved for, and never appears in a value.
    Unknown,
}

pub(crate) type Mono = BTreeMap<Atom, Q>;

/// A sum of coefficient × product. Empty means exactly zero.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub(crate) struct Canon(pub BTreeMap<Mono, Q>);

impl Hash for Canon {
    fn hash<H: Hasher>(&self, state: &mut H) {
        for (m, q) in &self.0 {
            m.hash(state);
            // A fraction's own hash recurses once for each step of dividing one by the other,
            // which is enough to run out of stack if they are long.
            q.numer().hash(state);
            q.denom().hash(state);
        }
    }
}

const MAX_TERMS: usize = 400;
/// The most terms that a sum is multiplied or divided out to.
const MAX_EXPANSION: usize = 40;

/// Compares products as polynomial terms, treating a missing atom as power zero.
fn degree_cmp(a: &Mono, b: &Mono) -> Ordering {
    let atoms: BTreeSet<&Atom> = a.keys().chain(b.keys()).collect();
    let zero = Q::zero();
    for atom in atoms.into_iter().rev() {
        let order = a.get(atom).unwrap_or(&zero).cmp(b.get(atom).unwrap_or(&zero));
        if order.is_ne() {
            return order;
        }
    }
    Ordering::Equal
}

pub(crate) fn single(atom: Atom, e: Q) -> Mono {
    if e.is_zero() { Mono::new() } else { Mono::from([(atom, e)]) }
}

pub(crate) fn merge(a: &Mono, b: &Mono, sign: i64) -> Mono {
    let mut out = a.clone();
    for (atom, e) in b {
        let total = out.get(atom).cloned().unwrap_or_else(Q::zero) + e * int(sign);
        if total.is_zero() {
            out.remove(atom);
        } else {
            out.insert(atom.clone(), total);
        }
    }
    out
}

thread_local! {
    static SIGNS: Cache<Canon, Option<i32>> = const { Cache::new() };
}

impl Canon {
    pub(crate) fn num(q: Q) -> Canon {
        Canon::term(q, Mono::new())
    }

    pub(crate) fn one() -> Canon {
        Canon::num(Q::one())
    }

    /// r·π
    pub(crate) fn num_pi(r: Q) -> Canon {
        Canon::term(r, single(Atom::Pi, Q::one()))
    }

    pub(crate) fn term(q: Q, m: Mono) -> Canon {
        if q.is_zero() { Canon::default() } else { Canon(BTreeMap::from([(m, q)])) }
    }

    pub(crate) fn atom(a: Atom) -> Canon {
        Canon::term(Q::one(), single(a, Q::one()))
    }

    pub(crate) fn as_num(&self) -> Option<Q> {
        match self.0.len() {
            0 => Some(Q::zero()),
            1 => self.0.get(&Mono::new()).cloned(),
            _ => None,
        }
    }

    /// The term that this is, if it is only one.
    pub(crate) fn only_term(&self) -> Option<(&Mono, &Q)> {
        self.0.iter().next().filter(|_| self.0.len() == 1)
    }

    /// Every factor of every term, with its power.
    pub(crate) fn atoms(&self) -> impl Iterator<Item = (&Atom, &Q)> {
        self.0.keys().flatten()
    }

    pub(crate) fn add(&self, o: &Canon) -> Canon {
        let mut out = self.clone();
        out.include(o.clone());
        out
    }

    /// Adds `o` to this.
    fn include(&mut self, o: Canon) {
        for (m, q) in o.0 {
            match self.0.entry(m) {
                Entry::Vacant(place) => {
                    place.insert(q);
                }
                Entry::Occupied(mut place) => {
                    *place.get_mut() += q;
                    if place.get().is_zero() {
                        place.remove();
                    }
                }
            }
        }
    }

    pub(crate) fn sub(&self, o: &Canon) -> Canon {
        self.add(&o.neg())
    }

    pub(crate) fn neg(&self) -> Canon {
        self.scale(&int(-1))
    }

    pub(crate) fn scale(&self, k: &Q) -> Canon {
        if k.is_zero() {
            return Canon::default();
        }
        Canon(self.0.iter().map(|(m, q)| (m.clone(), q * k)).collect())
    }

    pub(crate) fn mul(&self, o: &Canon) -> Res<Canon> {
        self.mul_plain(o)?.cancel()
    }

    /// The product of two sums that are too long to multiply out.
    fn beside(&self, o: &Canon) -> Res<Canon> {
        let ((p, a), (q, b)) = (self.positive_part()?, o.positive_part()?);
        let factors = merge(&single(Atom::Sum(a), Q::one()), &single(Atom::Sum(b), Q::one()), 1);
        Ok(Canon::term(p * q, factors))
    }

    pub(crate) fn mul_plain(&self, o: &Canon) -> Res<Canon> {
        if self.0.len() * o.0.len() > MAX_TERMS {
            return Err(Error::TooComplex);
        }
        let mut out = Canon::default();
        for (m, p) in &self.0 {
            for (n, q) in &o.0 {
                out.include(settle(p * q, merge(m, n, 1))?);
            }
        }
        Ok(out)
    }

    /// Proven sign; exact zero is recognised structurally.
    pub(crate) fn sign(&self) -> Res<i32> {
        if let Some(q) = self.as_num() {
            return Ok(q.numer().sign() as i32 - 1);
        }
        // It takes the longest to give up, on things that come up again and again.
        cached_value(&SIGNS, self.clone(), |x| numeric::sign(&x.to_expr())).ok_or(Error::Undetermined)
    }

    /// |self|
    pub(crate) fn size(&self) -> Res<Canon> {
        Ok(self.scale(&int(if self.sign()? < 0 { -1 } else { 1 })))
    }

    pub(crate) fn is_radical(&self) -> bool {
        self.0.keys().all(|m| m.keys().all(|a| matches!(a, Atom::Int(_))))
    }

    /// Positive rational that divides every coefficient, leaving coprime integers.
    pub(crate) fn content(&self) -> Q {
        let mut n = BigInt::zero();
        let mut d = BigInt::one();
        for q in self.0.values() {
            n = n.gcd(q.numer());
            d = d.lcm(q.denom());
        }
        Q::new(n, d)
    }

    /// The number of terms and factors, at every level.
    fn length(&self) -> usize {
        let inside = |a: &Atom| match a {
            Atom::Int(_) | Atom::Pi | Atom::Unknown => 0,
            Atom::Exp(m) => m.len(),
            Atom::Ln(x) | Atom::Sin(x) | Atom::Cos(x) | Atom::Atan(x) | Atom::Sum(x) => x.length(),
        };
        self.0.keys().map(|m| 1 + m.keys().map(|a| 1 + inside(a)).sum::<usize>()).sum()
    }

    /// Splits into a rational and a positive sum with coprime integer coefficients.
    fn positive_part(&self) -> Res<(Q, Canon)> {
        let scale = self.content() * int(self.sign()? as i64);
        Ok((scale.clone(), self.scale(&scale.recip())))
    }

    /// Divides out sums that appear both above and below the line.
    pub(crate) fn cancel(mut self) -> Res<Canon> {
        'again: loop {
            let below: BTreeSet<(Atom, Q)> = self
                .0
                .keys()
                .flatten()
                .filter(|(a, e)| matches!(a, Atom::Sum(_)) && e.is_negative())
                .map(|(a, e)| (a.clone(), e.clone()))
                .collect();
            for (atom, e) in below {
                let Atom::Sum(sum) = &atom else { continue };
                let (mut top, mut rest) = (Canon::default(), Canon::default());
                for (m, q) in &self.0 {
                    if m.get(&atom) == Some(&e) {
                        let mut m = m.clone();
                        m.remove(&atom);
                        top.0.insert(m, q.clone());
                    } else {
                        rest.0.insert(m.clone(), q.clone());
                    }
                }
                if let Some(quotient) = top.divide(sum)? {
                    let power = Canon::term(Q::one(), single(atom, e + Q::one()));
                    self = rest.add(&quotient.mul_plain(&power)?);
                    continue 'again;
                }
            }
            return Ok(self);
        }
    }

    /// Exact polynomial division, or `None` if there is a remainder.
    pub(crate) fn divide(&self, by: &Canon) -> Res<Option<Canon>> {
        let shared =
            |c: &Canon| -> BTreeSet<Atom> { c.atoms().map(|(a, _)| a.clone()).filter(|a| !matches!(a, Atom::Int(_))).collect() };
        if self.0.len() < 2 || !shared(by).is_subset(&shared(self)) {
            return Ok(None);
        }
        let leading = |c: &Canon| c.0.iter().max_by(|a, b| degree_cmp(a.0, b.0)).map(|(m, q)| (m.clone(), q.clone()));
        let (bm, bq) = leading(by).expect("divisors are never empty");
        let (mut rest, mut quotient) = (self.clone(), Canon::default());
        for _ in 0..2 * self.0.len() + 4 {
            let Some((m, q)) = leading(&rest) else { return Ok(Some(quotient)) };
            let step = settle(q / &bq, merge(&m, &bm, -1))?;
            rest = rest.sub(&step.mul_plain(by)?);
            quotient = quotient.add(&step);
            if rest.0.len() > MAX_EXPANSION {
                break;
            }
        }
        Ok(None)
    }

    /// Splits a sum into the largest single term that divides it, and what is left.
    pub(crate) fn split_common(&self) -> (Canon, Canon) {
        let mut common = Mono::new();
        for atom in self.0.keys().flat_map(|m| m.keys()) {
            let powers = self.0.keys().map(|m| m.get(atom).cloned().unwrap_or_else(Q::zero));
            let least = powers.min().unwrap_or_else(Q::zero);
            if !least.is_zero() {
                common.insert(atom.clone(), least);
            }
        }
        let content = self.content();
        let inner = self.0.iter().map(|(m, q)| (merge(m, &common, -1), q / &content)).collect();
        (Canon::term(content, common), Canon(inner))
    }
}

/// Moves whole powers out of the product where they simplify: √2·√2 becomes 2.
pub(crate) fn settle(mut coef: Q, m: Mono) -> Res<Canon> {
    let mut kept = Mono::new();
    let mut extra = vec![];
    for (atom, e) in m {
        let whole = e.floor();
        match &atom {
            Atom::Int(n) => {
                let part = match num_pow(&Q::from_integer(n.clone()), whole.numer()) {
                    Some(power) => {
                        coef *= power;
                        e - whole
                    }
                    None => e,
                };
                if !part.is_zero() {
                    kept.insert(atom, part);
                }
            }
            Atom::Sum(sum) if !whole.is_zero() => {
                let moved = if whole.is_positive() {
                    sum.expand(whole.numer())
                } else {
                    match sum.field_inverse()? {
                        Some(inv) => inv.expand(&-whole.numer()),
                        None => None,
                    }
                };
                let left = if let Some(x) = moved {
                    extra.push(x);
                    e - whole
                } else {
                    e
                };
                if !left.is_zero() {
                    kept.insert(atom, left);
                }
            }
            Atom::Sin(x) if e >= int(2) => {
                // sin² = 1 − cos²
                let pairs = (&e / int(2)).floor();
                let cos2 = Canon::term(int(-1), single(Atom::Cos(x.clone()), int(2)));
                match cos2.add(&Canon::one()).expand(pairs.numer()) {
                    Some(c) => {
                        extra.push(c);
                        let left = e - pairs * int(2);
                        if !left.is_zero() {
                            kept.insert(atom, left);
                        }
                    }
                    None => {
                        kept.insert(atom, e);
                    }
                }
            }
            _ => {
                kept.insert(atom, e);
            }
        }
    }
    let mut out = Canon::term(coef, kept);
    for x in extra {
        out = out.mul_plain(&x)?;
    }
    Ok(out)
}
