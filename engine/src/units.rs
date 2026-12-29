//! Units, and the dimensions they measure.
//!
//! Each unit is an exact multiple of the SI base units for its dimension. The tables are
//! public so that frontends can offer units to choose from.

use crate::expr::{Expr, Q, int};
use num_bigint::BigInt;
use num_traits::{One, Signed, Zero};
use std::fmt;

const BASES: usize = 7;
const BASE_SYMBOLS: [&str; BASES] = ["m", "kg", "s", "A", "K", "mol", "cd"];

/// Exponents of the SI base units, in the order of `BASE_SYMBOLS`. Boxed because the parser
/// holds several of these for every level of brackets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dimension(Box<[Q; BASES]>);

impl Dimension {
    pub fn none() -> Dimension {
        Dimension(Box::new(std::array::from_fn(|_| Q::zero())))
    }

    fn new(powers: [i64; BASES]) -> Dimension {
        Dimension(Box::new(powers.map(int)))
    }

    pub fn is_none(&self) -> bool {
        self.0.iter().all(Q::is_zero)
    }

    pub fn times(&self, o: &Dimension) -> Dimension {
        Dimension(Box::new(std::array::from_fn(|i| &self.0[i] + &o.0[i])))
    }

    pub fn power(&self, k: &Q) -> Dimension {
        Dimension(Box::new(std::array::from_fn(|i| &self.0[i] * k)))
    }

    /// What this measures, if there is a common word for it.
    pub fn name(&self) -> Option<&'static str> {
        NAMES.iter().find(|(powers, _)| *self == Dimension::new(*powers)).map(|(_, name)| *name)
    }

    /// The product of SI base units with this dimension.
    fn base_unit(&self) -> Unit {
        // Masses are usually written first, as in kg·m.
        let parts = [1, 0, 2, 3, 4, 5, 6].into_iter().filter(|i| !self.0[*i].is_zero());
        let symbol = |i: usize| Symbol::find(BASE_SYMBOLS[i]).expect("base units are in the table");
        Unit(parts.map(|i| (symbol(i), self.0[i].clone())).collect())
    }
}

const NAMES: &[([i64; BASES], &str)] = &[
    ([1, 0, 0, 0, 0, 0, 0], "a length"),
    ([0, 1, 0, 0, 0, 0, 0], "a mass"),
    ([0, 0, 1, 0, 0, 0, 0], "a time"),
    ([0, 0, 0, 1, 0, 0, 0], "an electric current"),
    ([0, 0, 0, 0, 1, 0, 0], "a temperature"),
    ([0, 0, 0, 0, 0, 1, 0], "an amount of substance"),
    ([0, 0, 0, 0, 0, 0, 1], "a luminous intensity"),
    ([2, 0, 0, 0, 0, 0, 0], "an area"),
    ([3, 0, 0, 0, 0, 0, 0], "a volume"),
    ([1, 0, -1, 0, 0, 0, 0], "a speed"),
    ([1, 0, -2, 0, 0, 0, 0], "an acceleration"),
    ([1, 1, -2, 0, 0, 0, 0], "a force"),
    ([-1, 1, -2, 0, 0, 0, 0], "a pressure"),
    ([2, 1, -2, 0, 0, 0, 0], "an energy"),
    ([2, 1, -3, 0, 0, 0, 0], "a power"),
    ([1, 1, -1, 0, 0, 0, 0], "a momentum"),
    ([-3, 1, 0, 0, 0, 0, 0], "a density"),
    ([0, 0, 1, 1, 0, 0, 0], "an electric charge"),
    ([2, 1, -3, -1, 0, 0, 0], "a voltage"),
    ([2, 1, -3, -2, 0, 0, 0], "a resistance"),
];

pub struct Prefix {
    pub symbol: &'static str,
    pub aliases: &'static [&'static str],
    pub name: &'static str,
    pub power_of_ten: i32,
}

const fn prefix(symbol: &'static str, name: &'static str, power_of_ten: i32) -> Prefix {
    Prefix { symbol, aliases: &[], name, power_of_ten }
}

pub const PREFIXES: &[Prefix] = &[
    prefix("Q", "quetta", 30),
    prefix("R", "ronna", 27),
    prefix("Y", "yotta", 24),
    prefix("Z", "zetta", 21),
    prefix("E", "exa", 18),
    prefix("P", "peta", 15),
    prefix("T", "tera", 12),
    prefix("G", "giga", 9),
    prefix("M", "mega", 6),
    prefix("k", "kilo", 3),
    prefix("h", "hecto", 2),
    prefix("da", "deca", 1),
    prefix("d", "deci", -1),
    prefix("c", "centi", -2),
    prefix("m", "milli", -3),
    // The micro sign, the Greek letter, and what can be typed.
    Prefix { symbol: "µ", aliases: &["μ", "u"], name: "micro", power_of_ten: -6 },
    prefix("n", "nano", -9),
    prefix("p", "pico", -12),
    prefix("f", "femto", -15),
    prefix("a", "atto", -18),
    prefix("z", "zepto", -21),
    prefix("y", "yocto", -24),
    prefix("r", "ronto", -27),
    prefix("q", "quecto", -30),
];

/// A unit with a name of its own.
pub struct NamedUnit {
    pub symbol: &'static str,
    pub aliases: &'static [&'static str],
    pub name: &'static str,
    /// What it measures, where the dimension alone doesn't say: hertz and becquerels are
    /// both one per second. Quantities stated to be of different kinds can't be added.
    pub kind: Option<&'static str>,
    /// The sizes worth offering as alternatives, by prefix.
    pub sizes: &'static [&'static str],
    powers: [i64; BASES],
    /// Its size is ten to this power, in SI base units.
    power_of_ten: i32,
}

const fn unit(
    symbol: &'static str,
    name: &'static str,
    powers: [i64; BASES],
    sizes: &'static [&'static str],
) -> NamedUnit {
    NamedUnit { symbol, aliases: &[], name, kind: None, sizes, powers, power_of_ten: 0 }
}

impl NamedUnit {
    const fn of(mut self, kind: &'static str) -> NamedUnit {
        self.kind = Some(kind);
        self
    }

    const fn or(mut self, aliases: &'static [&'static str]) -> NamedUnit {
        self.aliases = aliases;
        self
    }

    pub fn dimension(&self) -> Dimension {
        Dimension::new(self.powers)
    }
}

pub const UNITS: &[NamedUnit] = &[
    unit("m", "metre", [1, 0, 0, 0, 0, 0, 0], &["", "k", "c", "m", "µ", "n"]),
    // The kilogram is the base unit, so a gram is 10^-3.
    NamedUnit { power_of_ten: -3, ..unit("g", "gram", [0, 1, 0, 0, 0, 0, 0], &["k", "", "m", "µ"]) },
    unit("s", "second", [0, 0, 1, 0, 0, 0, 0], &["", "m", "µ", "n"]),
    unit("A", "ampere", [0, 0, 0, 1, 0, 0, 0], &["", "m", "µ"]),
    unit("K", "kelvin", [0, 0, 0, 0, 1, 0, 0], &["", "m"]),
    unit("mol", "mole", [0, 0, 0, 0, 0, 1, 0], &["", "m", "µ"]),
    unit("cd", "candela", [0, 0, 0, 0, 0, 0, 1], &["", "m"]),
    unit("N", "newton", [1, 1, -2, 0, 0, 0, 0], &["", "k", "m"]),
    unit("Pa", "pascal", [-1, 1, -2, 0, 0, 0, 0], &["", "k", "M", "h"]),
    unit("J", "joule", [2, 1, -2, 0, 0, 0, 0], &["", "k", "M"]),
    unit("W", "watt", [2, 1, -3, 0, 0, 0, 0], &["", "k", "M", "m"]),
    unit("C", "coulomb", [0, 0, 1, 1, 0, 0, 0], &["", "m", "µ"]),
    unit("V", "volt", [2, 1, -3, -1, 0, 0, 0], &["", "k", "m", "µ"]),
    unit("F", "farad", [-2, -1, 4, 2, 0, 0, 0], &["", "µ", "n", "p"]),
    unit("Ω", "ohm", [2, 1, -3, -2, 0, 0, 0], &["", "k", "M", "m"]).or(&["Ω", "ohm"]),
    unit("S", "siemens", [-2, -1, 3, 2, 0, 0, 0], &["", "m", "µ"]),
    unit("Wb", "weber", [2, 1, -2, -1, 0, 0, 0], &["", "m"]),
    unit("T", "tesla", [0, 1, -2, -1, 0, 0, 0], &["", "m", "µ"]),
    unit("H", "henry", [2, 1, -2, -2, 0, 0, 0], &["", "m", "µ"]),
    unit("Hz", "hertz", [0, 0, -1, 0, 0, 0, 0], &["", "k", "M", "G"]).of("frequency"),
    unit("Bq", "becquerel", [0, 0, -1, 0, 0, 0, 0], &["", "k", "M"]).of("radioactivity"),
    unit("Gy", "gray", [2, 0, -2, 0, 0, 0, 0], &["", "m"]).of("absorbed dose"),
    unit("Sv", "sievert", [2, 0, -2, 0, 0, 0, 0], &["", "m", "µ"]).of("equivalent dose"),
    unit("lm", "lumen", [0, 0, 0, 0, 0, 0, 1], &[""]).of("luminous flux"),
    unit("lx", "lux", [-2, 0, 0, 0, 0, 0, 1], &[""]).of("illuminance"),
    unit("kat", "katal", [0, 0, -1, 0, 0, 1, 0], &["", "m", "µ"]).of("catalytic activity"),
];

/// A named unit with a prefix, such as km.
#[derive(Clone, Copy)]
struct Symbol {
    prefix: Option<&'static Prefix>,
    unit: &'static NamedUnit,
}

impl Symbol {
    fn find(text: &str) -> Option<Symbol> {
        let named = |text: &str| UNITS.iter().find(|u| u.symbol == text || u.aliases.contains(&text));
        // A unit's own name wins, so that cd is a candela and not a hundredth of a day.
        if let Some(unit) = named(text) {
            return Some(Symbol { prefix: None, unit });
        }
        PREFIXES.iter().find_map(|p| {
            let mut spellings = p.aliases.iter().chain([&p.symbol]);
            let unit = spellings.find_map(|s| named(text.strip_prefix(s)?))?;
            Some(Symbol { prefix: Some(p), unit })
        })
    }

    fn power_of_ten(&self) -> i32 {
        self.unit.power_of_ten + self.prefix.map_or(0, |p| p.power_of_ten)
    }

    fn text(&self) -> String {
        format!("{}{}", self.prefix.map_or("", |p| p.symbol), self.unit.symbol)
    }
}

/// The full name of a unit such as km, or `None` if it isn't one.
pub fn describe(symbol: &str) -> Option<String> {
    let s = Symbol::find(symbol)?;
    Some(format!("{}{}", s.prefix.map_or("", |p| p.name), s.unit.name))
}

/// A product of powers of named units, such as km/s². With none, it is a plain number.
#[derive(Clone)]
pub struct Unit(Vec<(Symbol, Q)>);

impl Unit {
    pub fn none() -> Unit {
        Unit(vec![])
    }

    pub fn named(symbol: &str) -> Option<Unit> {
        Some(Unit(vec![(Symbol::find(symbol)?, Q::one())]))
    }

    pub fn is_none(&self) -> bool {
        self.0.is_empty()
    }

    pub fn dimension(&self) -> Dimension {
        self.0.iter().fold(Dimension::none(), |d, (s, e)| d.times(&s.unit.dimension().power(e)))
    }

    pub fn kind(&self) -> Option<&'static str> {
        match &self.0[..] {
            [(s, e)] if e.is_one() => s.unit.kind,
            _ => None,
        }
    }

    /// The size of one of these, in SI base units.
    pub(crate) fn scale(&self) -> Expr {
        let power = self.0.iter().map(|(s, e)| int(s.power_of_ten() as i64) * e).sum::<Q>();
        if power.is_integer()
            && let Ok(n) = i32::try_from(power.to_integer())
        {
            return Expr::Num(Q::from_integer(BigInt::from(10)).pow(n));
        }
        Expr::int(10).powq(power)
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

    /// The unit to show a product in. Lengths in km and m are joined into the first of the
    /// two, and a combination that has a name of its own takes it: kg·m/s² is N.
    pub(crate) fn times(&self, o: &Unit) -> Unit {
        let mut out: Vec<(Symbol, Q)> = vec![];
        for (s, e) in self.0.iter().chain(&o.0) {
            match out.iter_mut().find(|(t, _)| t.unit.symbol == s.unit.symbol) {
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
        let named = UNITS.iter().find(|u| u.kind.is_none() && u.dimension() == dimension);
        if let Some(unit) = named {
            return Unit(vec![(Symbol { prefix: None, unit }, Q::one())]);
        }
        // √(J/kg) is better as m/s.
        let whole = |u: &Unit| u.0.iter().all(|(_, e)| e.is_integer());
        if !whole(&out) && whole(&base) { base } else { out }
    }

    /// This unit, then others for the same dimension: those with names, the SI base units,
    /// and last those that only measure some particular kind of thing.
    pub(crate) fn alternatives(&self) -> Vec<Unit> {
        let dimension = self.dimension();
        let mut out = vec![self.clone()];
        if dimension.is_none() {
            return out;
        }
        let sizes = |u: &'static NamedUnit, e: Q| {
            u.sizes.iter().map(move |size| {
                let prefix = PREFIXES.iter().find(|p| p.symbol == *size);
                Unit(vec![(Symbol { prefix, unit: u }, e.clone())])
            })
        };
        let matching = |kinds: bool| {
            UNITS.iter().filter(move |u| u.kind.is_some() == kinds).filter(|u| u.dimension() == dimension)
        };
        let of_kind = |u: &&NamedUnit| u.kind == self.kind();
        out.extend(matching(true).filter(of_kind).flat_map(|u| sizes(u, Q::one())));
        out.extend(matching(false).flat_map(|u| sizes(u, Q::one())));
        let base = dimension.base_unit();
        if let [(s, e)] = &base.0[..]
            && !e.is_one()
        {
            // Areas and volumes: km², cm² and so on.
            out.extend(sizes(s.unit, e.clone()));
        }
        out.push(base);
        out.extend(matching(true).filter(|u| !of_kind(u)).flat_map(|u| sizes(u, Q::one())));
        let mut seen = vec![];
        out.retain(|u| {
            let text = u.to_string();
            let new = !seen.contains(&text);
            seen.push(text);
            new
        });
        out
    }
}

impl fmt::Debug for Unit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Unit({self})")
    }
}

impl PartialEq for Unit {
    fn eq(&self, o: &Unit) -> bool {
        self.to_string() == o.to_string()
    }
}

impl fmt::Display for Unit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let side = |sign: bool| {
            let parts = self.0.iter().filter(move |(_, e)| e.is_positive() == sign);
            parts
                .map(|(s, e)| match e.abs() {
                    e if e.is_one() => s.text(),
                    e if e.is_integer() => format!("{}^{e}", s.text()),
                    e => format!("{}^({e})", s.text()),
                })
                .collect::<Vec<_>>()
        };
        let (top, bottom) = (side(true), side(false));
        write!(f, "{}", top.join("·"))?;
        match bottom.len() {
            0 => Ok(()),
            1 => write!(f, "/{}", bottom[0]),
            _ => write!(f, "/({})", bottom.join("·")),
        }
    }
}
