//! The layout of a calculation or an answer: what goes over what, and what is raised. It is
//! made from the same tree that is worked out, so whatever is drawn shows how the calculator
//! understands it.

use crate::quantity::functions::{self, Drawn};
use crate::quantity::units::BEFORE;
use crate::syntax::{Join, Syntax, UnitSyntax};
use crate::text::parser;

/// Something to draw. Brackets that the layout makes unnecessary have been left out.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Layout {
    /// Written as it is.
    Text(String),
    /// Side by side.
    Row(Vec<Layout>),
    /// One thing over another.
    Fraction(Box<Layout>, Box<Layout>),
    /// A base, and what is raised.
    Power(Box<Layout>, Box<Layout>),
    /// The degree, unless it is a square root, and what is inside.
    Root(Option<Box<Layout>>, Box<Layout>),
    /// Inside round brackets.
    Brackets(Box<Layout>),
    /// The size of something, between upright lines.
    Bars(Box<Layout>),
}

fn text(s: &str) -> Layout {
    Layout::Text(s.into())
}

fn row(parts: Vec<Layout>) -> Layout {
    let mut out = vec![];
    for part in parts {
        match part {
            Layout::Row(xs) => out.extend(xs),
            x => out.push(x),
        }
    }
    if out.len() == 1 { out.remove(0) } else { Layout::Row(out) }
}

fn over(top: Layout, bottom: Layout) -> Layout {
    Layout::Fraction(Box::new(top.bare()), Box::new(bottom.bare()))
}

fn power(base: Layout, exponent: Layout) -> Layout {
    // A power of a power needs to show which was first.
    let base = if matches!(base, Layout::Power(..)) { Layout::Brackets(Box::new(base)) } else { base };
    Layout::Power(Box::new(base), Box::new(exponent.bare()))
}

fn minus(count: usize) -> Layout {
    Layout::Text("−".repeat(count))
}

fn whole(n: i64) -> Layout {
    Layout::Text(n.to_string().replace('-', "−"))
}

impl Layout {
    /// Reads a calculation, an answer, or part of one. Anything that isn't understood comes
    /// back as it was.
    pub fn read(from: &str) -> Layout {
        let Ok(line) = parser::line(from) else { return text(from) };
        let mut parts: Vec<Layout> = line.name.iter().map(|name| Layout::Text(format!("{name} = "))).collect();
        parts.push(layout(&line.value));
        row(parts)
    }

    /// Without brackets around all of it, for where the layout does their job.
    fn bare(self) -> Layout {
        match self {
            Layout::Brackets(x) => *x,
            x => x,
        }
    }

    fn ends_with_digit(&self) -> bool {
        match self {
            Layout::Text(t) => t.ends_with(|c: char| c.is_ascii_digit()),
            Layout::Row(xs) => xs.last().is_some_and(Layout::ends_with_digit),
            _ => false,
        }
    }
}

pub(crate) fn layout(node: &Syntax) -> Layout {
    let boxed = |x: &Syntax| Box::new(layout(x));
    match node {
        Syntax::Number(n) => text(n),
        // The fraction goes straight after the whole part.
        Syntax::Mixed(whole, top, bottom) => Layout::Row(vec![text(whole), over(text(top), text(bottom))]),
        // Such as π for pi.
        Syntax::Name(name) => text(functions::constant(name).map_or(name, |c| c.aliases.first().unwrap_or(&c.name))),
        Syntax::Call(name, arguments) => call(name, arguments),
        Syntax::Repeating(start, cycle) => Layout::Row(vec![text(start), Layout::Brackets(Box::new(text(cycle)))]),
        Syntax::About(x) => row(vec![text("≈ "), layout(x)]),
        Syntax::Words(words) => text(words),
        Syntax::Brackets(x) => Layout::Brackets(boxed(x)),
        Syntax::Bars(x) => Layout::Bars(boxed(x)),
        Syntax::Root(sign, x) => {
            let degree = (*sign > 0).then(|| Box::new(whole(*sign as i64 + 2)));
            Layout::Root(degree, Box::new(layout(x).bare()))
        }
        Syntax::Factorial(x) => row(vec![layout(x), text("!")]),
        Syntax::Percent(x) => row(vec![layout(x), text("%")]),
        Syntax::Power(x, n) => power(layout(x), layout(n)),
        Syntax::Raised(x, n) => power(layout(x), whole(*n)),
        Syntax::Negative(signs, x) => row(vec![minus(*signs), layout(x)]),
        Syntax::Unit(unit) => unit_layout(unit),
        Syntax::Measured(x, unit) => measured(x, unit, true),
        Syntax::Before(n) => Layout::Text(format!("{BEFORE} {n}")),
        Syntax::Product(first, rest) => product(first, rest),
        Syntax::Sum(terms) => {
            let term = |(i, (minus, x)): (usize, &(bool, Syntax))| {
                let sign = if *minus { " − " } else { " + " };
                let sign = (i > 0).then(|| text(sign));
                sign.into_iter().chain([layout(x)])
            };
            row(terms.iter().enumerate().flat_map(term).collect())
        }
        Syntax::Convert(x, targets) => {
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
fn measured(x: &Syntax, unit: &UnitSyntax, first: bool) -> Layout {
    let mut number = layout(x);
    // The line of a fraction shows where it ends. After another number, though, it would look
    // like a mixed number.
    if first && matches!(&number, Layout::Brackets(inside) if matches!(**inside, Layout::Fraction(..))) {
        number = number.bare();
    }
    // An answer such as 2 /s, which is typed as a division.
    if let UnitSyntax::Product(parts) = unit
        && let [(true, x)] = &parts[..]
    {
        return over(number, unit_layout(x));
    }
    let attached = unit.is_attached();
    let unit = unit_layout(unit);
    row(if attached { vec![number, unit] } else { vec![number, text(" "), unit] })
}

fn product(first: &Syntax, rest: &[(Join, Syntax)]) -> Layout {
    // The sign of a fraction goes beside it and not on top.
    let (sign, first) = match first {
        Syntax::Negative(signs, x) => (Some(minus(*signs)), &**x),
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
                let brackets = matches!(x, Syntax::Brackets(_))
                    || matches!(x, Syntax::Measured(x, _) | Syntax::Power(x, _) | Syntax::Raised(x, _) if matches!(**x, Syntax::Brackets(_)));
                if brackets || parts.last().is_some_and(Layout::ends_with_digit) { "" } else { " " }
            }
        };
        if !sign.is_empty() {
            parts.push(text(sign));
        }
        parts.push(match x {
            Syntax::Measured(x, unit) => measured(x, unit, false),
            x => layout(x),
        });
    }
    row(sign.into_iter().chain(parts).collect())
}

fn call(name: &str, arguments: &[Syntax]) -> Layout {
    let boxed = |i: usize| Box::new(layout(&arguments[i]));
    let drawn = functions::function(name).map_or(Drawn::Call, |f| f.drawn);
    match (drawn, arguments.len()) {
        (Drawn::Root(None), 1) => Layout::Root(None, boxed(0)),
        (Drawn::Root(Some(n)), 1) => Layout::Root(Some(Box::new(text(n))), boxed(0)),
        (Drawn::NthRoot, 2) => Layout::Root(Some(boxed(1)), boxed(0)),
        (Drawn::Bars, 1) => Layout::Bars(boxed(0)),
        _ => {
            let mut inside = vec![];
            for x in arguments {
                if !inside.is_empty() {
                    inside.push(text(", "));
                }
                inside.push(layout(x));
            }
            row(vec![text(name), Layout::Brackets(Box::new(row(inside)))])
        }
    }
}

fn unit_layout(node: &UnitSyntax) -> Layout {
    match node {
        UnitSyntax::Named(name) => text(name),
        UnitSyntax::Brackets(x) => Layout::Brackets(Box::new(unit_layout(x))),
        UnitSyntax::Power(x, n) => power(unit_layout(x), layout(n)),
        UnitSyntax::Raised(x, n) => power(unit_layout(x), whole(*n)),
        UnitSyntax::Product(parts) => {
            let part = |(i, (divide, x)): (usize, &(bool, UnitSyntax))| {
                let sign = if *divide { Some("/") } else { (i > 0).then_some("·") };
                sign.map(text).into_iter().chain([unit_layout(x)])
            };
            row(parts.iter().enumerate().flat_map(part).collect())
        }
    }
}
