//! Proves that values are zero.

use super::Canon;
use crate::exact::rules::{algebraic, arctan, congruence, logs, roots, trig};
use crate::exact::search::hidden_zero;
use crate::numeric;
use num_traits::Zero;
use std::cell::Cell;

/// Says whether a value is proved to be zero.
pub(crate) type IsZero = fn(&Canon) -> bool;

const MAX_PROOF_DEPTH: u32 = 8;

thread_local! {
    /// How many proofs that something is zero are going on, each resting on the next.
    static DEPTH: Cell<u32> = const { Cell::new(0) };
}

/// Whether this is part of a proof.
pub(super) fn proving() -> bool {
    DEPTH.get() > 0
}

/// True only if `x` is proved to be zero, by any means available.
pub(super) fn is_zero(x: &Canon) -> bool {
    if let Some(q) = x.as_num() {
        return q.is_zero();
    }
    // The proofs are slow, so first rule out anything that is plainly not zero.
    if numeric::sign_within(&x.to_expr(), 256).is_some() {
        return false;
    }
    // Each proof can rest on others about smaller values. Those normally run out quickly,
    // but a power too large to multiply out could otherwise lead round in a circle.
    if DEPTH.get() >= MAX_PROOF_DEPTH {
        return false;
    }
    DEPTH.set(DEPTH.get() + 1);
    let proved = prove_zero(x);
    DEPTH.set(DEPTH.get() - 1);
    proved
}

fn prove_zero(x: &Canon) -> bool {
    let Ok(resolved) = algebraic::resolve(x.clone()) else { return false };
    let mut x = trig::simplify(resolved);
    if let Some(y) = arctan::combine(&x, is_zero) {
        x = y;
    }
    if x.0.is_empty() || algebraic::vanishes(&x) || logs::cancels(&x, is_zero) {
        return true;
    }
    if let Some(y) = congruence::unify(&x, is_zero) {
        x = trig::simplify(y);
    }
    x.0.is_empty() || roots::cancels(&x, is_zero) || hidden_zero(&x)
}
