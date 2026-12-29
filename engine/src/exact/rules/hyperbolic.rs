//! Writes powers of e as hyperbolic functions, for display. In calculations sinh, cosh and
//! tanh are only ever powers of e. One rule covers them all:
//!
//!   A + B = 2·√(AB)·cosh(½·ln(A/B)),   and the same with − and sinh.

use crate::exact::canon::{Atom, Canon, Mono, merge};
use crate::exact::expr::{Expr, Func, Q, int, ratio};
use num_traits::{One, Signed};

/// A sum of two terms whose ratio is a power of e, as one hyperbolic function.
fn pair(a: (&Mono, &Q), b: (&Mono, &Q)) -> Option<(Mono, Expr)> {
    if a.1.abs() != b.1.abs() {
        return None;
    }
    let mut angle = Canon::default();
    for (atom, e) in merge(a.0, b.0, -1) {
        let Atom::Exp(m) = atom else { return None };
        // A power of a logarithm is an ordinary power, such as 2^π.
        if m.keys().any(|a| matches!(a, Atom::Ln(_))) {
            return None;
        }
        angle = angle.add(&Canon([(m, e * ratio(1, 2))].into()));
    }
    let middle = merge(a.0, b.0, 1).into_iter().map(|(a, e)| (a, e * ratio(1, 2))).collect();
    let same = a.1 == b.1;
    // cosh is even and sinh is odd, so the angle can always start positive.
    let flip = angle.0.values().next_back()?.is_negative();
    let angle = if flip { angle.neg() } else { angle };
    let k = a.1 * int(if flip && !same { -2 } else { 2 });
    let f = if same { Func::Cosh } else { Func::Sinh };
    Some((middle, Expr::Mul(vec![Expr::Num(k), Expr::call(f, angle.to_expr())])))
}

/// A product, with the sums inside it rewritten too.
fn product(m: &Mono) -> Expr {
    let (mut plain, mut out) = (m.clone(), vec![]);
    for (atom, e) in m {
        if let Atom::Sum(s) = atom
            && let [a, b] = s.0.iter().collect::<Vec<_>>()[..]
            && let Some((middle, call)) = pair(a, b)
        {
            plain.remove(atom);
            plain = merge(&plain, &middle.into_iter().map(|(a, k)| (a, k * e)).collect(), 1);
            out.push(call.powq(e.clone()));
        }
    }
    out.push(Canon([(plain, Q::one())].into()).to_expr());
    Expr::Mul(out)
}

pub(crate) fn rewrite(x: &Canon) -> Option<Expr> {
    let mut left: Vec<(&Mono, &Q)> = x.0.iter().collect();
    let mut out = vec![];
    while let Some(a) = left.pop() {
        let found = left.iter().enumerate().find_map(|(i, b)| {
            let (middle, call) = pair(a, *b)?;
            // In longer sums, only e^x ± e^−x is an improvement.
            let balanced = !middle.keys().any(|a| matches!(a, Atom::Exp(_)));
            (balanced || x.0.len() == 2).then_some((i, middle, call))
        });
        out.push(match found {
            Some((i, middle, call)) => {
                left.remove(i);
                Expr::Mul(vec![call, product(&middle)])
            }
            None => Expr::Mul(vec![Expr::Num(a.1.clone()), product(a.0)]),
        });
    }
    let out = Expr::Add(out).tidy();
    let mut parts = vec![&out];
    while let Some(p) = parts.pop() {
        if matches!(p, Expr::Call(Func::Sinh | Func::Cosh, _)) {
            return Some(out);
        }
        parts.extend(p.children());
    }
    None
}
