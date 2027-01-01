//! Chooses which of the ways of writing a value are worth showing, and names them.

use crate::Error;
use crate::display::views::Form;
use crate::exact::canon::Canon;
use crate::exact::egraph::{Search, cost};
use crate::exact::expr::{Expr, Q, int};
use crate::exact::search::{number_among, search};
use crate::numeric;

pub(crate) enum Found {
    Listed(Vec<(Form, Expr)>),
    Number(Q),
}

/// The kind of form, judged by its outermost shape. `None` if it is only partly expanded,
/// which is no use to anyone.
fn shape(x: &Expr) -> Option<Form> {
    Some(match x {
        Expr::Add(xs) => {
            let bracketed = |x: &Expr| matches!(x, Expr::Mul(ys) if ys.iter().any(|y| matches!(y, Expr::Add(_))));
            if xs.iter().any(bracketed) {
                return None;
            }
            Form::Expanded
        }
        Expr::Mul(xs) if matches!(&xs[0], Expr::Num(q) if !q.is_integer()) => Form::SingleFraction,
        Expr::Mul(xs) if matches!(&xs[..], [Expr::Num(q), Expr::Add(_)] if *q == int(-1)) => return None,
        Expr::Mul(xs) if xs.iter().any(|x| matches!(x, Expr::Add(_))) => Form::Factored,
        Expr::Mul(_) => Form::Product,
        // 1/√2, when there is √2/2
        Expr::Pow(b, e) if matches!((&**b, &**e), (Expr::Num(_), Expr::Num(q)) if *q < int(0)) => return None,
        _ => Form::Compact,
    })
}

/// Exact forms with their labels, simplest first. Also returns a plain number equal to
/// `value` if the search exposed one that `value` itself doesn't show.
pub(crate) fn exact(original: &Expr, value: &Canon, started: Option<Search>) -> Result<Found, Error> {
    let expanded = value.to_expr();
    // The exact core and this check share no code beyond the expression type.
    if numeric::agree(original, &expanded) == Some(false) {
        return Err(Error::Internal);
    }
    if matches!(expanded, Expr::Num(_)) {
        return Ok(Found::Listed(vec![(Form::Simplest, expanded)]));
    }
    let entered = original.tidy();
    let mut found = search(value, &entered, started);
    if let Some(q) = number_among(value, &found) {
        return Ok(Found::Number(q));
    }
    let standard = expanded.tidy();
    // What was typed is only worth showing if nothing else is as simple.
    found.retain(|x| *x != entered || *x == standard);
    // The standard form wins ties, so that asin(1) is π/2.
    found.sort_by_cached_key(|x| (cost(x), *x != standard, x.to_string()));
    if found.first().is_none_or(|x| cost(&entered) < cost(x)) {
        found.insert(0, entered);
    }

    let mut out: Vec<(Form, Expr)> = vec![];
    let mut shapes = vec![];
    // How much longer than the simplest a form can be and still be worth offering.
    let least = cost(&found[0]);
    let ceiling = |shape| match shape {
        Form::Expanded => u64::MAX,
        Form::Factored | Form::Product => 2 * least + 6,
        _ => 3 * least / 2 + 5,
    };
    for x in found {
        let shape = shape(&x);
        let new = shape.is_some_and(|s| cost(&x) <= ceiling(s) && !shapes.contains(&s));
        if !(out.is_empty() || new) || numeric::agree(&expanded, &x) == Some(false) {
            continue;
        }
        shapes.extend(shape);
        out.push((shape.filter(|_| !out.is_empty()).unwrap_or(Form::Simplest), x));
    }
    Ok(Found::Listed(out))
}
