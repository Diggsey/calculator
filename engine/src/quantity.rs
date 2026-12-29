//! Numbers with units, and which of them can be combined.
//!
//! The magnitude is always in base units, so arithmetic is the same whatever units were
//! typed. The unit is only how to show it. Nothing below this layer knows about units.
//!
//! A reading, such as 20 °C, is a place on a scale rather than an amount. It is held as its
//! distance from a start that all scales for the same thing share. In a sum, where that
//! start is has to cancel out, so one more reading must be added than taken away, giving
//! another reading, or as many, giving a difference.

use crate::canon::canon;
use crate::expr::{Expr, Func, Q, int, ratio};
use crate::units::{Dimension, FREQUENCY, Scale, Unit, ratio_logarithm};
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

/// e^(n·x)
fn exponential(n: i64, x: Expr) -> Expr {
    Expr::E.pow(Expr::Mul(vec![Expr::int(n), x]))
}

impl Quantity {
    /// `number` of `unit`.
    pub(crate) fn new(number: Expr, unit: Unit) -> Quantity {
        let number = match unit.start().filter(|s| !s.is_zero()) {
            Some(start) => Expr::Add(vec![number, Expr::Num(start)]),
            None => number,
        };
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
    pub(crate) fn measured_in(self, unit: Unit) -> Res<Quantity> {
        if self.is_plain() && self.unit.is_none() {
            return Ok(Quantity::new(self.value, unit));
        }
        Quantity::product(vec![self, Quantity::new(Expr::int(1), unit)])
    }

    /// How many of `unit` this is.
    pub(crate) fn number(&self, unit: &Unit) -> Expr {
        let number = match unit.scale() {
            Expr::Num(q) => scaled(self.value.clone(), Expr::Num(q.recip())),
            scale => scaled(self.value.clone(), scale.powq(int(-1))),
        };
        match unit.start().filter(|s| !s.is_zero()) {
            Some(start) => Expr::Add(vec![number, Expr::Num(-start)]),
            None => number,
        }
    }

    /// This, with its magnitude written as `o` has it.
    pub(crate) fn holding(mut self, o: Quantity) -> Quantity {
        self.value = o.value;
        self
    }

    /// For messages, such as "a length (km)".
    fn describe(&self) -> String {
        if self.is_plain() && self.kind.is_none() {
            return "a plain number".into();
        }
        let unit = self.unit.to_string();
        match self.reading().map(|s| s.reads).or(self.kind).or(self.dimension.name()) {
            Some(name) => format!("{name} ({unit})"),
            None => format!("a quantity in {unit}"),
        }
    }

    /// The scale this was read on, if it is a reading.
    pub(crate) fn reading(&self) -> Option<&'static Scale> {
        self.unit.reading()
    }

    /// An error if this is a reading, saying what can't be done to one.
    pub(crate) fn amount(&self, action: &str) -> Res<()> {
        match self.reading() {
            Some(s) => error(format!("can't {action} {}; convert it first, as in x to {}", self.describe(), s.measures)),
            None => Ok(()),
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
        let scales_differ = self.reading().map(|s| s.reads) != o.reading().map(|s| s.reads);
        if (self.dimension != o.dimension && !numbers) || kinds_differ || scales_differ {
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

    /// Adds terms together, or takes away those marked true.
    pub(crate) fn sum(mut terms: Vec<(Quantity, bool)>) -> Res<Quantity> {
        if terms.len() == 1 {
            return Ok(terms.remove(0).0);
        }
        let value = |(x, away): &(Quantity, bool)| if *away { x.value.clone().negated() } else { x.value.clone() };
        let total = Expr::Add(terms.iter().map(value).collect());
        let Some((reading, _)) = terms.iter().find(|(x, _)| x.reading().is_some()).cloned() else {
            let xs: Vec<Quantity> = terms.into_iter().map(|(x, _)| x).collect();
            return Quantity::alike(&xs, "add", total);
        };
        let scale = reading.reading().expect("it was found by having one");
        let difference = Quantity::new(Expr::int(0), Unit::named(scale.difference).expect("it is in the table"));
        let mut count = 0;
        for (x, away) in &terms {
            if x.reading().is_none() {
                difference.matches(x, "").or_else(|_| {
                    error(format!("can't add {} and {}", reading.describe(), x.describe()))
                })?;
            } else {
                reading.matches(x, if *away { "subtract" } else { "add" })?;
                count += if *away { -1 } else { 1 };
            }
        }
        let mut out = match count {
            1 => reading,
            0 => difference,
            _ => {
                let what = scale.reads.split_once(' ').map_or(scale.reads, |(_, name)| name);
                let (unit, difference, other) = (&reading.unit, scale.difference, scale.measures);
                return error(if count > 1 {
                    format!("can't add one {what} ({unit}) to another; add {difference}, convert to {other}, or use mean")
                } else {
                    format!("can't take {} from something that isn't a reading; convert it first, as in x to {other}", reading.describe())
                });
            }
        };
        out.value = total;
        Ok(out)
    }

    pub(crate) fn product(mut xs: Vec<Quantity>) -> Res<Quantity> {
        if xs.len() == 1 {
            return Ok(xs.remove(0));
        }
        xs.iter().try_for_each(|x| x.amount("multiply or divide"))?;
        let value = Expr::Mul(xs.iter().map(|x| x.value.clone()).collect());
        let mut with_units = xs.into_iter().filter(|x| !x.is_plain());
        let Some(mut out) = with_units.next() else { return Ok(value.into()) };
        for x in with_units {
            out.dimension = out.dimension.times(&x.dimension);
            out.unit = out.unit.times(&x.unit);
            out.kind = None;
        }
        out.dimension.check()?;
        out.value = value;
        Ok(out)
    }

    pub(crate) fn negated(mut self) -> Res<Quantity> {
        self.amount("negate")?;
        self.value = self.value.negated();
        Ok(self)
    }

    pub(crate) fn inverse(self) -> Res<Quantity> {
        self.powq(&int(-1))
    }

    fn powq(self, k: &Q) -> Res<Quantity> {
        self.amount(if *k == int(-1) { "divide by" } else { "raise to a power" })?;
        let value = self.value.powq(k.clone());
        let dimension = self.dimension.power(k);
        // Joining it to nothing gives fractional powers a chance to be tidied.
        let unit = self.unit.power(k).times(&Unit::none());
        if dimension.is_none() || (dimension.is_number() && !dimension.angle().is_integer()) {
            return Ok(value.into());
        }
        dimension.check()?;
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
        self.amount("find a remainder of")?;
        let value = functions::remainder(&self.value, &by.value)?;
        Quantity::alike(&[self, by], "find a remainder of", value)
    }

    /// The amount that a reading stands for, such as a power for a level.
    fn measured(self, scale: &Scale) -> Quantity {
        let value = match scale.logarithm {
            Some(n) => exponential(n, self.value),
            None => self.value,
        };
        Quantity::new(value, Unit::named(scale.measures).expect("it is in the table"))
    }

    /// Takes the logarithm that a gain or level is held as, for a ratio or power.
    fn logarithm(&self, n: i64, unit: Unit) -> Res<Quantity> {
        if canon(&self.value)?.sign()? <= 0 {
            return error(format!("only something above zero can be converted to {unit}"));
        }
        let value = Expr::Mul(vec![Expr::Num(ratio(1, n)), Expr::call(Func::Ln, self.value.clone())]);
        Ok(Quantity { value, dimension: unit.dimension(), kind: None, unit })
    }

    /// The same thing in another unit, which may be one for a different kind of thing.
    pub(crate) fn to(self, unit: Unit) -> Res<Quantity> {
        let hint = if self.is_plain() && unit.dimension().is_gain() || self.dimension.is_gain() && unit.dimension().is_none() {
            "; say which ratio it is, with power_ratio or amplitude_ratio"
        } else {
            ""
        };
        let refuse = |from: &Quantity, unit: &Unit| {
            let target = Quantity::new(Expr::int(1), unit.clone());
            error(format!("can't convert {} to {}{hint}", from.describe(), target.describe()))
        };
        match (self.reading(), unit.reading()) {
            (None, None) => {}
            (Some(a), Some(b)) if a.reads == b.reads => return Ok(Quantity { unit, ..self }),
            (Some(a), None) if !unit.is_difference() => {
                let amount = self.clone().measured(a);
                if amount.dimension != unit.dimension() {
                    return refuse(&self, &unit);
                }
                return amount.to(unit);
            }
            (None, Some(b)) if !self.unit.is_difference() => {
                let amount = Unit::named(b.measures).expect("it is in the table");
                if self.dimension != amount.dimension() {
                    return refuse(&self, &unit);
                }
                return match b.logarithm {
                    Some(n) => self.logarithm(n, unit),
                    None => Ok(Quantity { unit, ..self }),
                };
            }
            _ => return refuse(&self, &unit),
        }
        match (ratio_logarithm(self.kind), ratio_logarithm(unit.kind())) {
            (Some(n), None) if unit.dimension().is_gain() => return self.logarithm(n, unit),
            (None, Some(n)) if self.dimension.is_gain() => return Ok(Quantity::new(exponential(n, self.value), unit)),
            // Powers go as the square of amplitudes.
            (Some(a), Some(b)) if a != b => return Ok(Quantity::new(self.value.powq(ratio(b, a)), unit)),
            _ => {}
        }
        self.rescaled(unit, refuse)
    }

    /// As `to`, between two units that are both for amounts.
    fn rescaled(mut self, unit: Unit, refuse: impl Fn(&Quantity, &Unit) -> Res<Quantity>) -> Res<Quantity> {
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
                return refuse(&self, &unit);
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
