//! Inverse trigonometric functions, all from one fact: atan(x) is the angle of 1 + ix.
//!
//! Multiplying complex numbers adds their angles, so Σ nᵢ·atan(xᵢ) is the angle of
//! z = Π (1 + i·xᵢ)^nᵢ. That gives the sine and cosine of such a sum, and settles
//! identities such as Machin's, 4·atan(1/5) − atan(1/239) = π/4.
//!
//! Whether the angle is p/q·π for some p and q is decided, not guessed. It is so exactly
//! when z/z̄ is a q-th root of unity. If the xᵢ lie in a field of degree d then z/z̄ has
//! degree at most 2d, while a q-th root of unity has degree φ(q). So φ(q) ≤ 2d, which
//! leaves finitely many q to rule out or prove.
//!
//! asin and acos are written using atan.

use crate::canon::{Atom, Canon, Mono, merge, single};
use crate::expr::{Expr, Func, Q, int, ratio};
use crate::denest::powers;
use crate::factor::linear_roots;
use crate::{Error, algebraic, numeric, waves};
use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};
use std::collections::BTreeMap;

type Res<T> = Result<T, Error>;

/// Fields of a higher degree than this are too slow to work in.
const MAX_DEGREE: u64 = 4_000;
/// The most factors in a product of complex numbers.
const MAX_FACTORS: i64 = 64;
/// Dividing an angle whose cosine is longer than this gives nothing readable.
const MAX_WAVE_SIZE: usize = 24;
/// The largest prime that angles are divided by.
const MAX_DIVISOR: i64 = 13;
/// The most arctangents whose combinations are tried.
const MAX_TERMS: usize = 6;

/// n·atan(x) as (x, n).
type Part = (Canon, i64);

struct Complex {
    re: Canon,
    im: Canon,
}

impl Complex {
    fn times(&self, o: &Complex) -> Res<Complex> {
        let minus = |x: Canon| x.scale(&int(-1));
        Ok(Complex {
            re: self.re.mul(&o.re)?.add(&minus(self.im.mul(&o.im)?)).cancel()?,
            im: self.re.mul(&o.im)?.add(&self.im.mul(&o.re)?).cancel()?,
        })
    }

    fn power(&self, n: i64) -> Res<Complex> {
        let one = Complex { re: Canon::num(Q::one()), im: Canon::default() };
        (0..n).try_fold(one, |z, _| z.times(self))
    }
}

/// Π (1 + ix)^n, using the conjugate for negative n.
fn product(parts: &[Part]) -> Res<Complex> {
    if parts.iter().map(|(_, n)| n.abs()).sum::<i64>() > MAX_FACTORS {
        return Err(Error::TooComplex);
    }
    let mut out = Complex { re: Canon::num(Q::one()), im: Canon::default() };
    for (x, n) in parts {
        let z = Complex { re: Canon::num(Q::one()), im: x.scale(&int(n.signum())) };
        out = out.times(&z.power(n.abs())?)?;
    }
    Ok(out)
}

fn plain(m: Mono) -> Canon {
    Canon(BTreeMap::from([(m, Q::one())]))
}

/// The r for which `angle` is exactly r·π, if there is one. The complex number of size 1
/// at twice the angle must lie in a field of degree at most 2d, where d bounds the degree
/// of `xs`, and `proves` must settle whether a given r is right.
fn find_fraction<'a>(
    angle: Expr,
    xs: impl IntoIterator<Item = &'a Canon>,
    proves: impl Fn(&Q) -> bool,
) -> Option<Q> {
    let bits = 128;
    let turns = Expr::Mul(vec![angle, Expr::Pi.powq(int(-1))]);
    let turns = numeric::eval(&turns, bits)?;
    let degree = algebraic::degree_bound(xs).filter(|d| *d <= MAX_DEGREE)?;
    let mut failed: Vec<i64> = vec![];
    // q < 6·φ(q) for every q below two hundred million.
    for q in 1..=12 * degree as i64 {
        // Digits rule out nearly every q. Whether this one is right is then proved.
        let p: BigInt = (turns.hi() * q) >> bits;
        if (&p << bits) < turns.lo() * q || failed.iter().any(|f| q % f == 0) {
            continue;
        }
        let r = Q::new(p, q.into());
        if proves(&r) {
            return Some(r);
        }
        failed.push(q);
    }
    None
}

/// The r for which Σ n·atan(x) is exactly r·π, if there is one.
fn fraction_of_pi(parts: &[Part], is_zero: &dyn Fn(&Canon) -> bool) -> Option<Q> {
    let term = |(x, n): &Part| Expr::Mul(vec![Expr::int(*n), Expr::call(Func::Atan, x.to_expr())]);
    let angle = Expr::Add(parts.iter().map(term).collect());
    find_fraction(angle, parts.iter().map(|(x, _)| x), |r| {
        // The angle is within a hair of r·π, so it is that if z has the same slope.
        let gap = || -> Res<Canon> {
            let (z, angle) = (product(parts)?, Canon::num_pi(r.clone()));
            let gap = z.im.mul(&angle.cos()?)?.add(&z.re.mul(&angle.sin()?)?.scale(&int(-1)));
            algebraic::resolve(gap.cancel()?)
        };
        gap().is_ok_and(|g| is_zero(&g))
    })
}

/// The r for which acos(x) is exactly r·π, if there is one. Going through the tangent
/// would give the same answer, but needs a larger field.
pub fn acos_fraction(x: &Canon) -> Option<Q> {
    find_fraction(Expr::call(Func::Acos, x.to_expr()), [x], |r| {
        let gap = || algebraic::resolve(x.add(&Canon::num_pi(r.clone()).cos()?.scale(&int(-1))));
        gap().is_ok_and(|g| algebraic::vanishes(&g))
    })
}

/// atan(x) for any real x.
pub fn atan(x: &Canon) -> Res<Canon> {
    if x.0.is_empty() {
        return Ok(Canon::default());
    }
    if numeric::sign(&x.to_expr()) == Some(-1) {
        return Ok(atan(&x.scale(&int(-1)))?.scale(&int(-1)));
    }
    if let Some(angle) = undo_tangent(x).or_else(|| nearest_turn(waves::undo_tangent(x)?)) {
        return Ok(angle);
    }
    let proved = |y: &Canon| algebraic::vanishes(y);
    if let Some(r) = fraction_of_pi(&[(x.clone(), 1)], &proved) {
        return Ok(Canon::num_pi(r));
    }
    Ok(plain(single(Atom::Atan(x.clone()), Q::one())))
}

/// If x is sin(u)/cos(u), gives u less the whole number of half turns that brings it
/// between −π/2 and π/2.
fn undo_tangent(x: &Canon) -> Option<Canon> {
    let (m, _) = x.0.iter().next().filter(|_| x.0.len() == 1)?;
    let below = m.iter().find(|(_, e)| **e == int(-1)).map(|(a, _)| a)?;
    let u = match below {
        Atom::Cos(u) => u.clone(),
        Atom::Sin(u) => u.add(&Canon::num_pi(ratio(-1, 2))),
        _ => return None,
    };
    let tangent = u.sin().ok()?.mul(&u.cos().ok()?.pow(&int(-1)).ok()?).ok()?;
    let sign = [1, -1].into_iter().find(|s| tangent.scale(&int(*s)) == *x)?;
    nearest_turn(u.scale(&int(sign)))
}

/// u less the whole number of half turns that brings it between −π/2 and π/2.
fn nearest_turn(u: Canon) -> Option<Canon> {
    let turns = Expr::Mul(vec![u.to_expr(), Expr::Pi.powq(int(-1))]);
    let turns = Expr::Add(vec![turns, Expr::Num(ratio(1, 2))]);
    [64, 512, 4096].into_iter().find_map(|bits| {
        let t = numeric::eval(&turns, bits)?;
        let k: BigInt = t.lo() >> bits;
        (k == t.hi() >> bits).then(|| u.add(&Canon::num_pi(-Q::from_integer(k))))
    })
}

/// The part of x that is Σ n·atan(x)/d, as the n·atan(x) and d, and the rest.
fn split(x: &Canon) -> (Vec<Part>, i64, Canon) {
    let is_angle = |m: &Mono| m.len() == 1 && m.iter().all(|(a, e)| matches!(a, Atom::Atan(_)) && e.is_one());
    let (angles, rest): (BTreeMap<_, _>, BTreeMap<_, _>) = x.0.clone().into_iter().partition(|(m, _)| is_angle(m));
    let d = angles.values().fold(BigInt::one(), |d, q| d.lcm(q.denom()));
    let parts: Option<Vec<Part>> = angles
        .iter()
        .flat_map(|(m, q)| m.keys().map(move |a| (a, q)))
        .map(|(a, q)| match a {
            Atom::Atan(y) => Some((y.clone(), (q * Q::from_integer(d.clone())).to_integer().to_i64()?)),
            _ => None,
        })
        .collect();
    match (parts, d.to_i64()) {
        (Some(parts), Some(d)) => (parts, d, Canon(rest)),
        _ => (vec![], 1, x.clone()),
    }
}

/// The cosine and sine of Σ n·atan(x)/d.
fn wave(parts: &[Part], d: i64) -> Res<(Canon, Canon)> {
    let stuck = Error::TooComplex;
    if d == 1 {
        let z = product(parts)?;
        let mut size = Canon::num(Q::one());
        for (y, n) in parts {
            let square = y.mul(y)?.add(&Canon::num(Q::one())).cancel()?;
            size = size.mul(&square.pow(&ratio(-n.abs(), 2))?)?;
        }
        return Ok((z.re.mul(&size)?.cancel()?, z.im.mul(&size)?.cancel()?));
    }
    let k = (2..=d).find(|k| d % k == 0).ok_or(stuck.clone())?;
    if k > MAX_DIVISOR {
        return Err(stuck);
    }
    // From the cosine and sine of k times the angle.
    let (cos, sin) = wave(parts, d / k)?;
    let terms = parts.iter().map(|(x, n)| Expr::Mul(vec![Expr::Num(ratio(*n, d)), Expr::call(Func::Atan, x.to_expr())]));
    let angle = Expr::Add(terms.collect());
    // Twice the cosine of the angle, moved round by j k-ths of a turn.
    let twice = |j: i64| {
        let moved = Expr::Add(vec![angle.clone(), Expr::Mul(vec![Expr::Num(ratio(2 * j, k)), Expr::Pi])]);
        Expr::Mul(vec![Expr::int(2), Expr::call(Func::Cos, moved)])
    };
    let one = Canon::num(Q::one());
    if cos.to_expr().size() > MAX_WAVE_SIZE {
        return Err(stuck);
    }
    let (t, moved) = if k == 2 {
        let size = algebraic::resolve(cos.add(&one).scale(&int(2)))?.pow(&ratio(1, 2))?;
        (size.scale(&int(numeric::sign(&twice(0)).ok_or(stuck)? as i64)), 0)
    } else {
        // The values of twice(j) are the k roots of one polynomial. A solution is one of
        // them if it is certainly not any of the others.
        let unknown = Canon([(single(Atom::Unknown, Q::one()), Q::one())].into());
        let equation = powers(&unknown, &one, k)?.0.add(&cos.scale(&int(-2)));
        let differs = |x: &Canon, j: i64| {
            let gap = Expr::Add(vec![x.to_expr(), twice(j).negated()]);
            numeric::sign_within(&gap, 512).is_some()
        };
        let which = |x: &Canon| (0..k).find(|j| (0..k).all(|i| i == *j || differs(x, i)));
        linear_roots(&equation)?.into_iter().find_map(|x| Some((which(&x)?, x))).map(|(j, x)| (x, j)).ok_or(stuck)?
    };
    let share = powers(&t, &one, k)?.1.cancel()?;
    let (cos, sin) = (t.scale(&ratio(1, 2)), sin.mul(&share.pow(&int(-1))?)?);
    // Turn back by however far round that solution was.
    let back = Canon::num_pi(ratio(-2 * moved, k));
    let (c, s) = (back.cos()?, back.sin()?);
    Ok((
        cos.mul(&c)?.add(&sin.mul(&s)?.scale(&int(-1))).cancel()?,
        sin.mul(&c)?.add(&cos.mul(&s)?).cancel()?,
    ))
}

/// The cosine of an angle that includes arctangents, without them.
pub fn cosine(x: &Canon) -> Option<Canon> {
    let (parts, d, rest) = split(x);
    if parts.is_empty() {
        return None;
    }
    let expand = || -> Res<Canon> {
        let (cos, sin) = wave(&parts, d)?;
        rest.cos()?.mul(&cos)?.add(&rest.sin()?.mul(&sin)?.scale(&int(-1))).cancel()
    };
    expand().ok()
}

/// Replaces sums of arctangents by the multiples of π that they come to.
pub fn combine(x: &Canon, is_zero: &dyn Fn(&Canon) -> bool) -> Option<Canon> {
    // Collect the arctangents that multiply the same other atoms.
    let mut groups: BTreeMap<Mono, Vec<(Mono, Canon, Q)>> = BTreeMap::new();
    for (m, q) in &x.0 {
        for (a, e) in m {
            if let Atom::Atan(y) = a
                && e.is_one()
            {
                let others = merge(m, &single(a.clone(), Q::one()), -1);
                groups.entry(others).or_default().push((m.clone(), y.clone(), q.clone()));
            }
        }
    }
    for (others, terms) in groups.iter().filter(|(_, t)| (2..=MAX_TERMS).contains(&t.len())) {
        // The largest combinations first.
        let mut choices: Vec<u32> = (1..1u32 << terms.len()).filter(|c| c.count_ones() > 1).collect();
        choices.sort_by_key(|c| std::cmp::Reverse(c.count_ones()));
        for choice in choices {
            let chosen: Vec<_> = (0..terms.len()).filter(|i| choice >> i & 1 == 1).map(|i| &terms[i]).collect();
            // Σ q·atan(y) = (g/d)·Σ n·atan(y), for whole n with no common factor.
            let d = chosen.iter().fold(BigInt::one(), |d, t| d.lcm(t.2.denom()));
            let whole = |q: &Q| (q * Q::from_integer(d.clone())).to_integer();
            let g = chosen.iter().fold(BigInt::zero(), |g, t| g.gcd(&whole(&t.2)));
            let parts: Option<Vec<Part>> =
                chosen.iter().map(|(_, y, q)| Some((y.clone(), (whole(q) / &g).to_i64()?))).collect();
            let Some(r) = parts.and_then(|p| fraction_of_pi(&p, is_zero)) else { continue };
            let mut rest = x.clone();
            for (m, ..) in &chosen {
                rest.0.remove(m);
            }
            let total = Canon::num_pi(r * Q::new(g, d)).mul(&plain(others.clone())).ok()?;
            let next = rest.add(&total);
            return Some(combine(&next, is_zero).unwrap_or(next));
        }
    }
    None
}

/// Ways to write the arctangents in x, with any multiple of π, as one function.
pub fn single_calls(x: &Canon) -> Vec<Expr> {
    let (parts, d, rest) = split(x);
    if parts.is_empty() {
        return vec![];
    }
    let (r, rest) = rest.split_pi();
    if r.is_zero() && rest.0.is_empty() && numeric::sign_within(&x.to_expr(), 256) == Some(-1) {
        // −asin(1/3) rather than asin(−1/3)
        return single_calls(&x.scale(&int(-1))).into_iter().map(|c| c.negated().tidy()).collect();
    }
    let angle = x.add(&rest.scale(&int(-1)));
    // Whether the angle lies strictly between two multiples of π.
    let between = |low: Q, high: Q| {
        let gap = |k: Q, s: i64| angle.add(&Canon::num_pi(-k)).scale(&int(s)).to_expr();
        numeric::sign_within(&gap(low, 1), 256) == Some(1) && numeric::sign_within(&gap(high, -1), 256) == Some(1)
    };
    let (Ok(sin), Ok(cos)) = (angle.sin(), angle.cos()) else { return vec![] };
    let mut calls = vec![];
    if between(ratio(-1, 2), ratio(1, 2)) {
        calls.push(Expr::call(Func::Asin, sin.to_expr()));
        if (parts.len() > 1 || !r.is_zero() || d > 1 || parts[0].1.abs() != 1)
            && let Ok(tan) = cos.pow(&int(-1)).and_then(|c| sin.mul(&c))
        {
            calls.push(Expr::call(Func::Atan, tan.to_expr()));
        }
    }
    if between(int(0), int(1)) {
        calls.push(Expr::call(Func::Acos, cos.to_expr()));
    }
    calls.into_iter().map(|c| Expr::Add(vec![c, rest.to_expr()]).tidy()).collect()
}
