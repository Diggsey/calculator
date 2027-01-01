//! Finds equal ways of writing a number. All use of egglog is in this module,
//! because its API is still changing between releases.

use crate::exact::canon::{Canon, canon_direct, factor};
use crate::exact::expr::{Expr, Func, Q};
use crate::exact::search::{self, Join, Rewrite, is_searchable};
use crate::numeric;
use egglog::ast::{Literal, Span};
use egglog::constraint::{SimpleTypeConstraint, TypeConstraint};
use egglog::prelude::{BaseSort, add_base_sort};
use egglog::sort::{BaseValues, UnitSort};
use egglog::sort::{MultiSetContainer, Q as EggQ};
use egglog::{
    ArcSort, BaseValue, Core, EGraph, FullState, Primitive, RawValues, Read, TermDag, TermId, Value, Write, WritePrim,
    WriteState, span,
};
use num_traits::{One, Signed, ToPrimitive};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

const LANGUAGE: &str = include_str!("language.egg");
const RULES: &str = include_str!("rules.egg");
// Limits are on work rather than time, so the same input always gives the same answer.
const MAX_NODES: usize = 600;
const MAX_STEPS: usize = 30;
/// How many steps to go on for without finding anything cheaper.
const PATIENCE: usize = 8;
/// How much more than the cheapest way of writing the whole another can cost and still be
/// built on, as some things have to get longer before they get shorter. More than this finds
/// a little more but takes a lot longer.
const SLACK: u64 = 6;
const VARIANTS: usize = 40;

/// What it costs to leave a power of e in a logarithm, as in ln(2√e) for 1/2 + ln(2).
const LOG_OF_E: u64 = 5;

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

/// One way to write a class of equal expressions, in terms of other classes. Sums and
/// products also have the value that stands for the whole collection of their parts.
enum Node {
    Num(Q),
    Pi,
    E,
    Add(Value, Vec<Value>),
    Mul(Value, Vec<Value>),
    PowQ(Value, Q),
    Pow(Value, Value),
    Call(Func, Value),
}

impl Node {
    fn parts(&self) -> Vec<Value> {
        match self {
            Node::Num(_) | Node::Pi | Node::E => vec![],
            Node::PowQ(a, _) | Node::Call(_, a) => vec![*a],
            Node::Pow(a, b) => vec![*a, *b],
            Node::Add(_, xs) | Node::Mul(_, xs) => xs.clone(),
        }
    }
}

/// A node and the class it belongs to.
type Member = (Value, Node);

/// Every node in the graph, each with the class it belongs to. The order settles which of
/// two equally cheap forms is used.
fn read_nodes(graph: &FullState) -> Result<Vec<Member>, egglog::Error> {
    let mut nodes = vec![];
    let mut read = |head: &str, node: &dyn Fn(&[Value]) -> Node| {
        graph.constructor_enodes(head, |row| nodes.push((row.eclass, node(row.children))))
    };
    let number = |v: Value| graph.value_to_base::<EggQ>(v).0;
    read("Num", &|x| Node::Num(number(x[0])))?;
    read("Pi", &|_| Node::Pi)?;
    read("Euler", &|_| Node::E)?;
    let several = |v: Value| graph.value_to_container::<MultiSetContainer>(v).expect("a multiset").data.iter().copied().collect();
    read("Add", &|x| Node::Add(x[0], several(x[0])))?;
    read("Mul", &|x| Node::Mul(x[0], several(x[0])))?;
    read("PowQ", &|x| Node::PowQ(x[0], number(x[1])))?;
    read("Pow", &|x| Node::Pow(x[0], x[1]))?;
    for f in Func::ALL {
        read(f.head(), &|x| Node::Call(f, x[0]))?;
    }
    Ok(nodes)
}

/// The classes that can be written using only nodes that are `allowed`.
fn writable(nodes: &[Member], allowed: impl Fn(&Node) -> bool) -> HashSet<Value> {
    let mut found = HashSet::new();
    let mut changed = true;
    while changed {
        changed = false;
        for (class, node) in nodes {
            // Roots inside a function don't get in the way.
            if allowed(node) && (matches!(node, Node::Call(..)) || node.parts().iter().all(|x| found.contains(x))) {
                changed |= found.insert(*class);
            }
        }
    }
    found
}

/// The classes that can only be written as a product with a power of e in it, or a power of
/// one.
fn times_e(nodes: &[Member]) -> HashSet<Value> {
    let classes = |matches: &dyn Fn(&Node) -> bool| -> HashSet<Value> {
        nodes.iter().filter(|(_, node)| matches(node)).map(|(class, _)| *class).collect()
    };
    let e = classes(&|node| matches!(node, Node::E));
    let powers = classes(&|node| match node {
        Node::E => true,
        Node::PowQ(b, _) | Node::Pow(b, _) => e.contains(b),
        _ => false,
    });
    let product = |node: &Node| matches!(node, Node::Mul(_, xs) if xs.iter().any(|x| powers.contains(x)));
    let products = &classes(&product) - &classes(&|node| !product(node));
    let either = |node: &Node| product(node) || matches!(node, Node::PowQ(b, _) if products.contains(b));
    &classes(&either) - &classes(&|node| !either(node))
}

/// The cheapest way to write each class.
struct Cheapest<'a> {
    numbers: HashMap<Value, &'a Q>,
    /// What can be written without any root, and without the root of a plain number.
    rootless: HashSet<Value>,
    not_nested: HashSet<Value>,
    /// What can only be written as a product with a power of e in it, or a power of one.
    times_e: HashSet<Value>,
    costs: HashMap<Value, u64>,
    nodes: HashMap<Value, &'a Node>,
}

impl<'a> Cheapest<'a> {
    fn new(nodes: &'a [Member]) -> Self {
        let numbers: HashMap<Value, &Q> = nodes
            .iter()
            .filter_map(|(class, node)| match node {
                Node::Num(q) => Some((*class, q)),
                _ => None,
            })
            .collect();
        let rootless = writable(nodes, |node| !matches!(node, Node::PowQ(_, q) if !q.is_integer()));
        let not_nested = writable(nodes, |node| !matches!(node, Node::PowQ(a, q) if !q.is_integer() && numbers.contains_key(a)));
        let mut found =
            Cheapest { numbers, rootless, not_nested, times_e: times_e(nodes), costs: HashMap::new(), nodes: HashMap::new() };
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
        node.parts().into_iter().try_fold(self.own_cost(node), |sum, x| Some(sum.saturating_add(*self.costs.get(&x)?)))
    }

    /// What it costs without the classes it refers to, which is as near to `cost` as can be
    /// told from here. If this is zero then some part isn't free, so an expression always
    /// costs more than any part of it.
    fn own_cost(&self, node: &Node) -> u64 {
        match node {
            Node::Num(q) => digits(q),
            Node::PowQ(a, q) => {
                let awkward = match self.numbers.get(a) {
                    Some(base) if !q.is_integer() && !is_reduced(&Expr::Num((*base).clone()), q) => 5,
                    None if !q.is_integer() && !self.not_nested.contains(a) => 25,
                    None if q.is_integer() && q.is_negative() && !self.rootless.contains(a) => 5,
                    _ => 0,
                };
                exponent_cost(q) + awkward
            }
            Node::Pow(..) => 2,
            Node::Call(Func::Ln, a) if self.times_e.contains(a) => 3 + LOG_OF_E,
            Node::Call(..) => 3,
            Node::Pi | Node::E => 1,
            // One that only has one part has to cost more than that part.
            Node::Add(_, xs) | Node::Mul(_, xs) if xs.len() < 2 => 1,
            Node::Add(_, xs) => xs.len() as u64 - 1,
            Node::Mul(_, xs) => {
                let sign_or_divisor = |x| self.numbers.get(x).is_some_and(|q| q.numer().abs().is_one() && **q != Q::one());
                xs.len() as u64 - 1 - xs.iter().any(sign_or_divisor) as u64
            }
        }
    }

    /// The cheapest expression starting with this node.
    fn write(&self, node: &Node) -> Expr {
        // Parts always cost less than the whole, so this can't go round in circles.
        let part = |x: &Value| self.write(self.nodes[x]);
        match node {
            Node::Num(q) => Expr::Num(q.clone()),
            Node::Pi => Expr::Pi,
            Node::E => Expr::E,
            Node::Add(_, xs) => Expr::Add(xs.iter().map(part).collect()),
            Node::Mul(_, xs) => Expr::Mul(xs.iter().map(part).collect()),
            Node::PowQ(a, q) => part(a).powq(q.clone()),
            Node::Pow(a, b) => part(a).pow(part(b)),
            Node::Call(f, a) => Expr::call(*f, part(a)),
        }
    }
}

/// Adds `x` to the graph, or finds it there, and returns the class it is in.
fn insert<'a, 'db: 'a>(graph: &mut impl Write<'a, 'db>, x: &Expr) -> Result<Value, egglog::Error> {
    match x {
        Expr::Num(q) => {
            let q = graph.base_to_value(EggQ::new(q.clone()));
            graph.add("Num", (q,))
        }
        Expr::Pi => graph.add("Pi", RawValues(vec![])),
        Expr::E => graph.add("Euler", RawValues(vec![])),
        Expr::Add(xs) => insert_several(graph, "Add", xs),
        Expr::Mul(xs) => insert_several(graph, "Mul", xs),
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

/// Adds a sum or product, whose parts are in no particular order.
fn insert_several<'a, 'db: 'a>(graph: &mut impl Write<'a, 'db>, head: &str, xs: &[Expr]) -> Result<Value, egglog::Error> {
    let xs = xs.iter().map(|x| insert(graph, x)).collect::<Result<Vec<_>, _>>()?;
    let xs = graph.container_to_value(MultiSetContainer { do_rebuild: true, data: xs.into_iter().collect() });
    graph.add(head, (xs,))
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

/// Whether this is a product with a power of e in it, or a power of one.
fn is_times_e(x: &Expr) -> bool {
    let is_power = |x: &Expr| matches!(x, Expr::E) || matches!(x, Expr::Pow(b, _) if **b == Expr::E);
    match x {
        Expr::Mul(xs) => xs.iter().any(is_power),
        Expr::Pow(b, _) => is_times_e(b),
        _ => false,
    }
}

/// What "simplest" means: few symbols, short integers, no roots in denominators. This is
/// on the same scale as `Cheapest::own_cost`, plus penalties that need to see more than one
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
            3 + cost(a)
                + if undoes(*f, a) { 20 } else { 0 }
                + if *f == Func::Ln && is_times_e(a) { LOG_OF_E } else { 0 }
                + if negative { 3 } else { 0 }
        }
    }
}

/// Returns forms equal to `seeds`, cheapest first. The seeds must all be equal.
pub(crate) fn equal_forms(seeds: &[Expr]) -> Vec<Expr> {
    let mut found = search(seeds).unwrap_or_else(|e| {
        // The seeds alone are still a correct answer, just a less tidy one.
        debug_assert!(false, "form search failed: {e}");
        vec![]
    });
    for x in &found {
        debug_assert!(numeric::agree(x, &seeds[0]) != Some(false), "{x} isn't {}", seeds[0]);
    }
    found.extend(seeds.iter().cloned());
    let mut found: Vec<Expr> = found.iter().map(Expr::tidy).collect();
    found.sort_by_cached_key(|x| (cost(x), x.to_string()));
    found.dedup();
    found
}

/// A standard form, as something that egglog can hold and give to rules.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Standard(Canon);

impl BaseValue for Standard {}

#[derive(Debug)]
struct StandardSort;

impl BaseSort for StandardSort {
    type Base = Standard;

    fn name(&self) -> &str {
        "Standard"
    }

    fn reconstruct_termdag(&self, values: &BaseValues, x: Value, dag: &mut TermDag) -> TermId {
        dag.lit(Literal::String(values.unwrap::<Standard>(x).0.to_expr().to_string()))
    }
}

/// What a rule written in Rust does, and what it is given to do it with.
#[derive(Clone, Copy)]
enum Action {
    /// A class and its value.
    Rewrite(Rewrite),
    /// A sum, all but two of its parts, and the values of those two.
    Add(Join),
    /// As `Add`, for a product. What is joined is two of its parts, or one and what another
    /// divides by.
    Multiply(Join),
}

#[derive(Clone)]
struct RustRule {
    name: &'static str,
    action: Action,
    takes: Vec<ArcSort>,
    /// What it has worked out already, as the same values turn up in many places.
    known: Arc<Mutex<HashMap<Vec<Canon>, Vec<Expr>>>>,
}

impl RustRule {
    fn results(&self, values: Vec<Canon>, work_out: impl Fn(&[Canon]) -> Vec<Expr>) -> Vec<Expr> {
        let mut known = self.known.lock().unwrap();
        let found = known.entry(values).or_insert_with_key(|values| {
            let mut found = work_out(values);
            found.retain(is_searchable);
            found
        });
        found.clone()
    }
}

impl Primitive for RustRule {
    fn name(&self) -> &str {
        self.name
    }

    fn get_type_constraints(&self, span: &Span) -> Box<dyn TypeConstraint> {
        let sorts = self.takes.iter().cloned().chain([UnitSort.to_arcsort()]).collect();
        Box::new(SimpleTypeConstraint::new(self.name, sorts, span.clone()))
    }
}

impl WritePrim for RustRule {
    fn apply<'a, 'db>(&self, mut graph: WriteState<'a, 'db>, args: &[Value]) -> Option<Value> {
        let class = args[0];
        let value = |graph: &WriteState<'a, 'db>, i: usize| graph.value_to_base::<Standard>(args[i]).0;
        match self.action {
            Action::Rewrite(rewrite) => {
                for x in self.results(vec![value(&graph, 1)], |x| rewrite(&x[0])) {
                    let x = insert(&mut graph, &x).ok()?;
                    graph.union(class, x).ok()?;
                }
            }
            Action::Add(join) | Action::Multiply(join) => {
                let (a, b) = (value(&graph, 2), value(&graph, 3));
                let is_sum = matches!(self.action, Action::Add(_));
                // Every two parts of a sum are matched both ways round.
                if !is_sum || a <= b {
                    for x in self.results(vec![a, b], |x| join(&x[0], &x[1])) {
                        let x = insert(&mut graph, &x).ok()?;
                        let mut parts = graph.value_to_container::<MultiSetContainer>(args[1])?.clone();
                        parts.data = parts.data.iter().copied().chain([x]).collect();
                        let parts = graph.container_to_value(parts);
                        let whole = graph.add(if is_sum { "Add" } else { "Mul" }, (parts,)).ok()?;
                        graph.union(class, whole).ok()?;
                    }
                }
            }
        }
        Some(graph.base_to_value(()))
    }
}

/// Splits the nodes by whether they are in some way of writing `root` that costs no more
/// than `limit`.
fn worth_keeping<'a>(root: Value, nodes: &'a [Member], cheapest: &Cheapest, limit: u64) -> (Vec<&'a Member>, Vec<&'a Member>) {
    // What the rest of the cheapest whole that uses each class costs.
    let mut around = HashMap::from([(root, 0)]);
    let mut changed = true;
    while changed {
        changed = false;
        for (class, node) in nodes {
            let Some((rest, cost)) = around.get(class).copied().zip(cheapest.cost(node)) else { continue };
            for x in node.parts() {
                let rest = (rest + cost).saturating_sub(cheapest.costs[&x]);
                if around.get(&x).is_none_or(|least| rest < *least) {
                    around.insert(x, rest);
                    changed = true;
                }
            }
        }
    }
    let total = |class, node| Some(around.get(class)? + cheapest.cost(node)?);
    nodes.iter().partition(|(class, node)| total(class, node).is_some_and(|x| x <= limit))
}

/// Adds to the graph which classes are positive, either because of what they are made from
/// or by calculating them. That is only tried once for each class, and only for those that
/// have a node in `kept`. The ones it didn't work for are added to `unproved`.
fn find_positive(
    graph: &mut FullState,
    nodes: &[Member],
    kept: &[&Member],
    cheapest: &Cheapest,
    unproved: &mut HashSet<Value>,
) -> Result<(), egglog::Error> {
    let mut before = HashSet::new();
    graph.constructor_enodes("Pos", |row| {
        before.insert(row.children[0]);
    })?;
    let mut known = before.clone();
    spread_positive(&mut known, nodes);
    // The cheapest first, as they might be parts of the others.
    let mut classes: Vec<Value> = kept.iter().map(|(class, _)| *class).collect();
    classes.sort_by_key(|x| (cheapest.costs[x], *x));
    for class in classes {
        if known.contains(&class) || unproved.contains(&class) {
            continue;
        }
        let x = cheapest.write(cheapest.nodes[&class]);
        if is_searchable(&x) && numeric::sign_within(&x, 128) == Some(1) {
            known.insert(class);
            spread_positive(&mut known, nodes);
        } else {
            unproved.insert(class);
        }
    }
    let mut found: Vec<Value> = known.difference(&before).copied().collect();
    found.sort();
    for class in found {
        graph.add("Pos", (class,))?;
    }
    Ok(())
}

/// Adds everything that is positive because of what it is made from.
fn spread_positive(known: &mut HashSet<Value>, nodes: &[Member]) {
    let mut changed = true;
    while changed {
        changed = false;
        for (class, node) in nodes {
            let positive = match node {
                Node::Num(q) => q.is_positive(),
                Node::Pi | Node::E => true,
                Node::Add(_, xs) | Node::Mul(_, xs) => xs.iter().all(|x| known.contains(x)),
                Node::PowQ(a, _) | Node::Pow(a, _) => known.contains(a),
                Node::Call(..) => false,
            };
            changed |= positive && known.insert(*class);
        }
    }
}

/// What has been worked out so far, to save doing it again at every step.
#[derive(Default)]
struct Progress {
    values: HashMap<Expr, Option<Canon>>,
    /// Classes that couldn't be shown to be positive.
    unproved: HashSet<Value>,
}

/// Gets the graph ready for the next step: fills in what the rules look up, and stops them
/// from building on anything that only appears in long ways of writing `whole`. Returns how
/// many nodes they can still use, and what the cheapest way costs.
fn prepare(graph: &mut FullState, whole: &Expr, first: bool, done: &mut Progress) -> Result<(usize, u64), egglog::Error> {
    let root = insert(graph, whole)?;
    let nodes = read_nodes(graph)?;
    let cheapest = Cheapest::new(&nodes);
    let least = cheapest.costs[&root];
    // Everything that was there to begin with gets one try.
    let limit = if first { u64::MAX } else { least + SLACK };
    let (mut kept, mut culled) = worth_keeping(root, &nodes, &cheapest, limit);
    // A plain number can't get any simpler. If e·e⁻¹ or 1² were kept then it could take the
    // place of every 1, including those in what that gives.
    culled.extend(kept.extract_if(.., |(class, node)| cheapest.numbers.contains_key(class) && !matches!(node, Node::Num(_))));
    for (class, node) in &culled {
        // They are hidden rather than removed, or the rules would only find them again.
        match node {
            Node::Add(xs, _) => graph.subsume("Add", (*xs,))?,
            Node::Mul(xs, _) => graph.subsume("Mul", (*xs,))?,
            Node::PowQ(x, q) if cheapest.numbers.contains_key(class) => {
                let q = graph.base_to_value(EggQ::new(q.clone()));
                graph.subsume("PowQ", (*x, q))?;
            }
            _ => {}
        }
    }
    find_positive(graph, &nodes, &kept, &cheapest, &mut done.unproved)?;
    for (class, node) in &kept {
        if let Node::Add(all, xs) | Node::Mul(all, xs) = node {
            for x in xs {
                graph.add("Part", (*all, *x))?;
            }
        }
        let x = cheapest.write(node).tidy();
        if is_searchable(&x)
            && let Some(value) = done.values.entry(x).or_insert_with_key(|x| canon_direct(x).ok())
        {
            let value = graph.base_to_value(Standard(value.clone()));
            graph.add("Value", (*class, value))?;
            if first || std::ptr::eq(node, cheapest.nodes[class]) {
                graph.add("Simplest", (*class, value))?;
            }
        }
    }
    Ok((kept.len(), least))
}

fn search(seeds: &[Expr]) -> Result<Vec<Expr>, egglog::Error> {
    // Always a new graph: clones of an EGraph share internal state, so cloning a
    // prepared one gives errors when two searches run at once.
    let mut eg = EGraph::default();
    add_base_sort(&mut eg, StandardSort, span!())?;
    eg.parse_and_run_program(None, LANGUAGE)?;
    let sort = |name| eg.get_sort_by_name(name).expect("declared above").clone();
    let (class, parts, value) = (sort("E"), sort("Es"), sort("Standard"));
    let rewrites = search::REWRITES.iter().map(|(name, rewrite)| (*name, Action::Rewrite(*rewrite)));
    let sums = search::SUMS.iter().map(|(name, join)| (*name, Action::Add(*join)));
    let products = search::PRODUCTS.iter().map(|(name, join)| (*name, Action::Multiply(*join)));
    for (name, action) in rewrites.chain(sums).chain(products) {
        let takes = match action {
            Action::Add(_) | Action::Multiply(_) => vec![class.clone(), parts.clone(), value.clone(), value.clone()],
            Action::Rewrite(_) => vec![class.clone(), value.clone()],
        };
        eg.add_write_primitive(RustRule { name, action, takes, known: Arc::default() }, None);
    }
    eg.parse_and_run_program(None, RULES)?;
    eg.update(|mut graph| insert_equal(&mut graph, seeds))?;

    let mut done = Progress::default();
    let (mut best, mut since_best) = (u64::MAX, 0);
    for step in 0..MAX_STEPS {
        let (size, least) = eg.update(|mut graph| prepare(&mut graph, &seeds[0], step == 0, &mut done))?;
        since_best = if least < best { 0 } else { since_best + 1 };
        best = best.min(least);
        if size > MAX_NODES || since_best >= PATIENCE || !eg.step_rules("forms")?.updated {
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
            let found = search(std::slice::from_ref(&x)).unwrap();
            assert!(found.iter().any(|y| y.tidy() == x.tidy()), "{x}: {found:?}");
        }
    }
}
