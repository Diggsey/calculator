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
            let sum = |x: &Expr| match x {
                Expr::Pow(b, e) => matches!((&**b, &**e), (Expr::Add(_), Expr::Num(q)) if q.is_integer() && *q > int(0)),
                x => matches!(x, Expr::Add(_)),
            };
            let bracketed = |x: &Expr| matches!(x, Expr::Mul(ys) if ys.iter().any(sum)) || sum(x);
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
    let entered = original.arranged();
    let mut found = search(value, original, started);
    if let Some(q) = number_among(value, &found) {
        return Ok(Found::Number(q));
    }
    // Compared by how they are written, as 2π/7 can have either one number in it or two.
    let typed = entered.to_string();
    let was_typed = |x: &Expr| x.to_string() == typed;
    if !found.iter().any(was_typed) && (entered.is_worked_out() || found.is_empty()) {
        found.push(entered.clone());
    }
    // Of those that cost the same, π/2 is better than asin(1), √2·cosh(1/2) than √(1 + cosh(1)),
    // and 10ln(2) than ln(1024). After that it is only a matter of always choosing the same way.
    found.sort_by_cached_key(|x| {
        (cost(x), x.calls(), shape(x).is_none(), x.brackets(), x.functions(), x.longest_number(), x.to_string())
    });
    // What was typed is only worth showing if it is the simplest, or is some particular form.
    let simplest = found[0].clone();
    found.retain(|x| !was_typed(x) || *x == simplest || shape(x) != Some(Form::Compact));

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
