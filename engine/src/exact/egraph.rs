//! Finds equal ways of writing a number. All use of egglog is in this module,
//! because its API is still changing between releases.

use crate::exact::canon::{Canon, canon_direct, factor};
use crate::exact::decide::{MATCHING_BITS, MAX_COMPARED, touches};
use crate::exact::expr::{Expr, Func, Q};
use crate::exact::rules::steps;
use crate::exact::search::{self, Join, Power, Proof, Rewrite, is_searchable};
use crate::numeric::{self, Ball};
use egglog::ast::{Literal, Span};
use egglog::constraint::{SimpleTypeConstraint, TypeConstraint};
use egglog::prelude::{BaseSort, add_base_sort};
use egglog::sort::{BaseValues, UnitSort};
use egglog::sort::{MultiSetContainer, Q as EggQ};
use egglog::{
    ArcSort, BaseValue, Core, EGraph, FullState, Primitive, PurePrim, PureState, RawValues, Read, TermDag, TermId, Value, Write,
    WritePrim, WriteState, span,
};
use num_traits::{One, Signed, ToPrimitive};
use std::collections::{BTreeMap, HashMap, HashSet};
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
/// How many steps build on everything, whatever it costs.
const FREE_STEPS: usize = 2;
/// How many to take that suit each way of choosing. More than one, as `cost` can tell apart
/// some that cost the same here.
const CHOICES: usize = 5;

/// What it costs to leave a power of e in a logarithm, as in ln(2√e) for 1/2 + ln(2).
const LOG_OF_E: u64 = 5;
/// What it costs to leave something like sin(atan(2)), which reads better worked out.
const UNDOES: u64 = 20;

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
    /// A value that is too long to be worth pulling apart.
    Long(Canon),
}

impl Node {
    fn parts(&self) -> Vec<Value> {
        match self {
            Node::Num(_) | Node::Pi | Node::E | Node::Long(_) => vec![],
            Node::PowQ(a, _) | Node::Call(_, a) => vec![*a],
            Node::Pow(a, b) => vec![*a, *b],
            Node::Add(_, xs) | Node::Mul(_, xs) => xs.clone(),
        }
    }
}

/// A node and the class it belongs to.
type Member = (Value, Node);

/// Every node in the graph, each with the class it belongs to. Their order depends on how the
/// graph was built, so nothing that is shown can depend on it.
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
    read("Long", &|x| Node::Long(graph.value_to_base::<Standard>(x[0]).0))?;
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

/// The classes that are a whole number of arcsines or the like, and can't be written without
/// one.
fn inverses(nodes: &[Member], numbers: &HashMap<Value, &Q>) -> HashSet<Value> {
    let is_call = |node: &Node| matches!(node, Node::Call(Func::Asin | Func::Acos | Func::Atan, _));
    let calls: HashSet<Value> = nodes.iter().filter(|(_, node)| is_call(node)).map(|(class, _)| *class).collect();
    if calls.is_empty() {
        return calls;
    }
    let whole = |x: &Value| numbers.get(x).is_some_and(|q| q.is_integer());
    let multiple = |node: &Node| match node {
        Node::Mul(_, xs) => matches!(xs[..], [x, y] if (whole(&x) && calls.contains(&y)) || (whole(&y) && calls.contains(&x))),
        node => is_call(node),
    };
    let found: HashSet<Value> = nodes.iter().filter(|(_, node)| multiple(node)).map(|(class, _)| *class).collect();
    &found - &writable(nodes, |node| !is_call(node))
}

/// Settles which of two nodes that cost the same to use, by what they are made of: their kind,
/// how many functions and which ones, then any number, value and the ranks of their parts.
type Preference<'a> = (usize, usize, Vec<Func>, Option<&'a Q>, Option<&'a Canon>, Vec<usize>);

/// The cheapest way to write each class.
struct Cheapest<'a> {
    inverses: HashSet<Value>,
    numbers: HashMap<Value, &'a Q>,
    /// What can be written without any root, and without the root of a plain number.
    rootless: HashSet<Value>,
    not_nested: HashSet<Value>,
    /// What can only be written as a product with a power of e in it, or a power of one.
    times_e: HashSet<Value>,
    /// What can be written as 1 over something.
    reciprocals: HashSet<Value>,
    roots: HashSet<Value>,
    /// What can be written as a product with a negative number in it.
    negated: HashSet<Value>,
    costs: HashMap<Value, u64>,
    nodes: HashMap<Value, &'a Node>,
    /// The position of each class among all of them, cheapest first.
    ranks: HashMap<Value, usize>,
    /// The functions in the cheapest way to write each class.
    functions: HashMap<Value, Vec<Func>>,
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
        let classes =
            |matches: fn(&Node) -> bool| nodes.iter().filter(|(_, node)| matches(node)).map(|(class, _)| *class).collect();
        let is_negative = |x: &Value| numbers.get(x).is_some_and(|q| q.is_negative());
        let is_negated = |node: &Node| matches!(node, Node::Mul(_, xs) if xs.iter().any(is_negative));
        let negated = nodes.iter().filter(|(_, node)| is_negated(node)).map(|(class, _)| *class).collect();
        let mut found = Cheapest {
            inverses: inverses(nodes, &numbers),
            negated,
            numbers,
            rootless,
            not_nested,
            times_e: times_e(nodes),
            reciprocals: classes(|node| matches!(node, Node::PowQ(_, q) if q.is_negative())),
            roots: classes(|node| matches!(node, Node::PowQ(_, q) if !q.is_integer())),
            costs: HashMap::new(),
            nodes: HashMap::new(),
            ranks: HashMap::new(),
            functions: HashMap::new(),
        };
        // A class can get cheaper after something that uses it was priced, so this goes
        // round until nothing changes.
        let mut changed = true;
        while changed {
            changed = false;
            for (class, node) in nodes {
                // What comes to a plain number is always written as one.
                if found.numbers.contains_key(class) && !matches!(node, Node::Num(_)) {
                    continue;
                }
                let Some(cost) = found.cost(node) else { continue };
                if found.costs.get(class).is_none_or(|least| cost < *least) {
                    found.costs.insert(*class, cost);
                    changed = true;
                }
            }
        }
        // Parts always cost less than the whole, so they have been ranked by the time it is.
        let mut by_cost: BTreeMap<u64, Vec<&Member>> = BTreeMap::new();
        for member in nodes {
            let (class, node) = member;
            let skipped = found.numbers.contains_key(class) && !matches!(node, Node::Num(_));
            if let Some(cost) = found.cost(node).filter(|cost| !skipped && *cost == found.costs[class]) {
                by_cost.entry(cost).or_default().push(member);
            }
        }
        for members in by_cost.into_values() {
            let mut ranked: Vec<(Preference, &Member)> = members.into_iter().map(|m| (found.preference(&m.1), m)).collect();
            ranked.sort_by(|(a, _), (b, _)| a.cmp(b));
            for (preference, (class, node)) in ranked {
                if !found.nodes.contains_key(class) {
                    found.nodes.insert(*class, node);
                    found.ranks.insert(*class, found.ranks.len());
                    found.functions.insert(*class, preference.2);
                }
            }
        }
        found
    }

    /// Whether this is some other way to write a plain number, which is of no more use.
    fn is_settled(&self, (class, node): &Member) -> bool {
        self.numbers.contains_key(class) && !matches!(node, Node::Num(_))
    }

    /// The least of these is used. Sums come before products, so 1 + π/4 rather than
    /// (4 + π)/4.
    fn preference(&self, node: &'a Node) -> Preference<'a> {
        let (kind, q, value) = match node {
            Node::Num(q) => (0, Some(q), None),
            Node::Pi => (1, None, None),
            Node::E => (2, None, None),
            Node::Add(..) => (3, None, None),
            Node::Mul(..) => (4, None, None),
            Node::PowQ(_, q) => (5, Some(q), None),
            Node::Pow(..) => (6, None, None),
            Node::Long(x) => (7, None, Some(x)),
            Node::Call(..) => (8, None, None),
        };
        let parts = node.parts();
        let mut functions: Vec<Func> = parts.iter().filter_map(|x| self.functions.get(x)).flatten().copied().collect();
        if let Node::Call(f, _) = node {
            functions.push(*f);
        }
        functions.sort();
        let mut ranks: Vec<usize> = parts.iter().filter_map(|x| self.ranks.get(x)).copied().collect();
        if matches!(node, Node::Add(..) | Node::Mul(..)) {
            ranks.sort();
        }
        (kind, functions.len(), functions, q, value, ranks)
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
                    None if !q.is_integer() && self.reciprocals.contains(a) => 5,
                    None if q.is_integer() && q.is_negative() && !self.rootless.contains(a) => 5,
                    None if q.is_integer() && self.roots.contains(a) => 1,
                    None if q.is_negative() && self.negated.contains(a) => 1,
                    _ => 0,
                };
                exponent_cost(q) + awkward
            }
            Node::Pow(..) => 2,
            Node::Call(Func::Ln, a) if self.times_e.contains(a) => 3 + LOG_OF_E,
            Node::Call(Func::Ln, a) if self.numbers.get(a).is_some_and(|q| **q < Q::one()) => 3 + 1,
            Node::Call(Func::Sin | Func::Cos | Func::Tan, a) if self.inverses.contains(a) => 3 + UNDOES,
            Node::Call(..) => 3,
            Node::Pi | Node::E => 1,
            Node::Long(x) => cost(&x.to_expr()),
            // One that only has one part has to cost more than that part.
            Node::Add(_, xs) | Node::Mul(_, xs) if xs.len() < 2 => 1,
            Node::Add(_, xs) => xs.len() as u64 - 1 + has_repeats(xs) as u64,
            Node::Mul(_, xs) => {
                let sign_or_divisor = |x| self.numbers.get(x).is_some_and(|q| q.numer().abs().is_one() && **q != Q::one());
                xs.len() as u64 - 1 - xs.iter().any(sign_or_divisor) as u64 + has_repeats(xs) as u64
            }
        }
    }

    /// Whether the cheapest way to write `class` has any of these in it, or is one of them.
    fn contains_any(&self, class: &Value, these: &HashSet<Value>) -> bool {
        !these.is_empty() && (these.contains(class) || self.nodes[class].parts().iter().any(|x| self.contains_any(x, these)))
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
            Node::Long(x) => x.to_expr(),
        }
    }
}

/// The cheapest way to write each class without a sum, other than one inside a function or a
/// power. Classes that can't be written like that are left out.
struct Flat<'a> {
    cheapest: &'a Cheapest<'a>,
    costs: HashMap<Value, u64>,
    nodes: HashMap<Value, &'a Node>,
}

impl<'a> Flat<'a> {
    fn new(nodes: &'a [Member], cheapest: &'a Cheapest<'a>) -> Self {
        let mut found = Flat { cheapest, costs: HashMap::new(), nodes: HashMap::new() };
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
        let mut best: HashMap<Value, Preference> = HashMap::new();
        for (class, node) in nodes {
            if found.cost(node).is_some_and(|cost| cost == found.costs[class]) {
                let preference = cheapest.preference(node);
                if best.get(class).is_none_or(|least| preference < *least) {
                    best.insert(*class, preference);
                    found.nodes.insert(*class, node);
                }
            }
        }
        found
    }

    fn cost(&self, node: &Node) -> Option<u64> {
        match node {
            Node::Add(..) | Node::Long(_) => None,
            Node::Mul(_, xs) => self.cost_of_all(node, xs),
            // (1 + π)^2 can be multiplied out.
            Node::PowQ(x, q) if q.is_integer() && q.is_positive() => self.cost_of_all(node, &[*x]),
            _ => self.cheapest.cost(node),
        }
    }

    fn cost_of_all(&self, node: &Node, parts: &[Value]) -> Option<u64> {
        parts.iter().try_fold(self.cheapest.own_cost(node), |sum, x| Some(sum.saturating_add(*self.costs.get(x)?)))
    }

    fn write(&self, node: &Node) -> Expr {
        let all = |xs: &[Value]| xs.iter().map(|x| self.write(self.nodes[x])).collect();
        match node {
            Node::Add(_, xs) => Expr::Add(all(xs)),
            Node::Mul(_, xs) => Expr::Mul(all(xs)),
            Node::PowQ(x, q) if q.is_integer() && q.is_positive() => self.write(self.nodes[x]).powq(q.clone()),
            _ => self.cheapest.write(node),
        }
    }
}

/// The ways of writing a class that are worth a look: the cheapest of all, and the cheapest
/// that are multiplied out, a product of sums, a product without any, or one fraction. What
/// the rules have been stopped from building on can still be chosen.
fn choose(root: Value, nodes: &[Member]) -> Vec<Expr> {
    let cheapest = Cheapest::new(nodes);
    let flat = Flat::new(nodes, &cheapest);
    let ways: Vec<&Node> = nodes.iter().filter(|(class, _)| *class == root).map(|(_, node)| node).collect();
    let pick = |count: usize, cost: &dyn Fn(&Node) -> Option<u64>, write: &dyn Fn(&Node) -> Expr| -> Vec<Expr> {
        let mut suitable: Vec<(u64, &Node)> = ways.iter().filter_map(|node| Some((cost(node)?, *node))).collect();
        suitable.sort_by_cached_key(|(cost, node)| (*cost, cheapest.preference(node)));
        suitable.into_iter().take(count).map(|(_, node)| write(node)).collect()
    };
    let is_sum = |x: &Value| matches!(cheapest.nodes.get(x), Some(Node::Add(..)));
    let divides = |x: &Value| cheapest.numbers.get(x).is_some_and(|q| !q.is_integer());
    let is_plain = |node: &Node| !matches!(node, Node::Add(..) | Node::Mul(..));
    let product_with = |node: &Node, part: &dyn Fn(&Value) -> bool, fraction: bool| match node {
        Node::Mul(_, xs) if xs.iter().any(part) && xs.iter().any(divides) == fraction => cheapest.cost(node),
        _ => None,
    };
    let as_usual = |node: &Node| cheapest.write(node);
    let mut out = pick(VARIANTS, &|node| cheapest.cost(node), &as_usual);
    out.extend(pick(CHOICES, &|node| cheapest.cost(node).filter(|_| is_plain(node)), &as_usual));
    out.extend(pick(CHOICES, &|node| product_with(node, &is_sum, false), &as_usual));
    out.extend(pick(CHOICES, &|node| product_with(node, &|_| true, true), &as_usual));
    let without_sums = |node: &Node| match node {
        Node::Add(_, xs) | Node::Mul(_, xs) => flat.cost_of_all(node, xs),
        _ => None,
    };
    for sums in [true, false] {
        let cost = |node: &Node| without_sums(node).filter(|_| matches!(node, Node::Add(..)) == sums);
        out.extend(pick(CHOICES, &cost, &|node| flat.write(node)));
    }
    out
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

/// As `insert`, for a value of any length.
fn insert_value<'a, 'db: 'a>(graph: &mut impl Write<'a, 'db>, x: &Canon) -> Result<Value, egglog::Error> {
    let written = x.to_expr();
    if is_searchable(&written) {
        return insert(graph, &written);
    }
    let x = graph.base_to_value(Standard(x.clone()));
    graph.add("Long", (x,))
}

/// Adds a sum or product, whose parts are in no particular order.
fn insert_several<'a, 'db: 'a>(graph: &mut impl Write<'a, 'db>, head: &str, xs: &[Expr]) -> Result<Value, egglog::Error> {
    let xs = xs.iter().map(|x| insert(graph, x)).collect::<Result<Vec<_>, _>>()?;
    insert_parts(graph, head, xs)
}

fn insert_parts<'a, 'db: 'a>(
    graph: &mut impl Write<'a, 'db>,
    head: &str,
    xs: impl IntoIterator<Item = Value>,
) -> Result<Value, egglog::Error> {
    let xs = graph.container_to_value(MultiSetContainer { do_rebuild: true, data: xs.into_iter().collect() });
    graph.add(head, (xs,))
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

/// Whether two of these are the same, as 2π is better than π + π.
fn has_repeats<T: PartialEq>(xs: &[T]) -> bool {
    xs.iter().enumerate().any(|(i, x)| xs[..i].contains(x))
}

/// What "simplest" means: few symbols, short integers, no roots in denominators. This is
/// on the same scale as `Cheapest::own_cost`, plus penalties that need to see more than one
/// node at a time.
pub(crate) fn cost(x: &Expr) -> u64 {
    let below = |xs: &[Expr]| xs.iter().map(cost).sum::<u64>() + xs.len() as u64 - 1 + has_repeats(xs) as u64;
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
                // 1/√π rather than √(1/π), as the root is below the line either way.
                let of_reciprocal =
                    !q.is_integer() && matches!(&**b, Expr::Pow(_, e) if matches!(&**e, Expr::Num(q) if q.is_negative()));
                // 2√2 rather than (√2)^3
                let of_root =
                    q.is_integer() && matches!(&**b, Expr::Pow(_, e) if matches!(&**e, Expr::Num(q) if !q.is_integer()));
                let awkward = match () {
                    _ if below_the_line || reducible || of_reciprocal => 5,
                    _ if of_root => 1,
                    // −x/π rather than x/(−π)
                    _ if q.is_negative()
                        && matches!(&**b, Expr::Mul(xs) if matches!(&xs[0], Expr::Num(q) if q.is_negative())) =>
                    {
                        1
                    }
                    _ => 0,
                };
                cost(b) + exponent_cost(q) + awkward + nested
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
                + if undoes(*f, a) { UNDOES } else { 0 }
                + if *f == Func::Ln && is_times_e(a) { LOG_OF_E } else { 0 }
                // −ln(2) rather than ln(1/2)
                + if *f == Func::Ln && matches!(&**a, Expr::Num(q) if *q < Q::one()) { 1 } else { 0 }
                + if negative { 3 } else { 0 }
        }
    }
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
    /// A class, and the values of the two things it is worked out from.
    Combine(Join),
    /// A class, the value of what it is a power of, and the exponent.
    Power(Power),
    /// A class that might be zero, and its value.
    Prove(Proof),
}

#[derive(Clone)]
struct RustRule {
    name: &'static str,
    action: Action,
    takes: Vec<ArcSort>,
    /// What it has worked out already, as the same values turn up in many places.
    known: Arc<Mutex<HashMap<Vec<Canon>, Vec<Expr>>>>,
    proved: Arc<Mutex<HashSet<Canon>>>,
}

impl RustRule {
    fn results(&self, values: Vec<Canon>, work_out: impl Fn(&[Canon]) -> Vec<Expr>) -> Vec<Expr> {
        let mut known = self.known.lock().unwrap();
        let found = known.entry(values).or_insert_with_key(|values| {
            let mut found = work_out(values);
            // Something long can only be replaced by something simpler that is long.
            let limit = values.iter().map(|x| x.to_expr()).filter(|x| !is_searchable(x)).map(|x| cost(&x)).max();
            found.retain(|x| is_searchable(x) || limit.is_some_and(|limit| cost(x) < limit));
            let mut distinct: Vec<Expr> = vec![];
            for x in found {
                if !distinct.contains(&x) {
                    distinct.push(x);
                }
            }
            distinct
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

/// Gives a value with every function written out by its definition, if there are any.
#[derive(Clone)]
struct Define;

impl Primitive for Define {
    fn name(&self) -> &str {
        "define"
    }

    fn get_type_constraints(&self, span: &Span) -> Box<dyn TypeConstraint> {
        let sort = StandardSort.to_arcsort();
        Box::new(SimpleTypeConstraint::new(self.name(), vec![sort.clone(), sort], span.clone()))
    }
}

impl PurePrim for Define {
    fn apply<'a, 'db>(&self, state: PureState<'a, 'db>, args: &[Value]) -> Option<Value> {
        let x = state.value_to_base::<Standard>(args[0]).0;
        Some(state.base_to_value(Standard(steps::define(&x)?)))
    }
}

impl WritePrim for RustRule {
    fn apply<'a, 'db>(&self, mut graph: WriteState<'a, 'db>, args: &[Value]) -> Option<Value> {
        let class = args[0];
        let value = |graph: &WriteState<'a, 'db>, i: usize| graph.value_to_base::<Standard>(args[i]).0;
        match self.action {
            Action::Rewrite(rewrite) => {
                for x in self.results(vec![value(&graph, 1)], |x| rewrite(&x[0])) {
                    let x = insert_any(&mut graph, &x).ok()?;
                    graph.union(class, x).ok()?;
                }
            }
            Action::Combine(join) => {
                for x in self.results(vec![value(&graph, 1), value(&graph, 2)], |x| join(&x[0], &x[1])) {
                    let x = insert_any(&mut graph, &x).ok()?;
                    graph.union(class, x).ok()?;
                }
            }
            Action::Power(power) => {
                let q = graph.value_to_base::<EggQ>(args[2]).0;
                for x in self.results(vec![value(&graph, 1), Canon::num(q.clone())], |x| power(&x[0], &q)) {
                    let x = insert_any(&mut graph, &x).ok()?;
                    graph.union(class, x).ok()?;
                }
            }
            Action::Prove(proof) => {
                let value = value(&graph, 1);
                if self.proved.lock().unwrap().insert(value.clone()) {
                    for reason in proof(&value) {
                        let reason = insert_value(&mut graph, &reason).ok()?;
                        graph.add("ZeroIf", (class, reason)).ok()?;
                    }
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

/// The nodes, by position, in some way of writing `root` that costs no more than `limit`. What
/// comes to a plain number is only written as one. If e·e⁻¹ or 1² were kept then it could take
/// the place of every 1, including those in what that gives.
fn worth_keeping(root: Value, nodes: &[Member], cheapest: &Cheapest, limit: u64) -> HashSet<usize> {
    // What the rest of the cheapest whole that uses each class costs.
    let mut around = HashMap::from([(root, 0)]);
    let mut changed = true;
    while changed {
        changed = false;
        for (class, node) in nodes.iter().filter(|x| !cheapest.is_settled(x)) {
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
    let total = |(class, node): &Member| Some(around.get(class)? + cheapest.cost(node)?);
    let worth = |x: &Member| !cheapest.is_settled(x) && total(x).is_some_and(|cost| cost <= limit);
    let kept = nodes.iter().enumerate().filter(|(_, x)| worth(x));
    kept.map(|(i, _)| i).collect()
}

/// Adds to the graph which classes are positive, either because of what they are made from
/// or by calculating them, and which are only known not to be zero. Only looks at those that
/// have a node in `kept`. Returns the ones that might be zero.
fn find_signs(
    graph: &mut FullState,
    nodes: &[Member],
    kept: &[&Member],
    cheapest: &Cheapest,
    done: &mut Progress,
) -> Result<HashSet<Value>, egglog::Error> {
    let mut doubtful = HashSet::new();
    let mut before = HashSet::new();
    graph.constructor_enodes("Pos", |row| {
        before.insert(row.children[0]);
    })?;
    let mut positive = before.clone();
    spread_positive(&mut positive, nodes);
    // The cheapest first, as they might be parts of the others.
    let mut classes: Vec<Value> = kept.iter().map(|(class, _)| *class).collect();
    classes.sort_by_key(|x| cheapest.ranks[x]);
    classes.dedup();
    for class in classes {
        if positive.contains(&class) || done.negative.contains(&class) {
            continue;
        }
        let x = cheapest.write(cheapest.nodes[&class]);
        match numeric::sign_within(&x, MATCHING_BITS) {
            Some(1) => {
                positive.insert(class);
                spread_positive(&mut positive, nodes);
            }
            Some(-1) => {
                done.negative.insert(class);
                graph.add("NonZero", (class,))?;
            }
            _ if cheapest.numbers.contains_key(&class) => {}
            _ => {
                doubtful.insert(class);
            }
        }
    }
    let mut found: Vec<Value> = positive.difference(&before).copied().collect();
    found.sort();
    for class in found {
        graph.add("Pos", (class,))?;
        graph.add("NonZero", (class,))?;
    }
    Ok(doubtful)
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
                Node::Call(..) | Node::Long(_) => false,
            };
            changed |= positive && known.insert(*class);
        }
    }
}

/// What has been worked out so far, to save doing it again at every step.
#[derive(Default)]
struct Progress {
    values: HashMap<Expr, Option<Canon>>,
    /// Classes that are known to be negative.
    negative: HashSet<Value>,
    /// How many steps there have been for each thing being worked on, and what the cheapest
    /// way to write it cost at the first.
    started: HashMap<Value, (usize, u64)>,
    /// The same for the whole, whose class changes when it turns out to be equal to another.
    started_whole: Option<(usize, u64)>,
    /// Pairs of classes that are being compared.
    compared: HashSet<(Value, Value)>,
}

/// How far a search has got.
struct Status {
    /// How many nodes the rules can still use.
    size: usize,
    /// What the cheapest way to write everything that is being worked on costs.
    least: u64,
}

/// A search for equal ways to write things, which also settles whether they are zero.
pub(crate) struct Search {
    graph: EGraph,
    /// What to find simpler ways to write.
    whole: Expr,
    /// What to find out whether it is zero.
    goals: Vec<Expr>,
    done: Progress,
    /// Whether egglog gave an error, after which there are no more answers.
    failed: bool,
}

impl Search {
    pub(crate) fn new(whole: &Expr) -> Search {
        let mut search =
            Search { graph: EGraph::default(), whole: whole.clone(), goals: vec![], done: Progress::default(), failed: false };
        let started = search.start();
        search.check(started);
        search
    }

    fn check<T>(&mut self, result: Result<T, egglog::Error>) -> Option<T> {
        debug_assert!(result.is_ok(), "search failed: {}", result.as_ref().err().map(|e| e.to_string()).unwrap_or_default());
        self.failed |= result.is_err();
        result.ok()
    }

    fn start(&mut self) -> Result<(), egglog::Error> {
        // Always a new graph: clones of an EGraph share internal state, so cloning a
        // prepared one gives errors when two searches run at once.
        let graph = &mut self.graph;
        add_base_sort(graph, StandardSort, span!())?;
        graph.parse_and_run_program(None, LANGUAGE)?;
        let sort = |name| graph.get_sort_by_name(name).expect("declared above").clone();
        let (class, parts, value, rational) = (sort("E"), sort("Es"), sort("Standard"), sort("BigRat"));
        let rewrites = search::REWRITES.iter().map(|(name, rewrite)| (*name, Action::Rewrite(*rewrite)));
        let sums = search::SUMS.iter().map(|(name, join)| (*name, Action::Add(*join)));
        let products = search::PRODUCTS.iter().map(|(name, join)| (*name, Action::Multiply(*join)));
        let proofs = search::PROOFS.iter().map(|(name, proof)| (*name, Action::Prove(*proof)));
        let pairs = search::PAIRS.iter().map(|(name, join)| (*name, Action::Combine(*join)));
        let powers = search::POWERS.iter().map(|(name, power)| (*name, Action::Power(*power)));
        for (name, action) in rewrites.chain(sums).chain(products).chain(pairs).chain(powers).chain(proofs) {
            let takes = match action {
                Action::Add(_) | Action::Multiply(_) => vec![class.clone(), parts.clone(), value.clone(), value.clone()],
                Action::Combine(_) => vec![class.clone(), value.clone(), value.clone()],
                Action::Power(_) => vec![class.clone(), value.clone(), rational.clone()],
                Action::Rewrite(_) | Action::Prove(_) => vec![class.clone(), value.clone()],
            };
            graph.add_write_primitive(RustRule { name, action, takes, known: Arc::default(), proved: Arc::default() }, None);
        }
        graph.add_pure_primitive(Define, None);
        graph.parse_and_run_program(None, RULES)?;
        Ok(())
    }

    /// Finds out which of these are zero.
    pub(crate) fn ask(&mut self, goals: Vec<Expr>) -> Vec<bool> {
        self.goals = goals;
        let ran = if self.failed { Ok(()) } else { self.run() };
        self.check(ran);
        let zero = self.graph.update(|mut graph| {
            let nodes = read_nodes(&graph)?;
            let zeros: HashSet<Value> = nodes.iter().filter(|(_, node)| is_nought(node)).map(|(class, _)| *class).collect();
            self.goals.iter().map(|x| Ok(zeros.contains(&insert_any(&mut graph, x)?))).collect::<Result<Vec<bool>, _>>()
        });
        let count = self.goals.len();
        self.goals.clear();
        self.check(zero).unwrap_or_else(|| vec![false; count])
    }

    /// The ways found to write the whole that are worth a look. Nothing in it can be left
    /// that might be undefined.
    pub(crate) fn forms(&mut self) -> Vec<Expr> {
        let found = if self.failed { Ok(vec![]) } else { self.find_forms() };
        self.check(found).unwrap_or_default()
    }

    fn find_forms(&mut self) -> Result<Vec<Expr>, egglog::Error> {
        // More can be built on now that everything has been settled.
        self.done.started.clear();
        self.done.started_whole = None;
        self.run()?;
        self.graph.update(|mut graph| {
            // Looked up again because joining classes can change which value stands for them.
            let root = insert_any(&mut graph, &self.whole)?;
            Ok(choose(root, &read_nodes(&graph)?))
        })
    }

    /// Applies the rules until the goals are settled, or if there aren't any until nothing
    /// simpler turns up.
    fn run(&mut self) -> Result<(), egglog::Error> {
        let mut goals = self.goals.clone();
        let asking = !goals.is_empty();
        // Something long can have parts that aren't settled yet, so it waits until they are.
        let whole = Some(&self.whole).filter(|x| !asking || is_searchable(x));
        // Done separately because what is added can't be read until afterwards.
        self.graph.update(|mut graph| {
            if let Some(whole) = whole {
                insert_any(&mut graph, whole)?;
            }
            goals.iter().try_for_each(|x| insert_any(&mut graph, x).map(|_| ()))
        })?;
        let (mut best, mut since_best) = (u64::MAX, 0);
        for step in 0..MAX_STEPS {
            let rules = if step == 0 && !asking { "first" } else { "forms" };
            let status = self.graph.update(|mut graph| prepare(&mut graph, whole, &mut goals, &mut self.done))?;
            if asking && goals.is_empty() {
                break;
            }
            since_best = if status.least < best { 0 } else { since_best + 1 };
            best = best.min(status.least);
            if status.size > MAX_NODES || since_best >= PATIENCE {
                break;
            }
            self.graph.step_rules("values")?;
            if !self.graph.step_rules(rules)?.updated && rules == "forms" {
                break;
            }
        }
        Ok(())
    }
}

fn is_nought(node: &Node) -> bool {
    matches!(node, Node::Num(q) if *q == Q::default())
}

/// As `insert`, but in one piece if it is long.
fn insert_any<'a, 'db: 'a>(graph: &mut impl Write<'a, 'db>, x: &Expr) -> Result<Value, egglog::Error> {
    match canon_direct(x) {
        Ok(value) if !is_searchable(x) => insert_value(graph, &value),
        _ => insert(graph, x),
    }
}

/// Gets the graph ready for the next step: fills in what the rules look up, and stops them
/// from building on anything that only appears in long ways of writing what is being worked
/// on. Goals that turned out to be zero are removed.
fn prepare(
    graph: &mut FullState,
    whole: Option<&Expr>,
    goals: &mut Vec<Expr>,
    done: &mut Progress,
) -> Result<Status, egglog::Error> {
    let mut roots = vec![];
    if let Some(whole) = whole {
        roots.push(insert_any(graph, whole)?);
    }
    let top = roots.first().copied();
    let asked = goals.iter().map(|x| insert_any(graph, x)).collect::<Result<Vec<_>, _>>()?;
    let nodes = read_nodes(graph)?;
    let cheapest = Cheapest::new(&nodes);
    let is_zero = |x: &Value| cheapest.numbers.get(x).is_some_and(|q| **q == Q::default());
    let mut left = asked.iter().map(|x| !is_zero(x));
    goals.retain(|_| left.next().expect("one for each"));

    // What would settle a goal is a goal too, and so on.
    let mut open: Vec<Value> = asked.into_iter().filter(|x| !is_zero(x)).collect();
    if !open.is_empty() {
        let mut reasons: Vec<(Value, Value)> = vec![];
        graph.constructor_enodes("ZeroIf", |row| reasons.push((row.children[0], row.children[1])))?;
        graph.constructor_enodes("SameIf", |row| reasons.push((row.children[0], row.children[2])))?;
        reasons.sort();
        let mut i = 0;
        while let Some(goal) = open.get(i).copied() {
            let parts = worth_keeping(goal, &nodes, &cheapest, cheapest.costs[&goal]);
            let inside: HashSet<Value> = parts.into_iter().map(|i| nodes[i].0).collect();
            for (x, reason) in &reasons {
                if inside.contains(x) && !is_zero(reason) && !open.contains(reason) {
                    open.push(*reason);
                }
            }
            i += 1;
        }
    }
    let asking = !open.is_empty();
    for x in &open {
        graph.add("Goal", (*x,))?;
    }
    roots.extend(&open);
    roots.dedup();

    let (mut keep, mut least, mut first) = (HashSet::new(), 0, false);
    for root in roots {
        least += cheapest.costs[&root];
        // What was there to begin with gets a try, and then its standard form does.
        let cost = cheapest.costs[&root];
        let (steps, before) = if Some(root) == top {
            done.started_whole.get_or_insert((0, cost))
        } else {
            done.started.entry(root).or_insert((0, cost))
        };
        *steps += 1;
        // If that is far simpler then there is nothing more to get from how it was written.
        let new = *steps <= if asking || cost * 4 <= *before { 1 } else { FREE_STEPS };
        first |= new;
        let limit = if new { u64::MAX } else { cheapest.costs[&root] + SLACK };
        keep.extend(worth_keeping(root, &nodes, &cheapest, limit));
    }
    let mut kept: Vec<&Member> = vec![];
    for (i, member) in nodes.iter().enumerate() {
        if keep.contains(&i) {
            kept.push(member);
            continue;
        }
        // They are hidden rather than removed, or the rules would only find them again.
        match member {
            (_, Node::Add(xs, _)) => graph.subsume("Add", (*xs,))?,
            (_, Node::Mul(xs, _)) => graph.subsume("Mul", (*xs,))?,
            (class, Node::PowQ(x, q)) if cheapest.numbers.contains_key(class) => {
                let q = graph.base_to_value(EggQ::new(q.clone()));
                graph.subsume("PowQ", (*x, q))?;
            }
            _ => {}
        }
    }
    let doubtful = find_signs(graph, &nodes, &kept, &cheapest, done)?;
    if !open.is_empty() {
        compare_inputs(graph, &kept, &cheapest, done)?;
    }
    for (class, node) in &kept {
        if let Node::Add(all, xs) | Node::Mul(all, xs) = node {
            for x in xs {
                graph.add("Part", (*all, *x))?;
            }
        }
        if node.parts().iter().any(|x| cheapest.contains_any(x, &doubtful)) {
            // There is no use in working this out until what it depends on is settled.
            continue;
        }
        let x = cheapest.write(node).arranged();
        let fits = is_searchable(&x) || matches!(node, Node::Long(_));
        // Dividing by something that might be zero would take a long time to fail.
        let work_out = |x: &Expr| numeric::real(x, MATCHING_BITS).and_then(|_| canon_direct(x).ok());
        if fits && let Some(value) = done.values.entry(x).or_insert_with_key(work_out) {
            let value = graph.base_to_value(Standard(value.clone()));
            if doubtful.contains(class) {
                graph.add("Doubtful", (*class, value))?;
                continue;
            }
            graph.add("Value", (*class, value))?;
            if first || std::ptr::eq(node, cheapest.nodes[class]) {
                graph.add("Simplest", (*class, value))?;
            }
        }
    }
    Ok(Status { size: kept.len(), least })
}

/// Asks whether the inputs of functions are equal where digits can't tell them apart, as
/// equal inputs give equal results.
fn compare_inputs(
    graph: &mut FullState,
    kept: &[&Member],
    cheapest: &Cheapest,
    done: &mut Progress,
) -> Result<(), egglog::Error> {
    let mut inputs: Vec<Value> = vec![];
    for (_, node) in kept {
        match node {
            Node::Call(_, x) | Node::PowQ(x, _) => inputs.push(*x),
            Node::Pow(x, y) => inputs.extend([*x, *y]),
            _ => {}
        }
    }
    inputs.sort_by_key(|x| cheapest.ranks[x]);
    inputs.dedup();
    let digits = |x: &Value| {
        let x = cheapest.write(cheapest.nodes[x]);
        numeric::sign_within(&x, MATCHING_BITS).filter(|s| *s != 0)?;
        numeric::enclose(&x, MATCHING_BITS)
    };
    let inputs: Vec<(Value, Ball)> = inputs.iter().filter_map(|x| Some((*x, digits(x)?))).take(MAX_COMPARED).collect();
    for (i, (x, a)) in inputs.iter().enumerate() {
        for (y, b) in &inputs[..i] {
            let Some(sign) = touches(a, b) else { continue };
            if !done.compared.insert((*x, *y)) {
                continue;
            }
            let minus_one = insert(graph, &Expr::int(-1))?;
            let opposite = insert_parts(graph, "Mul", [minus_one, *y])?;
            let (same, other) = if sign == 1 { (*y, opposite) } else { (opposite, *y) };
            let gap = insert_parts(graph, "Add", [*x, other])?;
            graph.add("SameIf", (*x, same, gap))?;
        }
    }
    Ok(())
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
            let found = Search::new(&x).forms();
            assert!(found.iter().any(|y| y.arranged() == x.arranged()), "{x}: {found:?}");
        }
    }
}
