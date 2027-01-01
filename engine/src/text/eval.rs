//! Works out what the text of a calculation comes to, as an exact quantity.

use crate::Error;
use crate::exact::decide::{canon, number};
use crate::exact::expr::{Expr, int, ratio};
use crate::quantity::Quantity;
use crate::quantity::functions;
use crate::quantity::units::{self, BEFORE, Unit};
use crate::syntax::{Join, Syntax, UnitSyntax};
use crate::text::lexer;
use crate::text::parser;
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
    if !parser::is_name(name) {
        return Err(Error::Parse("only a name can go before '='".into()));
    }
    reserved(name).map_or(Ok(()), |reason| Err(Error::Parse(reason)))
}

/// Reads a unit as it is displayed. Nothing at all is the unit of a plain number.
pub(crate) fn unit(text: &str) -> Result<Unit, Error> {
    match parser::unit(text)? {
        Some(x) => unit_of(&x, &Vars::new())?.check(),
        None => Ok(Unit::none()),
    }
}

/// Reads back what `Quantity::saved` writes.
pub(crate) fn restored([number, unit_text, kind]: [&str; 3]) -> Result<Quantity, Error> {
    // An angle in the number is only its size, whatever that is a number of.
    let number = quantity(number, &Vars::new())?.value;
    canon(&number)?;
    Ok(Quantity::new(number, unit(unit_text)?).possible()?.of_kind(kind))
}

pub(crate) fn quantity(text: &str, vars: &Vars) -> Result<Quantity, Error> {
    let tree = parser::read(text).map_err(|e| match &e {
        // There's no use in saying where to put a name that doesn't mean anything.
        Error::Unclear(name) if parser::is_name(name) && functions::function(name).is_none() && Unit::named(name).is_none() => {
            named(name, vars).err().unwrap_or(e)
        }
        _ => e,
    })?;
    value(&tree, vars)
}

fn percent() -> Unit {
    Unit::named("%").expect("% is in the table")
}

fn value(node: &Syntax, vars: &Vars) -> Result<Quantity, Error> {
    Ok(match node {
        Syntax::Number(n) => Expr::Num(lexer::number(n)?).into(),
        Syntax::Mixed(whole, top, bottom) => {
            Expr::Num(lexer::number(whole)? + lexer::number(top)? / lexer::number(bottom)?).into()
        }
        Syntax::Name(name) => named(name, vars)?,
        Syntax::Call(name, arguments) => {
            let f = functions::function(name).expect("only functions are read as calls");
            let arguments = arguments.iter().map(|x| value(x, vars)).collect::<Result<Vec<_>, _>>()?;
            f.apply(&arguments)?
        }
        Syntax::Brackets(x) => value(x, vars)?,
        Syntax::Bars(x) => functions::function("abs").expect("abs is in the table").apply(&[value(x, vars)?])?,
        Syntax::Root(sign, x) => value(x, vars)?.power(&Expr::Num(ratio(1, *sign as i64 + 2)).into())?,
        Syntax::Factorial(x) => functions::factorial(value(x, vars)?.plain("factorials need a whole number")?)?.into(),
        Syntax::Percent(x) => value(x, vars)?.measured_in(percent())?,
        Syntax::Power(x, n) => value(x, vars)?.power(&value(n, vars)?)?,
        Syntax::Raised(x, n) => value(x, vars)?.power(&Expr::int(*n).into())?,
        Syntax::Negative(signs, x) if signs % 2 == 1 => value(x, vars)?.negated()?,
        Syntax::Negative(_, x) => value(x, vars)?,
        Syntax::Unit(unit) => Quantity::new(Expr::int(1), unit_of(unit, vars)?.check()?),
        Syntax::Measured(x, unit) => value(x, vars)?.measured_in(unit_of(unit, vars)?.check()?)?,
        Syntax::Before(n) => {
            let unit = Unit::named(BEFORE).expect("it is in the table");
            Quantity::from(Expr::Num(lexer::number(n)?)).measured_in(unit)?
        }
        Syntax::Product(first, rest) => {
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
        Syntax::Sum(terms) => {
            let terms = terms.iter().map(|(minus, x)| Ok((value(x, vars)?, *minus)));
            Quantity::sum(terms.collect::<Result<_, Error>>()?)?
        }
        Syntax::Convert(x, targets) => {
            let mut x = value(x, vars)?;
            for target in targets {
                x = x.to(unit_of(&target.unit, vars)?.check()?)?;
            }
            x
        }
        Syntax::Repeating(..) | Syntax::About(_) | Syntax::Words(_) => {
            return Err(Error::Parse("this is how an answer is shown, and not a calculation".into()));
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
        None => match crate::quantity::units::varieties(name) {
            units if units.is_empty() => Err(Error::Parse(format!("unknown name '{name}'"))),
            units => Err(Error::Parse(format!("there is more than one '{name}': use {}", units.join(" or ")))),
        },
    }
}

fn unit_of(node: &UnitSyntax, vars: &Vars) -> Result<Unit, Error> {
    let reasonable = |unit: Unit| if unit.is_reasonable() { Ok(unit) } else { Err(Error::TooLarge) };
    match node {
        UnitSyntax::Named(name) => Ok(Unit::named(name).expect("only units are read as units")),
        UnitSyntax::Brackets(x) => unit_of(x, vars),
        UnitSyntax::Raised(x, n) => reasonable(unit_of(x, vars)?.power(&int(*n))),
        UnitSyntax::Power(x, n) => {
            let n = value(n, vars)?;
            match number(n.plain("a power has to be a plain number")?)? {
                Some(n) => reasonable(unit_of(x, vars)?.power(&n)),
                None => Err(Error::Units("a unit can only be raised to a fraction or whole number".into())),
            }
        }
        UnitSyntax::Product(parts) => parts.iter().try_fold(Unit::none(), |out, (divide, x)| {
            let x = unit_of(x, vars)?;
            Ok(out.with(if *divide { x.power(&int(-1)) } else { x }))
        }),
    }
}
