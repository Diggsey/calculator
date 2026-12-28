//! Finds single functions equal to combinations of sines and cosines.
//!
//! Everything here writes a value as a sum of waves, Σ c·e^(iθ), with complex c.
//!
//! If T/B = tan(u) then z = B + iT is a real number times e^(iu), so z = e^(2iu)·z̄. That
//! turns the wave with the largest θ into the one with the smallest, which makes 2u the
//! sum of the two θ plus the angles of their coefficients. So u is worked out rather than
//! searched for, and multiplying out then proves it right.

use crate::canon::{Atom, Canon, merge, single};
use crate::expr::{Expr, Func, Q, int, ratio};
use crate::{algebraic, arctan, numeric, trig};
use num_traits::{One, Signed, Zero};
use std::cmp::Ordering;

/// The most waves in a sum that is written as a quotient.
const MAX_WAVES: usize = 24;

#[derive(Clone, Default)]
struct Complex {
    re: Canon,
    im: Canon,
}

impl Complex {
    fn add(&self, o: &Complex) -> Option<Complex> {
        let tidy = |x: Canon| algebraic::resolve(x.cancel().ok()?).ok();
        Some(Complex { re: tidy(self.re.add(&o.re))?, im: tidy(self.im.add(&o.im))? })
    }

    fn times(&self, o: &Complex) -> Option<Complex> {
        let product = |a: &Canon, b: &Canon| a.mul(b).ok();
        let minus = product(&self.im, &o.im)?.scale(&int(-1));
        Complex { re: product(&self.re, &o.re)?.add(&minus), im: product(&self.re, &o.im)? }
            .add(&Complex { re: Canon::default(), im: product(&self.im, &o.re)? })
    }

    fn times_i(&self) -> Complex {
        Complex { re: self.im.scale(&int(-1)), im: self.re.clone() }
    }

    fn is_zero(&self) -> bool {
        self.re.0.is_empty() && self.im.0.is_empty()
    }

    fn size(&self) -> Option<Canon> {
        let square = self.re.mul(&self.re).ok()?.add(&self.im.mul(&self.im).ok()?);
        algebraic::resolve(square.cancel().ok()?).ok()?.pow(&ratio(1, 2)).ok()
    }

    /// The angle from the positive real axis.
    fn angle(&self) -> Option<Canon> {
        if self.re.0.is_empty() {
            return Some(Canon::num_pi(ratio(self.im.sign().ok()? as i64, 2)));
        }
        let slope = self.im.mul(&self.re.pow(&int(-1)).ok()?).ok()?;
        let turn = if self.re.sign().ok()? < 0 { 1 } else { 0 };
        Some(arctan::atan(&slope).ok()?.add(&Canon::num_pi(int(turn))))
    }
}

/// The waves in a sum, from the smallest θ to the largest. Multiples of π are kept in the
/// coefficients rather than in θ.
struct Waves(Vec<(Canon, Complex)>);

fn compare(a: &Canon, b: &Canon) -> Option<Ordering> {
    if a == b {
        return Some(Ordering::Equal);
    }
    let gap = a.add(&b.scale(&int(-1)));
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
            out.insert(angle.scale(&int(-1)), Complex { re: re.clone(), im: im.scale(&int(-1)) })?;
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
                    *old = old.add(&c)?;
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
    let has_wave = |x: &Canon| x.0.keys().flatten().any(|(a, _)| trig::is_wave(a));
    let below = |(a, e): (&Atom, &Q)| e.is_negative() && (trig::is_wave(a) || matches!(a, Atom::Sum(_)));
    if !x.0.keys().flatten().any(below) {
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
    let twice = low.add(high).add(&a.times(b)?.angle()?);
    let u = twice.scale(&ratio(1, 2));
    // Half a turn in 2u can't be told from its coefficients, but makes a quarter in u.
    [int(0), ratio(1, 2)].into_iter().map(|r| u.add(&Canon::num_pi(r))).find(|u| {
        let gap = || {
            let gap = top.mul(&u.cos().ok()?).ok()?.add(&bottom.mul(&u.sin().ok()?).ok()?.scale(&int(-1)));
            trig::product_to_sum(&gap.cancel().ok()?).ok()
        };
        gap().is_some_and(|g| g.0.is_empty())
    })
}

/// An angle whose tangent is x, if x is made of sines and cosines.
pub fn undo_tangent(x: &Canon) -> Option<Canon> {
    let (top, bottom) = wave_fraction(x)?;
    angle_of(&top, &bottom)
}

/// x as a multiple of a single tangent.
fn tangent(x: &Canon) -> Option<Expr> {
    let (top, bottom) = wave_fraction(x)?;
    // For k·tan(u), the outermost waves above the line are k times the size of those below.
    let (t, b) = (Waves::new(&top)?, Waves::new(&bottom)?);
    let ((high, t), (other, b)) = (t.0.last()?, b.0.last()?);
    if high != other || high.0.is_empty() {
        return None;
    }
    let k = t.size()?.mul(&b.size()?.pow(&int(-1)).ok()?).ok()?;
    let (r, rest) = angle_of(&top, &bottom.mul(&k).ok()?)?.split_pi();
    let flip = rest.0.values().next()?.is_negative();
    let (r, rest) = if flip { (-r, rest.scale(&int(-1))) } else { (r, rest) };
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
    Some(Expr::Mul(vec![k.scale(&int(sign)).to_expr(), wave]).tidy())
}

/// a·cos(u) + b·sin(u) as a multiple of one cosine, moved round by a fraction of π.
fn shifted(x: &Canon) -> Option<Expr> {
    if x.0.len() < 2 {
        return None;
    }
    let waves = Waves::new(x)?;
    let [_, (angle, c)] = &waves.0[..] else { return None };
    let (r, rest) = c.angle()?.split_pi();
    if !rest.0.is_empty() {
        return None;
    }
    let wave = angle.add(&Canon::num_pi(r)).cos().ok()?;
    Some(wave.mul(&c.size()?.scale(&int(2))).ok()?.to_expr())
}

/// Equal waves with evenly spaced angles add up to a quotient:
/// Σ cos(a + jd) = sin(nd/2)·cos(a + (n − 1)d/2)/sin(d/2), for j from 0 to n − 1.
fn evenly_spaced(x: &Canon) -> Vec<Expr> {
    let Some(sum) = trig::product_to_sum(x).ok().and_then(|y| terms(&y)) else { return vec![] };
    if sum.len() < 2 || sum.len() > MAX_WAVES {
        return vec![];
    }
    let still = |t: &&(Q, Canon, Canon)| t.1.0.is_empty() && t.0.is_zero();
    let constant = sum.iter().find(still).map(|t| t.2.clone());
    let moving: Vec<_> = sum.iter().filter(|t| !still(t)).cloned().collect();
    // Each cosine is also half that at its angle and half at minus its angle. A number
    // among them is the cosine of zero.
    let mirrored = moving.iter().flat_map(|(r, a, c)| {
        let half = c.scale(&ratio(1, 2));
        [(r.clone(), a.clone(), half.clone()), (-r, a.scale(&int(-1)), half)]
    });
    let mirrored = mirrored.chain(constant.clone().map(|c| (Q::zero(), Canon::default(), c))).collect();
    let mut out = vec![];
    out.extend(quotient(mirrored));
    if constant.is_none() {
        out.extend(quotient(moving));
    }
    out.into_iter().flatten().collect()
}

fn quotient(mut waves: Vec<(Q, Canon, Canon)>) -> Option<Vec<Expr>> {
    let minus = |x: &Canon| x.scale(&int(-1));
    let mut known = true;
    waves.sort_by(|a, b| {
        compare(&a.1, &b.1).unwrap_or_else(|| {
            known = false;
            Ordering::Equal
        })
    });
    if !known || waves.len() < 3 {
        return None;
    }
    // −cos(a) is cos(a + π).
    let size = waves[0].2.clone();
    for (r, _, c) in &mut waves {
        if *c == minus(&size) {
            *r += int(1);
        } else if *c != size {
            return None;
        }
    }
    let turns = |r: Q| &r - (&r / int(2)).floor() * int(2);
    let steps: Vec<(Q, Canon)> =
        waves.windows(2).map(|w| (turns(&w[1].0 - &w[0].0), w[1].1.add(&minus(&w[0].1)))).collect();
    if steps[0].1.0.is_empty() || steps.iter().any(|s| *s != steps[0]) {
        return None;
    }
    let n = waves.len() as i64;
    let step = steps[0].1.add(&Canon::num_pi(steps[0].0.clone())).scale(&ratio(1, 2));
    let first = waves[0].1.add(&Canon::num_pi(waves[0].0.clone()));
    let middle = first.add(&step.scale(&int(n - 1)));
    let top = step.scale(&int(n)).sin().ok()?.mul(&middle.cos().ok()?).ok()?.mul(&size).ok()?;
    let under = step.sin().ok()?.pow(&int(-1)).ok()?;
    let tops = [Some(top.clone()), trig::product_to_sum(&top).ok()];
    Some(tops.into_iter().flatten().filter_map(|t| Some(t.mul(&under).ok()?.to_expr())).collect())
}

/// Ways to write x with fewer sines and cosines.
pub fn rewrites(x: &Canon) -> Vec<Expr> {
    if !x.0.keys().flatten().any(|(a, _)| trig::is_wave(a) || matches!(a, Atom::Sum(_))) {
        return vec![];
    }
    let mut out: Vec<Expr> = tangent(x).into_iter().chain(shifted(x)).collect();
    if x.0.keys().flatten().any(|(a, _)| trig::is_wave(a)) {
        out.extend(evenly_spaced(x));
    }
    out
}
