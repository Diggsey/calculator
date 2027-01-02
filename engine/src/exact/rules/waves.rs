//! Finds single functions equal to combinations of sines and cosines.
//!
//! Everything here writes a value as a sum of waves, Σ c·e^(iθ), with complex c.
//!
//! If T/B = tan(u) then z = B + iT is a real number times e^(iu), so z = e^(2iu)·z̄. That
//! turns the wave with the largest θ into the one with the smallest, which makes 2u the
//! sum of the two θ plus the angles of their coefficients. So u is worked out rather than
//! searched for, and multiplying out then proves it right.

use super::complex::Complex;
use super::powers::power;
use super::{algebraic, arctan, trig};
use crate::exact::canon::{Atom, Canon, Mono, Res, merge, single};
use crate::exact::expr::{Expr, Func, Q, int, ratio};
use crate::numeric;
use num_traits::{One, Signed, Zero};
use std::cmp::Ordering;

/// Longer fractions than this are hardly ever a multiple of a tangent, and are slow to check.
const MAX_TANGENT_TERMS: usize = 8;

fn tidy(x: Canon) -> Res<Canon> {
    algebraic::resolve(x.cancel()?)
}

/// How far z is from zero.
fn size(z: &Complex) -> Option<Canon> {
    power(&tidy(z.re.mul(&z.re).ok()?.add(&z.im.mul(&z.im).ok()?)).ok()?, &ratio(1, 2)).ok()
}

/// The angle of z from the positive real axis.
fn angle_from_axis(z: &Complex) -> Option<Canon> {
    if z.re.0.is_empty() {
        return Some(Canon::num_pi(ratio(z.im.sign().ok()? as i64, 2)));
    }
    let slope = z.im.mul(&z.re.pow(&int(-1)).ok()?).ok()?;
    let turn = if z.re.sign().ok()? < 0 { 1 } else { 0 };
    Some(arctan::atan_direct(&slope).ok()?.add(&Canon::num_pi(int(turn))))
}

/// The waves in a sum, from the smallest θ to the largest. Multiples of π are kept in the
/// coefficients rather than in θ.
struct Waves(Vec<(Canon, Complex)>);

fn compare(a: &Canon, b: &Canon) -> Option<Ordering> {
    if a == b {
        return Some(Ordering::Equal);
    }
    let gap = a.sub(b);
    Some(if numeric::sign_within(&gap.to_expr(), 512)? < 0 { Ordering::Less } else { Ordering::Greater })
}

/// The terms of a sum with no products of waves, as r, θ and c in c·cos(θ + rπ).
fn terms(x: &Canon) -> Option<Vec<(Q, Canon, Canon)>> {
    let mut out = vec![];
    for (m, q) in &x.0 {
        let mut waves = m.iter().filter(|(a, _)| trig::is_wave(a));
        let (rest, r, angle) = match (waves.next(), waves.next()) {
            (None, _) => (m.clone(), Q::zero(), Canon::default()),
            (Some((atom, e)), None) if e.is_one() => {
                let (r, angle) = trig::as_cosine(atom)?.split_pi();
                (merge(m, &single(atom.clone(), Q::one()), -1), r, angle)
            }
            _ => return None,
        };
        out.push((r, angle, Canon([(rest, q.clone())].into())));
    }
    Some(out)
}

impl Waves {
    fn new(x: &Canon) -> Option<Waves> {
        let mut out = Waves(vec![]);
        for (r, angle, c) in terms(&trig::product_to_sum(x).ok()?)? {
            let (turn, half) = (Canon::num_pi(r), c.scale(&ratio(1, 2)));
            let (re, im) = (half.mul(&turn.cos().ok()?).ok()?, half.mul(&turn.sin().ok()?).ok()?);
            out.insert(angle.neg(), Complex { re: re.clone(), im: im.neg() })?;
            out.insert(angle, Complex { re, im })?;
        }
        Some(out)
    }

    fn insert(&mut self, angle: Canon, c: Complex) -> Option<()> {
        let mut at = 0;
        while let Some((other, old)) = self.0.get_mut(at) {
            match compare(&angle, other)? {
                Ordering::Greater => at += 1,
                Ordering::Less => break,
                Ordering::Equal => {
                    *old = old.add(&c, tidy).ok()?;
                    if old.is_zero() {
                        self.0.remove(at);
                    }
                    return Some(());
                }
            }
        }
        if !c.is_zero() {
            self.0.insert(at, (angle, c));
        }
        Some(())
    }
}

/// x as a fraction, if there are sines or cosines in it.
fn wave_fraction(x: &Canon) -> Option<(Canon, Canon)> {
    let has_wave = |x: &Canon| x.atoms().any(|(a, _)| trig::is_wave(a));
    let below = |(a, e): (&Atom, &Q)| e.is_negative() && (trig::is_wave(a) || matches!(a, Atom::Sum(_)));
    if !x.atoms().any(below) {
        return None;
    }
    trig::fraction(x).filter(|(top, bottom)| has_wave(top) || has_wave(bottom))
}

/// An angle whose tangent is top/bottom.
fn angle_of(top: &Canon, bottom: &Canon) -> Option<Canon> {
    let mut z = Waves::new(bottom)?;
    for (angle, c) in Waves::new(top)?.0 {
        z.insert(angle, c.times_i())?;
    }
    let ((low, a), (high, b)) = (z.0.first()?, z.0.last()?);
    if low == high && low.0.is_empty() {
        // Nothing but constants, so u is only the angle of z itself, which is no simpler.
        return None;
    }
    let twice = low.add(high).add(&angle_from_axis(&a.times(b, tidy).ok()?)?);
    let u = twice.scale(&ratio(1, 2));
    // Half a turn in 2u can't be told from its coefficients, but makes a quarter in u.
    [int(0), ratio(1, 2)].into_iter().map(|r| u.add(&Canon::num_pi(r))).find(|u| {
        let gap = || {
            let gap = top.mul(&arctan::cos(u).ok()?).ok()?.add(&bottom.mul(&arctan::sin(u).ok()?).ok()?.neg());
            trig::product_to_sum(&gap.cancel().ok()?).ok()
        };
        gap().is_some_and(|g| g.0.is_empty())
    })
}

/// An angle whose tangent is x, if x is made of sines and cosines.
pub(crate) fn undo_tangent(x: &Canon) -> Option<Canon> {
    let (top, bottom) = wave_fraction(x)?;
    angle_of(&top, &bottom)
}

/// x as a multiple of a single tangent.
fn tangent(x: &Canon) -> Option<Expr> {
    let (top, bottom) = wave_fraction(x).filter(|(a, b)| a.0.len() + b.0.len() <= MAX_TANGENT_TERMS)?;
    // For k·tan(u), the outermost waves above the line are k times the size of those below.
    let (t, b) = (Waves::new(&top)?, Waves::new(&bottom)?);
    let ((high, t), (other, b)) = (t.0.last()?, b.0.last()?);
    if high != other || high.0.is_empty() {
        return None;
    }
    let k = size(t)?.mul(&size(b)?.pow(&int(-1)).ok()?).ok()?;
    let (r, rest) = angle_of(&top, &bottom.mul(&k).ok()?)?.split_pi();
    let flip = rest.0.values().next()?.is_negative();
    let (r, rest) = if flip { (-r, rest.neg()) } else { (r, rest) };
    let r = &r - (&r + ratio(1, 2)).floor();
    let sign = if flip { -1 } else { 1 };
    let call = |u: Canon| Expr::call(Func::Tan, u.to_expr());
    let (sign, wave) = if r == ratio(-1, 2) {
        // tan(u − π/2) = −1/tan(u), as long as it isn't zero.
        numeric::sign_within(&x.to_expr(), 256)?;
        (-sign, call(rest).powq(int(-1)))
    } else {
        (sign, call(rest.add(&Canon::num_pi(r))))
    };
    Some(Expr::product(vec![k.scale(&int(sign)).to_expr(), wave]).arranged())
}

/// a·cos(u) + b·sin(u) as a multiple of one cosine, moved round by a fraction of π.
fn shifted(x: &Canon) -> Option<Expr> {
    if x.0.len() < 2 {
        return None;
    }
    let waves = Waves::new(x)?;
    let [_, (angle, c)] = &waves.0[..] else { return None };
    let (r, rest) = angle_from_axis(c)?.split_pi();
    if !rest.0.is_empty() {
        return None;
    }
    let wave = angle.add(&Canon::num_pi(r)).cos().ok()?;
    Some(wave.mul(&size(c)?.scale(&int(2))).ok()?.to_expr())
}

/// x as a multiple of a tangent, if that is what it is.
pub(crate) fn rewrites(x: &Canon) -> Vec<Expr> {
    tangent(x).into_iter().collect()
}

/// Two waves multiplied together, where that doubles an angle:
///
///   sin(u)·cos(u) = sin(2u)/2,   and   cos(u)·cos(2u) = sin(4u)/(4·sin(u))
pub(crate) fn double(a: &Canon, b: &Canon) -> Option<Expr> {
    let wave = |x: &Canon| {
        let (m, q) = x.only_term()?;
        let (atom, e) = m.iter().next().filter(|_| m.len() == 1 && q.is_one())?;
        e.is_one().then(|| atom.clone())
    };
    let half_sine = |u: &Canon| Some(u.scale(&int(2)).sin().ok()?.scale(&ratio(1, 2)));
    let product = match (wave(a)?, wave(b)?) {
        (Atom::Sin(u), Atom::Cos(v)) if u == v => half_sine(&u)?,
        (Atom::Cos(u), Atom::Cos(v)) if v == u.scale(&int(2)) => {
            half_sine(&v)?.scale(&ratio(1, 2)).mul(&u.sin().ok()?.pow(&int(-1)).ok()?).ok()?
        }
        _ => return None,
    };
    Some(product.to_expr())
}

/// One sum of waves over another, as a multiple of a tangent.
pub(crate) fn divide(a: &Canon, b: &Canon) -> Option<Expr> {
    if a.0.len() < 2 && b.0.len() < 2 {
        return None;
    }
    tangent(&a.mul(&b.pow(&int(-1)).ok()?).ok()?)
}

/// The waves in a term, and everything else in it.
fn split(x: &Canon) -> Option<(Mono, Canon)> {
    let (m, q) = x.only_term()?;
    let (waves, rest): (Mono, Mono) = m.clone().into_iter().partition(|(a, _)| trig::is_wave(a));
    Some((waves, Canon::term(q.clone(), rest)))
}

/// The sum of two waves of the same size, as a product.
pub(crate) fn add(a: &Canon, b: &Canon) -> Option<Expr> {
    let ((v, size), (w, other)) = (split(a)?, split(b)?);
    let single = |m: &Mono| m.len() == 1 && m.values().all(|e| e.is_one());
    if !single(&v) || !single(&w) {
        return None;
    }
    let sign = [1, -1].into_iter().find(|s| other == size.scale(&int(*s)))?;
    let sum = Canon::term(Q::one(), v).add(&Canon::term(int(sign), w));
    Some(Expr::product(vec![size.to_expr(), trig::sum_to_product(&sum).ok()?.to_expr()]).arranged())
}

/// Two waves of the same angle as one, moved round by a fraction of π.
pub(crate) fn shift(a: &Canon, b: &Canon) -> Option<Expr> {
    let single = |x: &Canon| split(x).is_some_and(|(waves, _)| waves.len() == 1);
    (single(a) && single(b)).then(|| shifted(&a.add(b)))?
}

/// Adds one more to a sum of equal waves with evenly spaced angles, which is a quotient:
///
///   sin(t)·cos(m)/sin(d) + cos(m + t + d) = sin(t + d)·cos(m + d)/sin(d)
///
/// It starts from a number and a wave, or the product that two waves come to. There's no need
/// to know which wave is next: any other leaves more than two behind once it is multiplied
/// by sin(d).
pub(crate) fn extend(a: &Canon, b: &Canon) -> Vec<Expr> {
    let both = [(a, b), (b, a)];
    both.into_iter().flat_map(|(a, b)| extend_by(a, b).unwrap_or_default()).collect()
}

fn extend_by(sum: &Canon, next: &Canon) -> Option<Vec<Expr>> {
    let ((waves, size), (wave, other)) = (split(sum)?, split(next)?);
    if wave.len() > 1 || wave.values().any(|e| !e.is_one()) {
        return None;
    }
    let times = other.mul(&size.pow(&int(-1)).ok()?).ok()?.as_num()?;
    let angles = |m: &Mono| m.keys().filter_map(trig::as_cosine).collect::<Vec<_>>();
    let steps: Vec<Canon> = match waves.iter().find(|(_, e)| **e == int(-1)) {
        Some((below, _)) => vec![Canon::atom(below.clone())],
        None if waves.is_empty() => angles(&wave).iter().filter_map(|u| u.scale(&ratio(1, 2)).sin().ok()).collect(),
        None if waves.len() == 2 => angles(&waves).iter().filter_map(|u| u.sin().ok()).collect(),
        None => return None,
    };
    let (sum, next) = (Canon::term(Q::one(), waves), Canon::term(times, wave));
    let extended = |step: &Canon| {
        let top = trig::product_to_sum(&sum.add(&next).mul(step).ok()?.cancel().ok()?).ok()?;
        let top = if top.0.len() == 1 { top } else { trig::sum_to_product(&top).ok().filter(|x| x.0.len() == 1)? };
        let under = step.pow(&int(-1)).ok()?;
        Some(Expr::product(vec![size.to_expr(), top.mul(&under).ok()?.to_expr()]).arranged())
    };
    Some(steps.iter().filter_map(extended).collect())
}
