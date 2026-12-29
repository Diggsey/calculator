//! The units and prefixes that there are, as data. How they behave is in the module above.

use super::{ANGLE, BASES, GAIN, Logarithm, NamedUnit, Prefix, Prefixes, Ratio, Scale, Size};

/// The powers for one of the units that aren't in the SI, by its position.
const fn one(base: usize) -> [i64; BASES] {
    let mut powers = [0; BASES];
    powers[base] = 1;
    powers
}

/// The powers for something made only of SI base units.
const fn si(p: [i64; 7]) -> [i64; BASES] {
    [p[0], p[1], p[2], p[3], p[4], p[5], p[6], 0, 0, 0, 0, 0]
}

pub(super) const NONE: [i64; BASES] = [0; BASES];
const LENGTH: [i64; BASES] = si([1, 0, 0, 0, 0, 0, 0]);
const AREA: [i64; BASES] = si([2, 0, 0, 0, 0, 0, 0]);
const VOLUME: [i64; BASES] = si([3, 0, 0, 0, 0, 0, 0]);
const MASS: [i64; BASES] = si([0, 1, 0, 0, 0, 0, 0]);
const DURATION: [i64; BASES] = si([0, 0, 1, 0, 0, 0, 0]);
const SPEED: [i64; BASES] = si([1, 0, -1, 0, 0, 0, 0]);
const FORCE: [i64; BASES] = si([1, 1, -2, 0, 0, 0, 0]);
const PRESSURE: [i64; BASES] = si([-1, 1, -2, 0, 0, 0, 0]);
const ENERGY: [i64; BASES] = si([2, 1, -2, 0, 0, 0, 0]);
const POWER: [i64; BASES] = si([2, 1, -3, 0, 0, 0, 0]);
const PER_SECOND: [i64; BASES] = si([0, 0, -1, 0, 0, 0, 0]);
const DOSE: [i64; BASES] = si([2, 0, -2, 0, 0, 0, 0]);
const PLANE_ANGLE: [i64; BASES] = one(ANGLE);
pub(super) const TEMPERATURE: [i64; BASES] = si([0, 0, 0, 0, 1, 0, 0]);
const LOG_RATIO: [i64; BASES] = one(GAIN);
const ACIDITY_CHANGE: [i64; BASES] = one(GAIN + 2);
const INTERVAL: [i64; BASES] = one(GAIN + 1);
pub(super) const INFORMATION: [i64; BASES] = one(ANGLE + 1);

/// What each dimension is called in a message.
pub(super) const NAMES: &[([i64; BASES], &str)] = &[
    (LENGTH, "a length"),
    (MASS, "a mass"),
    (DURATION, "a time"),
    (si([0, 0, 0, 1, 0, 0, 0]), "an electric current"),
    (TEMPERATURE, "a temperature"),
    (si([0, 0, 0, 0, 0, 1, 0]), "an amount of substance"),
    (si([0, 0, 0, 0, 0, 0, 1]), "a luminous intensity"),
    (AREA, "an area"),
    (VOLUME, "a volume"),
    (SPEED, "a speed"),
    (si([1, 0, -2, 0, 0, 0, 0]), "an acceleration"),
    (FORCE, "a force"),
    (PRESSURE, "a pressure"),
    (ENERGY, "an energy"),
    (POWER, "a power"),
    (si([1, 1, -1, 0, 0, 0, 0]), "a momentum"),
    (si([-3, 1, 0, 0, 0, 0, 0]), "a density"),
    (si([0, 0, 1, 1, 0, 0, 0]), "an electric charge"),
    (si([2, 1, -3, -1, 0, 0, 0]), "a voltage"),
    (si([2, 1, -3, -2, 0, 0, 0]), "a resistance"),
    (PLANE_ANGLE, "an angle"),
    ([0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0], "a solid angle"),
    ([0, 0, -1, 0, 0, 0, 0, 1, 0, 0, 0, 0], "an angular velocity"),
    (INFORMATION, "an amount of information"),
    ([0, 0, -1, 0, 0, 0, 0, 0, 1, 0, 0, 0], "a data rate"),
    (LOG_RATIO, "a gain"),
    (INTERVAL, "an interval"),
    (ACIDITY_CHANGE, "a difference in acidity"),
];

const fn prefix(symbol: &'static str, name: &'static str, power_of_ten: i32) -> Prefix {
    Prefix { symbol, aliases: &[], name, power_of_ten, power_of_two: 0 }
}

const fn binary(symbol: &'static str, name: &'static str, power_of_two: i32) -> Prefix {
    Prefix { symbol, aliases: &[], name, power_of_ten: 0, power_of_two }
}

/// Every prefix.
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
    Prefix { symbol: "µ", aliases: &["μ", "u"], name: "micro", power_of_ten: -6, power_of_two: 0 },
    prefix("n", "nano", -9),
    prefix("p", "pico", -12),
    prefix("f", "femto", -15),
    prefix("a", "atto", -18),
    prefix("z", "zepto", -21),
    prefix("y", "yocto", -24),
    prefix("r", "ronto", -27),
    prefix("q", "quecto", -30),
    binary("Ki", "kibi", 10),
    binary("Mi", "mebi", 20),
    binary("Gi", "gibi", 30),
    binary("Ti", "tebi", 40),
    binary("Pi", "pebi", 50),
    binary("Ei", "exbi", 60),
];

/// Gains are held as the logarithm to base e of a ratio of amplitudes, and a power goes as
/// the square of an amplitude.
pub(super) static RATIO_TABLE: [Ratio; 3] = [POWER_RATIO, AMPLITUDE_RATIO, FREQUENCY_RATIO];

const POWER_RATIO: Ratio =
    Ratio { kind: "power ratio", symbol: "power_ratio", powers: LOG_RATIO, logarithm: Logarithm { base: None, times: 2 } };
const AMPLITUDE_RATIO: Ratio = Ratio {
    kind: "amplitude ratio",
    symbol: "amplitude_ratio",
    powers: LOG_RATIO,
    logarithm: Logarithm { base: None, times: 1 },
};
const FREQUENCY_RATIO: Ratio = Ratio {
    kind: "frequency ratio",
    symbol: "frequency_ratio",
    powers: INTERVAL,
    logarithm: Logarithm { base: Some(2), times: 1 },
};

const fn times_ten(numerator: i64, power_of_ten: i32) -> Size {
    Size { numerator, denominator: 1, power_of_ten, power_of_pi: 0, power_of_ln_ten: 0, power_of_ln_two: 0 }
}

const fn of_pi(numerator: i64, denominator: i64) -> Size {
    Size { numerator, denominator, power_of_ten: 0, power_of_pi: 1, power_of_ln_ten: 0, power_of_ln_two: 0 }
}

type Sizes = &'static [&'static str];

/// An SI unit, equal to the product of base units.
const fn unit(symbol: &'static str, name: &'static str, powers: [i64; BASES], sizes: Sizes) -> NamedUnit {
    let size = times_ten(1, 0);
    NamedUnit { symbol, aliases: &[], name, kind: None, sizes, prefixes: Prefixes::All, powers, size, scale: None }
}

/// A unit from outside the SI, without prefixes.
const fn other(symbol: &'static str, name: &'static str, powers: [i64; BASES], size: Size) -> NamedUnit {
    let sizes: Sizes = &[""];
    NamedUnit { symbol, aliases: &[], name, kind: None, sizes, prefixes: Prefixes::None, powers, size, scale: None }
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

    const fn prefixed(mut self, sizes: Sizes) -> NamedUnit {
        self.prefixes = Prefixes::All;
        self.sizes = sizes;
        self
    }

    /// Accepted, but not offered as an alternative.
    const fn rare(mut self) -> NamedUnit {
        self.sizes = &[];
        self
    }

    const fn read(mut self, start: i64, scale: Scale) -> NamedUnit {
        self.scale = Some(Scale { start, ..scale });
        self
    }
}

/// A neper is a factor of e in amplitude, and 20 dB is a factor of 10.
const DECIBEL: Size = Size { denominator: 20, power_of_ln_ten: 1, ..times_ten(1, 0) };
const FAHRENHEIT: Size = Size { denominator: 9, ..times_ten(5, 0) };

const fn thermometer(difference: &'static str) -> Scale {
    Scale { reads: "a temperature reading", difference, measures: &[("K", 1)], start: 0, logarithm: None }
}
const POWER_LEVEL: Scale =
    Scale { reads: "a power level", difference: "dB", measures: &[("W", 1)], start: 0, logarithm: Some(POWER_RATIO.logarithm) };
const VOLTAGE_LEVEL: Scale = Scale {
    reads: "a voltage level",
    difference: "dB",
    measures: &[("V", 1)],
    start: 0,
    logarithm: Some(AMPLITUDE_RATIO.logarithm),
};
const ACIDITY: Scale = Scale {
    reads: "an acidity reading",
    difference: "ΔpH",
    measures: &[("mol", 1), ("L", -1)],
    start: 0,
    logarithm: Some(Logarithm { base: Some(10), times: -1 }),
};
const DECADE: Size = Size { power_of_ln_ten: 1, power_of_ln_two: -1, ..times_ten(1, 0) };

/// Every unit with a name of its own.
#[rustfmt::skip]
pub const UNITS: &[NamedUnit] = &[
    unit("m", "metre", LENGTH, &["", "k", "c", "m", "µ", "n"]),
    // The kilogram is the base unit, so a gram is 10^-3.
    NamedUnit { size: times_ten(1, -3), ..unit("g", "gram", MASS, &["k", "", "m", "µ"]) },
    unit("s", "second", DURATION, &["", "m", "µ", "n"]),
    unit("A", "ampere", si([0, 0, 0, 1, 0, 0, 0]), &["", "m", "µ"]),
    unit("K", "kelvin", si([0, 0, 0, 0, 1, 0, 0]), &["", "m"]),
    unit("mol", "mole", si([0, 0, 0, 0, 0, 1, 0]), &["", "m", "µ"]),
    unit("cd", "candela", si([0, 0, 0, 0, 0, 0, 1]), &["", "m"]),
    unit("rad", "radian", PLANE_ANGLE, &["", "m"]),
    unit("bit", "bit", INFORMATION, &["", "k", "M", "G"]),
    unit("N", "newton", FORCE, &["", "k", "m"]),
    unit("Pa", "pascal", PRESSURE, &["", "k", "M", "h"]),
    unit("J", "joule", ENERGY, &["", "k", "M"]),
    unit("W", "watt", POWER, &["", "k", "M", "m"]),
    unit("C", "coulomb", si([0, 0, 1, 1, 0, 0, 0]), &["", "m", "µ"]),
    unit("V", "volt", si([2, 1, -3, -1, 0, 0, 0]), &["", "k", "m", "µ"]),
    unit("F", "farad", si([-2, -1, 4, 2, 0, 0, 0]), &["", "µ", "n", "p"]),
    unit("Ω", "ohm", si([2, 1, -3, -2, 0, 0, 0]), &["", "k", "M", "m"]).or(&["\u{2126}", "ohm"]),
    unit("S", "siemens", si([-2, -1, 3, 2, 0, 0, 0]), &["", "m", "µ"]),
    unit("Wb", "weber", si([2, 1, -2, -1, 0, 0, 0]), &["", "m"]),
    unit("T", "tesla", si([0, 1, -2, -1, 0, 0, 0]), &["", "m", "µ"]),
    unit("H", "henry", si([2, 1, -2, -2, 0, 0, 0]), &["", "m", "µ"]),
    unit("sr", "steradian", [0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0], &["", "m"]),
    unit("lm", "lumen", [0, 0, 0, 0, 0, 0, 1, 2, 0, 0, 0, 0], &["", "k"]),
    unit("lx", "lux", [-2, 0, 0, 0, 0, 0, 1, 2, 0, 0, 0, 0], &["", "k"]),
    unit("Hz", "hertz", PER_SECOND, &["", "k", "M", "G"]).of(FREQUENCY),
    unit("Bq", "becquerel", PER_SECOND, &["", "k", "M"]).of("radioactivity"),
    unit("Gy", "gray", DOSE, &["", "m"]).of("absorbed dose"),
    unit("Sv", "sievert", DOSE, &["", "m", "µ"]).of("equivalent dose"),
    unit("kat", "katal", si([0, 0, -1, 0, 0, 1, 0]), &["", "m", "µ"]).of("catalytic activity"),

    other("%", "percent", NONE, times_ten(1, -2)),
    other("ppm", "parts per million", NONE, times_ten(1, -6)),
    other("°", "degree", PLANE_ANGLE, of_pi(1, 180)).or(&["deg"]),
    other("turn", "turn", PLANE_ANGLE, of_pi(2, 1)).or(&["rev"]),
    other("arcmin", "minute of arc", PLANE_ANGLE, of_pi(1, 10_800)),
    other("arcsec", "second of arc", PLANE_ANGLE, of_pi(1, 648_000)),
    other("gon", "gradian", PLANE_ANGLE, of_pi(1, 200)).or(&["grad"]).rare(),
    other("rpm", "revolution per minute", [0, 0, -1, 0, 0, 0, 0, 1, 0, 0, 0, 0], of_pi(1, 30)),
    other("B", "byte", INFORMATION, times_ten(8, 0)).or(&["byte"]).prefixed(&["", "k", "M", "G", "Ki", "Mi", "Gi"]),

    other("°C", "degree Celsius", TEMPERATURE, times_ten(1, 0)).or(&["degC"]).read(27_315, thermometer("Δ°C")),
    other("°F", "degree Fahrenheit", TEMPERATURE, FAHRENHEIT).or(&["degF"]).read(45_967, thermometer("Δ°F")),
    other("Δ°C", "difference of a degree Celsius", TEMPERATURE, times_ten(1, 0)).or(&["deltaC"]),
    other("Δ°F", "difference of a degree Fahrenheit", TEMPERATURE, FAHRENHEIT).or(&["deltaF"]),

    other("dB", "decibel", LOG_RATIO, DECIBEL),
    other("Np", "neper", LOG_RATIO, times_ten(1, 0)),
    other("power_ratio", "ratio of two powers", NONE, times_ten(1, 0)).of(POWER_RATIO.kind),
    other("amplitude_ratio", "ratio of two amplitudes", NONE, times_ten(1, 0)).of(AMPLITUDE_RATIO.kind),
    other("dBm", "level in decibels above a milliwatt", LOG_RATIO, DECIBEL).read(-3_000, POWER_LEVEL),
    other("dBW", "level in decibels above a watt", LOG_RATIO, DECIBEL).read(0, POWER_LEVEL),
    other("dBV", "level in decibels above a volt", LOG_RATIO, DECIBEL).read(0, VOLTAGE_LEVEL),
    other("octave", "octave, a factor of 2 in frequency", INTERVAL, times_ten(1, 0)).or(&["oct"]),
    other("semitone", "semitone, a twelfth of an octave", INTERVAL, Size { denominator: 12, ..times_ten(1, 0) }),
    other("cent", "cent, a hundredth of a semitone", INTERVAL, Size { denominator: 1_200, ..times_ten(1, 0) }),
    other("decade", "decade, a factor of 10 in frequency", INTERVAL, DECADE),
    other("frequency_ratio", "ratio of two frequencies", NONE, times_ten(1, 0)).of(FREQUENCY_RATIO.kind),
    // This takes the place of the picohenry.
    other("pH", "acidity scale", ACIDITY_CHANGE, times_ten(1, 0)).read(0, ACIDITY),
    other("ΔpH", "difference in pH", ACIDITY_CHANGE, times_ten(1, 0)).or(&["deltapH"]),

    other("min", "minute", DURATION, times_ten(60, 0)),
    other("h", "hour", DURATION, times_ten(3_600, 0)).or(&["hr"]),
    other("d", "day", DURATION, times_ten(86_400, 0)).or(&["day"]),
    other("week", "week", DURATION, times_ten(604_800, 0)),
    other("yr", "year of 365.25 days", DURATION, times_ten(31_557_600, 0)).or(&["year"]),
    other("in", "inch", LENGTH, times_ten(254, -4)).or(&["inch"]),
    other("ft", "foot", LENGTH, times_ten(3_048, -4)),
    other("yd", "yard", LENGTH, times_ten(9_144, -4)),
    other("mi", "mile", LENGTH, times_ten(1_609_344, -3)).or(&["mile"]),
    other("nmi", "nautical mile", LENGTH, times_ten(1_852, 0)).rare(),
    other("au", "astronomical unit", LENGTH, times_ten(149_597_870_700, 0)).rare(),
    other("ly", "light year", LENGTH, times_ten(9_460_730_472_580_800, 0)).rare(),
    other("Å", "angstrom", LENGTH, times_ten(1, -10)).or(&["\u{212b}", "angstrom"]).rare(),
    other("ha", "hectare", AREA, times_ten(10_000, 0)),
    other("acre", "acre", AREA, times_ten(40_468_564_224, -7)),
    other("L", "litre", VOLUME, times_ten(1, -3)).or(&["l"]).prefixed(&["", "m"]),
    other("gal_uk", "UK gallon", VOLUME, times_ten(454_609, -8)),
    other("gal_us", "US gallon", VOLUME, times_ten(3_785_411_784, -12)),
    other("pt_uk", "UK pint", VOLUME, times_ten(56_826_125, -11)),
    other("pt_us", "US pint", VOLUME, times_ten(473_176_473, -12)),
    NamedUnit { prefixes: Prefixes::Large, ..other("t", "tonne", MASS, times_ten(1_000, 0)) },
    other("lb", "pound", MASS, times_ten(45_359_237, -8)),
    other("oz", "ounce", MASS, times_ten(28_349_523_125, -12)),
    other("st", "stone", MASS, times_ten(635_029_318, -8)),
    other("mph", "mile per hour", SPEED, times_ten(44_704, -5)),
    other("kn", "knot", SPEED, Size { denominator: 3_600, ..times_ten(1_852, 0) }),
    other("lbf", "pound-force", FORCE, times_ten(44_482_216_152_605, -13)),
    other("bar", "bar", PRESSURE, times_ten(100_000, 0)).prefixed(&["", "m"]),
    other("atm", "atmosphere", PRESSURE, times_ten(101_325, 0)),
    other("psi", "pound per square inch", PRESSURE, Size { denominator: 64_516, ..times_ten(44_482_216_152_605, -5) }),
    other("mmHg", "millimetre of mercury", PRESSURE, times_ten(133_322_387_415, -9)).rare(),
    other("Wh", "watt-hour", ENERGY, times_ten(3_600, 0)).prefixed(&["k"]),
    other("cal", "calorie", ENERGY, times_ten(4_184, -3)).prefixed(&["", "k"]),
    other("eV", "electronvolt", ENERGY, times_ten(1_602_176_634, -28)).prefixed(&[""]),
    other("hp", "horsepower", POWER, times_ten(74_569_987_158_227_022, -14)),
];

pub(crate) const FREQUENCY: &str = "frequency";
/// The units for parts of a whole.
pub(crate) const FRACTIONS: [&str; 2] = ["%", "ppm"];

/// Combinations that are often wanted but have no name of their own.
pub(super) const COMPOUNDS: &[&[(&str, i64)]] = &[
    &[("km", 1), ("h", -1)],
    &[("g", 1), ("cm", -3)],
    &[("N", 1), ("m", 1)],
    &[("°", 1), ("s", -1)],
    &[("Mbit", 1), ("s", -1)],
    &[("MB", 1), ("s", -1)],
    &[("dB", 1), ("octave", -1)],
    &[("dB", 1), ("decade", -1)],
    &[("mol", 1), ("L", -1)],
    &[("mmol", 1), ("L", -1)],
];
