//! Powers and roots.

use super::write::atom_expr;
use super::{Atom, Canon, MAX_EXPANSION, Mono, Res, degree_cmp, merge, settle, single};
use crate::Error;
use crate::exact::cache::{Cache, cached_value};
use crate::exact::expr::{Expr, Q, int, ratio};
use crate::exact::rules::denest::denest;
use crate::exact::rules::factor::{Factors, factorize, factorize_in};
use crate::exact::rules::{field, trig};
use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};
use std::collections::{BTreeMap, BTreeSet};

/// Powers of numbers with more bits than this are left as powers.
const MAX_BITS: u64 = 40_000;
/// Longer numbers than this aren't checked for being a power of a large factor.
const MAX_ROOT_BITS: u64 = 4_000;
/// The most terms and factors in the copies that multiplying out a power would make.
const MAX_COPIED: usize = 300;
/// The most roots, counting their products, in a sum that is inverted exactly.
const MAX_FIELD: usize = 64;

thread_local! {
    static EXPANDED: Cache<(Canon, u32), Option<Canon>> = const { Cache::new() };
}

/// q^n for a q other than zero, or `None` if that is too long to write out.
pub(super) fn num_pow(q: &Q, n: &BigInt) -> Option<Q> {
    if q.is_one() || n.is_zero() {
        return Some(Q::one());
    }
    if *q == int(-1) {
        return Some(if n.is_even() { Q::one() } else { q.clone() });
    }
    let bits = q.numer().bits().max(q.denom().bits());
    let n = n.to_i32().filter(|n| bits * n.unsigned_abs() as u64 <= MAX_BITS)?;
    Some(q.pow(n))
}

/// q^n for a q other than zero, left as powers of primes if it is too long.
fn number_power(q: &Q, n: &BigInt) -> Res<Canon> {
    if let Some(power) = num_pow(q, n) {
        return Ok(Canon::num(power));
    }
    let sign = if q.is_negative() && n.is_odd() { -1 } else { 1 };
    Ok(rational_power(&q.abs(), &Q::from_integer(n.clone()))?.scale(&int(sign)))
}

/// Whether this is a power of a number that was too long to multiply out.
pub(super) fn is_long_power(atom: &Atom, e: &Q) -> bool {
    matches!(atom, Atom::Int(_)) && e.abs() >= Q::one()
}

/// How many times p divides n, which isn't zero, and what is left.
fn valuation(n: &BigInt, p: &BigInt) -> (BigInt, u32) {
    let (q, r) = n.div_rem(p);
    if !r.is_zero() {
        return (n.clone(), 0);
    }
    // Dividing by squares makes the number of steps the length of the count.
    let (left, pairs) = valuation(&q, &(p * p));
    let (q, r) = left.div_rem(p);
    if r.is_zero() { (q, 2 * pairs + 2) } else { (left, 2 * pairs + 1) }
}

/// Moves the powers of p in the coefficient q into the product.
pub(super) fn absorb(m: &mut Mono, q: &mut Q, p: &BigInt) {
    let ((top, up), (bottom, down)) = (valuation(q.numer(), p), valuation(q.denom(), p));
    *q = Q::new(top, bottom);
    *m = merge(m, &single(Atom::Int(p.clone()), int(up as i64 - down as i64)), 1);
}

/// Adds up terms that share a power too long to multiply out, such as 2^300000 + 2^300001.
/// Each may have some of that power in its coefficient, so they don't look alike.
pub(super) fn gather_powers(x: Canon) -> Canon {
    let long: BTreeSet<BigInt> = x
        .atoms()
        .filter(|(a, e)| is_long_power(a, e))
        .filter_map(|(a, _)| match a {
            Atom::Int(p) => Some(p.clone()),
            _ => None,
        })
        .collect();
    if long.is_empty() || x.0.len() < 2 {
        return x;
    }
    let mut terms: Vec<(Mono, Q)> = x.0.clone().into_iter().collect();
    let mut common = Mono::new();
    for p in long {
        terms.iter_mut().for_each(|(m, q)| absorb(m, q, &p));
        let atom = Atom::Int(p);
        let least = terms.iter().map(|(m, _)| m.get(&atom).cloned().unwrap_or_else(Q::zero)).min();
        let least = least.expect("there are at least two terms").floor();
        terms.iter_mut().for_each(|(m, _)| *m = merge(m, &single(atom.clone(), least.clone()), -1));
        common.extend(single(atom, least));
    }
    let sum = terms.into_iter().try_fold(Canon::default(), |sum, (m, q)| Ok::<_, Error>(sum.add(&settle(q, m)?)));
    match sum.and_then(|sum| if sum.0.len() < x.0.len() { settle(Q::one(), common)?.mul_plain(&sum) } else { Ok(x.clone()) }) {
        Ok(y) => y,
        Err(_) => x,
    }
}

/// Prime factors of a positive integer. A factor beyond the search limit is returned whole.
pub(crate) fn factor(n: &BigInt) -> Vec<(BigInt, u32)> {
    let mut n = n.clone();
    let mut out = vec![];
    let limit: u32 = if n.bits() > 2000 { 2_000 } else { 100_000 };
    let mut d = 2u32;
    while d < limit && !n.is_one() {
        if let Some(small) = n.to_u64()
            && (d as u64) * (d as u64) > small
        {
            break;
        }
        if (&n % d).is_zero() {
            let (left, count) = valuation(&n, &d.into());
            n = left;
            out.push((d.into(), count));
        }
        d += if d == 2 { 1 } else { 2 };
    }
    if !n.is_one() {
        // Catch a square or higher power of one large factor.
        let most = if n.bits() > MAX_ROOT_BITS { 1 } else { (n.bits() as u32 / 16).clamp(1, 64) };
        let (root, k) = (2..=most).rev().map(|k| (n.nth_root(k), k)).find(|(r, k)| r.pow(*k) == n).unwrap_or((n, 1));
        out.push((root, k));
    }
    out
}

/// c^q for positive c, split into a rational times roots of primes.
pub(crate) fn rational_power(c: &Q, q: &Q) -> Res<Canon> {
    let mut m = Mono::new();
    for (n, sign) in [(c.numer(), 1), (c.denom(), -1)] {
        for (prime, k) in factor(n) {
            m = merge(&m, &single(Atom::Int(prime), q * int(k as i64)), sign);
        }
    }
    settle(Q::one(), m)
}

/// |atom|^e
fn size_power(atom: &Atom, e: &Q) -> Res<Canon> {
    let plain = settle(Q::one(), single(atom.clone(), e.clone()))?;
    if matches!(atom, Atom::Int(_) | Atom::Pi | Atom::Exp(_) | Atom::Sum(_)) {
        return Ok(plain);
    }
    let atom = Canon::atom(atom.clone());
    Ok(match (atom.sign()? < 0, e.is_integer()) {
        (false, _) => plain,
        (true, true) => plain.scale(&int(if e.numer().is_even() { 1 } else { -1 })),
        // The base of a fractional power has to be positive.
        (true, false) => settle(Q::one(), single(Atom::Sum(atom.neg()), e.clone()))?,
    })
}

/// Whether a product is positive whatever the values of its atoms are.
pub(super) fn atoms_positive(m: &Mono) -> bool {
    m.iter().all(|(a, e)| match a {
        Atom::Int(_) | Atom::Pi | Atom::Exp(_) | Atom::Sum(_) => true,
        Atom::Unknown => e.is_integer() && e.numer().is_even(),
        Atom::Ln(_) | Atom::Sin(_) | Atom::Cos(_) | Atom::Atan(_) => false,
    })
}

impl Canon {
    /// `None` if multiplying out would make too many terms.
    pub(super) fn expand(&self, n: &BigInt) -> Option<Canon> {
        let n = n.to_u32()?;
        // A sum of two terms with unrelated powers has more than n terms in its nth power.
        let unrelated = |a: &Atom| !matches!(a, Atom::Int(_) | Atom::Sum(_));
        if n as usize > MAX_EXPANSION && self.0.len() > 1 && self.atoms().any(|(a, _)| unrelated(a)) {
            return None;
        }
        // Multiplying out makes copies of what the sum is made of, so it is only done while
        // that is small. Otherwise repeating x² + π would treble in length every time.
        if n > 1 && self.0.len() > 1 && self.length() > MAX_COPIED {
            return None;
        }
        // Sums within sums each need to be tried, so without this the work would double
        // with every level.
        if n > 1 && self.atoms().any(|(a, _)| matches!(a, Atom::Sum(_))) {
            return cached_value(&EXPANDED, (self.clone(), n), |(x, n)| x.multiply_out(*n));
        }
        self.multiply_out(n)
    }

    fn multiply_out(&self, mut n: u32) -> Option<Canon> {
        let mut out = Canon::one();
        let mut base = self.clone();
        loop {
            if n & 1 == 1 {
                out = out.mul_plain(&base).ok()?;
            }
            n >>= 1;
            let big = |c: &Canon| c.0.len() > MAX_EXPANSION || c.0.values().any(|q| q.numer().bits() > MAX_BITS / 8);
            if big(&out) {
                return None;
            }
            if n == 0 {
                return Some(out);
            }
            base = base.mul_plain(&base).ok()?;
            if big(&base) {
                return None;
            }
        }
    }

    pub(crate) fn pow(&self, q: &Q) -> Res<Canon> {
        if q.is_zero() {
            return Ok(Canon::one());
        }
        if self.0.is_empty() {
            return if q.is_positive() { Ok(self.clone()) } else { Err(Error::DivisionByZero) };
        }
        if q.is_one() {
            return Ok(self.clone());
        }
        if q.is_integer() {
            return self.pow_int(q.numer());
        }
        if self.sign()? < 0 {
            if q.denom().is_even() {
                return Err(Error::Domain("even roots of negative numbers aren't real"));
            }
            let flip = if q.numer().is_even() { int(1) } else { int(-1) };
            return Ok(self.neg().pow(q)?.scale(&flip));
        }
        if self.0.len() == 1 {
            let (m, c) = self.0.iter().next().expect("one term");
            // The whole is positive, so it is also the product of its parts' sizes.
            let mut out = rational_power(&c.abs(), q)?;
            for (atom, e) in m {
                out = out.mul(&size_power(atom, &(e * q))?)?;
            }
            return Ok(out);
        }
        let content = self.content();
        let rest = self.scale(&content.recip());
        let outside = rational_power(&content, q)?;
        outside.mul(&rest.sum_power(q)?)
    }

    fn pow_int(&self, n: &BigInt) -> Res<Canon> {
        if n.is_negative() {
            return self.inverse()?.pow_int(&-n);
        }
        if self.0.len() == 1 {
            let (m, c) = self.0.iter().next().expect("one term");
            let k = Q::from_integer(n.clone());
            let powered = m.iter().map(|(a, e)| (a.clone(), e * &k)).collect();
            return number_power(c, n)?.mul_plain(&settle(Q::one(), powered)?)?.cancel();
        }
        if let Some(out) = self.expand(n) {
            return out.cancel();
        }
        let (scale, sum) = self.positive_part()?;
        let power = single(Atom::Sum(sum), Q::from_integer(n.clone()));
        number_power(&scale, n)?.mul_plain(&Canon::term(Q::one(), power))
    }

    fn inverse(&self) -> Res<Canon> {
        if self.0.is_empty() {
            return Err(Error::DivisionByZero);
        }
        if self.0.len() == 1 {
            let (m, c) = self.0.iter().next().expect("one term");
            // Products can still hide a zero, such as a sine that was not recognised.
            if !atoms_positive(m) {
                self.sign()?;
            }
            return settle(c.recip(), m.iter().map(|(a, e)| (a.clone(), -e)).collect());
        }
        if let Some(inv) = self.field_inverse()? {
            return Ok(inv);
        }
        let (scale, sum) = self.positive_part()?;
        Ok(sum.sum_power(&int(-1))?.scale(&scale.recip()))
    }

    /// Inverts a sum of roots of integers exactly, by solving x·y = 1 for the
    /// coefficients of y. This is what clears roots from denominators.
    pub(super) fn field_inverse(&self) -> Res<Option<Canon>> {
        if !self.is_radical() {
            return Ok(None);
        }
        let mut orders: BTreeMap<Atom, BigInt> = BTreeMap::new();
        for (a, e) in self.atoms() {
            let order = orders.entry(a.clone()).or_insert_with(BigInt::one);
            *order = order.lcm(e.denom());
        }
        let mut basis = vec![Mono::new()];
        for (atom, order) in &orders {
            let Some(order) = order.to_usize().filter(|o| o * basis.len() <= MAX_FIELD) else {
                return Ok(None);
            };
            basis = (0..order)
                .flat_map(|i| {
                    let e = ratio(i as i64, order as i64);
                    basis.iter().map(move |m| merge(m, &single(atom.clone(), e.clone()), 1)).collect::<Vec<_>>()
                })
                .collect();
        }
        let n = basis.len();
        let index: BTreeMap<&Mono, usize> = basis.iter().enumerate().map(|(i, m)| (m, i)).collect();
        let mut rows = vec![vec![Q::zero(); n + 1]; n];
        rows[0][n] = Q::one();
        for (col, m) in basis.iter().enumerate() {
            for (term, q) in self.mul_plain(&Canon::term(Q::one(), m.clone()))?.0 {
                let Some(&row) = index.get(&term) else { return Ok(None) };
                rows[row][col] = q;
            }
        }
        for col in 0..n {
            let Some(pivot) = (col..n).find(|&r| !rows[r][col].is_zero()) else { return Ok(None) };
            rows.swap(col, pivot);
            let lead = rows[col][col].clone();
            rows[col].iter_mut().for_each(|x| *x /= &lead);
            let pivot_row = rows[col].clone();
            for (r, row) in rows.iter_mut().enumerate() {
                if r != col && !row[col].is_zero() {
                    let k = row[col].clone();
                    for (x, p) in row.iter_mut().zip(&pivot_row).skip(col) {
                        *x -= &k * p;
                    }
                }
            }
        }
        let mut out = Canon::default();
        for (m, row) in basis.iter().zip(&rows) {
            out = out.add(&Canon::term(row[n].clone(), m.clone()));
        }
        let one = self.mul_plain(&out)?;
        Ok((one == Canon::one()).then_some(out))
    }

    /// self^q for a positive sum with no whole-number factor, with its factors split up.
    fn sum_power(&self, q: &Q) -> Res<Canon> {
        if let Some(root) = self.half_angle_root()? {
            return root.size()?.pow(&(q * int(2)));
        }
        for k in [2, 3, 5, 7] {
            if q.denom().is_multiple_of(&k.into())
                && let Some(root) = denest(self, k)?
            {
                // The root of a positive number is positive for even k, so take its size.
                return root.size()?.pow(&(q * int(k)));
            }
        }
        for (k, _) in factor(q.denom()) {
            if let Some(k) = k.to_i64()
                && let Some(root) = field::root(self, k)
            {
                return root.pow(&(q * int(k)));
            }
        }
        let whole = |x: &Canon, e: Q| settle(Q::one(), single(Atom::Sum(x.clone()), e));
        let Some(factors) = self.factors()? else { return whole(self, q.clone()) };
        let mut out = factors.outer.pow(q)?;
        for (part, k) in factors.sums {
            let e = q * int(k);
            let power = match part.half_angle_root()? {
                Some(root) => root.size()?.pow(&(e * int(2)))?,
                None => whole(&part, e)?,
            };
            out = out.mul(&power)?;
        }
        Ok(out)
    }

    /// The factors of a sum, including powers of sums that multiple angles hide:
    /// sin⁴x + 4cos²x = (1 + cos²x)².
    pub(super) fn factors(&self) -> Res<Option<Factors>> {
        let plain = factorize(self)?;
        let has_power = |f: &Factors| f.sums.iter().any(|(_, k)| *k > 1);
        if plain.as_ref().is_some_and(has_power) {
            return Ok(plain);
        }
        let Some(y) = trig::with_common_angle(self) else { return Ok(plain) };
        if y != *self
            && let Some(found) = factorize(&y)?.filter(has_power)
        {
            return Ok(Some(found));
        }
        for (polynomial, sine) in trig::in_one_sine(&y) {
            if let Some(found) = factorize_in(&polynomial, &sine)?.filter(has_power) {
                return Ok(Some(found));
            }
        }
        Ok(plain)
    }

    /// 1 + cos(2a) = (√2·cos a)² and 1 − cos(2a) = (√2·sin a)², which have no root as
    /// polynomials.
    pub(super) fn half_angle_root(&self) -> Res<Option<Canon>> {
        let rest = self.add(&Canon::num(int(-1)));
        let (Some((m, q)), 1) = (rest.0.iter().next(), rest.0.len()) else { return Ok(None) };
        let (Some((Atom::Cos(angle), e)), 1) = (m.iter().next(), m.len()) else { return Ok(None) };
        if !e.is_one() || !q.abs().is_one() {
            return Ok(None);
        }
        let half = angle.scale(&ratio(1, 2));
        let wave = if q.is_positive() { half.cos()? } else { half.sin()? };
        Ok(Some(wave.mul(&rational_power(&int(2), &ratio(1, 2))?)?))
    }

    /// The square of a single term, keeping sin² as it is rather than as 1 − cos².
    pub(super) fn square(&self) -> Expr {
        let parts = self.0.iter().flat_map(|(m, q)| {
            let factors = m.iter().map(|(a, e)| atom_expr(a, &(e * int(2))));
            factors.chain([Expr::Num(q * q)]).collect::<Vec<_>>()
        });
        Expr::product(parts).arranged()
    }

    /// √(1 ± sin 2a) = |sin a ± cos a|, when this is a multiple of such a root.
    pub(crate) fn sine_root(&self) -> Option<Expr> {
        let (m, q) = self.0.iter().next().filter(|_| self.0.len() == 1)?;
        let (atom, sum) = m.iter().find_map(|(a, e)| match a {
            Atom::Sum(s) if *e == ratio(1, 2) => Some((a, s)),
            _ => None,
        })?;
        let wave = sum.add(&Canon::num(int(-1)));
        let (inner, sign) = wave.0.iter().next().filter(|(_, k)| wave.0.len() == 1 && k.abs().is_one())?;
        let Some((Atom::Sin(angle), e)) = inner.iter().next() else { return None };
        if inner.len() != 1 || !e.is_one() {
            return None;
        }
        let half = angle.scale(&ratio(1, 2));
        let root = half.sin().ok()?.add(&half.cos().ok()?.scale(sign)).size().ok()?;
        let mut rest = m.clone();
        rest.remove(atom);
        Some(Expr::product(vec![Canon::term(q.clone(), rest).to_expr(), root.to_expr()]).arranged())
    }

    /// Finds r with r^k = self a term at a time, largest first, as in long division.
    pub(crate) fn polynomial_root(&self, k: i64) -> Option<Canon> {
        let leading = |c: &Canon| c.0.iter().max_by(|a, b| degree_cmp(a.0, b.0)).map(|(m, q)| (m.clone(), q.clone()));
        let (m, q) = leading(self)?;
        if q.is_negative() || !atoms_positive(&m) && m.values().any(|e| !(e / int(k)).is_integer()) {
            return None;
        }
        let part = ratio(1, k);
        let shrunk = m.iter().map(|(a, e)| (a.clone(), e * &part)).collect();
        let first = rational_power(&q, &part).ok()?.mul_plain(&settle(Q::one(), shrunk).ok()?).ok()?;
        // Each later term is what remains, divided by the derivative k·first^(k−1).
        let slope = first.expand(&(k - 1).into())?.scale(&int(k));
        let (sm, sq) = slope.0.iter().next().filter(|_| slope.0.len() == 1)?;
        let mut root = first;
        let mut last = m;
        for _ in 0..=self.0.len() {
            // A root with more terms than its power would be a freak, so it's a failure.
            if root.0.len() > self.0.len() {
                return None;
            }
            let rest = self.add(&root.expand(&k.into())?.neg());
            let Some((m, q)) = leading(&rest) else { return Some(root) };
            // Each step has to remove the leading term, or this isn't a polynomial's root.
            if degree_cmp(&m, &last).is_ge() {
                return None;
            }
            last = m.clone();
            root = root.add(&settle(q / sq, merge(&m, sm, -1)).ok()?);
        }
        None
    }
}
