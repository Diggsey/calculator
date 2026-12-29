//! Shared by the tests. Not all of them use all of it.
#![allow(dead_code)]

use engine::{Form, Vars, evaluate};

/// Exactly zero: the eleventh-power counterpart of Cardano's formula, for the root z = π.
/// Only roots up to the seventh are denested.
pub const HIDDEN_ZERO: &str = "root((pi^11 - 11pi^9 + 44pi^7 - 77pi^5 + 55pi^3 - 11pi \
       + sqrt((pi^11 - 11pi^9 + 44pi^7 - 77pi^5 + 55pi^3 - 11pi)^2 - 4))/2, 11) \
     + root((pi^11 - 11pi^9 + 44pi^7 - 77pi^5 + 55pi^3 - 11pi \
       - sqrt((pi^11 - 11pi^9 + 44pi^7 - 77pi^5 + 55pi^3 - 11pi)^2 - 4))/2, 11) - pi";

/// Without any unit: these are about numbers, and angles are in radians.
pub fn simplest(text: &str) -> String {
    let mut views = evaluate(text, &Vars::new()).unwrap_or_else(|e| panic!("{text}: {e}")).views(12);
    // Rather than a mixed number or a short decimal.
    let fraction = views.iter().position(|v| v.form == Form::Fraction);
    views.swap_remove(fraction.unwrap_or(0)).number
}

pub fn views(text: &str) -> Vec<String> {
    evaluate(text, &Vars::new()).unwrap().views(12).into_iter().map(|v| v.number).collect()
}

pub fn check(cases: &[(&str, &str)]) {
    for (text, want) in cases {
        assert_eq!(simplest(text), *want, "{text}");
    }
}
