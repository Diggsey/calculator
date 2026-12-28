//! The exact core: turns an expression into a sum of rational multiples of
//! products of atoms, which decides most equalities without any search.

use crate::Error;
use crate::denest::denest;
use crate::expr::{Expr, Func, Q, int, ratio};
use crate::factor::{Factors, factorize, factorize_in};
use crate::{arctan, field, numeric};
use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};
use std::cell::Cell;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

type Res<T> = Result<T, Error>;

/// Something that can't be broken down further. `Int` holds a prime (or a factor too
/// large to split) under a fractional exponent; `Sum` always holds a positive sum.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Atom {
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

pub type Mono = BTreeMap<Atom, Q>;

/// A sum of coefficient × product. Empty means exactly zero.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Canon(pub BTreeMap<Mono, Q>);

const MAX_BITS: u64 = 200_000;
const MAX_TERMS: usize = 400;
const MAX_EXPANSION: usize = 40;
const MAX_FIELD: usize = 64;
const MAX_PROOF_DEPTH: u32 = 8;

/// The standard form of an expression. A value that can be shown to be zero by any means
/// the calculator has comes back as exactly zero, wherever it is in the expression, so a
/// divisor is judged just as it would be on its own.
pub fn canon(x: &Expr) -> Res<Canon> {
    normalize(x, true)
}

/// As `canon`, but without the search. Used on what the search itself finds.
pub fn canon_direct(x: &Expr) -> Res<Canon> {
    normalize(x, false)
}

fn normalize(x: &Expr, search: bool) -> Res<Canon> {
    Ok(finish(crate::algebraic::resolve(reduce(x, search)?)?, search))
}

/// The last steps for a value: combines what is proved equal, and recognises zero.
fn finish(x: Canon, search: bool) -> Canon {
    let mut x = crate::trig::simplify(x);
    if let Some(q) = crate::logs::quotient(&x) {
        return Canon::num(q);
    }
    if let Some(y) = crate::roots::three_cube_roots(&x) {
        x = y;
    }
    let proof: &dyn Fn(&Canon) -> bool = if search { &is_zero } else { &crate::algebraic::vanishes };
    if let Some(y) = arctan::combine(&x, proof) {
        x = crate::trig::simplify(y);
    }
    if search && let Some(y) = crate::congruence::unify(&x, &is_zero) {
        x = crate::trig::simplify(y);
    }
    if search && x.as_num().is_none() && is_zero(&x) { Canon::default() } else { x }
}

/// True only if `x` is proved to be zero, by any means available.
fn is_zero(x: &Canon) -> bool {
    if let Some(q) = x.as_num() {
        return q.is_zero();
    }
    // The proofs are slow, so first rule out anything that is plainly not zero.
    if numeric::sign_within(&x.to_expr(), 256).is_some() {
        return false;
    }
    // Each proof can rest on others about smaller values. Those normally run out quickly,
    // but a power too large to multiply out could otherwise lead round in a circle.
    thread_local!(static DEPTH: Cell<u32> = const { Cell::new(0) });
    if DEPTH.get() >= MAX_PROOF_DEPTH {
        return false;
    }
    DEPTH.set(DEPTH.get() + 1);
    let proved = prove_zero(x);
    DEPTH.set(DEPTH.get() - 1);
    proved
}

fn prove_zero(x: &Canon) -> bool {
    let Ok(resolved) = crate::algebraic::resolve(x.clone()) else { return false };
    let mut x = crate::trig::simplify(resolved);
    if let Some(y) = arctan::combine(&x, &is_zero) {
        x = y;
    }
    if x.0.is_empty() || crate::algebraic::vanishes(&x) || crate::logs::cancels(&x, &is_zero) {
        return true;
    }
    if let Some(y) = crate::congruence::unify(&x, &is_zero) {
        x = crate::trig::simplify(y);
    }
    x.0.is_empty()
        || crate::roots::cancels(&x, &is_zero)
        || crate::views::hidden_zero(&x)
}

fn reduce(x: &Expr, search: bool) -> Res<Canon> {
    let go = |x: &Expr| normalize(x, search);
    match x {
        Expr::Num(q) => Ok(Canon::num(q.clone())),
        Expr::Pi => Ok(Canon::atom(Atom::Pi)),
        Expr::E => Ok(Canon::atom(Atom::Exp(Mono::new()))),
        Expr::Add(xs) => {
            let mut sum = Canon::default();
            for x in xs {
                sum = sum.add(&go(x)?);
            }
            sum.cancel()
        }
        Expr::Mul(xs) => xs.iter().try_fold(Canon::num(Q::one()), |a, x| a.mul(&go(x)?)),
        Expr::Pow(b, e) => {
            if let (Expr::Pow(inner, p), Expr::Num(q)) = (&**b, &**e)
                && let Expr::Num(p) = &**p
                && p.is_integer()
                && p.numer().is_even()
                && !q.is_integer()
            {
                // (x^2)^(1/2) is |x|, not x.
                let x = go(inner)?;
                let x = if x.sign()? < 0 { x.scale(&int(-1)) } else { x };
                return x.pow(&(p * q));
            }
            let (base, e) = (go(b)?, go(e)?);
            match e.as_num() {
                Some(q) => base.pow(&q),
                None => match base.sign()? {
                    0 if e.sign()? > 0 => Ok(Canon::default()),
                    0 => Err(Error::DivisionByZero),
                    -1 => Err(Error::Domain("a negative number can't be raised to an irrational power")),
                    _ => base.ln()?.mul(&e)?.exp(),
                },
            }
        }
        Expr::Call(f, a) => {
            let a = go(a)?;
            let asin = |a: &Canon| -> Res<Canon> {
                let square = Canon::num(Q::one()).add(&a.mul(a)?.scale(&int(-1)));
                let square = finish(crate::algebraic::resolve(square.cancel()?)?, search);
                match square.sign()? {
                    0 => Ok(Canon::num_pi(ratio(a.sign()? as i64, 2))),
                    1 if let Some(r) = arctan::acos_fraction(a) => Ok(Canon::num_pi(ratio(1, 2) - r)),
                    1 => arctan::atan(&a.mul(&square.pow(&ratio(-1, 2))?)?.cancel()?),
                    _ => Err(Error::Domain("asin and acos need a number from -1 to 1")),
                }
            };
            match f {
                Func::Atan => arctan::atan(&a),
                Func::Sinh | Func::Cosh => {
                    let sign = if f == &Func::Cosh { 1 } else { -1 };
                    let sum = a.exp()?.add(&a.scale(&int(-1)).exp()?.scale(&int(sign)));
                    Ok(sum.scale(&ratio(1, 2)))
                }
                Func::Tanh => {
                    let square = a.scale(&int(2)).exp()?;
                    let one = Canon::num(Q::one());
                    square.add(&one.scale(&int(-1))).mul(&square.add(&one).pow(&int(-1))?)
                }
                Func::Asin => asin(&a),
                Func::Acos => Ok(Canon::num_pi(ratio(1, 2)).add(&asin(&a)?.scale(&int(-1)))),
                Func::Ln => a.ln(),
                Func::Cos => a.cos(),
                Func::Sin => a.sin(),
                Func::Tan => {
                    let c = finish(a.cos()?, search);
                    if c.0.is_empty() {
                        return Err(Error::Domain("tan is undefined at odd multiples of π/2"));
                    }
                    a.sin()?.mul(&c.pow(&int(-1))?)
                }
            }
        }
    }
}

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

pub fn single(atom: Atom, e: Q) -> Mono {
    if e.is_zero() { Mono::new() } else { Mono::from([(atom, e)]) }
}

pub fn merge(a: &Mono, b: &Mono, sign: i64) -> Mono {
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

fn num_pow(q: &Q, n: &BigInt) -> Res<Q> {
    if q.is_zero() && n.is_negative() {
        return Err(Error::DivisionByZero);
    }
    if q.is_one() || n.is_zero() {
        return Ok(Q::one());
    }
    if *q == int(-1) {
        return Ok(if n.is_even() { Q::one() } else { q.clone() });
    }
    let bits = q.numer().bits().max(q.denom().bits());
    match n.to_i32() {
        Some(n) if bits * n.unsigned_abs() as u64 <= MAX_BITS => Ok(q.pow(n)),
        // Growing or shrinking depends on both the base and the sign of the power.
        _ if (q.numer().abs() > *q.denom()) == n.is_positive() => Err(Error::TooLarge),
        _ => Err(Error::TooSmall),
    }
}

/// Prime factors of a positive integer. A factor beyond the search limit is returned whole.
pub fn factor(n: &BigInt) -> Vec<(BigInt, u32)> {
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
        let mut count = 0;
        while (&n % d).is_zero() {
            n /= d;
            count += 1;
        }
        if count > 0 {
            out.push((BigInt::from(d), count));
        }
        d += if d == 2 { 1 } else { 2 };
    }
    if !n.is_one() {
        // Catch a square or higher power of one large factor.
        let most = (n.bits() as u32 / 16).clamp(1, 64);
        let (root, k) = (2..=most)
            .rev()
            .map(|k| (n.nth_root(k), k))
            .find(|(r, k)| r.pow(*k) == n)
            .unwrap_or((n, 1));
        out.push((root, k));
    }
    out
}

impl Canon {
    pub fn num(q: Q) -> Canon {
        Canon::term(q, Mono::new())
    }

    /// r·π
    pub fn num_pi(r: Q) -> Canon {
        Canon::term(r, single(Atom::Pi, Q::one()))
    }

    fn term(q: Q, m: Mono) -> Canon {
        if q.is_zero() { Canon::default() } else { Canon(BTreeMap::from([(m, q)])) }
    }

    fn atom(a: Atom) -> Canon {
        Canon::term(Q::one(), single(a, Q::one()))
    }

    pub fn as_num(&self) -> Option<Q> {
        match self.0.len() {
            0 => Some(Q::zero()),
            1 => self.0.get(&Mono::new()).cloned(),
            _ => None,
        }
    }

    pub fn add(&self, o: &Canon) -> Canon {
        let mut out = self.clone();
        for (m, q) in &o.0 {
            let total = out.0.get(m).cloned().unwrap_or_else(Q::zero) + q;
            if total.is_zero() {
                out.0.remove(m);
            } else {
                out.0.insert(m.clone(), total);
            }
        }
        out
    }

    pub fn scale(&self, k: &Q) -> Canon {
        if k.is_zero() {
            return Canon::default();
        }
        Canon(self.0.iter().map(|(m, q)| (m.clone(), q * k)).collect())
    }

    pub fn mul(&self, o: &Canon) -> Res<Canon> {
        self.mul_plain(o)?.cancel()
    }

    pub fn mul_plain(&self, o: &Canon) -> Res<Canon> {
        if self.0.len() * o.0.len() > MAX_TERMS {
            return Err(Error::TooComplex);
        }
        let mut out = Canon::default();
        for (m, p) in &self.0 {
            for (n, q) in &o.0 {
                out = out.add(&settle(p * q, merge(m, n, 1))?);
            }
        }
        Ok(out)
    }

    /// Proven sign; exact zero is recognised structurally.
    pub fn sign(&self) -> Res<i32> {
        if let Some(q) = self.as_num() {
            return Ok(q.numer().sign() as i32 - 1);
        }
        numeric::sign(&self.to_expr()).ok_or(Error::Undetermined)
    }

    pub fn is_radical(&self) -> bool {
        self.0.keys().all(|m| m.keys().all(|a| matches!(a, Atom::Int(_))))
    }

    /// Positive rational that divides every coefficient, leaving coprime integers.
    pub fn content(&self) -> Q {
        let mut n = BigInt::zero();
        let mut d = BigInt::one();
        for q in self.0.values() {
            n = n.gcd(q.numer());
            d = d.lcm(q.denom());
        }
        Q::new(n, d)
    }

    /// `None` if multiplying out would make too many terms.
    fn expand(&self, n: &BigInt) -> Option<Canon> {
        let mut n = n.to_u32()?;
        let mut out = Canon::num(Q::one());
        let mut base = self.clone();
        loop {
            if n & 1 == 1 {
                out = out.mul_plain(&base).ok()?;
            }
            n >>= 1;
            let big = |c: &Canon| {
                c.0.len() > MAX_EXPANSION || c.0.values().any(|q| q.numer().bits() > MAX_BITS / 8)
            };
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

    pub fn pow(&self, q: &Q) -> Res<Canon> {
        if q.is_zero() {
            return Ok(Canon::num(Q::one()));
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
            return Ok(self.scale(&int(-1)).pow(q)?.scale(&flip));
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
            return settle(num_pow(c, n)?, powered)?.cancel();
        }
        if let Some(out) = self.expand(n) {
            return out.cancel();
        }
        let (scale, sum) = self.positive_part()?;
        let power = single(Atom::Sum(sum), Q::from_integer(n.clone()));
        Ok(Canon::term(num_pow(&scale, n)?, power))
    }

    /// Splits into a rational and a positive sum with coprime integer coefficients.
    fn positive_part(&self) -> Res<(Q, Canon)> {
        let scale = self.content() * int(self.sign()? as i64);
        Ok((scale.clone(), self.scale(&scale.recip())))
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
    fn field_inverse(&self) -> Res<Option<Canon>> {
        if !self.is_radical() {
            return Ok(None);
        }
        let mut orders: BTreeMap<Atom, BigInt> = BTreeMap::new();
        for (a, e) in self.0.keys().flatten() {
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
        Ok((one == Canon::num(Q::one())).then_some(out))
    }

    /// |self|
    fn size(&self) -> Res<Canon> {
        Ok(self.scale(&int(if self.sign()? < 0 { -1 } else { 1 })))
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
    fn factors(&self) -> Res<Option<Factors>> {
        let plain = factorize(self)?;
        let has_power = |f: &Factors| f.sums.iter().any(|(_, k)| *k > 1);
        if plain.as_ref().is_some_and(has_power) {
            return Ok(plain);
        }
        let Some(y) = crate::trig::with_common_angle(self) else { return Ok(plain) };
        if y != *self
            && let Some(found) = factorize(&y)?.filter(has_power)
        {
            return Ok(Some(found));
        }
        for (polynomial, sine) in crate::trig::in_one_sine(&y) {
            if let Some(found) = factorize_in(&polynomial, &sine)?.filter(has_power) {
                return Ok(Some(found));
            }
        }
        Ok(plain)
    }

    /// 1 + cos(2a) = (√2·cos a)² and 1 − cos(2a) = (√2·sin a)², which have no root as
    /// polynomials.
    fn half_angle_root(&self) -> Res<Option<Canon>> {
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
    fn square(&self) -> Expr {
        let parts = self.0.iter().flat_map(|(m, q)| {
            let factors = m.iter().map(|(a, e)| atom_expr(a, &(e * int(2))));
            factors.chain([Expr::Num(q * q)]).collect::<Vec<_>>()
        });
        Expr::Mul(parts.collect()).tidy()
    }

    /// √(1 ± sin 2a) = |sin a ± cos a|, when this is a multiple of such a root.
    pub fn sine_root(&self) -> Option<Expr> {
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
        Some(Expr::Mul(vec![Canon::term(q.clone(), rest).to_expr(), root.to_expr()]).tidy())
    }

    /// Finds r with r^k = self a term at a time, largest first, as in long division.
    pub fn polynomial_root(&self, k: i64) -> Option<Canon> {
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
            let rest = self.add(&root.expand(&k.into())?.scale(&int(-1)));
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

    /// Divides out sums that appear both above and below the line.
    pub fn cancel(mut self) -> Res<Canon> {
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
    pub fn divide(&self, by: &Canon) -> Res<Option<Canon>> {
        let shared = |c: &Canon| -> BTreeSet<Atom> {
            c.0.keys().flatten().map(|(a, _)| a.clone()).filter(|a| !matches!(a, Atom::Int(_))).collect()
        };
        if self.0.len() < 2 || !shared(by).is_subset(&shared(self)) {
            return Ok(None);
        }
        let leading = |c: &Canon| c.0.iter().max_by(|a, b| degree_cmp(a.0, b.0)).map(|(m, q)| (m.clone(), q.clone()));
        let (bm, bq) = leading(by).expect("divisors are never empty");
        let (mut rest, mut quotient) = (self.clone(), Canon::default());
        for _ in 0..2 * self.0.len() + 4 {
            let Some((m, q)) = leading(&rest) else { return Ok(Some(quotient)) };
            let step = settle(q / &bq, merge(&m, &bm, -1))?;
            rest = rest.add(&step.mul_plain(by)?.scale(&int(-1)));
            quotient = quotient.add(&step);
            if rest.0.len() > MAX_EXPANSION {
                break;
            }
        }
        Ok(None)
    }

    pub fn ln(&self) -> Res<Canon> {
        if self.sign()? <= 0 {
            return Err(Error::Domain("ln needs a number greater than zero"));
        }
        let whole = || Canon::atom(Atom::Ln(self.clone()));
        let (m, c) = match self.0.len() {
            1 => self.0.iter().next().expect("one term"),
            _ => {
                let (base, n) = field::primitive(self, &Canon::default());
                if n > 1 {
                    return Ok(base.ln()?.scale(&int(n)));
                }
                let (scale, sum) = self.positive_part()?;
                if let Some(root) = sum.half_angle_root()? {
                    return Ok(ln_rational(&scale).add(&root.size()?.ln()?.scale(&int(2))));
                }
                if let Some(factors) = sum.factors()? {
                    let mut out = ln_rational(&scale).add(&factors.outer.ln()?);
                    for (part, k) in factors.sums {
                        out = out.add(&part.ln()?.scale(&int(k)));
                    }
                    return Ok(out);
                }
                if !scale.is_one() {
                    let (base, n) = field::primitive(&sum, &Canon::default());
                    if n > 1 {
                        return Ok(ln_rational(&scale).add(&base.ln()?.scale(&int(n))));
                    }
                }
                if scale.is_one() {
                    return Ok(whole());
                }
                return Ok(ln_rational(&scale).add(&Canon::atom(Atom::Ln(sum))));
            }
        };
        if m.len() == 1 && c.is_one() && !atoms_positive(m) && m.values().all(|e| e.is_one()) {
            return Ok(whole());
        }
        let mut out = ln_rational(&c.abs());
        for (atom, e) in m {
            let part = match atom {
                Atom::Exp(inner) => Canon::term(Q::one(), inner.clone()),
                Atom::Int(n) => ln_rational(&Q::from_integer(n.clone())),
                Atom::Sum(sum) => Canon::atom(Atom::Ln(sum.clone())),
                other => Canon::atom(Atom::Ln(Canon::atom(other.clone()).size()?)),
            };
            out = out.add(&part.scale(e));
        }
        Ok(out)
    }

    pub fn exp(&self) -> Res<Canon> {
        let mut out = Canon::num(Q::one());
        for (m, c) in &self.0 {
            let part = match m.iter().next() {
                Some((Atom::Ln(x), e)) if m.len() == 1 && e.is_one() => x.pow(c)?,
                _ => Canon::term(Q::one(), single(Atom::Exp(m.clone()), c.clone())),
            };
            out = out.mul(&part)?;
        }
        Ok(out)
    }

    /// Splits off the rational multiple of π: self = r·π + rest.
    pub fn split_pi(&self) -> (Q, Canon) {
        let mut rest = self.clone();
        let r = rest.0.remove(&single(Atom::Pi, Q::one())).unwrap_or_else(Q::zero);
        (r, rest)
    }

    pub fn sin(&self) -> Res<Canon> {
        // sin x = cos(x − π/2)
        self.add(&Canon::term(ratio(-1, 2), single(Atom::Pi, Q::one()))).cos()
    }

    pub fn cos(&self) -> Res<Canon> {
        if let Some(y) = arctan::cosine(self) {
            return Ok(y);
        }
        let (r, rest) = self.split_pi();
        let two = int(2);
        let r = &r - (&r / &two).floor() * &two;
        if rest.0.is_empty() {
            return cos_pi(&r);
        }
        // Reduce the π part to [0, 1/2) in quarter turns, then make the rest start positive.
        let flip = rest.0.values().next_back().is_some_and(|q| q.is_negative());
        let (r, rest) = if flip { (-r, rest.scale(&int(-1))) } else { (r, rest) };
        let turns = (&r * &two).floor();
        let left = r - &turns / &two;
        let arg = rest.add(&Canon::term(left, single(Atom::Pi, Q::one())));
        Ok(match turns.to_integer().mod_floor(&BigInt::from(4)).to_i32() {
            Some(0) => Canon::atom(Atom::Cos(arg)),
            Some(1) => Canon::atom(Atom::Sin(arg)).scale(&int(-1)),
            Some(2) => Canon::atom(Atom::Cos(arg)).scale(&int(-1)),
            _ => Canon::atom(Atom::Sin(arg)),
        })
    }

    pub fn to_expr(&self) -> Expr {
        let terms = self.0.iter().map(|(m, q)| {
            let mut factors = vec![Expr::Num(q.clone())];
            factors.extend(m.iter().map(|(a, e)| atom_expr(a, e)));
            Expr::Mul(factors)
        });
        match self.0.len() {
            0 => Expr::int(0),
            _ => Expr::Add(terms.collect()).tidy(),
        }
    }

    /// Splits a sum into the largest single term that divides it, and what is left.
    pub fn split_common(&self) -> (Canon, Canon) {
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

    /// The same value written as products: with only its common factor pulled out, and
    /// fully factored.
    pub fn factored(&self) -> Vec<Expr> {
        if self.0.len() < 2 {
            return vec![];
        }
        let (outer, inner) = self.split_common();
        let mut out = vec![Expr::Mul(vec![outer.to_expr(), inner.to_expr()]).tidy()];
        if let Ok(Some(root)) = inner.half_angle_root()
        {
            out.push(Expr::Mul(vec![outer.to_expr(), root.square()]).tidy());
        }
        if let Ok(Some(factors)) = factorize(self) {
            let mut outer = factors.outer;
            let (mut product, mut halved) = (vec![], vec![]);
            for (sum, k) in factors.sums {
                // Write −(π − 1) as 1 − π.
                let flip = outer.0.values().any(|q| q.is_negative())
                    && k % 2 == 1
                    && sum.0.values().any(|q| q.is_negative());
                let sign = int(if flip { -1 } else { 1 });
                outer = outer.scale(&sign);
                // 1 − cos(2a) = 2·sin²(a), which can cancel where the sum can't.
                halved.push(match sum.half_angle_root() {
                    Ok(Some(root)) => Expr::Mul(vec![Expr::Num(sign.clone()), root.square().powq(int(k))]),
                    _ => sum.scale(&sign).to_expr().powq(int(k)),
                });
                product.push(sum.scale(&sign).to_expr().powq(int(k)));
            }
            for mut factors in [product, halved] {
                factors.push(outer.to_expr());
                out.push(Expr::Mul(factors).tidy());
            }
        }
        out
    }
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
        (true, false) => settle(Q::one(), single(Atom::Sum(atom.scale(&int(-1))), e.clone()))?,
    })
}

fn atom_expr(a: &Atom, e: &Q) -> Expr {
    let base = match a {
        Atom::Int(n) => Expr::Num(Q::from_integer(n.clone())),
        // Unknown is only used while solving, so never gets as far as being shown.
        Atom::Pi | Atom::Unknown => Expr::Pi,
        Atom::Ln(x) => Expr::call(Func::Ln, x.to_expr()),
        Atom::Sin(x) => Expr::call(Func::Sin, x.to_expr()),
        Atom::Cos(x) => Expr::call(Func::Cos, x.to_expr()),
        Atom::Atan(x) => Expr::call(Func::Atan, x.to_expr()),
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
    base.powq(e.clone())
}

fn atoms_positive(m: &Mono) -> bool {
    m.iter().all(|(a, e)| match a {
        Atom::Int(_) | Atom::Pi | Atom::Exp(_) | Atom::Sum(_) => true,
        _ => e.is_integer() && e.numer().is_even() && numeric::sign(&atom_expr(a, &Q::one())).is_some(),
    }) && !m.keys().any(|a| matches!(a, Atom::Ln(_) | Atom::Sin(_) | Atom::Cos(_) | Atom::Atan(_)))
}

/// Moves whole powers out of the product where they simplify: √2·√2 becomes 2.
pub fn settle(mut coef: Q, m: Mono) -> Res<Canon> {
    let mut kept = Mono::new();
    let mut extra = vec![];
    for (atom, e) in m {
        let whole = e.floor();
        match &atom {
            Atom::Int(n) => {
                coef *= num_pow(&Q::from_integer(n.clone()), whole.numer())?;
                let part = e - whole;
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
                match cos2.add(&Canon::num(Q::one())).expand(pairs.numer()) {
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

/// c^q for positive c, split into a rational times roots of primes.
pub fn rational_power(c: &Q, q: &Q) -> Res<Canon> {
    let mut m = Mono::new();
    for (n, sign) in [(c.numer(), 1), (c.denom(), -1)] {
        for (prime, k) in factor(n) {
            m = merge(&m, &single(Atom::Int(prime), q * int(k as i64)), sign);
        }
    }
    settle(Q::one(), m)
}

fn ln_rational(c: &Q) -> Canon {
    let mut out = Canon::default();
    for (n, sign) in [(c.numer(), 1), (c.denom(), -1)] {
        for (prime, k) in factor(n) {
            let log = Atom::Ln(Canon::num(Q::from_integer(prime)));
            out = out.add(&Canon::atom(log).scale(&int(sign * k as i64)));
        }
    }
    out
}

/// cos(r·π) for r in [0, 2).
fn cos_pi(r: &Q) -> Res<Canon> {
    let one = Q::one();
    let r = if *r > one { int(2) - r } else { r.clone() };
    if r > ratio(1, 2) {
        return Ok(cos_pi(&(one - r))?.scale(&int(-1)));
    }
    let root = |x: Expr| x.powq(ratio(1, 2));
    let sqrt = |n: i64| root(Expr::int(n));
    let over = |d: i64, x: Expr| Expr::Mul(vec![Expr::Num(ratio(1, d)), x]);
    let sum = |a: Expr, k: i64, b: Expr| Expr::Add(vec![a, Expr::Mul(vec![Expr::int(k), b])]);
    let key = (r.numer().to_i64().unwrap_or(0), r.denom().to_i64().unwrap_or(0));
    let exact = match key {
        (0, _) => Expr::int(1),
        (1, 2) => Expr::int(0),
        (1, 3) => Expr::Num(ratio(1, 2)),
        (1, 4) => over(2, sqrt(2)),
        (1, 6) => over(2, sqrt(3)),
        (1, 5) => over(4, sum(sqrt(5), 1, Expr::int(1))),
        (2, 5) => over(4, sum(sqrt(5), -1, Expr::int(1))),
        (1, 8) => over(2, root(sum(Expr::int(2), 1, sqrt(2)))),
        (3, 8) => over(2, root(sum(Expr::int(2), -1, sqrt(2)))),
        (1, 10) => over(4, root(sum(Expr::int(10), 2, sqrt(5)))),
        (3, 10) => over(4, root(sum(Expr::int(10), -2, sqrt(5)))),
        (1, 12) => over(4, sum(sqrt(6), 1, sqrt(2))),
        (5, 12) => over(4, sum(sqrt(6), -1, sqrt(2))),
        _ => return Ok(Canon::atom(Atom::Cos(Canon::term(r, single(Atom::Pi, Q::one()))))),
    };
    canon_direct(&exact)
}
