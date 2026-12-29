//! Works out what the text of a calculation comes to, as an exact quantity.

use crate::expr::{Expr, int, ratio};
use crate::quantity::Quantity;
use crate::syntax::{self, BEFORE, Join, Node, UnitNode};
use crate::units::{self, Unit};
use crate::{Error, functions};
use std::collections::BTreeMap;

/// Stored values by name.
pub type Vars = BTreeMap<String, Quantity>;

/// Why a name can't be assigned to, if it can't.
pub(crate) fn reserved(name: &str) -> Option<String> {
    if let Some(unit) = units::describe(name) {
        return Some(format!("'{name}' is a unit, the {unit}"));
    }
    let words = ["ans", "to", "mod"];
    let taken = functions::function(name).is_some() || functions::constant(name).is_some() || words.contains(&name);
    taken.then(|| format!("'{name}' is already taken"))
}

/// Whether a value can be stored under this name.
pub fn check_name(name: &str) -> Result<(), Error> {
    if !syntax::is_name(name) {
        return Err(Error::Parse("only a name can go before '='".into()));
    }
    reserved(name).map_or(Ok(()), |reason| Err(Error::Parse(reason)))
}

/// Reads a unit as it is displayed. Nothing at all is the unit of a plain number.
pub(crate) fn unit(text: &str) -> Result<Unit, Error> {
    match syntax::unit(text)? {
        Some(x) => unit_of(&x, &Vars::new())?.check(),
        None => Ok(Unit::none()),
    }
}

pub(crate) fn quantity(text: &str, vars: &Vars) -> Result<Quantity, Error> {
    let tree = syntax::read(text).map_err(|e| match &e {
        // There's no use in saying where to put a name that doesn't mean anything.
        Error::Unclear(name) if syntax::is_name(name) && functions::function(name).is_none() && Unit::named(name).is_none() => {
            named(name, vars).err().unwrap_or(e)
        }
        _ => e,
    })?;
    value(&tree, vars)
}

fn percent() -> Unit {
    Unit::named("%").expect("% is in the table")
}

fn value(node: &Node, vars: &Vars) -> Result<Quantity, Error> {
    Ok(match node {
        Node::Number(n) => Expr::Num(syntax::number(n)?).into(),
        Node::Mixed(whole, top, bottom) => {
            Expr::Num(syntax::number(whole)? + syntax::number(top)? / syntax::number(bottom)?).into()
        }
        Node::Name(name) => named(name, vars)?,
        Node::Call(f, _, arguments) => {
            let arguments = arguments.iter().map(|x| value(x, vars)).collect::<Result<Vec<_>, _>>()?;
            f.apply(&arguments)?
        }
        Node::Brackets(x) => value(x, vars)?,
        Node::Bars(x) => functions::function("abs").expect("abs is in the table").apply(&[value(x, vars)?])?,
        Node::Root(x) => value(x, vars)?.power(&Expr::Num(ratio(1, 2)).into())?,
        Node::Factorial(x) => functions::factorial(value(x, vars)?.plain("factorials need a whole number")?)?.into(),
        Node::Percent(x) => value(x, vars)?.measured_in(percent())?,
        Node::Power(x, n) => value(x, vars)?.power(&value(n, vars)?)?,
        Node::Raised(x, n) => value(x, vars)?.power(&Expr::int(*n).into())?,
        Node::Negative(signs, x) if signs % 2 == 1 => value(x, vars)?.negated()?,
        Node::Negative(_, x) => value(x, vars)?,
        Node::Unit(unit) => Quantity::new(Expr::int(1), unit_of(unit, vars)?.check()?),
        Node::Measured(x, unit) => value(x, vars)?.measured_in(unit_of(unit, vars)?.check()?)?,
        Node::Before(n) => {
            let unit = Unit::named(BEFORE).expect("it is in the table");
            Quantity::from(Expr::Num(syntax::number(n)?)).measured_in(unit)?
        }
        Node::Product(first, rest) => {
            let mut factors = vec![value(first, vars)?];
            for (join, x) in rest {
                let x = value(x, vars)?;
                match join {
                    Join::Times(_) | Join::Beside => factors.push(x),
                    Join::Over => factors.push(x.inverse()?),
                    Join::Mod => factors = vec![Quantity::product(factors)?.remainder(x)?],
                }
            }
            Quantity::product(factors)?
        }
        Node::Sum(terms) => {
            let terms = terms.iter().map(|(minus, x)| Ok((value(x, vars)?, *minus)));
            Quantity::sum(terms.collect::<Result<_, Error>>()?)?
        }
        Node::Convert(x, targets) => {
            let mut x = value(x, vars)?;
            for target in targets {
                x = x.to(unit_of(&target.unit, vars)?.check()?)?;
            }
            x
        }
    })
}

fn named(name: &str, vars: &Vars) -> Result<Quantity, Error> {
    if let Some(c) = functions::constant(name) {
        return Ok((c.value)().into());
    }
    match vars.get(name) {
        Some(x) => Ok(x.clone()),
        None if name == "ans" => Err(Error::Parse("there is no previous answer yet".into())),
        None => match crate::units::varieties(name) {
            units if units.is_empty() => Err(Error::Parse(format!("unknown name '{name}'"))),
            units => Err(Error::Parse(format!("there is more than one '{name}': use {}", units.join(" or ")))),
        },
    }
}

fn unit_of(node: &UnitNode, vars: &Vars) -> Result<Unit, Error> {
    let reasonable = |unit: Unit| if unit.is_reasonable() { Ok(unit) } else { Err(Error::TooLarge) };
    match node {
        UnitNode::Named(name) => Ok(Unit::named(name).expect("only units are read as units")),
        UnitNode::Brackets(x) => unit_of(x, vars),
        UnitNode::Raised(x, n) => reasonable(unit_of(x, vars)?.power(&int(*n))),
        UnitNode::Power(x, n) => {
            let n = value(n, vars)?;
            match crate::canon::canon(n.plain("a power has to be a plain number")?)?.as_num() {
                Some(n) => reasonable(unit_of(x, vars)?.power(&n)),
                None => Err(Error::Units("a unit can only be raised to a fraction or whole number".into())),
            }
        }
        UnitNode::Product(parts) => parts.iter().try_fold(Unit::none(), |out, (divide, x)| {
            let x = unit_of(x, vars)?;
            Ok(out.with(if *divide { x.power(&int(-1)) } else { x }))
        }),
    }
}
