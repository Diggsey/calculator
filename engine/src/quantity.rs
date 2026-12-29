//! Numbers with units, and which of them can be combined.
//!
//! The magnitude is always in SI base units, so arithmetic is the same whatever units were
//! typed. The unit is only how to show it. Nothing below this layer knows about units.

use crate::canon::canon;
use crate::expr::{Expr, Q, int};
use crate::units::{Dimension, Unit};
use crate::{Error, functions};

type Res<T> = Result<T, Error>;

#[derive(Clone, Debug)]
pub struct Quantity {
    pub(crate) value: Expr,
    dimension: Dimension,
    /// What it is said to measure, where its dimension leaves that open. A product or
    /// quotient could be of any kind, so it has none.
    kind: Option<&'static str>,
    pub(crate) unit: Unit,
}

impl From<Expr> for Quantity {
    fn from(value: Expr) -> Quantity {
        Quantity { value, dimension: Dimension::none(), kind: None, unit: Unit::none() }
    }
}

fn error<T>(message: String) -> Res<T> {
    Err(Error::Units(message))
}

/// Multiplies by a scale, leaving out a factor of 1.
fn scaled(x: Expr, scale: Expr) -> Expr {
    if scale == Expr::int(1) { x } else { Expr::Mul(vec![x, scale]) }
}

impl Quantity {
    /// `number` of `unit`.
    pub(crate) fn new(number: Expr, unit: Unit) -> Quantity {
        let value = scaled(number, unit.scale());
        Quantity { value, dimension: unit.dimension(), kind: unit.kind(), unit }
    }

    pub fn is_plain(&self) -> bool {
        self.dimension.is_none()
    }

    /// How many of `unit` this is.
    pub(crate) fn number(&self, unit: &Unit) -> Expr {
        match unit.scale() {
            Expr::Num(q) => scaled(self.value.clone(), Expr::Num(q.recip())),
            scale => scaled(self.value.clone(), scale.powq(int(-1))),
        }
    }

    /// This, with its magnitude written as `o` has it.
    pub(crate) fn holding(mut self, o: Quantity) -> Quantity {
        self.value = o.value;
        self
    }

    /// For messages, such as "a length (km)".
    fn describe(&self) -> String {
        if self.is_plain() {
            return "a plain number".into();
        }
        let unit = self.unit.to_string();
        match self.kind.or(self.dimension.name()) {
            Some(name) => format!("{name} ({unit})"),
            None => format!("a quantity in {unit}"),
        }
    }

    /// A plain number, or an error saying what needs one.
    pub(crate) fn plain(&self, what: &str) -> Res<&Expr> {
        if self.is_plain() { Ok(&self.value) } else { error(format!("{what}, not {}", self.describe())) }
    }

    /// Checks that these can be added, or compared.
    fn matches(&self, o: &Quantity, action: &str) -> Res<()> {
        let kinds_differ = self.kind.is_some() && o.kind.is_some() && self.kind != o.kind;
        if self.dimension != o.dimension || kinds_differ {
            return error(format!("can't {action} {} and {}", self.describe(), o.describe()));
        }
        Ok(())
    }

    /// The common type of quantities that are being added or compared, holding `value`.
    pub(crate) fn alike(xs: &[Quantity], action: &str, value: Expr) -> Res<Quantity> {
        let mut out = xs[0].clone();
        for x in &xs[1..] {
            out.matches(x, action)?;
            out.kind = out.kind.or(x.kind);
        }
        out.value = value;
        Ok(out)
    }

    pub(crate) fn sum(mut xs: Vec<Quantity>) -> Res<Quantity> {
        if xs.len() == 1 {
            return Ok(xs.remove(0));
        }
        let total = Expr::Add(xs.iter().map(|x| x.value.clone()).collect());
        Quantity::alike(&xs, "add", total)
    }

    pub(crate) fn product(mut xs: Vec<Quantity>) -> Quantity {
        if xs.len() == 1 {
            return xs.remove(0);
        }
        let value = Expr::Mul(xs.iter().map(|x| x.value.clone()).collect());
        let mut with_units = xs.into_iter().filter(|x| !x.is_plain());
        let Some(mut out) = with_units.next() else { return value.into() };
        for x in with_units {
            out.dimension = out.dimension.times(&x.dimension);
            out.unit = out.unit.times(&x.unit);
            out.kind = None;
        }
        out.value = value;
        out
    }

    pub(crate) fn negated(mut self) -> Quantity {
        self.value = self.value.negated();
        self
    }

    pub(crate) fn inverse(self) -> Quantity {
        self.powq(&int(-1))
    }

    fn powq(self, k: &Q) -> Quantity {
        Quantity {
            value: self.value.powq(k.clone()),
            dimension: self.dimension.power(k),
            kind: self.kind.filter(|_| *k == int(1)),
            // Joining it to nothing gives fractional powers a chance to be tidied.
            unit: self.unit.power(k).times(&Unit::none()),
        }
    }

    pub(crate) fn power(self, exponent: &Quantity) -> Res<Quantity> {
        let k = exponent.plain("a power has to be a plain number")?;
        if self.is_plain() {
            return Ok(self.value.pow(k.clone()).into());
        }
        match canon(k)?.as_num() {
            Some(k) => Ok(self.powq(&k)),
            None => error(format!("{} can only be raised to a fraction or whole number", self.describe())),
        }
    }

    /// a − b·⌊a/b⌋
    pub(crate) fn remainder(self, by: Quantity) -> Res<Quantity> {
        let value = functions::remainder(&self.value, &by.value)?;
        Quantity::alike(&[self, by], "find a remainder of", value)
    }

    pub(crate) fn to(mut self, unit: Unit) -> Res<Quantity> {
        if self.dimension != unit.dimension() {
            let target = Quantity::new(Expr::int(1), unit);
            return error(format!("can't convert {} to {}", self.describe(), target.describe()));
        }
        self.kind = unit.kind();
        self.unit = unit;
        Ok(self)
    }
}
