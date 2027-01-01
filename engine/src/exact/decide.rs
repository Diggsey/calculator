//! Settles everything that an exact value depends on, such as whether a divisor is zero.
//!
//! Digits can show that something isn't zero, and nearly always do. What they can't tell
//! from zero, or from each other, is asked about in the same graph that finds the simplest
//! way to write the whole calculation.

use crate::exact::cache::{Cache, cached};
use crate::exact::canon::{Canon, Res, canon_direct};
use crate::exact::egraph::Search;
use crate::exact::expr::{Expr, Func, Q, ratio};
use crate::numeric::{self, Ball};
use num_bigint::BigInt;
use std::collections::BTreeMap;

/// Two values that agree to this many bits might be equal.
pub(crate) const MATCHING_BITS: u64 = 256;
/// Settling one thing can uncover another. This is how many times that is followed up.
const MAX_ROUNDS: usize = 6;
/// The most values that are compared with each other.
pub(crate) const MAX_COMPARED: usize = 24;

thread_local! {
    static KNOWN: Cache<Expr, Canon> = const { Cache::new() };
}

/// The standard form of an expression. Anything in it that can be shown to be zero counts as
/// exactly zero, so a divisor is judged just as it would be on its own.
pub(crate) fn canon(x: &Expr) -> Res<Canon> {
    if x.children().is_empty() {
        return canon_direct(x);
    }
    cached(&KNOWN, x.clone(), |x| Ok(solve(x)?.0))
}

/// As `canon`, along with the search that settled it, if there had to be one.
pub(crate) fn solve(x: &Expr) -> Res<(Canon, Option<Search>)> {
    let mut x = x.clone();
    let mut search: Option<Search> = None;
    let mut asked: Vec<Question> = vec![];
    for _ in 0..MAX_ROUNDS {
        let found = questions(&x, &asked);
        if found.is_empty() {
            break;
        }
        let zeros = found.iter().map(|q| q.zero.clone()).collect();
        let answers = search.get_or_insert_with(|| Search::new(&x)).ask(zeros);
        for (Question { this, with, .. }, yes) in found.iter().zip(answers) {
            if yes {
                x = replace(&x, this, with);
            }
        }
        asked.extend(found);
    }
    Ok((canon_direct(&x)?, search))
}

/// The fraction that x is equal to, if it is one.
pub(crate) fn number(x: &Expr) -> Res<Option<Q>> {
    let value = canon(x)?;
    match value.as_num() {
        Some(q) => Ok(Some(q)),
        // Digits say which one it could be.
        None => match numeric::nearby_fraction(&value.to_expr(), MATCHING_BITS) {
            Some(q) => Ok((compare(x, &q)? == 0).then_some(q)),
            None => Ok(None),
        },
    }
}

/// The largest whole number that is no more than x.
pub(crate) fn floor(x: &Expr) -> Res<BigInt> {
    let value = canon(x)?;
    if let Some(q) = value.as_num() {
        return Ok(q.floor().to_integer());
    }
    let (least, most) = numeric::floor(&value.to_expr(), MATCHING_BITS)?;
    // If digits can't tell then it is very close to this, if not equal to it.
    let below = least != most && compare(x, &Q::from_integer(most.clone()))? < 0;
    Ok(if below { least } else { most })
}

/// The sign of x − q.
fn compare(x: &Expr, q: &Q) -> Res<i32> {
    canon(&Expr::Add(vec![x.clone(), Expr::Num(-q)]))?.sign()
}

/// Whether one part of a calculation is equal to something shorter.
#[derive(Clone, PartialEq)]
struct Question {
    /// What is zero if the answer is yes.
    zero: Expr,
    this: Expr,
    with: Expr,
}

impl Question {
    fn is_zero(x: &Expr) -> Question {
        Question { zero: x.clone(), this: x.clone(), with: Expr::int(0) }
    }

    fn are_equal(this: &Expr, with: Expr) -> Question {
        Question { zero: Expr::Add(vec![this.clone(), with.clone().negated()]), this: this.clone(), with }
    }
}

/// What digits leave open about x, other than what has been asked already.
fn questions(x: &Expr, asked: &[Question]) -> Vec<Question> {
    let mut out = vec![];
    zeros(x, asked, &mut out);
    let mut inputs = BTreeMap::new();
    collect_inputs(x, &mut inputs);
    // The shortest first, so that the others are written in terms of those.
    let mut inputs: Vec<(Expr, Ball)> = inputs.into_iter().filter_map(|(x, y)| Some((x, y?))).collect();
    inputs.sort_by_cached_key(|(x, _)| (x.size(), x.to_string()));
    inputs.truncate(MAX_COMPARED);
    for (i, (this, a)) in inputs.iter().enumerate() {
        let found = inputs[..i].iter().find_map(|(with, b)| match touches(a, b) {
            Some(1) => Some(with.clone()),
            Some(_) => Some(with.clone().negated()),
            None => None,
        });
        if let Some(with) = found
            && canon_direct(this).ok() != canon_direct(&with).ok()
        {
            out.push(Question::are_equal(this, with));
        }
    }
    out.retain(|q| !asked.contains(q));
    out
}

/// Whether two values might be equal, which is 1, or opposite, which is −1.
pub(crate) fn touches(a: &Ball, b: &Ball) -> Option<i32> {
    let meets = |lo: BigInt, hi: BigInt| a.lo() <= hi && lo <= a.hi();
    if meets(b.lo(), b.hi()) {
        Some(1)
    } else if meets(-b.hi(), -b.lo()) {
        Some(-1)
    } else {
        None
    }
}

/// Adds the innermost parts of x that can't be told from zero, as the others can depend on
/// them. Returns whether there were any.
fn zeros(x: &Expr, asked: &[Question], out: &mut Vec<Question>) -> bool {
    let mut inside = false;
    for y in x.children() {
        inside |= zeros(y, asked, out);
    }
    if !inside && let Some(question) = at_an_edge(x) {
        let new = !asked.contains(&question) && !out.contains(&question);
        if new {
            out.push(question);
        }
        return new;
    }
    let undefined = || numeric::real(x, MATCHING_BITS).is_none();
    if inside || matches!(x, Expr::Num(_)) || numeric::sign_within(x, MATCHING_BITS).is_some() || undefined() {
        return inside;
    }
    let question = Question::is_zero(x);
    let new = !asked.contains(&question);
    if new && !out.contains(&question) {
        out.push(question);
    }
    new
}

/// Some functions have a zero that isn't there to see. tan divides by a cosine, and asin and
/// acos go through √(1 − x²). Something negative can only be raised to a fraction.
fn at_an_edge(x: &Expr) -> Option<Question> {
    let open = |x: &Expr| numeric::sign_within(x, MATCHING_BITS).is_none();
    let (f, a) = match x {
        Expr::Call(f, a) => (f, a),
        Expr::Pow(b, e) if !matches!(**e, Expr::Num(_)) && numeric::sign_within(b, MATCHING_BITS) == Some(-1) => {
            let fraction = numeric::nearby_fraction(e, MATCHING_BITS)?;
            return canon_direct(e).is_ok_and(|e| e.as_num().is_none()).then(|| Question::are_equal(e, Expr::Num(fraction)));
        }
        _ => return None,
    };
    match f {
        Func::Tan => {
            let zero = Expr::call(Func::Cos, (**a).clone());
            let quarter_turn = Expr::Mul(vec![Expr::Num(ratio(1, 2)), Expr::Pi]);
            (**a != quarter_turn && open(&zero)).then(|| Question { zero, this: (**a).clone(), with: quarter_turn })
        }
        Func::Asin | Func::Acos if !matches!(**a, Expr::Num(_)) => {
            [1, -1].into_iter().map(|n| Question::are_equal(a, Expr::int(n))).find(|q| open(&q.zero))
        }
        _ => None,
    }
}

/// Everything that a function or power in x is of.
fn collect_inputs(x: &Expr, out: &mut BTreeMap<Expr, Option<Ball>>) {
    for y in x.children() {
        if matches!(x, Expr::Call(..) | Expr::Pow(..)) && !y.children().is_empty() && !out.contains_key(y) {
            let digits = numeric::sign_within(y, MATCHING_BITS).and_then(|_| numeric::enclose(y, MATCHING_BITS));
            out.insert(y.clone(), digits);
        }
        collect_inputs(y, out);
    }
}

fn replace(x: &Expr, this: &Expr, with: &Expr) -> Expr {
    if x == this {
        return with.clone();
    }
    let go = |x: &Expr| replace(x, this, with);
    match x {
        Expr::Num(_) | Expr::Pi | Expr::E => x.clone(),
        Expr::Add(xs) => Expr::Add(xs.iter().map(go).collect()),
        Expr::Mul(xs) => Expr::Mul(xs.iter().map(go).collect()),
        // Not the same as `powq`, which can join powers.
        Expr::Pow(b, e) => Expr::Pow(Box::new(go(b)), Box::new(go(e))),
        Expr::Call(f, a) => Expr::Call(*f, Box::new(go(a))),
    }
}
