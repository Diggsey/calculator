//! Factors sums as polynomials in their atoms, such as 1 − π² = (1 − π)(1 + π).
//!
//! The polynomial is evaluated at large whole numbers, and the divisors of the result
//! are read back as polynomials by their digits. A factor found this way is only a guess
//! until it divides exactly, so an unlucky choice can miss a factor but not invent one.

use crate::Error;
use crate::canon::{Atom, Canon, Mono};
use crate::expr::{Q, int};
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive};
use std::cell::RefCell;
use std::collections::BTreeMap;

const MAX_DEPTH: u32 = 8;
const MAX_KNOWN: usize = 1_000;
const MAX_DIVISORS: usize = 2_000;
const MAX_VALUE: i128 = 1 << 100;

/// Each atom's smallest step in power, and its place value in the combined exponent.
struct Layout {
    atoms: Vec<(Atom, Q, u32)>,
    /// (combined exponent, coefficient)
    terms: Vec<(u32, i128)>,
}

impl Layout {
    fn new(x: &Canon) -> Option<Layout> {
        let mut steps: BTreeMap<&Atom, (Q, Q)> = BTreeMap::new();
        for (a, e) in x.0.keys().flatten() {
            let (step, most) = steps.entry(a).or_insert_with(|| (Q::one(), e.clone()));
            *step = Q::new(1.into(), step.denom().lcm(e.denom()));
            *most = most.clone().max(e.clone());
        }
        let mut place = 1u32;
        let mut atoms = vec![];
        for (a, (step, most)) in steps {
            let degree = (most / &step).to_u32()?;
            atoms.push((a.clone(), step, place));
            place = place.checked_mul(degree + 1).filter(|p| *p <= 64)?;
        }
        let mut terms = vec![];
        for (m, q) in &x.0 {
            let mut at = 0;
            for (a, step, place) in &atoms {
                at += m.get(a).map_or(Some(0), |e| (e / step).to_u32())? * place;
            }
            terms.push((at, q.is_integer().then(|| q.numer().to_i128())??));
        }
        Some(Layout { atoms, terms })
    }

    fn at(&self, base: i128) -> Option<i128> {
        let mut sum = 0i128;
        for (e, c) in &self.terms {
            let power = base.checked_pow(*e).filter(|p| *p <= MAX_VALUE)?;
            sum = sum.checked_add(c.checked_mul(power)?)?;
        }
        Some(sum).filter(|s| *s != 0 && s.abs() <= MAX_VALUE)
    }

    /// Reads a number's digits, from −base/2 to base/2, as coefficients.
    fn decode(&self, mut n: i128, base: i128) -> Canon {
        let mut out = Canon::default();
        let mut e = 0;
        while n != 0 {
            let mut digit = n.rem_euclid(base);
            if digit > base / 2 {
                digit -= base;
            }
            n = (n - digit) / base;
            if digit != 0 {
                let mut m = Mono::new();
                let mut left: u32 = e;
                for (a, step, place) in self.atoms.iter().rev() {
                    let k = left / place;
                    left %= place;
                    if k > 0 {
                        m.insert(a.clone(), step * int(k as i64));
                    }
                }
                out.0.insert(m, Q::from_integer(digit.into()));
            }
            e += 1;
        }
        out
    }
}

/// Divisors up to the square root, as one of any pair of factors is that small.
fn divisors(n: i128) -> Vec<i128> {
    let whole = n.abs();
    let mut out = vec![1i128];
    let mut add = |p: i128, count: u32| {
        let old = out.clone();
        let mut power = 1;
        for _ in 0..count {
            power *= p;
            if out.len() < MAX_DIVISORS {
                out.extend(old.iter().filter_map(|d| d.checked_mul(power)));
            }
        }
    };
    let mut rest = whole;
    let mut p = 2i128;
    while p < 30_000 && p * p <= rest {
        // Machine-word division is far quicker, and nearly always enough.
        let divides = match u64::try_from(rest) {
            Ok(r) => r.is_multiple_of(p as u64),
            _ => rest % p == 0,
        };
        if divides {
            let mut count = 0;
            while rest % p == 0 {
                rest /= p;
                count += 1;
            }
            add(p, count);
        }
        p += if p == 2 { 1 } else { 2 };
    }
    if rest > 1 {
        add(rest, 1);
    }
    out.retain(|d| *d > 1 && d.checked_mul(*d).is_none_or(|s| s <= whole));
    out.sort_unstable();
    out.dedup();
    out
}

/// Splits `x` into two sums, or `None` if it can't find a way.
type Split = Option<(Canon, Canon)>;

thread_local! {
    /// Results already worked out, as the same sums come up many times in a search.
    static KNOWN: RefCell<BTreeMap<Canon, Split>> = const { RefCell::new(BTreeMap::new()) };
}

fn split(x: &Canon) -> Split {
    if let Some(known) = KNOWN.with_borrow(|k| k.get(x).cloned()) {
        return known;
    }
    let out = find_split(x);
    KNOWN.with_borrow_mut(|known| {
        if known.len() >= MAX_KNOWN {
            known.clear();
        }
        known.insert(x.clone(), out.clone());
    });
    out
}

fn find_split(x: &Canon) -> Split {
    let layout = Layout::new(x)?;
    let largest = layout.terms.iter().map(|t| t.1.abs()).max()?;
    // Small bases keep the numbers small enough to factor; the last allows for factors
    // with coefficients as large as those of x.
    [7, 11, 2 * largest + 3].into_iter().find_map(|base| split_at(x, &layout, base))
}

fn split_at(x: &Canon, layout: &Layout, base: i128) -> Option<(Canon, Canon)> {
    let value = layout.at(base)?;
    let checks: Vec<(i128, i128)> = [base + 2, 3, 2, 5].into_iter().filter_map(|b| Some((b, layout.at(b)?))).collect();
    for d in divisors(value) {
        let g = layout.decode(d, base);
        // A true factor also divides at any other point, which is far quicker to check.
        if g.0.len() < 2 || checks.iter().any(|(b, c)| !divides_at(layout, &g, *b, *c)) {
            continue;
        }
        if let Ok(Some(rest)) = x.divide(&g)
            && rest.0.len() > 1
            && (!g.is_radical() || rest.0.len() < x.0.len())
            && rest.0.values().all(|q| q.is_integer())
        {
            return Some((g, rest));
        }
    }
    None
}

fn divides_at(layout: &Layout, g: &Canon, base: i128, value: i128) -> bool {
    let mut sum = 0i128;
    for (m, q) in &g.0 {
        let e: Option<u32> = layout
            .atoms
            .iter()
            .map(|(a, step, place)| m.get(a).map_or(Some(0), |e| Some((e / step).to_u32()? * place)))
            .sum();
        let term = e.and_then(|e| base.checked_pow(e)).and_then(|p| p.checked_mul(q.numer().to_i128()?));
        match term.and_then(|t| sum.checked_add(t)) {
            Some(t) => sum = t,
            None => return true, // too large to say
        }
    }
    if sum == 0 { value == 0 } else { value % sum == 0 }
}

fn parts(x: Canon, depth: u32) -> Vec<Canon> {
    if depth < MAX_DEPTH && !x.is_radical() {
        for k in [2, 3, 5, 7] {
            if let Some(root) = x.polynomial_root(k) {
                let inner = parts(root, depth + 1);
                return (0..k).flat_map(|_| inner.clone()).collect();
            }
        }
        if let Some((a, b)) = split(&x) {
            let mut out = parts(a, depth + 1);
            out.extend(parts(b, depth + 1));
            return out;
        }
    }
    vec![x]
}

/// Solves for `Atom::Unknown`, returning the solutions that come from factors in which
/// it appears once.
pub fn linear_roots(x: &Canon) -> Result<Vec<Canon>, Error> {
    let mut out = vec![];
    for part in parts(x.split_common().1, 0) {
        let (mut slope, mut rest) = (Canon::default(), Canon::default());
        let mut linear = true;
        for (m, q) in &part.0 {
            let mut m = m.clone();
            match m.remove(&Atom::Unknown) {
                None => rest.0.insert(m, q.clone()),
                Some(e) => {
                    linear &= e.is_one();
                    slope.0.insert(m, -q)
                }
            };
        }
        if linear && !slope.0.is_empty() {
            out.push(rest.mul(&slope.pow(&int(-1))?)?);
        }
    }
    Ok(out)
}

/// A single term times powers of sums.
pub struct Factors {
    pub outer: Canon,
    /// Each sum is positive.
    pub sums: Vec<(Canon, i64)>,
}

/// `None` if `x` isn't a sum, or has no factors to pull out.
pub fn factorize(x: &Canon) -> Result<Option<Factors>, Error> {
    if x.0.len() < 2 || x.0.len() > 40 || x.is_radical() {
        return Ok(None);
    }
    let (outer, inner) = x.split_common();
    let found = parts(inner, 0);
    if found.len() == 1 && outer == Canon::num(Q::one()) {
        return Ok(None);
    }
    collect(outer, found).map(Some)
}

/// As `factorize`, for a polynomial in `Atom::Unknown`, which stands for `value`.
pub fn factorize_in(x: &Canon, value: &Canon) -> Result<Option<Factors>, Error> {
    if x.0.len() < 2 || x.0.len() > 40 {
        return Ok(None);
    }
    let put_back = |x: &Canon| {
        x.0.iter().try_fold(Canon::default(), |sum, (m, q)| {
            let mut m = m.clone();
            let power = m.remove(&Atom::Unknown);
            let rest = Canon([(m, q.clone())].into());
            let term = match power {
                Some(e) => rest.mul(&value.pow(&e)?)?,
                None => rest,
            };
            Ok::<_, Error>(sum.add(&term))
        })
    };
    let (outer, inner) = x.split_common();
    let found = parts(inner, 0);
    // Only a repeated factor is news, so don't work out the rest.
    if (1..found.len()).all(|i| found[i..].iter().all(|p| *p != found[i - 1])) {
        return Ok(None);
    }
    let found: Result<_, Error> = found.iter().map(put_back).collect();
    collect(put_back(&outer)?, found?).map(Some)
}

fn collect(mut outer: Canon, found: Vec<Canon>) -> Result<Factors, Error> {
    let mut sums: BTreeMap<Canon, i64> = BTreeMap::new();
    for part in found {
        let negative = part.sign()? < 0;
        if negative {
            outer = outer.scale(&int(-1));
        }
        *sums.entry(part.scale(&int(if negative { -1 } else { 1 }))).or_insert(0) += 1;
    }
    Ok(Factors { outer, sums: sums.into_iter().collect() })
}
