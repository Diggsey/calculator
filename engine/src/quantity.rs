//! Numbers with units, and which of them can be combined.
//!
//! The magnitude is always in base units, so arithmetic is the same whatever units were
//! typed. The unit is only how to show it. Nothing below this layer knows about units.

use crate::canon::canon;
use crate::expr::{Expr, Q, int, ratio};
use crate::units::{Dimension, FREQUENCY, Unit};
use crate::{Error, functions};
use num_traits::{One, Zero};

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

    /// Whether this has no dimension. It may still have a unit, such as %.
    pub fn is_plain(&self) -> bool {
        self.dimension.is_none()
    }

    /// A number in radians.
    pub(crate) fn angle(value: Expr) -> Quantity {
        let unit = Unit::named("rad").expect("rad is in the table");
        Quantity { value, dimension: unit.dimension(), kind: None, unit }
    }

    /// Gives a number a unit. Something that already has one is multiplied by it.
    pub(crate) fn measured_in(self, unit: Unit) -> Quantity {
        if self.is_plain() && self.unit.is_none() {
            return Quantity::new(self.value, unit);
        }
        Quantity::product(vec![self, Quantity::new(Expr::int(1), unit)])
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

    /// A plain number, or an error saying what needs one. An angle counts, in radians.
    pub(crate) fn plain(&self, what: &str) -> Res<&Expr> {
        if self.dimension.is_number() { Ok(&self.value) } else { error(format!("{what}, not {}", self.describe())) }
    }

    /// Checks that these can be added, or compared.
    fn matches(&self, o: &Quantity, action: &str) -> Res<()> {
        let kinds_differ = self.kind.is_some() && o.kind.is_some() && self.kind != o.kind;
        // Angles go with numbers, but in a larger unit radians matter: Hz isn't rad/s.
        let numbers = self.dimension.is_number() && o.dimension.is_number();
        if (self.dimension != o.dimension && !numbers) || kinds_differ {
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
            if out.dimension != x.dimension {
                // A number and an angle make an angle. Different powers make a number.
                let type_of = if out.is_plain() { x.clone() } else { out.clone() };
                let mixed = !out.is_plain() && !x.is_plain();
                out = if mixed { Expr::int(0).into() } else { type_of };
            }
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

    pub(crate) fn inverse(self) -> Res<Quantity> {
        self.powq(&int(-1))
    }

    fn powq(self, k: &Q) -> Res<Quantity> {
        let value = self.value.powq(k.clone());
        let dimension = self.dimension.power(k);
        // Joining it to nothing gives fractional powers a chance to be tidied.
        let unit = self.unit.power(k).times(&Unit::none());
        if dimension.is_none() || (dimension.is_number() && !dimension.angle().is_integer()) {
            return Ok(value.into());
        }
        if !unit.is_reasonable() {
            return Err(Error::TooLarge);
        }
        Ok(Quantity { value, dimension, kind: self.kind.filter(|_| *k == int(1)), unit })
    }

    pub(crate) fn power(self, exponent: &Quantity) -> Res<Quantity> {
        let k = exponent.plain("a power has to be a plain number")?;
        if self.is_plain() {
            return Ok(self.value.pow(k.clone()).into());
        }
        match canon(k)?.as_num() {
            Some(k) => self.powq(&k),
            None if self.dimension.is_number() => Ok(self.value.pow(k.clone()).into()),
            None => error(format!("{} can only be raised to a fraction or whole number", self.describe())),
        }
    }

    /// a − b·⌊a/b⌋
    pub(crate) fn remainder(self, by: Quantity) -> Res<Quantity> {
        let value = functions::remainder(&self.value, &by.value)?;
        Quantity::alike(&[self, by], "find a remainder of", value)
    }

    /// The same thing in another unit, which may be one for a different kind of thing.
    pub(crate) fn to(mut self, unit: Unit) -> Res<Quantity> {
        let target = unit.dimension();
        if self.dimension != target {
            let (from, to) = (self.dimension.angle(), target.angle());
            let turns = |kind: Option<&str>, angle: &Q| kind == Some(FREQUENCY) && *angle == int(1);
            let scale = if self.dimension.without_angle() != target.without_angle() {
                None
            } else if turns(self.kind, to) {
                Some(int(2)) // a cycle is a whole turn
            } else if turns(unit.kind(), from) {
                Some(ratio(1, 2))
            } else {
                // One radian is 1, so it can be put in or left out.
                let either = from.is_zero() || to.is_zero();
                (either && self.kind.is_none() && unit.kind().is_none()).then(Q::one)
            };
            let Some(scale) = scale else {
                let target = Quantity::new(Expr::int(1), unit);
                return error(format!("can't convert {} to {}", self.describe(), target.describe()));
            };
            if !scale.is_one() {
                let pi = Expr::Pi.powq(int(if scale == int(2) { 1 } else { -1 }));
                self.value = Expr::Mul(vec![self.value, Expr::Num(scale), pi]);
            }
            self.dimension = target;
        }
        self.kind = unit.kind();
        self.unit = unit;
        Ok(self)
    }
}
