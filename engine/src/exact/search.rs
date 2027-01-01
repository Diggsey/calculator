//! Searches for every way of writing a value, by applying every rule to every part of it.

use crate::exact::canon::{Canon, canon_direct};
use crate::exact::egraph;
use crate::exact::expr::{Expr, Q, int};
use crate::exact::rules::{arctan, denest, hyperbolic, trig, waves};
use crate::numeric;
use num_traits::Zero;

/// Past this size the search is skipped and only the direct forms are shown.
const MAX_SEARCH_SIZE: usize = 60;
/// The same goes for longer numbers than this, which the search handles recursively.
const MAX_SEARCH_BITS: u64 = 512;
/// How many of the simplest forms are checked for being a plain number.
const MAX_CHECKED: usize = 4;

pub(crate) fn is_searchable(x: &Expr) -> bool {
    x.size() <= MAX_SEARCH_SIZE && x.longest_number() <= MAX_SEARCH_BITS
}

/// Gives any number of other ways to write a value.
pub(crate) type Rewrite = fn(&Canon) -> Vec<Expr>;
/// Gives any number of ways to write the sum of two values, or the product or quotient.
pub(crate) type Join = fn(&Canon, &Canon) -> Vec<Expr>;

/// The rules that are written in Rust, by what `rules.egg` calls them.
pub(crate) const REWRITES: &[(&str, Rewrite)] = &[
    ("standard-form", standard_form),
    ("rewrite-trig", rewrite_trig),
    ("rewrite-arctan", arctan::rewrites),
    ("rewrite-waves", waves::rewrites),
];
pub(crate) const SUMS: &[(&str, Join)] = &[
    ("add-exponentials", |a, b| hyperbolic::add(a, b).into_iter().collect()),
    ("add-waves", |a, b| waves::add(a, b).into_iter().collect()),
    ("extend-waves", waves::extend),
    ("shift-waves", |a, b| waves::shift(a, b).into_iter().collect()),
    ("add-arctans", arctan::add),
    ("add-square-roots", |a, b| denest::add_roots(a, b).map(|x| x.to_expr()).into_iter().collect()),
];
pub(crate) const PRODUCTS: &[(&str, Join)] = &[
    ("double-angles", |a, b| waves::double(a, b).into_iter().collect()),
    ("divide-exponentials", |a, b| hyperbolic::divide(a, b).into_iter().collect()),
    ("divide-waves", |a, b| waves::divide(a, b).into_iter().collect()),
];

fn standard_form(value: &Canon) -> Vec<Expr> {
    let mut out = vec![value.to_expr()];
    out.extend(value.factored());
    out
}

fn rewrite_trig(value: &Canon) -> Vec<Expr> {
    let mut out = vec![];
    for other in trig::alternatives(value) {
        out.push(other.to_expr());
        if trig::is_quick_to_factor(&other) {
            out.extend(other.factored());
        }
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
    out
}

/// Every way found of writing `value`, which is the same as `typed`.
pub(crate) fn search(value: &Canon, typed: Option<&Expr>) -> Vec<Expr> {
    let mut seeds = standard_form(value);
    if !is_searchable(&seeds[0]) {
        return seeds;
    }
    seeds.extend(typed.cloned());
    seeds.retain(is_searchable);
    egraph::equal_forms(&seeds)
}

/// The plain number that one of these forms works out to, such as 0 for ln(1).
pub(crate) fn number_among<'a>(value: &Canon, forms: impl IntoIterator<Item = &'a Expr>) -> Option<Q> {
    let q = forms.into_iter().take(MAX_CHECKED).find_map(|x| canon_direct(x).ok()?.as_num())?;
    let agrees = numeric::agree(&value.to_expr(), &Expr::Num(q.clone())) != Some(false);
    agrees.then_some(q)
}

/// Whether the search shows that `value` is zero.
pub(crate) fn hidden_zero(value: &Canon) -> bool {
    number_among(value, &search(value, None)).is_some_and(|q| q.is_zero())
}
