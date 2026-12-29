//! What units measure, as powers of base units. Each is made from others by name, as in
//! `METRE.over(SECOND)`, and only this file knows how the powers are stored.

use crate::Error;
use crate::exact::expr::{Q, int};
use num_traits::{One, Signed, Zero};

/// A unit that isn't made of any others.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Base {
    Kilogram,
    Metre,
    Second,
    Ampere,
    Kelvin,
    Mole,
    Candela,
    // These aren't base units in the SI, but have to be tracked for the same reason: without
    // them, bytes per second times seconds would be a plain number.
    Radian,
    Bit,
    Neper,
    Octave,
    PhDifference,
}

impl Base {
    /// In the order to write them, so with masses first as in kg·m.
    const ALL: [Base; 12] = [
        Base::Kilogram,
        Base::Metre,
        Base::Second,
        Base::Ampere,
        Base::Kelvin,
        Base::Mole,
        Base::Candela,
        Base::Radian,
        Base::Bit,
        Base::Neper,
        Base::Octave,
        Base::PhDifference,
    ];

    fn symbol(self) -> &'static str {
        match self {
            Base::Kilogram => "kg",
            Base::Metre => "m",
            Base::Second => "s",
            Base::Ampere => "A",
            Base::Kelvin => "K",
            Base::Mole => "mol",
            Base::Candela => "cd",
            Base::Radian => "rad",
            Base::Bit => "bit",
            Base::Neper => "Np",
            Base::Octave => "octave",
            Base::PhDifference => "ΔpH",
        }
    }

    /// Whether it measures the logarithm of something.
    fn is_logarithm(self) -> bool {
        matches!(self, Base::Neper | Base::Octave | Base::PhDifference)
    }
}

/// Whole powers of the base units, for the units that have names.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Powers([i64; Base::ALL.len()]);

impl Powers {
    const fn of(base: Base) -> Powers {
        let mut out = NONE;
        out.0[base as usize] = 1;
        out
    }

    pub(super) const fn times(mut self, o: Powers) -> Powers {
        let mut i = 0;
        while i < Base::ALL.len() {
            self.0[i] += o.0[i];
            i += 1;
        }
        self
    }

    pub(super) const fn power(mut self, n: i64) -> Powers {
        let mut i = 0;
        while i < Base::ALL.len() {
            self.0[i] *= n;
            i += 1;
        }
        self
    }

    pub(super) const fn over(self, o: Powers) -> Powers {
        self.times(o.power(-1))
    }
}

pub(super) const NONE: Powers = Powers([0; Base::ALL.len()]);

pub(super) const KILOGRAM: Powers = Powers::of(Base::Kilogram);
pub(super) const METRE: Powers = Powers::of(Base::Metre);
pub(super) const SECOND: Powers = Powers::of(Base::Second);
pub(super) const AMPERE: Powers = Powers::of(Base::Ampere);
pub(super) const KELVIN: Powers = Powers::of(Base::Kelvin);
pub(super) const MOLE: Powers = Powers::of(Base::Mole);
pub(super) const CANDELA: Powers = Powers::of(Base::Candela);
pub(super) const RADIAN: Powers = Powers::of(Base::Radian);
pub(super) const BIT: Powers = Powers::of(Base::Bit);
pub(super) const NEPER: Powers = Powers::of(Base::Neper);
pub(super) const OCTAVE: Powers = Powers::of(Base::Octave);
pub(super) const PH_DIFFERENCE: Powers = Powers::of(Base::PhDifference);

pub(super) const AREA: Powers = METRE.power(2);
pub(super) const VOLUME: Powers = METRE.power(3);
pub(super) const PER_SECOND: Powers = NONE.over(SECOND);
pub(super) const SPEED: Powers = METRE.over(SECOND);
const ACCELERATION: Powers = SPEED.over(SECOND);
pub(super) const FORCE: Powers = KILOGRAM.times(ACCELERATION);
pub(super) const PRESSURE: Powers = FORCE.over(AREA);
pub(super) const ENERGY: Powers = FORCE.times(METRE);
pub(super) const POWER: Powers = ENERGY.over(SECOND);
/// Of radiation.
pub(super) const DOSE: Powers = ENERGY.over(KILOGRAM);
pub(super) const CHARGE: Powers = AMPERE.times(SECOND);
pub(super) const VOLTAGE: Powers = POWER.over(AMPERE);
pub(super) const RESISTANCE: Powers = VOLTAGE.over(AMPERE);
pub(super) const CONDUCTANCE: Powers = AMPERE.over(VOLTAGE);
pub(super) const CAPACITANCE: Powers = CHARGE.over(VOLTAGE);
pub(super) const MAGNETIC_FLUX: Powers = VOLTAGE.times(SECOND);
pub(super) const MAGNETIC_FIELD: Powers = MAGNETIC_FLUX.over(AREA);
pub(super) const INDUCTANCE: Powers = MAGNETIC_FLUX.over(AMPERE);
pub(super) const SOLID_ANGLE: Powers = RADIAN.power(2);
pub(super) const LUMINOUS_FLUX: Powers = CANDELA.times(SOLID_ANGLE);
pub(super) const ILLUMINANCE: Powers = LUMINOUS_FLUX.over(AREA);
pub(super) const ANGULAR_VELOCITY: Powers = RADIAN.over(SECOND);
pub(super) const CATALYTIC_ACTIVITY: Powers = MOLE.over(SECOND);

/// What each dimension is called in a message.
pub(super) const NAMES: &[(Powers, &str)] = &[
    (METRE, "a length"),
    (KILOGRAM, "a mass"),
    (SECOND, "a time"),
    (AMPERE, "an electric current"),
    (KELVIN, "a temperature"),
    (MOLE, "an amount of substance"),
    (CANDELA, "a luminous intensity"),
    (AREA, "an area"),
    (VOLUME, "a volume"),
    (SPEED, "a speed"),
    (ACCELERATION, "an acceleration"),
    (FORCE, "a force"),
    (PRESSURE, "a pressure"),
    (ENERGY, "an energy"),
    (POWER, "a power"),
    (KILOGRAM.times(SPEED), "a momentum"),
    (KILOGRAM.over(VOLUME), "a density"),
    (CHARGE, "an electric charge"),
    (VOLTAGE, "a voltage"),
    (RESISTANCE, "a resistance"),
    (RADIAN, "an angle"),
    (SOLID_ANGLE, "a solid angle"),
    (ANGULAR_VELOCITY, "an angular velocity"),
    (BIT, "an amount of information"),
    (BIT.over(SECOND), "a data rate"),
    (NEPER, "a gain"),
    (OCTAVE, "an interval"),
    (PH_DIFFERENCE, "a difference in acidity"),
];

/// The powers of the base units in a quantity, which needn't be whole. Boxed because the
/// parser holds several of these for every level of brackets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Dimension(Box<[Q; Base::ALL.len()]>);

impl From<Powers> for Dimension {
    fn from(powers: Powers) -> Dimension {
        Dimension(Box::new(powers.0.map(int)))
    }
}

impl Dimension {
    pub(crate) fn none() -> Dimension {
        NONE.into()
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
        &self.0[Base::Radian as usize]
    }

    pub(crate) fn without_angle(&self) -> Dimension {
        let mut out = self.clone();
        out.0[Base::Radian as usize] = Q::zero();
        out
    }

    /// Whether this is a plain number or a power of an angle, which can stand for one.
    pub(crate) fn is_number(&self) -> bool {
        self.without_angle().is_none()
    }

    /// Gains and the like are logarithms, so one times another means nothing.
    pub(crate) fn check(&self) -> Result<(), Error> {
        if self.bases().all(|(base, e)| !base.is_logarithm() || (e.is_integer() && e.abs() <= Q::one())) {
            return Ok(());
        }
        Err(Error::Units("logarithms such as dB can't be multiplied together or raised to a power".into()))
    }

    /// What this measures, if there is a common word for it.
    pub(crate) fn name(&self) -> Option<&'static str> {
        NAMES.iter().find(|(powers, _)| *self == Dimension::from(*powers)).map(|(_, name)| *name)
    }

    fn bases(&self) -> impl Iterator<Item = (Base, &Q)> {
        Base::ALL.into_iter().map(|base| (base, &self.0[base as usize])).filter(|(_, e)| !e.is_zero())
    }

    /// The symbols and powers of the base units in this.
    pub(super) fn symbols(&self) -> impl Iterator<Item = (&'static str, &Q)> {
        self.bases().map(|(base, e)| (base.symbol(), e))
    }
}
