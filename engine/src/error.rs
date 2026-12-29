//! Why something couldn't be worked out.

use std::fmt;

/// Why something couldn't be worked out. Each is written out as a message to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The text isn't a calculation, or has a name in it that doesn't mean anything.
    Parse(String),
    /// This is written straight after a division, so it could go with all of it or with only
    /// the last part.
    Unclear(String),
    /// Something is divided by exactly zero.
    DivisionByZero,
    /// A function has no real value here, as with the square root of -1.
    Domain(&'static str),
    /// Quantities that can't be combined, or a unit where there shouldn't be one.
    Units(String),
    /// A value is too close to zero to prove it is or isn't zero.
    Undetermined,
    /// A value is too large to work with.
    TooLarge,
    /// A value is too close to zero to work with.
    TooSmall,
    /// There are too many terms to work with.
    TooComplex,
    /// Two independent calculations disagreed.
    Internal,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Parse(m) | Error::Units(m) => write!(f, "{m}"),
            Error::Unclear(x) => {
                write!(f, "it isn't clear what {x} applies to: write 1/2 {x} for (1/2) {x}, or 1 / 2{x} for 1/(2 {x})")
            }
            Error::DivisionByZero => write!(f, "division by zero"),
            Error::Domain(m) => write!(f, "{m}"),
            Error::Undetermined => write!(f, "can't determine whether part of this is exactly zero"),
            Error::TooLarge => write!(f, "part of this is too large to work out exactly"),
            Error::TooSmall => write!(f, "part of this is too close to zero to work out exactly"),
            Error::TooComplex => write!(f, "this has too many terms to work out exactly"),
            Error::Internal => write!(f, "internal error: the exact and numeric results disagree"),
        }
    }
}

impl std::error::Error for Error {}
