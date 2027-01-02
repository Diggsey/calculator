//! What a calculation comes to, in each unit and form it can be shown in.

use crate::display::forms::{self, Found};
use crate::display::views::{self, Form, View};
use crate::exact::canon::Canon;
use crate::exact::decide;
use crate::exact::expr::Expr;
use crate::quantity::Quantity;
use crate::quantity::units::{self, Unit};
use crate::text::eval::{self, Vars};
use crate::{DEFAULT_DIGITS, Error, MAX_DIGITS};
use std::sync::OnceLock;

/// The exact forms of the number of some unit.
#[derive(Clone, Debug)]
struct Shown {
    value: Canon,
    exact: Vec<(Form, Expr)>,
}

impl Shown {
    fn new(x: &Expr) -> Result<Shown, Error> {
        let (value, search) = decide::solve(x)?;
        Ok(match forms::exact(x, &value, search)? {
            Found::Listed(exact) => Shown { value, exact },
            Found::Number(q) => Shown { value: Canon::num(q.clone()), exact: vec![(Form::Simplest, Expr::Num(q))] },
        })
    }
}

/// An evaluated expression. How it is written and which unit it is in are separate choices.
#[derive(Clone, Debug)]
pub struct Answer {
    quantity: Quantity,
    /// Each unit it can be shown in, with its forms once they have been asked for.
    units: Vec<(Unit, OnceLock<Shown>)>,
}

impl Answer {
    fn forms(&self, unit: usize) -> Result<&Shown, Error> {
        let (_, forms) = self.units.get(unit).ok_or_else(|| Error::Units("there is no such unit to show".into()))?;
        if let Some(forms) = forms.get() {
            return Ok(forms);
        }
        // The others start from the simplest form in the best unit, which took a search to find.
        let from = if unit == 0 { self.quantity.clone() } else { self.quantity(0)? };
        let (unit, forms) = &self.units[unit];
        let new = Shown::new(&from.to(unit.clone())?.number(unit))?;
        Ok(forms.get_or_init(|| new))
    }

    /// The units this can be shown in, best first. A plain number has one, which is empty.
    pub fn units(&self) -> impl ExactSizeIterator<Item = &Unit> {
        self.units.iter().map(|(u, _)| u)
    }

    /// The units this can be converted to, as they are typed.
    pub fn conversions(&self) -> Vec<String> {
        let plain = self.units().all(Unit::is_none);
        let fractions = plain.then_some(units::FRACTIONS).into_iter().flatten().map(|u| u.to_string());
        self.units().filter(|u| !u.is_none()).map(ToString::to_string).chain(fractions).collect()
    }

    /// The simplest exact form, in the best unit.
    pub fn simplest(&self) -> String {
        self.views(DEFAULT_DIGITS).swap_remove(0).text
    }

    /// Every view in the best unit, in cycle order. The decimal comes last, unless it is short
    /// enough to be the simplest.
    pub fn views(&self, digits: usize) -> Vec<View> {
        self.views_in(0, digits).expect("the best unit was tried first")
    }

    /// As `views`, for any of `units` by its position. Fails if there is no such unit or this
    /// can't be shown in it. There are never more digits than `MAX_DIGITS`.
    pub fn views_in(&self, unit: usize, digits: usize) -> Result<Vec<View>, Error> {
        let forms = self.forms(unit)?;
        Ok(views::list(&forms.value, &forms.exact, &self.units[unit].0, digits.clamp(1, MAX_DIGITS)))
    }

    /// The value as shown in one of `units`, for use in later calculations.
    pub fn quantity(&self, unit: usize) -> Result<Quantity, Error> {
        let simplest = self.forms(unit)?.exact[0].1.clone();
        let out = Quantity::new(simplest, self.units[unit].0.clone());
        // Unless the unit has been changed, it is still of the kind it was.
        Ok(if unit == 0 { self.quantity.clone().holding(out) } else { out })
    }
}

/// Works out a calculation, which can use the values in `vars` by name.
pub fn evaluate(text: &str, vars: &Vars) -> Result<Answer, Error> {
    let quantity = eval::quantity(text, vars)?;
    let units = quantity.unit.alternatives().into_iter().map(|u| (u, OnceLock::new())).collect();
    let answer = Answer { quantity, units };
    answer.forms(0)?;
    Ok(answer)
}
