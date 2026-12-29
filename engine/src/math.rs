//! The layout of a calculation or an answer: what goes over what, and what is raised. It is
//! made from the same tree that is worked out, so whatever is drawn shows how the calculator
//! understands it.

use crate::functions::{self, Drawn};
use crate::syntax::{self, BEFORE, Join, Node, UnitNode};

/// Something to draw. Brackets that the layout makes unnecessary have been left out.
#[derive(Clone, Debug, PartialEq)]
pub enum Math {
    /// Written as it is.
    Text(String),
    /// Side by side.
    Row(Vec<Math>),
    /// One thing over another.
    Fraction(Box<Math>, Box<Math>),
    /// A base, and what is raised.
    Power(Box<Math>, Box<Math>),
    /// The degree, unless it is a square root, and what is inside.
    Root(Option<Box<Math>>, Box<Math>),
    /// Inside round brackets.
    Brackets(Box<Math>),
    /// The size of something, between upright lines.
    Bars(Box<Math>),
}

fn text(s: &str) -> Math {
    Math::Text(s.into())
}

fn row(parts: Vec<Math>) -> Math {
    let mut out = vec![];
    for part in parts {
        match part {
            Math::Row(xs) => out.extend(xs),
            x => out.push(x),
        }
    }
    if out.len() == 1 { out.remove(0) } else { Math::Row(out) }
}

fn over(top: Math, bottom: Math) -> Math {
    Math::Fraction(Box::new(top.bare()), Box::new(bottom.bare()))
}

fn power(base: Math, exponent: Math) -> Math {
    // A power of a power needs to show which was first.
    let base = if matches!(base, Math::Power(..)) { Math::Brackets(Box::new(base)) } else { base };
    Math::Power(Box::new(base), Box::new(exponent.bare()))
}

fn minus(count: usize) -> Math {
    Math::Text("−".repeat(count))
}

fn whole(n: i64) -> Math {
    Math::Text(n.to_string().replace('-', "−"))
}

impl Math {
    /// Reads a calculation, an answer, or part of one. Anything that isn't understood comes
    /// back as it was.
    pub fn read(from: &str) -> Math {
        let Ok(line) = syntax::line(from) else { return text(from) };
        let mut parts: Vec<Math> = line.name.iter().map(|name| Math::Text(format!("{name} = "))).collect();
        if line.about {
            parts.push(text("≈ "));
        }
        parts.push(layout(&line.value));
        row(parts)
    }

    /// Without brackets around all of it, for where the layout does their job.
    fn bare(self) -> Math {
        match self {
            Math::Brackets(x) => *x,
            x => x,
        }
    }

    fn ends_with_digit(&self) -> bool {
        match self {
            Math::Text(t) => t.ends_with(|c: char| c.is_ascii_digit()),
            Math::Row(xs) => xs.last().is_some_and(Math::ends_with_digit),
            _ => false,
        }
    }
}

fn layout(node: &Node) -> Math {
    let boxed = |x: &Node| Box::new(layout(x));
    match node {
        Node::Number(n) => text(n),
        // The fraction goes straight after the whole part.
        Node::Mixed(whole, top, bottom) => Math::Row(vec![text(whole), over(text(top), text(bottom))]),
        // Such as π for pi.
        Node::Name(name) => text(functions::constant(name).map_or(name, |c| c.aliases.first().unwrap_or(&c.name))),
        Node::Call(f, name, arguments) => call(f, name, arguments),
        Node::Brackets(x) => Math::Brackets(boxed(x)),
        Node::Bars(x) => Math::Bars(boxed(x)),
        Node::Root(x) => Math::Root(None, Box::new(layout(x).bare())),
        Node::Factorial(x) => row(vec![layout(x), text("!")]),
        Node::Percent(x) => row(vec![layout(x), text("%")]),
        Node::Power(x, n) => power(layout(x), layout(n)),
        Node::Raised(x, n) => power(layout(x), whole(*n)),
        Node::Negative(signs, x) => row(vec![minus(*signs), layout(x)]),
        Node::Unit(unit) => unit_layout(unit),
        Node::Measured(x, unit) => measured(x, unit, true),
        Node::Before(n) => Math::Text(format!("{BEFORE} {n}")),
        Node::Product(first, rest) => product(first, rest),
        Node::Sum(terms) => {
            let term = |(i, (minus, x)): (usize, &(bool, Node))| {
                let sign = if *minus { " − " } else { " + " };
                let sign = (i > 0).then(|| text(sign));
                sign.into_iter().chain([layout(x)])
            };
            row(terms.iter().enumerate().flat_map(term).collect())
        }
        Node::Convert(x, targets) => {
            let mut parts = vec![layout(x)];
            for target in targets {
                parts.push(text(if target.one { " to 1" } else { " to " }));
                parts.push(unit_layout(&target.unit));
            }
            row(parts)
        }
    }
}

/// `first` is whether nothing is multiplied by this from the left.
fn measured(x: &Node, unit: &UnitNode, first: bool) -> Math {
    let mut number = layout(x);
    // The line of a fraction shows where it ends. After another number, though, it would look
    // like a mixed number.
    if first && matches!(&number, Math::Brackets(inside) if matches!(**inside, Math::Fraction(..))) {
        number = number.bare();
    }
    let unit = unit_layout(unit);
    let start = match &unit {
        Math::Row(xs) => &xs[0],
        x => x,
    };
    let attached = matches!(start, Math::Text(t) if t == "°" || t == "%");
    row(if attached { vec![number, unit] } else { vec![number, text(" "), unit] })
}

fn product(first: &Node, rest: &[(Join, Node)]) -> Math {
    // The sign of a fraction goes beside it and not on top.
    let (sign, first) = match first {
        Node::Negative(signs, x) => (Some(minus(*signs)), &**x),
        x => (None, x),
    };
    let mut parts = vec![layout(first)];
    for (join, x) in rest {
        let sign = match join {
            Join::Over => {
                parts = vec![over(row(parts), layout(x))];
                continue;
            }
            Join::Times('*') => " × ",
            Join::Times('·') => "·",
            Join::Times(_) => "×",
            Join::Mod => " mod ",
            Join::Beside => {
                let brackets = matches!(x, Node::Brackets(_))
                    || matches!(x, Node::Measured(x, _) | Node::Power(x, _) | Node::Raised(x, _) if matches!(**x, Node::Brackets(_)));
                if brackets || parts.last().is_some_and(Math::ends_with_digit) { "" } else { " " }
            }
        };
        parts.push(text(sign));
        parts.push(match x {
            Node::Measured(x, unit) => measured(x, unit, false),
            x => layout(x),
        });
    }
    parts.retain(|x| *x != text(""));
    row(sign.into_iter().chain(parts).collect())
}

fn call(f: &functions::Function, name: &str, arguments: &[Node]) -> Math {
    let boxed = |i: usize| Box::new(layout(&arguments[i]));
    match (f.drawn, arguments.len()) {
        (Drawn::Root(None), 1) => Math::Root(None, boxed(0)),
        (Drawn::Root(Some(n)), 1) => Math::Root(Some(Box::new(text(n))), boxed(0)),
        (Drawn::NthRoot, 2) => Math::Root(Some(boxed(1)), boxed(0)),
        (Drawn::Bars, 1) => Math::Bars(boxed(0)),
        _ => {
            let mut inside = vec![];
            for x in arguments {
                if !inside.is_empty() {
                    inside.push(text(", "));
                }
                inside.push(layout(x));
            }
            row(vec![text(name), Math::Brackets(Box::new(row(inside)))])
        }
    }
}

fn unit_layout(node: &UnitNode) -> Math {
    match node {
        UnitNode::Named(name) => text(name),
        UnitNode::Brackets(x) => Math::Brackets(Box::new(unit_layout(x))),
        UnitNode::Power(x, n) => power(unit_layout(x), layout(n)),
        UnitNode::Raised(x, n) => power(unit_layout(x), whole(*n)),
        UnitNode::Product(parts) => {
            let part = |(i, (divide, x)): (usize, &(bool, UnitNode))| {
                let sign = if *divide { Some("/") } else { (i > 0).then_some("·") };
                sign.map(text).into_iter().chain([unit_layout(x)])
            };
            row(parts.iter().enumerate().flat_map(part).collect())
        }
    }
}
