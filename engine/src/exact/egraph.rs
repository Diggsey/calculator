//! Finds equal ways of writing a number. All use of egglog is in this module,
//! because its API is still changing between releases.

use crate::exact::canon::factor;
use crate::exact::expr::{Expr, Func, Q};
use egglog::sort::Q as EggQ;
use egglog::{Core, EGraph, FullState, RawValues, Read, Value, Write};
use num_traits::{One, Signed, ToPrimitive};
use std::collections::HashMap;

const RULES: &str = include_str!("rules.egg");
// Limits are on work rather than time, so the same input always gives the same answer.
const MAX_TUPLES: usize = 1_500;
const MAX_STEPS: usize = 8;
const VARIANTS: usize = 40;

fn digits(q: &Q) -> u64 {
    let len = |n: &num_bigint::BigInt| n.abs().to_string().len() as u64;
    let sign = q.is_negative() as u64;
    sign + len(q.numer()) + if q.is_integer() { 0 } else { 1 + len(q.denom()) }
}

fn exponent_cost(q: &Q) -> u64 {
    let root_in_denominator = q.is_negative() && !q.is_integer();
    let shape = if q.abs() == crate::exact::expr::ratio(1, 2) { 1 } else { 1 + digits(&q.abs()) };
    shape + q.is_negative() as u64 + if root_in_denominator { 5 } else { 0 }
}

/// One way to write a class of equal expressions, in terms of other classes.
enum Node {
    Num(Q),
    Pi,
    E,
    Add(Value, Value),
    Mul(Value, Value),
    PowQ(Value, Q),
    Pow(Value, Value),
    Call(Func, Value),
}

impl Node {
    /// What it costs without the classes it refers to. Never zero, so that an expression
    /// always costs more than any part of it.
    fn own_cost(&self) -> u64 {
        match self {
            Node::Num(q) => digits(q),
            Node::PowQ(_, q) => exponent_cost(q),
            Node::Pow(..) => 2,
            Node::Call(..) => 3,
            Node::Pi | Node::E | Node::Add(..) | Node::Mul(..) => 1,
        }
    }

    fn parts(&self) -> impl Iterator<Item = Value> {
        let (a, b) = match *self {
            Node::Num(_) | Node::Pi | Node::E => (None, None),
            Node::PowQ(a, _) | Node::Call(_, a) => (Some(a), None),
            Node::Add(a, b) | Node::Mul(a, b) | Node::Pow(a, b) => (Some(a), Some(b)),
        };
        a.into_iter().chain(b)
    }
}

/// Every node in the graph, each with the class it belongs to. The order settles which of
/// two equally cheap forms is used.
fn read_nodes(graph: &FullState) -> Result<Vec<(Value, Node)>, egglog::Error> {
    let mut nodes = vec![];
    let mut read = |head: &str, node: &dyn Fn(&[Value]) -> Node| {
        graph.constructor_enodes(head, |row| nodes.push((row.eclass, node(row.children))))
    };
    let number = |v: Value| graph.value_to_base::<EggQ>(v).0;
    read("Num", &|x| Node::Num(number(x[0])))?;
    read("Pi", &|_| Node::Pi)?;
    read("Euler", &|_| Node::E)?;
    read("Add", &|x| Node::Add(x[0], x[1]))?;
    read("Mul", &|x| Node::Mul(x[0], x[1]))?;
    read("PowQ", &|x| Node::PowQ(x[0], number(x[1])))?;
    read("Pow", &|x| Node::Pow(x[0], x[1]))?;
    for f in Func::ALL {
        read(f.head(), &|x| Node::Call(f, x[0]))?;
    }
    Ok(nodes)
}

/// The cheapest way to write each class.
struct Cheapest<'a> {
    costs: HashMap<Value, u64>,
    nodes: HashMap<Value, &'a Node>,
}

impl<'a> Cheapest<'a> {
    fn new(nodes: &'a [(Value, Node)]) -> Self {
        let mut found = Cheapest { costs: HashMap::new(), nodes: HashMap::new() };
        // A class can get cheaper after something that uses it was priced, so this goes
        // round until nothing changes.
        let mut changed = true;
        while changed {
            changed = false;
            for (class, node) in nodes {
                let Some(cost) = found.cost(node) else { continue };
                if found.costs.get(class).is_none_or(|least| cost < *least) {
                    found.costs.insert(*class, cost);
                    changed = true;
                }
            }
        }
        // Of those that cost the same, the first is used. That puts sums before products, so
        // 1 + π/4 rather than (4 + π)/4.
        for (class, node) in nodes {
            if found.cost(node).is_some_and(|cost| cost == found.costs[class]) {
                found.nodes.entry(*class).or_insert(node);
            }
        }
        found
    }

    /// The least that an expression starting with this node can cost, if there is a price
    /// for all of its parts yet.
    fn cost(&self, node: &Node) -> Option<u64> {
        node.parts().try_fold(node.own_cost(), |sum, x| Some(sum.saturating_add(*self.costs.get(&x)?)))
    }

    /// The cheapest expression starting with this node.
    fn write(&self, node: &Node) -> Expr {
        // Parts always cost less than the whole, so this can't go round in circles.
        let part = |x: &Value| self.write(self.nodes[x]);
        match node {
            Node::Num(q) => Expr::Num(q.clone()),
            Node::Pi => Expr::Pi,
            Node::E => Expr::E,
            Node::Add(a, b) => Expr::Add(vec![part(a), part(b)]),
            Node::Mul(a, b) => Expr::Mul(vec![part(a), part(b)]),
            Node::PowQ(a, q) => part(a).powq(q.clone()),
            Node::Pow(a, b) => part(a).pow(part(b)),
            Node::Call(f, a) => Expr::call(*f, part(a)),
        }
    }
}

/// Adds `x` to the graph, or finds it there, and returns the class it is in.
fn insert(graph: &mut FullState, x: &Expr) -> Result<Value, egglog::Error> {
    match x {
        Expr::Num(q) => {
            let q = graph.base_to_value(EggQ::new(q.clone()));
            graph.add("Num", (q,))
        }
        Expr::Pi => graph.add("Pi", RawValues(vec![])),
        Expr::E => graph.add("Euler", RawValues(vec![])),
        Expr::Add(xs) => insert_chain(graph, "Add", xs),
        Expr::Mul(xs) => insert_chain(graph, "Mul", xs),
        Expr::Pow(b, e) => {
            let b = insert(graph, b)?;
            match &**e {
                Expr::Num(q) => {
                    let q = graph.base_to_value(EggQ::new(q.clone()));
                    graph.add("PowQ", (b, q))
                }
                _ => {
                    let e = insert(graph, e)?;
                    graph.add("Pow", (b, e))
                }
            }
        }
        Expr::Call(f, a) => {
            let a = insert(graph, a)?;
            graph.add(f.head(), (a,))
        }
    }
}

/// Sums and products take two things at a time in the graph, so a + b + c is a + (b + c).
fn insert_chain(graph: &mut FullState, head: &str, xs: &[Expr]) -> Result<Value, egglog::Error> {
    let (last, rest) = xs.split_last().expect("sums and products are never empty");
    let mut chain = insert(graph, last)?;
    for x in rest.iter().rev() {
        let x = insert(graph, x)?;
        chain = graph.add(head, (x, chain))?;
    }
    Ok(chain)
}

/// Adds expressions that are all equal, in one class.
fn insert_equal(graph: &mut FullState, equal: &[Expr]) -> Result<(), egglog::Error> {
    let first = insert(graph, &equal[0])?;
    for other in &equal[1..] {
        let other = insert(graph, other)?;
        graph.union(first, other)?;
    }
    Ok(())
}

fn has_root(x: &Expr) -> bool {
    matches!(x, Expr::Pow(_, e) if matches!(&**e, Expr::Num(q) if !q.is_integer())) || x.children().into_iter().any(has_root)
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
    matches!(f, Func::Sin | Func::Cos | Func::Tan) && matches!(inner, Expr::Call(Func::Asin | Func::Acos | Func::Atan, _))
}

/// What "simplest" means: few symbols, short integers, no roots in denominators. This is
/// on the same scale as `Node::own_cost`, plus penalties that need to see more than one
/// node at a time.
pub(crate) fn cost(x: &Expr) -> u64 {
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
            let negative = !inverse
                && match &**a {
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
pub(crate) fn equal_forms(seeds: &[Expr], parts: &[Vec<Expr>], positive: &[Expr]) -> Vec<Expr> {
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
    eg.update(|mut graph| {
        insert_equal(&mut graph, seeds)?;
        for equal in parts {
            insert_equal(&mut graph, equal)?;
        }
        for p in positive {
            let p = insert(&mut graph, p)?;
            graph.add("Pos", (p,))?;
        }
        Ok(())
    })?;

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

    let (root, nodes) = eg.update(|mut graph| {
        // Looked up again because joining classes can change which value stands for them.
        let root = insert(&mut graph, &seeds[0])?;
        Ok((root, read_nodes(&graph)?))
    })?;
    let cheapest = Cheapest::new(&nodes);
    let mut variants: Vec<&Node> = nodes.iter().filter(|(class, _)| *class == root).map(|(_, node)| node).collect();
    variants.sort_by_key(|node| cheapest.cost(node));
    variants.truncate(VARIANTS);
    Ok(variants.into_iter().map(|node| cheapest.write(node)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exact::expr::ratio;

    #[test]
    fn everything_survives_the_search() {
        let half = Expr::Num(ratio(-1, 2));
        let calls = Func::ALL.map(|f| Expr::call(f, Expr::Pi));
        let others = [half.clone(), Expr::E, Expr::Pi.powq(ratio(1, 3)), Expr::E.pow(Expr::Pi), Expr::Add(vec![Expr::Pi, half])];
        for x in calls.into_iter().chain(others) {
            let found = search(std::slice::from_ref(&x), &[], &[]).unwrap();
            assert!(found.iter().any(|y| y.tidy() == x.tidy()), "{x}: {found:?}");
        }
    }
}
