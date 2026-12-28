//! Finds equal ways of writing a number. All use of egglog is in this module,
//! because its extraction API is still changing between releases.

use crate::canon::factor;
use crate::expr::{Expr, Func, Q};
use egglog::ast::Literal;
use egglog::extract::{CostModel, Extractor};
use egglog::sort::Q as EggQ;
use egglog::{ArcSort, EGraph, Enode, Function, Term, TermDag, TermId, Value};
use num_traits::{One, Signed, ToPrimitive};

const RULES: &str = include_str!("rules.egg");
// Limits are on work rather than time, so the same input always gives the same answer.
const MAX_TUPLES: usize = 1_500;
const MAX_STEPS: usize = 8;
const VARIANTS: usize = 40;

/// What "simplest" means: few symbols, short integers, no roots in denominators.
struct Simplest;

fn digits(q: &Q) -> u64 {
    let len = |n: &num_bigint::BigInt| n.abs().to_string().len() as u64;
    let sign = q.is_negative() as u64;
    sign + len(q.numer()) + if q.is_integer() { 0 } else { 1 + len(q.denom()) }
}

fn exponent_cost(q: &Q) -> u64 {
    let root_in_denominator = q.is_negative() && !q.is_integer();
    let shape = if q.abs() == crate::expr::ratio(1, 2) { 1 } else { 1 + digits(&q.abs()) };
    shape + q.is_negative() as u64 + if root_in_denominator { 5 } else { 0 }
}

impl CostModel<u64> for Simplest {
    fn fold(&self, _head: &str, children: &[u64], head: u64) -> u64 {
        children.iter().fold(head, |a, b| a.saturating_add(*b))
    }

    fn enode_cost(&self, eg: &EGraph, func: &Function, node: &Enode<'_>) -> u64 {
        match func.name() {
            "Num" => digits(&eg.value_to_base::<EggQ>(node.children[0]).0),
            "PowQ" => exponent_cost(&eg.value_to_base::<EggQ>(node.children[1]).0),
            "Pow" => 2,
            "Ln" | "Sin" | "Cos" | "Tan" | "Asin" | "Acos" | "Atan" | "Sinh" | "Cosh" | "Tanh" => 3,
            _ => 1,
        }
    }

    fn base_value_cost(&self, _: &EGraph, _: &ArcSort, _: Value) -> u64 {
        0 // counted by the node that holds it
    }
}

fn rational(q: &Q) -> String {
    format!("(bigrat (from-string \"{}\") (from-string \"{}\"))", q.numer(), q.denom())
}

fn to_egg(x: &Expr) -> String {
    let chain = |op: &str, xs: &[Expr]| {
        let mut it = xs.iter().rev().map(to_egg);
        let last = it.next().expect("sums and products are never empty");
        it.fold(last, |acc, x| format!("({op} {x} {acc})"))
    };
    match x {
        Expr::Num(q) => format!("(Num {})", rational(q)),
        Expr::Pi => "(Pi)".into(),
        Expr::E => "(Euler)".into(),
        Expr::Add(xs) => chain("Add", xs),
        Expr::Mul(xs) => chain("Mul", xs),
        Expr::Pow(b, e) => match &**e {
            Expr::Num(q) => format!("(PowQ {} {})", to_egg(b), rational(q)),
            _ => format!("(Pow {} {})", to_egg(b), to_egg(e)),
        },
        Expr::Call(f, a) => {
            let head = match f {
                Func::Ln => "Ln",
                Func::Sin => "Sin",
                Func::Cos => "Cos",
                Func::Tan => "Tan",
                Func::Asin => "Asin",
                Func::Acos => "Acos",
                Func::Atan => "Atan",
                Func::Sinh => "Sinh",
                Func::Cosh => "Cosh",
                Func::Tanh => "Tanh",
            };
            format!("({head} {})", to_egg(a))
        }
    }
}

fn read_rational(dag: &TermDag, id: TermId) -> Option<Q> {
    let Term::App(_, parts) = dag.get(id) else { return None };
    let mut ints = parts.iter().map(|p| match dag.get(*p) {
        Term::App(_, s) => match dag.get(*s.first()?) {
            Term::Lit(Literal::String(s)) => s.parse().ok(),
            _ => None,
        },
        _ => None,
    });
    Some(Q::new(ints.next()??, ints.next()??))
}

fn from_egg(dag: &TermDag, id: TermId) -> Option<Expr> {
    let Term::App(head, args) = dag.get(id) else { return None };
    let arg = |i: usize| from_egg(dag, args[i]);
    let call = |f| Some(Expr::call(f, arg(0)?));
    match head.as_str() {
        "Num" => Some(Expr::Num(read_rational(dag, args[0])?)),
        "Pi" => Some(Expr::Pi),
        "Euler" => Some(Expr::E),
        "Add" => Some(Expr::Add(vec![arg(0)?, arg(1)?])),
        "Mul" => Some(Expr::Mul(vec![arg(0)?, arg(1)?])),
        "Pow" => Some(arg(0)?.pow(arg(1)?)),
        "PowQ" => Some(arg(0)?.powq(read_rational(dag, args[1])?)),
        "Ln" => call(Func::Ln),
        "Sin" => call(Func::Sin),
        "Cos" => call(Func::Cos),
        "Tan" => call(Func::Tan),
        "Asin" => call(Func::Asin),
        "Acos" => call(Func::Acos),
        "Atan" => call(Func::Atan),
        "Sinh" => call(Func::Sinh),
        "Cosh" => call(Func::Cosh),
        "Tanh" => call(Func::Tanh),
        _ => None,
    }
}

fn has_root(x: &Expr) -> bool {
    matches!(x, Expr::Pow(_, e) if matches!(&**e, Expr::Num(q) if !q.is_integer()))
        || x.children().into_iter().any(has_root)
}

/// Whether a root of a plain number appears, or the cosine or so of a fraction of π,
/// which is made of roots too.
fn has_number_root(x: &Expr) -> bool {
    match x {
        Expr::Pow(b, e) if matches!((&**b, &**e), (Expr::Num(_), Expr::Num(q)) if !q.is_integer()) => true,
        Expr::Call(Func::Sin | Func::Cos | Func::Tan, a) => match &**a {
            Expr::Mul(xs) => matches!(xs[..], [Expr::Num(_), Expr::Pi]),
            a => *a == Expr::Pi,
        },
        Expr::Call(..) => false,
        _ => x.children().into_iter().any(has_number_root),
    }
}

/// Whether there is a sum outside any function.
fn has_sum(x: &Expr) -> bool {
    match x {
        Expr::Add(_) => true,
        Expr::Mul(xs) => xs.iter().any(has_sum),
        Expr::Pow(b, _) => has_sum(b),
        _ => false,
    }
}

/// False for roots like √8 that could give up a whole factor, and for √(1/2).
fn is_reduced(base: &Expr, exponent: &Q) -> bool {
    let Expr::Num(q) = base else { return true };
    let Some(k) = exponent.denom().to_u32() else { return true };
    q.is_integer() && factor(&q.numer().abs()).iter().all(|(_, n)| *n < k)
}

/// Whether this is something like sin(atan(2)), which reads better worked out.
fn undoes(f: Func, arg: &Expr) -> bool {
    let inner = match arg {
        Expr::Mul(xs) if xs.len() == 2 && matches!(&xs[0], Expr::Num(q) if q.is_integer()) => &xs[1],
        x => x,
    };
    matches!(f, Func::Sin | Func::Cos | Func::Tan)
        && matches!(inner, Expr::Call(Func::Asin | Func::Acos | Func::Atan, _))
}

/// The cost of one specific tree, on the extractor's scale plus
/// penalties that need to see more than one node at a time.
pub fn cost(x: &Expr) -> u64 {
    let below = |xs: &[Expr]| xs.iter().map(cost).sum::<u64>() + xs.len() as u64 - 1;
    match x {
        Expr::Num(q) => digits(q),
        Expr::Pi | Expr::E => 1,
        Expr::Add(xs) => below(xs),
        // Dividing by n reads as one more number, not as a factor of 1/n.
        Expr::Mul(xs) => match &xs[0] {
            Expr::Num(q) if q.numer().abs().is_one() && !q.is_integer() => below(xs) - 1,
            Expr::Num(q) if *q == -Q::one() => below(xs) - 1,
            _ => below(xs),
        },
        Expr::Pow(b, e) => match &**e {
            Expr::Num(q) => {
                let below_the_line = q.is_negative() && q.is_integer() && has_root(b);
                let reducible = !q.is_integer() && !is_reduced(b, q);
                // A root of a sum is harder to take in than a product, and roots inside
                // roots are worth a good deal of length to avoid.
                let nested = match () {
                    _ if q.is_integer() => 0,
                    _ if has_number_root(b) => 25,
                    _ if has_sum(b) => 2,
                    _ => 0,
                };
                cost(b) + exponent_cost(q) + if below_the_line || reducible { 5 } else { 0 } + nested
            }
            _ => cost(b) + cost(e) + 2,
        },
        Expr::Call(f, a) => {
            // −sin(3) rather than sin(−3)
            let inverse = matches!(f, Func::Ln | Func::Asin | Func::Acos | Func::Atan);
            let negative = !inverse && match &**a {
                Expr::Num(q) => q.is_negative(),
                Expr::Mul(xs) => matches!(&xs[0], Expr::Num(q) if q.is_negative()),
                _ => false,
            };
            3 + cost(a) + if undoes(*f, a) { 20 } else { 0 } + if negative { 3 } else { 0 }
        }
    }
}

/// Returns forms equal to `seeds`, cheapest first. The seeds must all be equal to
/// each other, as must the members of each list in `parts`, and every expression in
/// `positive` must be greater than zero.
pub fn equal_forms(seeds: &[Expr], parts: &[Vec<Expr>], positive: &[Expr]) -> Vec<Expr> {
    let mut found = search(seeds, parts, positive).unwrap_or_else(|e| {
        // The seeds alone are still a correct answer, just a less tidy one.
        debug_assert!(false, "form search failed: {e}");
        vec![]
    });
    found.extend(seeds.iter().cloned());
    let mut found: Vec<Expr> = found.iter().map(Expr::tidy).collect();
    found.sort_by_cached_key(|x| (cost(x), x.to_string()));
    found.dedup();
    found
}

fn search(seeds: &[Expr], parts: &[Vec<Expr>], positive: &[Expr]) -> Result<Vec<Expr>, egglog::Error> {
    // Always a new graph: clones of an EGraph share internal state, so cloning a
    // prepared one gives errors when two searches run at once.
    let mut eg = EGraph::default();
    eg.parse_and_run_program(None, RULES)?;
    let mut program = format!("(let root {})\n", to_egg(&seeds[0]));
    for seed in &seeds[1..] {
        program += &format!("(union root {})\n", to_egg(seed));
    }
    for equal in parts {
        let first = to_egg(&equal[0]);
        for other in &equal[1..] {
            program += &format!("(union {first} {})\n", to_egg(other));
        }
    }
    for p in positive {
        program += &format!("(Pos {})\n", to_egg(p));
    }
    eg.parse_and_run_program(None, &program)?;

    for _ in 0..MAX_STEPS {
        let before = eg.num_tuples();
        let report = eg.step_rules("forms")?;
        if !report.updated || eg.num_tuples() > MAX_TUPLES {
            break;
        }
        // Growth is roughly geometric, so stop before a step that would overshoot.
        if eg.num_tuples() > MAX_TUPLES / 3 && eg.num_tuples() > before * 2 {
            break;
        }
    }

    let (sort, root) = eg.eval_expr(&egglog::prelude::exprs::var("root"))?;
    let extractor = Extractor::compute_costs_from_rootsorts(Some(vec![sort]), &eg, Simplest);
    let mut dag = TermDag::default();
    let variants = extractor.extract_variants(&eg, &mut dag, root, VARIANTS);
    Ok(variants.iter().filter_map(|(_, t)| from_egg(&dag, *t)).collect())
}
