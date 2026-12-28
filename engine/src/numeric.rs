//! Evaluates expressions to any precision with a proven error bound.
//!
//! A `Ball` is `mid ± rad` in units of 2^-p; `Real` adds an unlimited exponent. Every operation widens `rad` enough to
//! cover its own rounding, so the true value always lies inside.

use crate::expr::{Expr, Func};
use crate::real::Real;
use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct Ball {
    pub mid: BigInt,
    pub rad: BigInt,
}

/// The precision limit for deciding a sign, in bits.
const MAX_SIGN_BITS: u64 = 8192;

impl Ball {
    fn new(mid: BigInt, rad: impl Into<BigInt>) -> Ball {
        Ball { mid, rad: rad.into() }
    }

    pub fn lo(&self) -> BigInt {
        &self.mid - &self.rad
    }

    pub fn hi(&self) -> BigInt {
        &self.mid + &self.rad
    }

    pub fn from_bounds(lo: BigInt, hi: BigInt) -> Ball {
        let mid: BigInt = (&lo + &hi) >> 1;
        let rad = BigInt::max(&hi - &mid, &mid - &lo);
        Ball { mid, rad }
    }

    fn add(&self, o: &Ball) -> Ball {
        Ball::new(&self.mid + &o.mid, &self.rad + &o.rad)
    }

    fn mul(&self, o: &Ball, p: u64) -> Ball {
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
        if negative { sum -= t } else { sum += t }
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

fn pi(p: u64) -> Ball {
    cached("pi", p, |p| {
        // Machin: π = 16·atan(1/5) − 4·atan(1/239)
        let (a, b) = (inverse_series(5, true, p + 8), inverse_series(239, true, p + 8));
        Ball::new((a.mid * 16 - b.mid * 4) >> 8, 2)
    })
}

pub fn ln2(p: u64) -> Ball {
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

pub fn exp(x: &Ball, p: u64) -> Option<Ball> {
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
pub fn ln_point(m: &BigInt, p: u64) -> Ball {
    let w = p + 16;
    let shift = m.bits() as i64 - p as i64;
    // Scale into [1/2, 1), where |z| ≤ 1/3.
    let scaled = if w as i64 >= m.bits() as i64 {
        m << (w - m.bits())
    } else {
        m >> (m.bits() - w)
    };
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

pub fn cos(x: &Ball, p: u64) -> Ball {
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

pub fn sin(x: &Ball, p: u64) -> Ball {
    let quarter = pi(p);
    cos(&Ball::new(&x.mid - (quarter.mid >> 1), &x.rad + 3), p)
}

/// atan of the exact value `m`·2^-p, for sizes up to about 2.
pub fn atan_point(m: &BigInt, p: u64) -> Ball {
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
pub fn quarter_turn(p: u64) -> Ball {
    let b = pi(p + 1);
    Ball::new(b.mid >> 2, (b.rad >> 2) + 2)
}

/// Evaluates to about `w` significant bits. `None` means that is not enough to finish.
pub fn real(x: &Expr, w: u64) -> Option<Real> {
    match x {
        Expr::Num(q) => Some(Real::rational(q, w)),
        Expr::Pi => Some(Real::fixed(pi(w), w)),
        Expr::E => Real::int(1).exp(w),
        Expr::Add(xs) => xs.iter().try_fold(Real::int(0), |a, x| a.add(&real(x, w)?, w)),
        Expr::Mul(xs) => xs.iter().try_fold(Real::int(1), |a, x| a.mul(&real(x, w)?, w)),
        Expr::Pow(b, e) => {
            let base = real(b, w)?;
            if let Expr::Num(q) = &**e
                && let (Some(n), Some(k)) = (q.numer().abs().to_u64(), q.denom().to_u32())
                && k <= 64
            {
                let root = if k == 1 { base } else { base.root(k, w)? };
                let y = root.powi(n, w)?;
                return if q.is_negative() { y.inv(w) } else { Some(y) };
            }
            real(e, w)?.mul(&base.ln(w)?, w)?.exp(w)
        }
        Expr::Call(f, a) => {
            let a = real(a, w)?;
            match f {
                Func::Ln => a.ln(w),
                Func::Sin => a.sin(w),
                Func::Cos => a.cos(w),
                Func::Tan => a.sin(w)?.mul(&a.cos(w)?.inv(w)?, w),
                Func::Atan => a.atan(w),
                Func::Sinh => a.hyperbolic(-1, w),
                Func::Cosh => a.hyperbolic(1, w),
                Func::Tanh => a.hyperbolic(-1, w)?.mul(&a.hyperbolic(1, w)?.inv(w)?, w),
                Func::Asin => a.asin(w),
                Func::Acos => Real::fixed(quarter_turn(w), w).add(&a.asin(w)?.neg(), w),
            }
        }
    }
}

/// The value in units of 2^-p.
pub fn eval(x: &Expr, p: u64) -> Option<Ball> {
    real(x, p)?.to_fixed(p)
}

/// The proven sign, or `None` if the value is too close to zero to tell.
pub fn sign(x: &Expr) -> Option<i32> {
    sign_within(x, MAX_SIGN_BITS)
}

pub fn sign_within(x: &Expr, max_bits: u64) -> Option<i32> {
    let mut w = 64;
    while w <= max_bits {
        if let Some(s) = real(x, w).and_then(|r| r.sign()) {
            return Some(s);
        }
        w *= 2;
    }
    None
}

/// Compares two expressions to about 50 digits. `None` if that can't be settled.
pub fn agree(a: &Expr, b: &Expr) -> Option<bool> {
    const MATCH: u64 = 166;
    let mut w = 192;
    while w <= MAX_SIGN_BITS {
        if let (Some(x), Some(y)) = (real(a, w), real(b, w))
            && let Some(gap) = x.add(&y.neg(), w)
        {
            match gap.sign() {
                Some(0) => return Some(true),
                Some(_) => return Some(false),
                None => {}
            }
            // The gap may be zero; accept once it is tiny next to the values themselves.
            if let (Some(gap), Some(size)) = (gap.top(), x.top())
                && gap <= size.max(0.into()) - MATCH
            {
                return Some(true);
            }
        }
        w *= 2;
    }
    None
}

/// A value written in base ten.
pub enum Decimal {
    /// digits[0].digits[1..] × 10^exponent, truncated. If not `certain`, the last digit
    /// may be one out.
    Digits { negative: bool, digits: String, exponent: i64, certain: bool },
    /// ±10^exponent, when the exponent is itself too long to write out.
    Power { negative: bool, exponent: Box<Decimal> },
    /// Not zero to any precision tried, but known to be smaller than 10^-places.
    NearZero { places: u64 },
    /// The precision needed is out of reach, as for the sine of an enormous number.
    Unknown,
}

pub fn decimal(x: &Expr, significant: usize) -> Decimal {
    let mut w = 64 + significant as u64 * 4;
    let limit = w.max(1024) * 8;
    let mut last = Decimal::Unknown;
    while w <= limit {
        if let Some(r) = real(x, w) {
            if let Some(d) = in_base_ten(&r, significant, w) {
                if is_certain(&d) {
                    return d;
                }
                last = d;
            } else if let Some(top) = r.top()
                && let Some(bits) = (-top).to_u64()
                && bits >= 64
            {
                last = Decimal::NearZero { places: bits * 30102 / 100_000 };
            }
        }
        w *= 2;
    }
    last
}

fn is_certain(d: &Decimal) -> bool {
    match d {
        Decimal::Digits { certain, .. } => *certain,
        Decimal::Power { exponent, .. } => is_certain(exponent),
        _ => false,
    }
}

/// `None` if the sign isn't settled at this precision.
fn in_base_ten(r: &Real, significant: usize, w: u64) -> Option<Decimal> {
    let negative = match r.sign()? {
        0 => return None,
        s => s < 0,
    };
    if let Real::Near { ball, exp } = r
        && let Some(p) = (-exp).to_i64().filter(|p| p.abs() < 40_000)
    {
        let (a, z) = (ball.lo().abs(), ball.hi().abs());
        let first = truncated(&a, p, significant);
        let second = truncated(&z, p, significant);
        let certain = first == second;
        return Some(Decimal::Digits { negative, digits: second.0, exponent: second.1, certain });
    }
    let ln10 = Real::int(10).ln(w)?;
    let log = r.log_size(w)?.mul(&ln10.inv(w)?, w)?;
    // Exponents up to 15 digits are written out; the rest become a power of a power.
    if log.top().is_some_and(|t| t < 50.into()) {
        let fixed = log.to_fixed(w)?;
        let whole = fixed.lo() >> w;
        if whole != fixed.hi() >> w {
            return None;
        }
        let part = Ball::new(&fixed.mid - (&whole << w), fixed.rad);
        let lead = Real::fixed(part, w).mul(&ln10, w)?.exp(w)?;
        return match in_base_ten(&lead, significant, w)? {
            Decimal::Digits { digits, exponent: 0, certain, .. } => {
                Some(Decimal::Digits { negative, digits, exponent: whole.to_i64()?, certain })
            }
            _ => None,
        };
    }
    Some(Decimal::Power { negative, exponent: Box::new(in_base_ten(&log, significant, w)?) })
}

/// Leading decimal digits of m·2^-p, and the power of ten of the first.
fn truncated(m: &BigInt, p: i64, significant: usize) -> (String, i64) {
    // log10(2) as a fraction gives an estimate that is at most a few places out.
    let guess = (m.bits() as i64 - p) * 30103 / 100_000;
    let places = significant as i64 + 2 - guess;
    let (mut top, mut bottom) = (m.clone(), BigInt::one());
    if places >= 0 { top *= BigInt::from(10).pow(places as u32) } else { bottom *= BigInt::from(10).pow(-places as u32) }
    if p >= 0 { bottom <<= p } else { top <<= -p }
    let mut text = (top / bottom).to_string();
    let exponent = text.len() as i64 - 1 - places;
    text.truncate(significant);
    (text, exponent)
}
