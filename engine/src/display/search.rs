//! Searches for every way of writing a value, by applying every rule to every part of it.

use crate::Error;
use crate::display::egraph;
use crate::display::views::Form;
use crate::exact::canon::{Canon, canon_direct};
use crate::exact::expr::{Expr, Q, int};
use crate::exact::rules::{arctan, denest, hyperbolic, logs, trig, waves};
use crate::numeric;
use num_traits::Zero;
use std::collections::{HashSet, VecDeque};

pub(crate) enum Found {
    Listed(Vec<(Form, Expr)>),
    Number(Q),
}

/// Past this size the search is skipped and only the direct forms are shown.
const MAX_SEARCH_SIZE: usize = 60;
/// The same goes for longer numbers than this, which the search handles recursively.
const MAX_SEARCH_BITS: u64 = 512;
/// The most sub-expressions that rules are applied to.
const MAX_PARTS: usize = 16;
/// How many of the simplest forms are checked for being a plain number.
const MAX_CHECKED: usize = 4;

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
        _ => Form::Compact,
    })
}

fn positive_parts(x: &Expr, out: &mut Vec<Expr>) {
    if !matches!(x, Expr::Num(_) | Expr::Pi | Expr::E) && !out.contains(x) && numeric::sign_within(x, 128) == Some(1) {
        out.push(x.clone());
    }
    for c in x.children() {
        positive_parts(c, out);
    }
}

fn is_searchable(x: &Expr) -> bool {
    x.size() <= MAX_SEARCH_SIZE && x.longest_number() <= MAX_SEARCH_BITS
}

/// Other ways to write one value, from every rule that can rewrite rather than only prove.
fn rewrites(value: &Canon) -> Vec<Expr> {
    let mut out = vec![value.to_expr()];
    out.extend(value.factored());
    for other in trig::alternatives(value) {
        out.push(other.to_expr());
        out.extend(other.factored());
    }
    if let Some((top, bottoms)) = trig::single_fraction(value) {
        let mut tops = vec![top.to_expr()];
        tops.extend(top.factored());
        for top in tops {
            for bottom in &bottoms {
                out.push(Expr::Mul(vec![top.clone(), bottom.to_expr().powq(int(-1))]).tidy());
                // Also with each factor under its own power, so they can cancel separately.
                if let Ok(inverse) = bottom.pow(&int(-1)) {
                    out.push(Expr::Mul(vec![top.clone(), inverse.to_expr()]).tidy());
                }
            }
        }
    }
    out.extend(value.sine_root());
    out.extend(arctan::single_calls(value));
    out.extend(waves::rewrites(value));
    out.extend(logs::joined(value));
    out.extend(logs::gathered(value));
    out.extend(hyperbolic::rewrite(value));
    out.extend(denest::add_roots(value).map(|x| x.to_expr()));
    out.retain(is_searchable);
    out
}

/// Applies the rules to each part of the expressions as well as to the whole, so that
/// the search can combine a rewrite in one place with a different one elsewhere. The
/// pieces of what the rules produce are left alone, as they are in simplest terms already.
fn part_rewrites(whole: &Expr) -> Vec<Vec<Expr>> {
    let mut seen = HashSet::new();
    let mut queue: VecDeque<Expr> = whole.children().into_iter().cloned().collect();
    let mut out = vec![];
    while let Some(x) = queue.pop_front() {
        if out.len() >= MAX_PARTS || x.children().is_empty() || !seen.insert(x.clone()) {
            continue;
        }
        queue.extend(x.children().into_iter().cloned());
        let Ok(value) = canon_direct(&x) else { continue };
        let mut equal = rewrites(&value);
        equal.retain(|y| *y != x);
        equal.dedup();
        if !equal.is_empty() {
            equal.insert(0, x);
            out.push(equal);
        }
    }
    out
}

/// Every way found of writing `value`.
fn search(value: &Canon) -> Vec<Expr> {
    let expanded = value.to_expr();
    if !is_searchable(&expanded) {
        let mut seeds = vec![expanded];
        seeds.extend(value.factored());
        return seeds;
    }
    let seeds = rewrites(value);
    let parts = part_rewrites(&expanded);
    let mut positive = vec![];
    seeds.iter().chain(parts.iter().flatten()).for_each(|s| positive_parts(s, &mut positive));
    egraph::equal_forms(&seeds, &parts, &positive)
}

/// The plain number that one of these forms works out to, such as 0 for ln(1).
fn number_among<'a>(value: &Canon, forms: impl IntoIterator<Item = &'a Expr>) -> Option<Q> {
    let q = forms.into_iter().take(MAX_CHECKED).find_map(|x| canon_direct(x).ok()?.as_num())?;
    let agrees = numeric::agree(&value.to_expr(), &Expr::Num(q.clone())) != Some(false);
    agrees.then_some(q)
}

/// Whether the search shows that `value` is zero.
pub(crate) fn hidden_zero(value: &Canon) -> bool {
    number_among(value, &search(value)).is_some_and(|q| q.is_zero())
}

/// Exact forms with their labels, simplest first. Also returns a plain number equal to
/// `value` if the search exposed one that `value` itself doesn't show.
pub(crate) fn exact(original: &Expr, value: &Canon) -> Result<Found, Error> {
    let expanded = value.to_expr();
    // The exact core and this check share no code beyond the expression type.
    if numeric::agree(original, &expanded) == Some(false) {
        return Err(Error::Internal);
    }
    if matches!(expanded, Expr::Num(_)) {
        return Ok(Found::Listed(vec![(Form::Simplest, expanded)]));
    }
    let mut found = search(value);
    if let Some(q) = number_among(value, &found) {
        return Ok(Found::Number(q));
    }
    found.sort_by_cached_key(|x| (egraph::cost(x), x.to_string()));
    // What was typed is only worth showing if nothing found is as simple.
    let entered = original.tidy();
    if egraph::cost(&entered) < egraph::cost(&found[0]) {
        found.insert(0, entered);
    }

    let mut out: Vec<(Form, Expr)> = vec![];
    let mut shapes = vec![];
    // How much longer than the simplest a form can be and still be worth offering.
    let least = egraph::cost(&found[0]);
    let ceiling = |shape| match shape {
        Form::Expanded => u64::MAX,
        Form::Factored | Form::Product => 2 * least + 6,
        _ => 3 * least / 2 + 5,
    };
    for x in found {
        let shape = shape(&x);
        let new = shape.is_some_and(|s| egraph::cost(&x) <= ceiling(s) && !shapes.contains(&s));
        if !(out.is_empty() || new) || numeric::agree(&expanded, &x) == Some(false) {
            continue;
        }
        shapes.extend(shape);
        out.push((shape.filter(|_| !out.is_empty()).unwrap_or(Form::Simplest), x));
    }
    Ok(Found::Listed(out))
}
