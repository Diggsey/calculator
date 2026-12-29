//! Arithmetic on intervals of fixed precision. A `Ball` is `mid ± rad` in units of 2^-p.
//! Every operation widens `rad` enough to cover its own rounding, so the true value always
//! lies inside.

use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, Zero};
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub(crate) struct Ball {
    pub mid: BigInt,
    pub rad: BigInt,
}

impl Ball {
    pub(crate) fn new(mid: BigInt, rad: impl Into<BigInt>) -> Ball {
        Ball { mid, rad: rad.into() }
    }

    pub(crate) fn lo(&self) -> BigInt {
        &self.mid - &self.rad
    }

    pub(crate) fn hi(&self) -> BigInt {
        &self.mid + &self.rad
    }

    pub(crate) fn from_bounds(lo: BigInt, hi: BigInt) -> Ball {
        let mid: BigInt = (&lo + &hi) >> 1;
        let rad = BigInt::max(&hi - &mid, &mid - &lo);
        Ball { mid, rad }
    }

    pub(crate) fn add(&self, o: &Ball) -> Ball {
        Ball::new(&self.mid + &o.mid, &self.rad + &o.rad)
    }

    pub(crate) fn mul(&self, o: &Ball, p: u64) -> Ball {
        let err = self.mid.abs() * &o.rad + o.mid.abs() * &self.rad + &self.rad * &o.rad;
        Ball::new((&self.mid * &o.mid) >> p, (err >> p) + 2)
    }
}

/// atanh(1/n) or atan(1/n), to within a few units of 2^-p.
fn inverse_series(n: u32, alternating: bool, p: u64) -> Ball {
    let guard = 32;
    let square = BigInt::from(n) * n;
    let mut term = (BigInt::one() << (p + guard)) / n;
    let (mut sum, mut k, mut negative) = (BigInt::zero(), 1u32, false);
    while !term.is_zero() {
        let t = &term / k;
        if negative {
            sum -= t
        } else {
            sum += t
        }
        negative ^= alternating;
        term /= &square;
        k += 2;
    }
    Ball::new(sum >> guard, 2)
}

/// Looks up a constant, computing it to a round precision so that nearby requests share it.
fn cached(name: &'static str, p: u64, make: fn(u64) -> Ball) -> Ball {
    thread_local!(static CACHE: RefCell<HashMap<(&'static str, u64), Ball>> = RefCell::default());
    let full = (p + 8).next_power_of_two();
    let known = CACHE.with(|c| c.borrow().get(&(name, full)).cloned());
    let b = known.unwrap_or_else(|| {
        let b = make(full);
        CACHE.with(|c| c.borrow_mut().insert((name, full), b.clone()));
        b
    });
    Ball::new(b.mid >> (full - p), (b.rad >> (full - p)) + 2)
}

pub(super) fn pi(p: u64) -> Ball {
    cached("pi", p, |p| {
        // Machin: π = 16·atan(1/5) − 4·atan(1/239)
        let (a, b) = (inverse_series(5, true, p + 8), inverse_series(239, true, p + 8));
        Ball::new((a.mid * 16 - b.mid * 4) >> 8, 2)
    })
}

pub(super) fn ln2(p: u64) -> Ball {
    cached("ln2", p, |p| {
        let a = inverse_series(3, false, p + 8);
        Ball::new((a.mid * 2) >> 8, 2)
    })
}

/// Σ x^k / k!, taking every `step`-th term from `first`, for |x| ≤ 1.
fn taylor(x: &Ball, p: u64, step: u32, alternating: bool) -> Ball {
    let factor = if step == 2 { x.mul(x, p) } else { x.clone() };
    let mut term = Ball::new(BigInt::one() << p, 0);
    let mut sum = term.clone();
    let mut k = 0u32;
    while !term.mid.is_zero() {
        term = term.mul(&factor, p);
        let divisor = if step == 2 { (k + 1) * (k + 2) } else { k + 1 };
        term = Ball::new(term.mid.div_floor(&divisor.into()), term.rad / divisor + 2);
        if alternating {
            term.mid = -term.mid;
        }
        sum = sum.add(&term);
        k += step;
    }
    // The remaining tail is smaller than the last term's own error bound.
    Ball::new(sum.mid, sum.rad + term.rad * 2 + 2)
}

pub(super) fn exp(x: &Ball, p: u64) -> Option<Ball> {
    let bits = x.mid.bits().saturating_sub(p);
    if bits > 21 {
        return None;
    }
    let halvings = bits + 8;
    let w = p + 2 * halvings + 8;
    let small = Ball::new(&x.mid << (w - p - halvings), (&x.rad << (w - p - halvings)) + 1);
    let mut y = taylor(&small, w, 1, false);
    for _ in 0..halvings {
        y = y.mul(&y, w);
    }
    Some(Ball::new(y.mid >> (w - p), (y.rad >> (w - p)) + 2))
}

/// ln of the exact value `m`·2^-p, for positive `m`.
pub(super) fn ln_point(m: &BigInt, p: u64) -> Ball {
    let w = p + 16;
    let shift = m.bits() as i64 - p as i64;
    // Scale into [1/2, 1), where |z| ≤ 1/3.
    let scaled = if w as i64 >= m.bits() as i64 { m << (w - m.bits()) } else { m >> (m.bits() - w) };
    let one = BigInt::one() << w;
    let z = ((&scaled - &one) << w).div_floor(&(&scaled + &one));
    let square = (&z * &z) >> w;
    let (mut term, mut sum, mut k) = (z, BigInt::zero(), 1u32);
    while !term.is_zero() && term != BigInt::from(-1) {
        sum += term.div_floor(&k.into());
        term = (&term * &square) >> w;
        k += 2;
    }
    let l2 = ln2(w);
    let mid = sum * 2 + l2.mid * shift;
    let rad = BigInt::from(8 * k as i64 + 16) + l2.rad * shift.abs();
    Ball::new(mid >> 16, (rad >> 16) + 2)
}

pub(super) fn cos(x: &Ball, p: u64) -> Ball {
    let halvings = 6;
    let extra = 2 * halvings + 8 + x.mid.bits().saturating_sub(p);
    let w = p + extra;
    let two_pi = pi(w).mid * 2;
    let wide = &x.mid << extra;
    let turns = BigInt::div_floor(&(&wide + (&two_pi >> 1)), &two_pi);
    let reduced = Ball::new(wide - &two_pi * &turns, turns.abs() * 4);
    let small = Ball::new(reduced.mid >> halvings, (reduced.rad >> halvings) + 1);
    let mut y = taylor(&small, w, 2, true);
    let one = BigInt::one() << w;
    for _ in 0..halvings {
        let sq = y.mul(&y, w);
        y = Ball::new(sq.mid * 2 - &one, sq.rad * 2);
    }
    // cos never changes faster than its argument, so the input error carries over as is.
    Ball::new(y.mid >> extra, (y.rad >> extra) + 2 + &x.rad)
}

pub(super) fn sin(x: &Ball, p: u64) -> Ball {
    let quarter = pi(p);
    cos(&Ball::new(&x.mid - (quarter.mid >> 1), &x.rad + 3), p)
}

/// atan of the exact value `m`·2^-p, for sizes up to about 2.
pub(super) fn atan_point(m: &BigInt, p: u64) -> Ball {
    let halvings = 8;
    let w = p + 32;
    let one = BigInt::one() << w;
    let mut x: BigInt = m << 32;
    for _ in 0..halvings {
        // tan(a/2) = tan(a)/(1 + √(1 + tan²(a)))
        let root = ((&one << w) + &x * &x).sqrt();
        x = (x << w).div_floor(&(&one + root));
    }
    let square = (&x * &x) >> w;
    let (mut term, mut sum, mut k) = (x, BigInt::zero(), 1i64);
    while !term.is_zero() && term != BigInt::from(-1) {
        sum += term.div_floor(&k.into());
        term = -((&term * &square) >> w);
        k += 2;
    }
    // Each step is out by a few units at most, and doubling back multiplies that by 2^8.
    let rad = BigInt::from(8 * k + 64) << halvings;
    Ball::new((sum << halvings) >> 32, (rad >> 32) + 2)
}

/// π/2
pub(super) fn quarter_turn(p: u64) -> Ball {
    let b = pi(p + 1);
    Ball::new(b.mid >> 2, (b.rad >> 2) + 2)
}
