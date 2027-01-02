//! Writes powers of e as hyperbolic functions, for display. In calculations sinh, cosh and
//! tanh are only ever powers of e. One rule covers them all:
//!
//!   A + B = 2·√(AB)·cosh(½·ln(A/B)),   and the same with − and sinh.

use crate::exact::canon::{Atom, Canon, Mono, merge};
use crate::exact::expr::{Expr, Func, Q, int, ratio};
use crate::exact::rules::factor::factorize;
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

/// 1 + cosh(2a) = 2·cosh²(a), and the same with − and sinh.
pub(crate) fn square(x: &Canon) -> Option<Expr> {
    let found = factorize(x).ok()??;
    let [(sum, 2)] = &found.sums[..] else { return None };
    let mut terms = sum.0.iter();
    let (middle, call) = pair(terms.next()?, terms.next().filter(|_| sum.0.len() == 2)?)?;
    let middle = Canon::term(Q::one(), middle);
    let Expr::Mul(parts) = call else { return None };
    let [Expr::Num(k), call] = &parts[..] else { return None };
    let outside = found.outer.mul(&middle).ok()?.mul(&middle).ok()?.scale(&(k * k));
    Some(Expr::product(vec![outside.to_expr(), call.clone().powq(int(2))]).arranged())
}

/// The sum of two terms as a multiple of one hyperbolic function.
pub(crate) fn add(a: &Canon, b: &Canon) -> Option<Expr> {
    let (middle, call) = pair(a.only_term()?, b.only_term()?)?;
    Some(Expr::product(vec![call, Canon::term(Q::one(), middle).to_expr()]).arranged())
}

/// One sum of two terms over another, as a multiple of a tanh.
pub(crate) fn divide(a: &Canon, b: &Canon) -> Option<Expr> {
    let two_terms = |x: &Canon| {
        let mut terms = x.0.iter();
        pair(terms.next()?, terms.next().filter(|_| x.0.len() == 2)?)
    };
    let ((top, sinh), (bottom, cosh)) = (two_terms(a)?, two_terms(b)?);
    let parts = |x: Expr| match x {
        Expr::Mul(xs) => match &xs[..] {
            [Expr::Num(k), Expr::Call(f, angle)] => Some((k.clone(), *f, (**angle).clone())),
            _ => None,
        },
        _ => None,
    };
    let ((j, f, u), (k, g, v)) = (parts(sinh)?, parts(cosh)?);
    if u != v {
        return None;
    }
    let tanh = Expr::call(Func::Tanh, u);
    let call = match (f, g) {
        (Func::Sinh, Func::Cosh) => tanh,
        (Func::Cosh, Func::Sinh) => tanh.powq(int(-1)),
        _ => return None,
    };
    Some(Expr::product(vec![Canon::term(j / k, merge(&top, &bottom, -1)).to_expr(), call]).arranged())
}
