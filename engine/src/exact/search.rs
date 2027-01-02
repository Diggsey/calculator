//! Searches for every way of writing a value, by applying every rule to every part of it.

use crate::exact::canon::{Canon, canon_direct};
use crate::exact::egraph::{Search, cost};
use crate::exact::expr::{Expr, Q, int};
use crate::exact::rules::{algebraic, arctan, denest, hyperbolic, logs, powers, roots, steps, trig, waves};
use crate::numeric;

/// Anything larger than this is searched as a single value, without looking at its parts.
const MAX_SEARCH_SIZE: usize = 60;
/// Past this size the search is skipped and only the direct forms are shown.
const MAX_VALUE_SIZE: usize = 400;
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
/// Gives any number of ways to write a power of a value.
pub(crate) type Power = fn(&Canon, &Q) -> Vec<Expr>;
/// Gives any number of values, where if one of them is zero then so is the one given.
pub(crate) type Proof = fn(&Canon) -> Vec<Canon>;

/// The rules that are written in Rust, by what `rules.egg` calls them.
pub(crate) const REWRITES: &[(&str, Rewrite)] = &[
    ("rewrite-trig", rewrite_trig),
    ("rewrite-arctan", arctan::rewrites),
    ("rewrite-waves", waves::rewrites),
    ("simplify-trig", |x| standard_forms(trig::simplify(x))),
    ("factor-sum", Canon::factored),
    ("take-arctangent", |x| vec![x.to_expr()]),
    ("take-sine", |x| standard_forms(steps::sine(x))),
    ("take-cosine", |x| standard_forms(steps::cosine(x))),
    ("take-log", |x| standard_forms(steps::log(x))),
    ("halve-cosh", |x| hyperbolic::square(x).into_iter().collect()),
    ("take-sinh", |x| standard_forms(steps::hyperbolic(x, -1))),
    ("take-cosh", |x| standard_forms(steps::hyperbolic(x, 1))),
    ("take-tanh", |x| standard_forms(steps::hyperbolic_tangent(x))),
    ("settle-waves", |x| standard_forms(trig::settle_waves(x).ok().filter(|y| y != x))),
    ("join-roots", |x| standard_forms(algebraic::simplify(x))),
    ("simplify-powers", |x| standard_forms(powers::simplify(x))),
    ("divide-logs", |x| logs::quotient(x).map(Expr::Num).into_iter().collect()),
    ("add-cube-roots", |x| standard_forms(roots::three_cube_roots(x))),
    ("total-arctans", |x| standard_forms(arctan::combine(x))),
    ("find-sine", |x| standard_forms(arctan::sine_of(x))),
    ("find-cosine", |x| standard_forms(arctan::cosine(x))),
    ("find-tangent", |x| standard_forms(arctan::tangent_of(x))),
    ("find-arcsine", |x| standard_forms(arctan::arcsine_of(x))),
    ("find-arccosine", |x| standard_forms(arctan::arccosine_of(x))),
    ("find-arctangent", |x| standard_forms(arctan::arctangent_of(x))),
];
pub(crate) const SUMS: &[(&str, Join)] = &[
    ("add-values", |a, b| standard_forms(steps::sum(a, b))),
    ("add-exponentials", |a, b| hyperbolic::add(a, b).into_iter().collect()),
    ("add-waves", |a, b| waves::add(a, b).into_iter().collect()),
    ("extend-waves", waves::extend),
    ("shift-waves", |a, b| waves::shift(a, b).into_iter().collect()),
    ("add-arctans", arctan::add),
    ("add-square-roots", |a, b| denest::add_roots(a, b).map(|x| x.to_expr()).into_iter().collect()),
];
pub(crate) const PRODUCTS: &[(&str, Join)] = &[
    ("divide-sums", |a, b| standard_forms(steps::quotient(a, b))),
    ("multiply-numbers", |a, b| standard_forms(steps::number_product(a, b))),
    ("double-angles", |a, b| waves::double(a, b).into_iter().collect()),
    ("divide-exponentials", |a, b| hyperbolic::divide(a, b).into_iter().collect()),
    ("divide-waves", |a, b| waves::divide(a, b).into_iter().collect()),
];
/// The rules that work something out from two others.
pub(crate) const PAIRS: &[(&str, Join)] = &[("take-exponential", |x, y| standard_forms(steps::exponential(x, y)))];
/// And from one other and an exponent.
pub(crate) const POWERS: &[(&str, Power)] = &[("take-power", |x, q| standard_forms(steps::power(x, q)))];
/// The rules that prove things are zero.
pub(crate) const PROOFS: &[(&str, Proof)] = &[
    ("undo-logs", logs::undo),
    ("undo-roots", |x| roots::undo(x).into_iter().collect()),
    ("expand-arctans", |x| arctan::expand(x).into_iter().collect()),
];

fn standard_form(value: &Canon) -> Vec<Expr> {
    let mut out = vec![value.to_expr()];
    if !arctan::is_unfinished(value) {
        out.extend(value.factored());
    }
    out
}

fn standard_forms(found: Option<Canon>) -> Vec<Expr> {
    found.iter().flat_map(standard_form).collect()
}

fn rewrite_trig(value: &Canon) -> Vec<Expr> {
    let mut out = vec![];
    if arctan::is_unfinished(value) {
        return out;
    }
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
                out.push(Expr::product(vec![top.clone(), bottom.to_expr().powq(int(-1))]).arranged());
                // Also with each factor under its own power, so they can cancel separately.
                if let Ok(inverse) = bottom.pow(&int(-1)) {
                    out.push(Expr::product(vec![top.clone(), inverse.to_expr()]).arranged());
                }
            }
        }
    }
    out.extend(value.sine_root());
    out
}

/// The ways found of writing `typed` that are worth a look, where `value` is what it comes to.
/// Goes on with the search that settled that, if there was one.
pub(crate) fn search(value: &Canon, typed: &Expr, started: Option<Search>) -> Vec<Expr> {
    let standard = value.to_expr();
    let whole = if is_searchable(typed) { typed } else { &standard };
    if whole.size() > MAX_VALUE_SIZE || whole.longest_number() > MAX_SEARCH_BITS {
        return standard_form(value);
    }
    let mut search = started.filter(|_| whole == typed).unwrap_or_else(|| Search::new(whole));
    let mut found: Vec<Expr> = search.forms().iter().map(Expr::arranged).collect();
    found.retain(Expr::is_worked_out);
    // Something too long to take apart in the graph has only its standard form there.
    let long = found.iter().min_by_key(|x| cost(x)).filter(|x| !is_searchable(x)).and_then(|x| canon_direct(x).ok());
    if found.is_empty() || long.is_some() {
        found.extend(standard_form(long.as_ref().unwrap_or(value)));
    }
    found.sort_by_cached_key(|x| (cost(x), x.to_string()));
    found.dedup();
    for x in &found {
        debug_assert!(numeric::agree(x, typed) != Some(false), "{x} isn't {typed}");
    }
    found
}

/// The plain number that one of these forms works out to, such as 0 for ln(1).
pub(crate) fn number_among<'a>(value: &Canon, forms: impl IntoIterator<Item = &'a Expr>) -> Option<Q> {
    let q = forms.into_iter().take(MAX_CHECKED).find_map(|x| canon_direct(x).ok()?.as_num())?;
    let agrees = numeric::agree(&value.to_expr(), &Expr::Num(q.clone())) != Some(false);
    agrees.then_some(q)
}
