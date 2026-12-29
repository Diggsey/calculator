//! Units, and the dimensions they measure.
//!
//! Each unit is an exact multiple of the base units for its dimension. They are listed
//! in `table`, which frontends can also read to offer units to choose from.

use crate::Error;
use crate::exact::expr::{Expr, Func, Q, int, ratio};
use crate::syntax::{Syntax, UnitSyntax};
use num_traits::{One, Signed, ToPrimitive, Zero};
use std::fmt;

mod table;

use table::{COMPOUNDS, INFORMATION, NAMES, NONE, RATIO_TABLE, TEMPERATURE};
pub(crate) use table::{FRACTIONS, FREQUENCY};
pub use table::{PREFIXES, UNITS};

/// The unit that is written before its number, as in pH 7.
pub(crate) const BEFORE: &str = "pH";

/// The SI base units, then others that have to be tracked for the same reason: without
/// them, bytes per second times seconds would be a plain number.
const BASES: usize = 12;
const BASE_SYMBOLS: [&str; BASES] = ["m", "kg", "s", "A", "K", "mol", "cd", "rad", "bit", "Np", "octave", "ΔpH"];
const ANGLE: usize = 7;
/// These and any after them are logarithms.
const GAIN: usize = 9;

/// Exponents of the base units, in the order of `BASE_SYMBOLS`. Boxed because the parser
/// holds several of these for every level of brackets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Dimension(Box<[Q; BASES]>);

impl Dimension {
    pub(crate) fn none() -> Dimension {
        Dimension(Box::new(std::array::from_fn(|_| Q::zero())))
    }

    fn new(powers: [i64; BASES]) -> Dimension {
        Dimension(Box::new(powers.map(int)))
    }

    pub(crate) fn is_none(&self) -> bool {
        self.0.iter().all(Q::is_zero)
    }

    pub(crate) fn times(&self, o: &Dimension) -> Dimension {
        Dimension(Box::new(std::array::from_fn(|i| &self.0[i] + &o.0[i])))
    }

    pub(crate) fn power(&self, k: &Q) -> Dimension {
        Dimension(Box::new(std::array::from_fn(|i| &self.0[i] * k)))
    }

    pub(crate) fn angle(&self) -> &Q {
        &self.0[ANGLE]
    }

    /// Gains and the like are logarithms, so one times another means nothing.
    pub(crate) fn check(&self) -> Result<(), Error> {
        if self.0[GAIN..].iter().all(|e| e.is_integer() && e.abs() <= Q::one()) {
            return Ok(());
        }
        Err(Error::Units("logarithms such as dB can't be multiplied together or raised to a power".into()))
    }

    /// The kinds of ratio that this is a logarithm of.
    pub(crate) fn ratios(&self) -> impl Iterator<Item = &'static Ratio> {
        RATIO_TABLE.iter().filter(|r| *self == Dimension::new(r.powers))
    }

    pub(crate) fn without_angle(&self) -> Dimension {
        let mut out = self.clone();
        out.0[ANGLE] = Q::zero();
        out
    }

    /// Whether this is a plain number or a power of an angle, which can stand for one.
    pub(crate) fn is_number(&self) -> bool {
        self.without_angle().is_none()
    }

    /// What this measures, if there is a common word for it.
    pub(crate) fn name(&self) -> Option<&'static str> {
        NAMES.iter().find(|(powers, _)| *self == Dimension::new(*powers)).map(|(_, name)| *name)
    }

    /// The product of base units with this dimension.
    pub(crate) fn base_unit(&self) -> Unit {
        // Masses are usually written first, as in kg·m.
        let parts = [1, 0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11].into_iter().filter(|i| !self.0[*i].is_zero());
        let symbol = |i: usize| Symbol::find(BASE_SYMBOLS[i]).expect("base units are in the table");
        Unit(parts.map(|i| (symbol(i), self.0[i].clone())).collect())
    }
}

/// Something that goes before a unit to make another, such as the k in km.
pub struct Prefix {
    /// How it is written.
    pub symbol: &'static str,
    /// Other ways to write it.
    pub aliases: &'static [&'static str],
    /// Its name in full.
    pub name: &'static str,
    pub(crate) power_of_ten: i32,
    /// And of two, for the prefixes that are only used with bits and bytes.
    pub(crate) power_of_two: i32,
}

/// A unit with a name of its own.
pub struct NamedUnit {
    /// How it is written.
    pub symbol: &'static str,
    /// Other ways to write it.
    pub aliases: &'static [&'static str],
    /// Its name in full.
    pub name: &'static str,
    /// What it measures, where the dimension alone doesn't say: hertz and becquerels are
    /// both one per second. Quantities stated to be of different kinds can't be added.
    pub(crate) kind: Option<&'static str>,
    /// The sizes worth offering as alternatives, by prefix. With none, it still works.
    pub(crate) sizes: &'static [&'static str],
    pub(crate) prefixes: Prefixes,
    powers: [i64; BASES],
    size: Size,
    /// Set for a scale that readings are taken on, such as °C.
    pub(crate) scale: Option<Scale>,
}

/// Which prefixes a unit can have.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Prefixes {
    /// There are no kilominutes.
    None,
    /// Only those for more than one, such as megatonnes. A ct is a carat, and a pt a pint.
    Large,
    All,
}

/// How readings on a scale relate to other quantities. Two readings can be subtracted but
/// not added, as 20 °C + 20 °C would depend on where the scale starts.
pub(crate) struct Scale {
    /// What is read. Readings of the same thing can be compared whatever scale they are on.
    pub reads: &'static str,
    /// The unit for the difference between two readings.
    pub difference: &'static str,
    /// The ordinary quantity that a reading can be converted to and from.
    pub measures: &'static [(&'static str, i64)],
    /// Added to a reading, in hundredths, to count from the start that all scales share.
    start: i64,
    /// For levels, which logarithm of the quantity they are. Temperatures aren't one.
    pub logarithm: Option<Logarithm>,
}

impl Scale {
    pub(crate) fn unit(&self) -> Unit {
        Unit::compound(self.measures)
    }
}

/// How a logarithm x is related to what it is a logarithm of: base^(times·x).
#[derive(Clone, Copy)]
pub(crate) struct Logarithm {
    /// `None` for e.
    base: Option<i64>,
    pub times: i64,
}

impl Logarithm {
    pub(crate) fn undo(&self, x: Expr) -> Expr {
        self.base.map_or(Expr::E, Expr::int).pow(Expr::Mul(vec![Expr::int(self.times), x]))
    }

    pub(crate) fn of(&self, x: Expr) -> Expr {
        let mut out = vec![Expr::Num(ratio(1, self.times)), Expr::call(Func::Ln, x)];
        out.extend(self.base.map(|b| Expr::call(Func::Ln, Expr::int(b)).powq(int(-1))));
        Expr::Mul(out)
    }
}

/// A kind of ratio whose logarithm has units of its own.
pub(crate) struct Ratio {
    kind: &'static str,
    pub symbol: &'static str,
    /// The powers for the logarithm. The ratio itself has no dimension.
    pub powers: [i64; BASES],
    pub logarithm: Logarithm,
}

pub(crate) fn ratio_of_kind(kind: Option<&str>) -> Option<&'static Ratio> {
    RATIO_TABLE.iter().find(|r| kind == Some(r.kind))
}

/// numerator/denominator · 10^power_of_ten · π^power_of_pi · ln(10)^power_of_ln_ten ·
/// ln(2)^power_of_ln_two, in base units.
#[derive(Clone, Copy)]
struct Size {
    numerator: i64,
    denominator: i64,
    power_of_ten: i32,
    power_of_pi: i32,
    power_of_ln_ten: i32,
    power_of_ln_two: i32,
}

impl NamedUnit {
    /// Whether this is what a product of SI units should turn into.
    fn is_coherent(&self) -> bool {
        let s = self.size;
        let powers = (s.power_of_ten, s.power_of_pi, s.power_of_ln_ten, s.power_of_ln_two);
        self.kind.is_none() && self.scale.is_none() && (s.numerator, s.denominator, powers) == (1, 1, (0, 0, 0, 0))
    }

    pub(crate) fn dimension(&self) -> Dimension {
        Dimension::new(self.powers)
    }
}

/// A named unit with a prefix, such as km.
#[derive(Clone, Copy)]
struct Symbol {
    prefix: Option<&'static Prefix>,
    unit: &'static NamedUnit,
}

impl Symbol {
    fn find(text: &str) -> Option<Symbol> {
        let named = |text: &str| UNITS.iter().find(|u| u.symbol == text || u.aliases.contains(&text));
        // A unit's own name wins, so that ft is a foot and not a femtotonne.
        if let Some(unit) = named(text) {
            return Some(Symbol { prefix: None, unit });
        }
        PREFIXES.iter().find_map(|p| {
            let mut spellings = p.aliases.iter().chain([&p.symbol]);
            let unit = spellings.find_map(|s| named(text.strip_prefix(s)?))?;
            let allowed = match unit.prefixes {
                Prefixes::None => false,
                Prefixes::Large => p.power_of_ten > 0,
                Prefixes::All => p.power_of_two == 0 || unit.powers == INFORMATION,
            };
            allowed.then_some(())?;
            Some(Symbol { prefix: Some(p), unit })
        })
    }

    /// Its size without the powers of ten and π.
    fn ratio(&self) -> Q {
        let two = self.prefix.map_or(0, |p| p.power_of_two);
        Q::new(self.unit.size.numerator.into(), self.unit.size.denominator.into()) * int(1i64 << two)
    }

    fn power_of_ten(&self) -> i32 {
        self.unit.size.power_of_ten + self.prefix.map_or(0, |p| p.power_of_ten)
    }

    /// How a power of this is written.
    fn to_power(self, e: &Q) -> UnitSyntax {
        let unit = UnitSyntax::Named(self.text());
        if e.is_one() {
            return unit;
        }
        let exponent = Syntax::from(e);
        let simple = matches!(exponent, Syntax::Number(_));
        UnitSyntax::Power(Box::new(unit), Box::new(if simple { exponent } else { exponent.brackets() }))
    }

    fn text(&self) -> String {
        format!("{}{}", self.prefix.map_or("", |p| p.symbol), self.unit.symbol)
    }
}

/// A kind of quantity by its name.
pub(crate) fn kind(name: &str) -> Option<&'static str> {
    UNITS.iter().find_map(|u| u.kind.filter(|k| *k == name))
}

/// The full name of a unit such as km, or `None` if it isn't one.
pub fn describe(symbol: &str) -> Option<String> {
    let s = Symbol::find(symbol)?;
    Some(format!("{}{}", s.prefix.map_or("", |p| p.name), s.unit.name))
}

/// The units that a name which isn't one could be short for, such as a pint.
pub(crate) fn varieties(name: &str) -> Vec<&'static str> {
    let of = |symbol: &str| symbol.strip_prefix(name).is_some_and(|rest| rest.starts_with('_'));
    UNITS.iter().map(|u| u.symbol).filter(|symbol| of(symbol)).collect()
}

/// Units that go together, for choosing from.
pub struct Group {
    /// What they measure, such as `length`.
    pub measures: &'static str,
    /// How to write each of them. Powers are raised, as in m².
    pub units: Vec<String>,
}

/// Every named unit in the sizes that are most used, and some common combinations.
pub fn groups() -> Vec<Group> {
    let raise = |unit: &Unit| {
        let mut out = String::new();
        let mut raised = false;
        for c in unit.to_string().chars() {
            match c.to_digit(10).filter(|_| raised) {
                Some(d) => out.extend("⁰¹²³⁴⁵⁶⁷⁸⁹".chars().nth(d as usize)),
                None if c == '^' => raised = true,
                None => {
                    raised = false;
                    out.push(c);
                }
            }
        }
        out
    };
    let sizes = |u: &'static NamedUnit| {
        let sizes = if u.sizes.is_empty() { &[""][..] } else { u.sizes };
        sizes.iter().map(move |size| format!("{size}{}", u.symbol))
    };
    let ratio = |u: &NamedUnit| u.powers == NONE;
    let named = |u: &NamedUnit| u.dimension().name().filter(|_| u.kind.is_none());
    let mut out = vec![];
    for (powers, name) in NAMES {
        let dimension = Dimension::new(*powers);
        let own = || UNITS.iter().filter(|u| named(u) == Some(name));
        let mut units: Vec<String> = own().flat_map(sizes).collect();
        units.extend(COMPOUNDS.iter().map(|c| Unit::compound(c)).filter(|u| u.dimension() == dimension).map(|u| raise(&u)));
        // The base units are only of use where there is nothing shorter, such as N.
        if !own().any(|u| u.prefixes != Prefixes::None) {
            let base = raise(&dimension.base_unit());
            if !units.contains(&base) {
                units.insert(0, base);
            }
        }
        out.push(Group { measures: name.split_once(' ').map_or(*name, |(_, name)| name), units });
    }
    let rest = |wanted: &dyn Fn(&NamedUnit) -> bool| UNITS.iter().filter(|u| wanted(u)).flat_map(sizes).collect();
    out.push(Group { measures: FREQUENCY, units: rest(&|u| u.kind == Some(FREQUENCY)) });
    out.push(Group { measures: "ratio", units: rest(&ratio) });
    out.push(Group { measures: "other", units: rest(&|u| !ratio(u) && named(u).is_none() && u.kind != Some(FREQUENCY)) });
    out
}

/// The highest power of a unit, and the largest denominator of one.
const MAX_POWER: i64 = 1_000;

/// A product of powers of named units, such as km/s². With none, it is a plain number.
#[derive(Clone)]
pub struct Unit(Vec<(Symbol, Q)>);

impl Unit {
    pub(crate) fn none() -> Unit {
        Unit(vec![])
    }

    pub(crate) fn named(symbol: &str) -> Option<Unit> {
        Some(Unit(vec![(Symbol::find(symbol)?, Q::one())]))
    }

    fn compound(parts: &[(&str, i64)]) -> Unit {
        let symbol = |s| Symbol::find(s).expect("compounds are made of units in the table");
        Unit(parts.iter().map(|(s, e)| (symbol(s), int(*e))).collect())
    }

    pub(crate) fn is_none(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn dimension(&self) -> Dimension {
        self.0.iter().fold(Dimension::none(), |d, (s, e)| d.times(&s.unit.dimension().power(e)))
    }

    pub(crate) fn kind(&self) -> Option<&'static str> {
        match &self.0[..] {
            [(s, e)] if e.is_one() => s.unit.kind,
            _ => None,
        }
    }

    /// The size of one of these, in base units.
    pub(crate) fn scale(&self) -> Expr {
        let total = |f: &dyn Fn(&Symbol) -> i32| self.0.iter().map(|(s, e)| int(f(s) as i64) * e).sum::<Q>();
        let mut number = Q::one();
        let mut rest = vec![];
        let mut include = |x: Q, e: &Q| match e.to_integer().to_i32().filter(|_| e.is_integer()) {
            Some(n) => number *= x.pow(n),
            None if !x.is_one() => rest.push(Expr::Num(x).powq(e.clone())),
            None => {}
        };
        self.0.iter().for_each(|(s, e)| include(s.ratio(), e));
        include(int(10), &total(&|s| s.power_of_ten()));
        let pi = total(&|s| s.unit.size.power_of_pi);
        if !pi.is_zero() {
            rest.push(Expr::Pi.powq(pi));
        }
        let ln_ten = total(&|s| s.unit.size.power_of_ln_ten);
        if !ln_ten.is_zero() {
            rest.push(Expr::call(Func::Ln, Expr::int(10)).powq(ln_ten));
        }
        let ln_two = total(&|s| s.unit.size.power_of_ln_two);
        if !ln_two.is_zero() {
            rest.push(Expr::call(Func::Ln, Expr::int(2)).powq(ln_two));
        }
        if rest.is_empty() {
            return Expr::Num(number);
        }
        rest.insert(0, Expr::Num(number));
        Expr::Mul(rest)
    }

    /// The scale this is, if it is for readings.
    pub(crate) fn reading(&self) -> Option<&'static Scale> {
        self.0.iter().find_map(|(s, _)| s.unit.scale.as_ref())
    }

    /// What to add to a reading so that it counts from the start of every such scale.
    pub(crate) fn start(&self) -> Option<Q> {
        self.reading().map(|s| ratio(s.start, 100))
    }

    /// Whether this is for differences between readings, such as Δ°C, and nothing else.
    pub(crate) fn is_difference(&self) -> bool {
        let [(s, _)] = &self.0[..] else { return false };
        let of = |u: &NamedUnit| u.scale.as_ref().is_some_and(|x| x.difference == s.unit.symbol);
        s.unit.powers == TEMPERATURE && UNITS.iter().any(of)
    }

    /// Checks that these units can go together.
    pub(crate) fn check(self) -> Result<Unit, Error> {
        let alone = matches!(&self.0[..], [(_, e)] if e.is_one());
        if let Some(scale) = self.reading().filter(|_| !alone) {
            let (s, _) = self.0.iter().find(|(s, _)| s.unit.scale.is_some()).expect("one is a scale");
            let (unit, difference) = (s.text(), scale.difference);
            return Err(Error::Units(format!(
                "{unit} is for readings, so it can't be part of another unit; use {difference} for a difference"
            )));
        }
        self.dimension().check()?;
        if self.is_reasonable() { Ok(self) } else { Err(Error::TooLarge) }
    }

    /// How this is written, unless there is no unit.
    pub(crate) fn syntax(&self) -> Option<UnitSyntax> {
        let side = |sign: bool| -> Vec<UnitSyntax> {
            self.0.iter().filter(|(_, e)| e.is_positive() == sign).map(|(s, e)| s.to_power(&e.abs())).collect()
        };
        let (top, mut bottom) = (side(true), side(false));
        let mut parts: Vec<_> = top.into_iter().map(|x| (false, x)).collect();
        match bottom.len() {
            0 => {}
            1 => parts.push((true, bottom.remove(0))),
            _ => {
                let bottom = bottom.into_iter().map(|x| (false, x)).collect();
                parts.push((true, UnitSyntax::Brackets(Box::new(UnitSyntax::Product(bottom)))));
            }
        }
        match parts.len() {
            0 => None,
            1 if !parts[0].0 => Some(parts.remove(0).1),
            _ => Some(UnitSyntax::Product(parts)),
        }
    }

    /// As `syntax`, but with negative powers instead of a division.
    pub(crate) fn without_division(&self) -> UnitSyntax {
        UnitSyntax::Product(self.0.iter().map(|(s, e)| (false, s.to_power(e))).collect())
    }

    /// Whether its powers are small enough to work with.
    pub(crate) fn is_reasonable(&self) -> bool {
        self.0.iter().all(|(_, e)| e.numer().abs() <= MAX_POWER.into() && *e.denom() <= MAX_POWER.into())
    }

    /// Multiplies without joining different prefixes, as when a unit is written out.
    pub(crate) fn with(mut self, o: Unit) -> Unit {
        self.0.extend(o.0);
        self
    }

    pub(crate) fn power(mut self, k: &Q) -> Unit {
        self.0.iter_mut().for_each(|(_, e)| *e = &*e * k);
        self.0.retain(|(_, e)| !e.is_zero());
        self
    }

    /// The unit to show a product in. Lengths in km and ft are joined into the first of the
    /// two, and a combination that has a name of its own takes it: kg·m/s² is N.
    pub(crate) fn times(&self, o: &Unit) -> Unit {
        let mut out: Vec<(Symbol, Q)> = vec![];
        for (s, e) in self.0.iter().chain(&o.0) {
            match out.iter_mut().find(|(t, _)| t.unit.powers == s.unit.powers && t.unit.kind == s.unit.kind) {
                Some((_, total)) => *total += e,
                None => out.push((*s, e.clone())),
            }
        }
        out.retain(|(_, e)| !e.is_zero());
        let out = Unit(out);
        if out.0.len() < 2 {
            return out;
        }
        let dimension = out.dimension();
        if dimension.is_none() {
            return Unit::none();
        }
        let base = dimension.base_unit();
        if base.0.len() == 1 && base.0[0].1.is_one() {
            return base;
        }
        let named = UNITS.iter().find(|u| u.is_coherent() && u.dimension() == dimension);
        if let Some(unit) = named {
            return Unit(vec![(Symbol { prefix: None, unit }, Q::one())]);
        }
        // √(J/kg) is better as m/s.
        let whole = |u: &Unit| u.0.iter().all(|(_, e)| e.is_integer());
        if !whole(&out) && whole(&base) { base } else { out }
    }

    /// This unit, then others for the same dimension: those with names, the base units,
    /// and last those that only measure some particular kind of thing.
    pub(crate) fn alternatives(&self) -> Vec<Unit> {
        let dimension = self.dimension();
        let mut out = vec![self.clone()];
        let scales = |wanted: &dyn Fn(&Scale) -> bool| {
            let fits = UNITS.iter().filter(|u| u.scale.as_ref().is_some_and(wanted));
            fits.filter_map(|u| Unit::named(u.symbol)).collect::<Vec<_>>()
        };
        if let Some(scale) = self.reading() {
            out.extend(scales(&|s| s.reads == scale.reads));
            out.extend(scale.unit().alternatives());
            out.retain(|u| !u.is_difference());
            return distinct(out);
        }
        if dimension.is_none() {
            if let Some(ratio) = ratio_of_kind(self.kind()) {
                out.push(Unit::none());
                out.extend(Unit::named("%"));
                let logarithms = UNITS.iter().filter(|u| u.powers == ratio.powers && u.scale.is_none());
                out.extend(logarithms.filter_map(|u| Unit::named(u.symbol)));
                out.extend(Dimension::new(ratio.powers).ratios().filter_map(|r| Unit::named(r.symbol)));
                return distinct(out);
            }
            if !self.is_none() {
                out.extend(FRACTIONS.into_iter().filter_map(Unit::named));
                out.push(Unit::none());
                out.dedup();
            }
            return out;
        }
        let sizes = |u: &'static NamedUnit, e: Q| {
            u.sizes.iter().map(move |size| {
                let prefix = PREFIXES.iter().find(|p| p.symbol == *size);
                Unit(vec![(Symbol { prefix, unit: u }, e.clone())])
            })
        };
        let matching = |kinds: bool| {
            UNITS.iter().filter(move |u| u.scale.is_none() && u.kind.is_some() == kinds).filter(|u| u.dimension() == dimension)
        };
        let of_kind = |u: &&NamedUnit| u.kind == self.kind();
        out.extend(matching(true).filter(of_kind).flat_map(|u| sizes(u, Q::one())));
        out.extend(matching(false).flat_map(|u| sizes(u, Q::one())));
        out.extend(COMPOUNDS.iter().map(|c| Unit::compound(c)).filter(|u| u.dimension() == dimension));
        let base = dimension.base_unit();
        if let [(s, e)] = &base.0[..]
            && !e.is_one()
        {
            // Areas and volumes: km², cm² and so on.
            out.extend(sizes(s.unit, e.clone()));
        }
        out.push(base);
        out.extend(matching(true).filter(|u| !of_kind(u)).flat_map(|u| sizes(u, Q::one())));
        // Radians can be left out of a larger unit.
        if !dimension.angle().is_zero() && !dimension.is_number() {
            out.push(dimension.without_angle().base_unit());
        }
        out.extend(dimension.ratios().filter_map(|r| Unit::named(r.symbol)));
        if !self.is_difference() {
            out.extend(scales(&|s| s.unit().dimension() == dimension));
        }
        distinct(out)
    }
}

/// Leaves out units that are there already.
fn distinct(units: Vec<Unit>) -> Vec<Unit> {
    let mut out: Vec<Unit> = vec![];
    for u in units {
        if !out.contains(&u) {
            out.push(u);
        }
    }
    out
}

impl fmt::Debug for Unit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Unit({self})")
    }
}

impl PartialEq for Unit {
    /// Whatever order they are written in.
    fn eq(&self, o: &Unit) -> bool {
        let parts = |u: &Unit| {
            let mut parts: Vec<_> = u.0.iter().map(|(s, e)| (s.unit.symbol, s.prefix.map(|p| p.symbol), e.clone())).collect();
            parts.sort();
            parts
        };
        parts(self) == parts(o)
    }
}

impl fmt::Display for Unit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.syntax().map_or(Ok(()), |x| write!(f, "{x}"))
    }
}
