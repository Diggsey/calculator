//! Roots of numbers such as ∛2 − 1, within the field that their own roots generate.
//!
//! Such a field has a basis of products of roots, b. Its conjugates multiply each b by a
//! root of unity. If γ^k = x then every conjugate of γ is a k-th root of one of x, which
//! leaves finitely many choices, and each choice fixes the coefficients of γ. A whole
//! multiple of γ that is known beforehand has whole coefficients. So either some choice
//! gives whole numbers, and is checked by multiplying out, or there is no such γ.
//!
//! A root may also need a factor from outside, as in ∛(∛2 − 1) = ∛(1/9)·(1 − ∛2 + ∛4).
//! That factor r makes x·r a k-th power, which is only possible if r is made of primes
//! that divide the norm of x or are already under its roots.

use crate::canon::{Atom, Canon, Mono, factor, merge, rational_power, settle, single};
use crate::expr::{Expr, Func, Q, int, ratio};
use crate::numeric;
use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

/// Binary places in the numerical work. The outcome is always checked exactly.
const P: u64 = 640;
const MAX_DEGREE: usize = 16;
const MAX_CONJUGATES: usize = 256;
const MAX_CHOICES: usize = 1_024;
const MAX_FACTORS: usize = 2_000;
const MAX_NORM_BITS: u64 = 160;
const MAX_KNOWN: usize = 1_000;

#[derive(Clone)]
struct Complex(BigInt, BigInt);

impl Complex {
    fn times(&self, o: &Complex) -> Complex {
        Complex((&self.0 * &o.0 - &self.1 * &o.1) >> P, (&self.0 * &o.1 + &self.1 * &o.0) >> P)
    }

    fn plus(&self, o: &Complex) -> Complex {
        Complex(&self.0 + &o.0, &self.1 + &o.1)
    }

    fn conjugate(&self) -> Complex {
        Complex(self.0.clone(), -&self.1)
    }

    fn over(&self, o: &Complex) -> Option<Complex> {
        let size: BigInt = (&o.0 * &o.0 + &o.1 * &o.1) >> P;
        if size.is_zero() {
            return None;
        }
        let top = self.times(&o.conjugate());
        Some(Complex((top.0 << P) / &size, (top.1 << P) / &size))
    }

    /// The k-th root nearest the positive real axis, by Newton's method.
    fn root(&self, k: i64) -> Option<Complex> {
        let float = |x: &BigInt| Some((x >> (P - 200)).to_f64()? / 2f64.powi(200));
        let (re, im) = (float(&self.0)?, float(&self.1)?);
        let size = re.hypot(im).powf(1.0 / k as f64);
        let angle = im.atan2(re) / k as f64;
        if !(1e-20..1e20).contains(&size) {
            return None;
        }
        let fixed = |x: f64| BigInt::from((x * 2f64.powi(60)) as i128) << (P - 60);
        let mut w = Complex(fixed(size * angle.cos()), fixed(size * angle.sin()));
        for _ in 0..8 {
            let below = (2..k).fold(w.clone(), |a, _| a.times(&w));
            // w − (w^k − z)/(k·w^(k−1))
            let step = self.over(&below)?;
            w = Complex((&w.0 * (k - 1) + step.0) / k, (&w.1 * (k - 1) + step.1) / k);
        }
        Some(w)
    }
}

/// e^(2πi·turn)
fn unit(turn: &Q) -> Option<Complex> {
    let angle = Expr::Mul(vec![Expr::Num(turn * int(2)), Expr::Pi]);
    let part = |f| Some(numeric::eval(&Expr::call(f, angle.clone()), P)?.mid);
    Some(Complex(part(Func::Cos)?, part(Func::Sin)?))
}

fn term(m: Mono, q: Q) -> Canon {
    Canon([(m, q)].into())
}

/// A product of roots with every power brought between 0 and 1.
fn fractional(m: &Mono) -> Mono {
    m.iter().map(|(a, e)| (a.clone(), e - e.floor())).filter(|(_, e)| !e.is_zero()).collect()
}

thread_local! {
    /// Results already worked out, as the same sums come up many times in a search.
    static KNOWN: RefCell<BTreeMap<(Canon, i64), Option<Canon>>> = const { RefCell::new(BTreeMap::new()) };
}

/// The k-th root of a positive x, for prime k, as a product of roots times a number in the
/// field that the ratios of x's terms generate.
pub fn root(x: &Canon, k: i64) -> Option<Canon> {
    if x.0.len() < 2 || !x.is_radical() {
        return None;
    }
    let key = (x.clone(), k);
    if let Some(out) = KNOWN.with_borrow(|m| m.get(&key).cloned()) {
        return out;
    }
    // Taking out one term leaves only the ratios, which can lie in a smaller field.
    let lead = x.0.keys().next()?.clone();
    let inverse = term(lead.iter().map(|(a, e)| (a.clone(), -e)).collect(), Q::one());
    let find = || -> Option<Canon> {
        let y = x.mul(&inverse).ok()?;
        let mut out = find(&y, &Field::new(&y, &Canon::default())?, k, true)?;
        for (a, e) in &lead {
            out = out.mul(&settle(Q::one(), single(a.clone(), e * ratio(1, k))).ok()?).ok()?;
        }
        Some(out)
    };
    let out = find();
    KNOWN.with_borrow_mut(|m| {
        if m.len() >= MAX_KNOWN {
            m.clear();
        }
        m.insert(key, out.clone());
    });
    out
}

/// Writes a positive x as c^n with n as large as possible, for c in the field generated by
/// the terms of x and `also`.
pub fn primitive(x: &Canon, also: &Canon) -> (Canon, i64) {
    let (mut c, mut n) = (x.clone(), 1);
    if x.0.len() < 2 || !x.is_radical() || !also.is_radical() {
        return (c, n);
    }
    let Some(mut field) = Field::new(x, also) else { return (c, n) };
    let most = field.highest_power();
    let mut k = 2;
    while n * k <= most {
        match find(&c, &field, k, false) {
            Some(y) => {
                (c, n) = (y, n * k);
                // The basis stays the same, so that both sides of a comparison share it.
                match Field::new(&c, x).filter(|_| c.0.len() > 1) {
                    Some(f) => field = f,
                    None => break,
                }
            }
            None => k = (k + 1..).find(|k| (2..*k).all(|d| k % d != 0)).unwrap_or(k + 1),
        }
    }
    (c, n)
}

struct Field {
    basis: Vec<Mono>,
    /// The size of each basis element.
    sizes: Vec<BigInt>,
    /// By conjugate and then basis element, the root of unity it is multiplied by.
    turns: Vec<Vec<Complex>>,
    /// For each conjugate, the one that is its reflection.
    mirror: Vec<usize>,
    /// The conjugates of x.
    conjugates: Vec<Complex>,
    /// Multiplying x by this makes it an algebraic integer.
    scale: BigInt,
    /// `None` if it is too large to factor.
    norm: Option<Norm>,
}

/// The product of all the conjugates of x.
struct Norm {
    negative: bool,
    /// Its prime factors, along with any others that a factor from outside could have.
    primes: BTreeMap<BigInt, i64>,
}

impl Norm {
    fn new(conjugates: &[Complex], basis: &[Mono], scale: &BigInt) -> Option<Norm> {
        let one = Complex(BigInt::one() << P, BigInt::zero());
        let below = scale.pow(basis.len() as u32);
        let norm = conjugates.iter().fold(one, |a, z| a.times(z)).0;
        let norm = Q::new(near_whole(&(norm * &below))?, below);
        if norm.is_zero() || norm.numer().bits() > MAX_NORM_BITS {
            return None;
        }
        let mut primes: BTreeMap<BigInt, i64> = BTreeMap::new();
        for (n, sign) in [(norm.numer().abs(), 1), (norm.denom().clone(), -1)] {
            for (p, e) in factor(&n) {
                *primes.entry(p).or_default() += sign * e as i64;
            }
        }
        let mut others: BTreeSet<BigInt> = factor(scale).into_iter().map(|(p, _)| p).collect();
        for (a, e) in basis.iter().flatten() {
            if let Atom::Int(p) = a {
                others.insert(p.clone());
                others.extend(factor(e.denom()).into_iter().map(|(p, _)| p));
            }
        }
        others.into_iter().for_each(|p| {
            primes.entry(p).or_default();
        });
        Some(Norm { negative: norm.is_negative(), primes })
    }
}

impl Field {
    /// A limit on n when x = c^n. Unless c is a root of unity, a conjugate of it is larger
    /// than 2^(1/4d) in a field of degree d (Dimitrov), or it has a denominator.
    fn highest_power(&self) -> i64 {
        let sizes = self.conjugates.iter().map(|z| z.0.bits().max(z.1.bits()) + 1);
        let bits = sizes.max().unwrap_or(0).saturating_sub(P).max(1).max(self.scale.bits());
        4 * self.basis.len() as i64 * bits as i64
    }

    fn new(x: &Canon, also: &Canon) -> Option<Field> {
        let monos: BTreeSet<Mono> = x.0.keys().chain(also.0.keys()).map(fractional).collect();
        let mut orders: BTreeMap<Atom, BigInt> = BTreeMap::new();
        for (a, e) in monos.iter().flatten() {
            let order = orders.entry(a.clone()).or_insert_with(BigInt::one);
            *order = order.lcm(e.denom());
        }
        // Everything reached by multiplying terms together.
        let mut basis = vec![Mono::new()];
        let mut i = 0;
        while i < basis.len() {
            for m in &monos {
                let next = fractional(&merge(&basis[i], m, 1));
                if !basis.contains(&next) {
                    basis.push(next);
                }
            }
            i += 1;
            if basis.len() > MAX_DEGREE {
                return None;
            }
        }
        // Each choice of conjugate for every root, keeping those that differ on the basis.
        let mut moves = vec![vec![]];
        for order in orders.values() {
            let order = order.to_usize().filter(|o| o * moves.len() <= MAX_CONJUGATES)?;
            moves = moves.iter().flat_map(|m| (0..order).map(move |j| [m.clone(), vec![j as i64]].concat())).collect();
        }
        let angle = |choice: &Vec<i64>, m: &Mono| -> Q {
            let total: Q = orders.keys().zip(choice).filter_map(|(a, j)| Some(m.get(a)? * int(*j))).sum();
            &total - total.floor()
        };
        let mut angles: Vec<Vec<Q>> = vec![];
        for choice in &moves {
            let row: Vec<Q> = basis.iter().map(|m| angle(choice, m)).collect();
            if !angles.contains(&row) {
                angles.push(row);
            }
        }
        if angles.len() != basis.len() {
            return None;
        }
        let reflect = |row: &Vec<Q>| -> Vec<Q> {
            row.iter().map(|t| if t.is_zero() { t.clone() } else { Q::one() - t }).collect()
        };
        let mirror = angles.iter().map(|r| angles.iter().position(|s| *s == reflect(r))).collect::<Option<_>>()?;
        let turns: Vec<Vec<Complex>> =
            angles.iter().map(|r| r.iter().map(unit).collect()).collect::<Option<_>>()?;
        let sizes: Vec<BigInt> = basis
            .iter()
            .map(|m| Some(numeric::eval(&term(m.clone(), Q::one()).to_expr(), P)?.mid))
            .collect::<Option<_>>()?;
        // The coefficients of x on the basis.
        let mut parts = vec![Q::zero(); basis.len()];
        for (m, q) in &x.0 {
            let whole = settle(q.clone(), merge(m, &fractional(m), -1)).ok()?.as_num()?;
            parts[basis.iter().position(|b| *b == fractional(m))?] += whole;
        }
        let scale = parts.iter().fold(BigInt::one(), |d, q| d.lcm(q.denom()));
        let conjugates: Vec<Complex> = turns
            .iter()
            .map(|row| {
                parts.iter().zip(&sizes).zip(row).fold(Complex(BigInt::zero(), BigInt::zero()), |sum, ((q, b), t)| {
                    let size = b * q.numer() / q.denom();
                    sum.plus(&t.times(&Complex(size, BigInt::zero())))
                })
            })
            .collect();
        let norm = Norm::new(&conjugates, &basis, &scale);
        Some(Field { basis, sizes, turns, mirror, conjugates, scale, norm })
    }
}

fn near_whole(x: &BigInt) -> Option<BigInt> {
    let n: BigInt = (x + (BigInt::one() << (P - 1))) >> P;
    ((x - (&n << P)).bits() < P / 2).then_some(n)
}

/// The k-th root of y, or with `scaled` of y times some whole number.
fn find(y: &Canon, field: &Field, k: i64, scaled: bool) -> Option<Canon> {
    let n = field.basis.len();

    let norm = field.norm.as_ref().filter(|n| k != 2 || !n.negative)?;
    // Conjugates that aren't real come in pairs, with k choices for each pair.
    let pairs = field.mirror.iter().enumerate().filter(|(i, m)| i < *m).count();
    (k as usize).checked_pow(pairs as u32).filter(|c| *c <= MAX_CHOICES)?;
    // Everything that r could be made of, with the powers that make its norm fit.
    let mut outside = vec![BigInt::one()];
    for (p, v) in &norm.primes {
        let powers: Vec<i64> = (0..k).filter(|e| (n as i64 * e + v) % k == 0 && (scaled || *e == 0)).collect();
        outside = outside.iter().flat_map(|r| powers.iter().map(move |e| r * p.pow(*e as u32))).collect();
        if outside.is_empty() || outside.len() > MAX_FACTORS {
            return None;
        }
    }
    let outside: Vec<(BigInt, BigInt)> = outside
        .into_iter()
        .map(|r| {
            let size = (&r << (P * k as u64)).nth_root(k as u32);
            (r, size)
        })
        .collect();

    // The k-th roots of each conjugate that are possible, fixing γ itself as positive.
    let mut options: Vec<(usize, Vec<Complex>)> = vec![];
    for (i, z) in field.conjugates.iter().enumerate().filter(|(i, _)| *i <= field.mirror[*i]) {
        let real = field.mirror[i] == i;
        if real && k == 2 && z.0.is_negative() {
            return None;
        }
        let principal = if real && z.0.is_negative() {
            let r = Complex(-&z.0, BigInt::zero()).root(k)?;
            Complex(-r.0, BigInt::zero())
        } else {
            z.root(k)?
        };
        let all: Option<Vec<Complex>> = match (i, real) {
            (0, _) => Some(vec![principal]),
            (_, true) if k == 2 => Some(vec![principal.clone(), Complex(-&principal.0, BigInt::zero())]),
            (_, true) => Some(vec![principal]),
            _ => (0..k).map(|j| Some(principal.times(&unit(&ratio(j, k))?))).collect(),
        };
        options.push((i, all?));
    }
    let choices = options.iter().try_fold(1usize, |a, (_, o)| a.checked_mul(o.len()))?;
    if choices > MAX_CHOICES {
        return None;
    }
    // γ's coefficient on b, times this, is whole.
    let denominators: Vec<BigInt> = field
        .basis
        .iter()
        .map(|m| {
            let radical = m.keys().filter_map(|a| if let Atom::Int(p) = a { Some(p) } else { None });
            radical.product::<BigInt>() * n * &field.scale
        })
        .collect();
    for choice in 0..choices {
        let mut rest = choice;
        let mut picked = vec![Complex(BigInt::zero(), BigInt::zero()); n];
        for (i, all) in &options {
            let z = &all[rest % all.len()];
            rest /= all.len();
            picked[*i] = z.clone();
            picked[field.mirror[*i]] = if field.mirror[*i] == *i { z.clone() } else { z.conjugate() };
        }
        let coefficient = |b: usize| -> BigInt {
            let sum: BigInt = (0..n).map(|h| picked[h].times(&field.turns[h][b].conjugate()).0).sum();
            ((sum * &denominators[b]) << P) / (&field.sizes[b] * n)
        };
        let parts: Vec<BigInt> = (0..n).map(coefficient).collect();
        for (r, size) in &outside {
            let whole: Option<Vec<BigInt>> = parts.iter().map(|c| near_whole(&((c * size) >> P))).collect();
            let Some(whole) = whole else { continue };
            let mut gamma = Canon::default();
            for ((m, c), d) in field.basis.iter().zip(whole).zip(&denominators) {
                if !c.is_zero() {
                    gamma = gamma.add(&term(m.clone(), Q::new(c, d.clone())));
                }
            }
            let r = Q::from_integer(r.clone());
            let power = (1..k).try_fold(gamma.clone(), |a, _| a.mul(&gamma)).ok()?;
            if power == y.scale(&r) {
                return gamma.mul(&rational_power(&r.recip(), &ratio(1, k)).ok()?).ok();
            }
        }
    }
    None
}
