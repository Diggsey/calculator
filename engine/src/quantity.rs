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
use crate::expr::{Expr, Q, int, ratio};
use crate::units::{Dimension, FREQUENCY, Logarithm, Scale, Unit, ratio_of_kind};
use crate::{Error, functions, parse, units};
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

    /// Gives a number a unit. Something that already has one is multiplied by it, except
    /// that an angle is a number here: asin(1/3) m is a length.
    pub(crate) fn measured_in(self, unit: Unit) -> Res<Quantity> {
        if self.dimension.is_number() {
            return Quantity::new(self.value, unit).possible();
        }
        Quantity::product(vec![self, Quantity::new(Expr::int(1), unit)])
    }

    /// An error if this is a temperature below absolute zero. A difference can be negative.
    pub(crate) fn possible(self) -> Res<Quantity> {
        let temperature = self.reading().is_some_and(|s| s.logarithm.is_none());
        if temperature && canon(&self.value)?.sign()? < 0 {
            return error("that is below absolute zero, which is -273.15 °C or -459.67 °F".into());
        }
        Ok(self)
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

    /// This as text that `restored` reads back exactly: how many, of which unit, and the
    /// kind. A single expression wouldn't do, as asin(x) /s means radians per second.
    pub(crate) fn saved(&self) -> Res<[String; 3]> {
        let matching = self.unit.dimension() == self.dimension;
        let unit = if matching { self.unit.clone() } else { self.dimension.base_unit() };
        // As it was written, rather than in the standard form.
        let number = self.number(&unit).tidy();
        Ok([number.to_string(), unit.to_string(), self.kind.unwrap_or_default().into()])
    }

    pub(crate) fn restored([number, unit, kind]: [&str; 3]) -> Res<Quantity> {
        // An angle in the number is only its size, whatever that is a number of.
        let number = parse::parse(number, &parse::Vars::new())?.value;
        canon(&number)?;
        let quantity = Quantity::new(number, parse::unit(unit)?).possible()?;
        Ok(Quantity { kind: units::kind(kind), ..quantity })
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
            Some(s) => error(format!("can't {action} {}; convert it first, as in x to {}", self.describe(), s.unit())),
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
                let (unit, difference, other) = (&reading.unit, scale.difference, scale.unit());
                return error(if count > 1 {
                    format!("can't add one {what} ({unit}) to another; add {difference}, convert to {other}, or use mean")
                } else {
                    format!("can't take {} from something that isn't a reading; convert it first, as in x to {other}", reading.describe())
                });
            }
        };
        out.value = total;
        out.possible()
    }

    pub(crate) fn product(mut xs: Vec<Quantity>) -> Res<Quantity> {
        if xs.len() == 1 {
            return Ok(xs.remove(0));
        }
        xs.iter().try_for_each(|x| x.amount("multiply or divide"))?;
        let value = Expr::Mul(xs.iter().map(|x| x.value.clone()).collect());
        if xs.iter().all(Quantity::is_plain) {
            // Twice a ratio of amplitudes is still one, and so are two multiplied together.
            let mut ratios = xs.into_iter().filter(|x| ratio_of_kind(x.kind).is_some());
            let Some(first) = ratios.next() else { return Ok(value.into()) };
            let same = ratios.all(|x| x.kind == first.kind);
            return Ok(if same { Quantity { value, ..first } } else { value.into() });
        }
        let mut with_units = xs.into_iter().filter(|x| !x.is_plain());
        let mut out = with_units.next().expect("one isn't plain");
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
        if *k == int(-1) && ratio_of_kind(self.kind).is_some() {
            return Ok(Quantity { value, ..self });
        }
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
            Some(l) => l.undo(self.value),
            None => self.value,
        };
        Quantity::new(value, scale.unit())
    }

    /// Takes the logarithm that a gain or level is held as, for a ratio or power.
    fn logarithm(&self, logarithm: Logarithm, measured_in: &Unit, unit: Unit) -> Res<Quantity> {
        if canon(&self.value)?.sign()? <= 0 {
            return error(format!("only something above zero can be converted to {unit}"));
        }
        let value = logarithm.of(self.number(measured_in));
        Ok(Quantity { value, dimension: unit.dimension(), kind: None, unit })
    }

    /// The same thing in another unit, which may be one for a different kind of thing.
    pub(crate) fn to(self, unit: Unit) -> Res<Quantity> {
        let ratios = |a: &Dimension, b: &Dimension| {
            let names: Vec<_> = a.ratios().filter(|_| b.is_none()).map(|r| r.symbol).collect();
            names.join(" or ")
        };
        let (from, to) = (&self.dimension, unit.dimension());
        let hint = match ratios(from, &to) + &ratios(&to, from) {
            names if names.is_empty() => names,
            names => format!("; say what the ratio is of, with {names}"),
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
                let amount = b.unit();
                if self.dimension != amount.dimension() {
                    return refuse(&self, &unit);
                }
                return match b.logarithm {
                    Some(l) => self.logarithm(l, &amount, unit),
                    None => Quantity { unit, ..self }.possible(),
                };
            }
            _ => return refuse(&self, &unit),
        }
        // Only frequencies have intervals, so a plain number will do for the ratio.
        let interval = (self.is_plain() && self.kind.is_none() && to.ratios().count() == 1).then(|| to.ratios().next());
        match (interval.flatten().or(ratio_of_kind(self.kind)), ratio_of_kind(unit.kind())) {
            (Some(r), None) if to.ratios().any(|x| x.symbol == r.symbol) => {
                return self.logarithm(r.logarithm, &Unit::none(), unit);
            }
            (None, Some(r)) if self.dimension.ratios().any(|x| x.symbol == r.symbol) => {
                return Ok(Quantity::new(r.logarithm.undo(self.value), unit));
            }
            (Some(a), Some(b)) if a.powers != b.powers => return refuse(&self, &unit),
            // Powers go as the square of amplitudes.
            (Some(a), Some(b)) if a.symbol != b.symbol => {
                let k = ratio(b.logarithm.times, a.logarithm.times);
                return Ok(Quantity::new(self.value.powq(k), unit));
            }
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
