//! Simplifies roots of sums that contain other roots, such as ∛(7 + 5√2) = 1 + √2.
//!
//! Write the inside as a + b·r with r² = d. If it is the k-th power of (t + w)/2, where w
//! is a multiple of r, then (a − b·r) is that of (t − w)/2, and their product is
//! n = (a² − b²d)^(1/k). For odd k that makes t a root of a polynomial (Dickson's) with
//! known coefficients, found by factoring. For k = 2 there is a direct formula.

use crate::Error;
use crate::canon::{Atom, Canon, Mono, merge, single};
use crate::expr::{Q, int, ratio};
use crate::factor::linear_roots;
use num_traits::{One, Signed, Zero};
use std::collections::BTreeSet;

type Res<T> = Result<T, Error>;

fn roots_in(x: &Canon) -> BTreeSet<&Atom> {
    x.0.keys().flatten().filter(|(_, e)| !e.is_integer()).map(|(a, _)| a).collect()
}

/// How many different roots there are, including those inside others. Each step of
/// denesting has to reduce this, or it could go round in circles.
fn count_roots(x: &Canon) -> usize {
    fn collect<'a>(x: &'a Canon, out: &mut BTreeSet<&'a Atom>) {
        for (a, e) in x.0.keys().flatten() {
            if !e.is_integer() {
                out.insert(a);
            }
            if let Atom::Sum(inner) = a {
                collect(inner, out);
            }
        }
    }
    let mut out = BTreeSet::new();
    collect(x, &mut out);
    out.len()
}

/// How deeply roots are nested.
fn depth(x: &Canon) -> usize {
    let one = |(a, e): (&Atom, &Q)| match a {
        Atom::Sum(s) => depth(s) + !e.is_integer() as usize,
        _ => !e.is_integer() as usize,
    };
    x.0.keys().flatten().map(one).max().unwrap_or(0)
}

/// Splits x into a + b·r, where r is the square root of `atom`. Returns a, b·r.
fn split(x: &Canon, atom: &Atom) -> Option<(Canon, Canon)> {
    let (mut a, mut br) = (Canon::default(), Canon::default());
    for (m, q) in &x.0 {
        let twice = m.get(atom).map_or_else(Q::zero, |e| e * int(2));
        if !twice.is_integer() {
            return None;
        }
        let part = if (twice / int(2)).is_integer() { &mut a } else { &mut br };
        part.0.insert(m.clone(), q.clone());
    }
    (!a.0.is_empty() && !br.0.is_empty()).then_some((a, br))
}

/// The k-th root of a positive sum, for prime k, if it can be written with less nesting.
pub fn denest(x: &Canon, k: i64) -> Res<Option<Canon>> {
    if x.0.len() > 24 {
        return Ok(None);
    }
    for atom in roots_in(x) {
        let Some((a, br)) = split(x, atom) else { continue };
        let found = if k == 2 { square_root(x, &a, &br) } else { odd_root(x, &a, &br, k) };
        // Running into a limit part-way only means that this route isn't useful.
        if let Ok(Some(root)) = found
            && depth(&root) <= depth(x)
        {
            return Ok(Some(root));
        }
    }
    Ok(None)
}

fn square_root(x: &Canon, a: &Canon, br: &Canon) -> Res<Option<Canon>> {
    let norm = a.mul(a)?.add(&br.mul(br)?.scale(&int(-1))).cancel()?;
    let count = count_roots(x);
    if count_roots(&norm) >= count || norm.sign()? < 0 {
        return Ok(None);
    }
    let m = norm.pow(&ratio(1, 2))?;
    if depth(&m) > depth(x) {
        return Ok(None);
    }
    let half = |s: i64| a.add(&m.scale(&int(s))).scale(&ratio(1, 2));
    let (p, q) = (half(1), half(-1));
    if count_roots(&p) >= count || count_roots(&q) >= count {
        return Ok(None);
    }
    let (p, q) = (p.pow(&ratio(1, 2))?, q.pow(&ratio(1, 2))?);
    let root = p.add(&q.scale(&int(br.sign()? as i64)));
    let same = root.mul(&root)?.add(&x.scale(&int(-1))).cancel()?.0.is_empty();
    Ok(same.then_some(root))
}

fn odd_root(x: &Canon, a: &Canon, br: &Canon, k: i64) -> Res<Option<Canon>> {
    let norm = |a: &Canon, br: &Canon| a.mul(a)?.add(&br.mul(br)?.scale(&int(-1))).cancel();
    // Scale so that the numeric part of the norm is a perfect power.
    let first = norm(a, br)?;
    if count_roots(&first) >= count_roots(x) {
        return Ok(None);
    }
    let content = first.content();
    if content.is_zero() {
        return Ok(None);
    }
    let scale = content.pow(((k - 1) / 2) as i32);
    let (a, br) = (a.scale(&scale), br.scale(&scale));
    let n = norm(&a, &br)?.pow(&ratio(1, k))?;
    if count_roots(&n) >= count_roots(x) || depth(&n) > depth(x) {
        return Ok(None);
    }
    let unknown = Canon([(single(Atom::Unknown, Q::one()), Q::one())].into());
    let (sum, _) = powers(&unknown, &n, k)?;
    let equation = sum.add(&a.scale(&int(-2)));
    for t in linear_roots(&equation)? {
        let (_, difference) = powers(&t, &n, k)?;
        let Ok(inverse) = difference.pow(&int(-1)) else { continue };
        let w = br.scale(&int(2)).mul(&inverse)?;
        let root = t.add(&w).scale(&ratio(1, 2));
        let power = (0..k).try_fold(Canon::num(Q::one()), |y, _| y.mul(&root))?;
        if power.add(&x.scale(&-&scale)).cancel()?.0.is_empty() {
            let back = Canon::num(scale).pow(&ratio(-1, k))?;
            return Ok(Some(root.mul(&back)?));
        }
    }
    Ok(None)
}

/// For u + v = t and uv = n, gives u^k + v^k and (u^k − v^k)/(u − v).
pub fn powers(t: &Canon, n: &Canon, k: i64) -> Res<(Canon, Canon)> {
    let step = |x: &Canon, before: &Canon| -> Res<Canon> {
        Ok(t.mul(x)?.add(&n.mul(before)?.scale(&int(-1))))
    };
    let (mut s0, mut s1) = (Canon::num(int(2)), t.clone());
    let (mut d0, mut d1) = (Canon::default(), Canon::num(Q::one()));
    for _ in 1..k {
        (s0, s1) = (s1.clone(), step(&s1, &s0)?);
        (d0, d1) = (d1.clone(), step(&d1, &d0)?);
    }
    Ok((s1, d1))
}

fn sum_roots(m: &Mono) -> usize {
    m.iter().filter(|(a, e)| matches!(a, Atom::Sum(_)) && !e.is_integer()).count()
}

/// Puts roots of the same order under one root where that makes the inside simpler:
/// √(2 + √2)·√(2 − √2) = √2.
pub fn join_roots(x: &Canon) -> Res<Canon> {
    let mut out = Canon::default();
    for (m, q) in &x.0 {
        let sums: Vec<(&Atom, &Canon, &Q)> = m
            .iter()
            .filter_map(|(a, e)| match a {
                Atom::Sum(s) if !e.is_integer() && e.is_positive() => Some((a, s, e)),
                _ => None,
            })
            .collect();
        let pairs = (0..sums.len()).flat_map(|i| (0..i).map(move |j| (i, j)));
        let mut joined = None;
        for ((a, s, e), (b, t, f)) in pairs.map(|(i, j)| (sums[i], sums[j])) {
            if e == f
                && let Ok(inside) = s.mul(t)
                && (inside.0.len() == 1 || roots_in(&inside).len() < roots_in(s).len().max(roots_in(t).len()))
            {
                let used = Mono::from([(a.clone(), e.clone()), (b.clone(), f.clone())]);
                let rest = Canon([(merge(m, &used, -1), q.clone())].into());
                let whole = rest.mul(&inside.pow(e)?)?;
                // Factoring can split the inside up again, so check that roots were saved.
                if whole.0.keys().all(|m| sum_roots(m) < sums.len()) {
                    joined = Some(join_roots(&whole)?);
                    break;
                }
            }
        }
        out = out.add(&joined.unwrap_or_else(|| Canon([(m.clone(), q.clone())].into())));
    }
    Ok(out)
}

/// Adds two square roots of sums where that leaves only one, for display:
/// √(11 + 2√29) + √(11 − 2√29) = √(22 + 2√5).
pub fn add_roots(x: &Canon) -> Option<Canon> {
    let half = |m: &Mono| {
        let (a, _) = m.iter().find(|(a, e)| matches!(a, Atom::Sum(_)) && **e == ratio(1, 2))?;
        let Atom::Sum(s) = a else { return None };
        Some((s.clone(), merge(m, &single(a.clone(), ratio(1, 2)), -1)))
    };
    let terms: Vec<_> = x.0.iter().filter_map(|(m, q)| Some((m, q, half(m)?))).collect();
    for (i, (m, q, (a, c))) in terms.iter().enumerate() {
        for (n, r, (b, d)) in &terms[..i] {
            if c != d || q.abs() != r.abs() {
                continue;
            }
            // (√a ± √b)² = a + b ± 2√(ab)
            let sign = int(if q == r { 2 } else { -2 });
            let Some(product) = a.mul(b).and_then(|y| y.cancel()?.pow(&ratio(1, 2))).ok() else { continue };
            if depth(&product) > 1 || product.0.keys().any(|m| sum_roots(m) > 0) {
                continue;
            }
            let square = a.add(b).add(&product.scale(&sign));
            let positive = q == r || a.add(&b.scale(&int(-1))).sign().ok()? > 0;
            let whole = square.pow(&ratio(1, 2)).ok()?.mul(&Canon([(c.clone(), Q::one())].into())).ok()?;
            let mut rest = x.clone();
            rest.0.remove(*m);
            rest.0.remove(*n);
            return Some(rest.add(&whole.scale(&(*q * int(if positive { 1 } else { -1 })))));
        }
    }
    None
}
