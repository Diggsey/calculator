//! Real numbers of any size, held as intervals.
//!
//! `Near` is (mid ± rad)·2^exp. Past about 2^(2^2000) even the exponent is unwieldy, so
//! `Far` stores a number by the logarithm of its size. That can itself be `Far`, so
//! towers of powers work, and very large is never confused with very small.

use super::ball::{self, Ball};
use crate::exact::expr::Q;
use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};

#[derive(Clone, Debug)]
pub(crate) enum Real {
    Near {
        ball: Ball,
        exp: BigInt,
    },
    /// ±e^log, where log is far from zero in either direction.
    Far {
        negative: bool,
        log: Box<Real>,
    },
}

use Real::{Far, Near};

/// Logarithms with more bits than this are kept as `Far`.
const MAX_LOG_BITS: i64 = 2_000;
/// Angles with more bits than this are not reduced; the result is just 0 ± 1.
const MAX_ANGLE_BITS: i64 = 20_000;

fn near(mid: BigInt, rad: BigInt, exp: BigInt) -> Real {
    Near { ball: Ball { mid, rad }, exp }
}

fn shift(x: &BigInt, by: i64) -> BigInt {
    if by >= 0 { x << by } else { x >> -by }
}

/// Every operation takes `w`, the number of significant bits to keep. `None` means the
/// interval is too wide to continue, so a larger `w` is needed.
impl Real {
    pub(crate) fn int(n: i64) -> Real {
        near(n.into(), BigInt::zero(), BigInt::zero())
    }

    pub(crate) fn rational(q: &Q, w: u64) -> Real {
        let up = w + q.denom().bits();
        let exact = q.is_integer();
        let mid = if exact { q.numer().clone() } else { (q.numer() << up).div_floor(q.denom()) };
        near(mid, (!exact as i32).into(), if exact { 0.into() } else { -BigInt::from(up) }).trim(w)
    }

    /// A ball in units of 2^-p.
    pub(crate) fn fixed(ball: Ball, p: u64) -> Real {
        Near { ball, exp: -BigInt::from(p) }
    }

    fn trim(self, w: u64) -> Real {
        match self {
            Near { ball, exp } if ball.mid.bits() > w => {
                let s = ball.mid.bits() - w;
                near(ball.mid >> s, (ball.rad >> s) + 2, exp + s)
            }
            Near { ball, exp } if ball.rad.bits() > 64 && ball.mid.bits() <= ball.rad.bits() => {
                let s = ball.rad.bits() - 64;
                near(ball.mid >> s, (ball.rad >> s) + 2, exp + s)
            }
            x => x,
        }
    }

    /// 1 or -1 if the sign is certain, 0 if this is exactly zero.
    pub(crate) fn sign(&self) -> Option<i32> {
        match self {
            Far { negative, .. } => Some(if *negative { -1 } else { 1 }),
            Near { ball, .. } => match () {
                _ if ball.lo().is_positive() => Some(1),
                _ if ball.hi().is_negative() => Some(-1),
                _ if ball.mid.is_zero() && ball.rad.is_zero() => Some(0),
                _ => None,
            },
        }
    }

    /// The least n for which |self| < 2^n is known, for `Near` values.
    pub(crate) fn top(&self) -> Option<BigInt> {
        match self {
            Near { ball, exp } => Some(exp + (ball.mid.abs() + &ball.rad).bits()),
            Far { .. } => None,
        }
    }

    pub(crate) fn neg(self) -> Real {
        match self {
            Near { ball, exp } => near(-ball.mid, ball.rad, exp),
            Far { negative, log } => Far { negative: !negative, log },
        }
    }

    fn with_sign(self, negative: bool) -> Real {
        if negative { self.neg() } else { self }
    }

    /// In units of 2^-p, or `None` if that would be enormous.
    pub(crate) fn to_fixed(&self, p: u64) -> Option<Ball> {
        let tiny = || Ball { mid: BigInt::zero(), rad: BigInt::one() };
        match self {
            Far { log, .. } => (log.sign()? < 0).then(tiny),
            Near { ball, exp } => {
                if ball.mid.is_zero() && ball.rad.is_zero() {
                    return Some(ball.clone());
                }
                let by = exp + p;
                if (self.top()? + p).is_negative() {
                    return Some(tiny());
                }
                let by = by.to_i64().filter(|b| *b < 1_000_000)?;
                let rad = shift(&ball.rad, by) + if by < 0 { 2 } else { 0 };
                Some(Ball { mid: shift(&ball.mid, by), rad })
            }
        }
    }

    pub(crate) fn mul(&self, o: &Real, w: u64) -> Option<Real> {
        if let (Near { ball: a, exp: e }, Near { ball: b, exp: f }) = (self, o) {
            let rad = a.mid.abs() * &b.rad + b.mid.abs() * &a.rad + &a.rad * &b.rad;
            return Some(near(&a.mid * &b.mid, rad, e + f).trim(w));
        }
        let (s, t) = (self.sign()?, o.sign()?);
        if s == 0 || t == 0 {
            return Some(Real::int(0));
        }
        let log = self.log_size(w)?.add(&o.log_size(w)?, w)?;
        Some(log.exp(w)?.with_sign(s != t))
    }

    pub(crate) fn add(&self, o: &Real, w: u64) -> Option<Real> {
        if self.sign() == Some(0) {
            return Some(o.clone());
        }
        if o.sign() == Some(0) {
            return Some(self.clone());
        }
        if let (Near { ball: a, exp: e }, Near { ball: b, exp: f }) = (self, o) {
            if e < f {
                return o.add(self, w);
            }
            // Give short values such as 1 a full set of bits, so that a term below the
            // last place of the other can be covered by widening it one unit.
            let pad = w.saturating_sub(a.mid.bits());
            let last_place = e - pad;
            if o.top()? <= last_place {
                return Some(near(&a.mid << pad, (&a.rad << pad) + 1, last_place));
            }
            let by = (e - f).to_i64()?;
            return Some(near((&a.mid << by) + &b.mid, (&a.rad << by) + &b.rad, f.clone()).trim(w));
        }
        // Work relative to the larger: a + b = a·(1 + b/a).
        let (big, small) = match (self.sign(), o.sign()) {
            (Some(_), Some(_)) => {
                let gap = self.log_size(w)?.add(&o.log_size(w)?.neg(), w)?;
                if gap.sign() == Some(-1) { (o, self) } else { (self, o) }
            }
            (Some(_), None) => (self, o),
            _ => (o, self),
        };
        let share = match small.sign() {
            Some(_) => small.mul(&big.inv(w)?, w)?,
            None => {
                // Only a bound on the size of the small term is known.
                let Near { ball, exp } = small else { return None };
                let bound = near(ball.mid.abs() + &ball.rad, BigInt::zero(), exp.clone());
                match bound.mul(&big.inv(w)?, w)? {
                    Near { ball, exp } => near(BigInt::zero(), ball.mid.abs() + ball.rad, exp),
                    Far { log, .. } if log.sign()? < 0 => negligible(),
                    Far { .. } => return None,
                }
            }
        };
        let share = match share {
            Far { log, .. } if log.sign()? < 0 => negligible(),
            x => x,
        };
        if matches!(share, Far { .. }) {
            return None;
        }
        big.mul(&Real::int(1).add(&share, w)?, w)
    }

    pub(crate) fn inv(&self, w: u64) -> Option<Real> {
        if self.sign()? == 0 {
            return None;
        }
        match self {
            Far { negative, log } => Some(Far { negative: *negative, log: Box::new(log.clone().neg()) }),
            Near { ball, exp } => {
                let up = ball.mid.bits() + w;
                let one = BigInt::one() << up;
                let (lo, hi) = (one.div_floor(&ball.hi()), one.div_floor(&ball.lo()) + 1);
                Some(Near { ball: Ball::from_bounds(lo, hi), exp: -exp - up }.trim(w))
            }
        }
    }

    pub(crate) fn powi(&self, mut n: u64, w: u64) -> Option<Real> {
        let (mut out, mut base) = (Real::int(1), self.clone());
        while n > 0 {
            if n & 1 == 1 {
                out = out.mul(&base, w)?;
            }
            n >>= 1;
            if n > 0 {
                base = base.mul(&base, w)?;
            }
        }
        Some(out)
    }

    pub(crate) fn root(&self, k: u32, w: u64) -> Option<Real> {
        let (ball, exp) = match self {
            Far { negative, log } => {
                if *negative && k.is_multiple_of(2) {
                    return None;
                }
                let part = log.mul(&Real::rational(&Q::new(1.into(), k.into()), w), w)?;
                return Some(part.exp(w)?.with_sign(*negative));
            }
            Near { ball, exp } => (ball, exp),
        };
        // Make the exponent a multiple of k, with room for w bits of root.
        let up = exp.mod_floor(&k.into()).to_u64()? + k as u64 * w;
        let root = |x: BigInt, away: bool| -> BigInt {
            let r = (x.abs() << up).nth_root(k) + (away as i32);
            if x.is_negative() { -r } else { r }
        };
        let (mut lo, hi) = (ball.lo(), ball.hi());
        if k.is_multiple_of(2) {
            if hi.is_negative() {
                return None;
            }
            // A lower bound below zero is only rounding: the exact core has already
            // rejected even roots of negative numbers.
            lo = lo.max(BigInt::zero());
        }
        let (down, upward) = (lo.is_negative(), !hi.is_negative());
        let ball = Ball::from_bounds(root(lo, down), root(hi, upward));
        Some(Near { ball, exp: (exp - up).div_floor(&k.into()) }.trim(w))
    }

    pub(crate) fn exp(&self, w: u64) -> Option<Real> {
        let far = || Far { negative: false, log: Box::new(self.clone()) };
        let Some(top) = self.top() else { return Some(far()) };
        if top > MAX_LOG_BITS.into() {
            self.sign()?;
            return Some(far());
        }
        // e^x = 2^k · e^(x − k·ln 2)
        let p = w + 16;
        let x = self.to_fixed(p)?;
        if x.rad.bits() > p {
            return None;
        }
        let precise = p + top.to_u64().unwrap_or(0) + 8;
        let ln2 = ball::ln2(precise);
        let k = (&x.mid << (precise - p)).div_floor(&ln2.mid);
        let rest = &x.mid - ((&ln2.mid * &k) >> (precise - p));
        let y = ball::exp(&Ball { mid: rest, rad: x.rad + 4 }, p)?;
        Some(Near { ball: y, exp: k - p }.trim(w))
    }

    /// ln|self|
    pub(crate) fn log_size(&self, w: u64) -> Option<Real> {
        match self {
            Far { log, .. } => Some((**log).clone()),
            Near { ball, exp } => {
                let (lo, hi) = if self.sign()? < 0 { (-ball.hi(), -ball.lo()) } else { (ball.lo(), ball.hi()) };
                if !lo.is_positive() {
                    return None;
                }
                let p = w + 16;
                let (a, b) = (ball::ln_point(&lo, p), ball::ln_point(&hi, p));
                let k = exp + p;
                let precise = p + k.bits();
                let ln2 = ball::ln2(precise);
                let whole = Ball { mid: (ln2.mid * &k) >> (precise - p), rad: 4.into() };
                let ball = Ball::from_bounds(a.lo() + whole.lo(), b.hi() + whole.hi());
                Some(Real::fixed(ball, p).trim(w + 64))
            }
        }
    }

    pub(crate) fn ln(&self, w: u64) -> Option<Real> {
        if self.sign()? <= 0 { None } else { self.log_size(w) }
    }

    pub(crate) fn cos(&self, w: u64) -> Option<Real> {
        self.wave(w, ball::cos)
    }

    pub(crate) fn sin(&self, w: u64) -> Option<Real> {
        self.wave(w, ball::sin)
    }

    pub(crate) fn atan(&self, w: u64) -> Option<Real> {
        let large = match self {
            Far { log, .. } => log.sign()? > 0,
            Near { .. } => self.top()? > BigInt::one(),
        };
        if large {
            // atan(x) = ±π/2 − atan(1/x)
            let negative = self.sign()? < 0;
            let quarter = Real::fixed(ball::quarter_turn(w), w).with_sign(negative);
            return quarter.add(&self.inv(w)?.atan(w)?.neg(), w);
        }
        let tiny = self.top().is_none_or(|t| t < -BigInt::from(w));
        if tiny {
            // Within x³/3 of x itself.
            return self.mul(&near(BigInt::one() << (2 * w), BigInt::one(), -BigInt::from(2 * w)), w);
        }
        let p = w + 16;
        let x = self.to_fixed(p)?;
        let y = ball::atan_point(&x.mid, p);
        // atan never changes faster than its argument.
        Some(Real::fixed(Ball { mid: y.mid, rad: y.rad + x.rad }, p).trim(w))
    }

    /// (e^x ± e^−x)/2
    pub(crate) fn hyperbolic(&self, sign: i64, w: u64) -> Option<Real> {
        let back = self.clone().neg().exp(w)?.mul(&Real::int(sign), w)?;
        self.exp(w)?.add(&back, w)?.mul(&Real::rational(&Q::new(1.into(), 2.into()), w), w)
    }

    pub(crate) fn asin(&self, w: u64) -> Option<Real> {
        // asin(x) = 2·atan(x/(1 + √(1 − x²)))
        let below = Real::int(1).add(&self.mul(self, w)?.neg(), w)?.root(2, w)?;
        let half = self.mul(&Real::int(1).add(&below, w)?.inv(w)?, w)?.atan(w)?;
        half.mul(&Real::int(2), w)
    }

    fn wave(&self, w: u64, f: fn(&Ball, u64) -> Ball) -> Option<Real> {
        let anywhere = near(BigInt::zero(), BigInt::one(), BigInt::zero());
        match self.top() {
            Some(top) if top <= MAX_ANGLE_BITS.into() => {
                let p = w + 16;
                let y = f(&self.to_fixed(p)?, p);
                Some(if y.rad.bits() > p { anywhere } else { Real::fixed(y, p) })
            }
            // Finding where in its cycle such an angle falls is out of reach.
            _ => Some(anywhere),
        }
    }
}

/// An interval around zero smaller than any difference that is ever resolved.
fn negligible() -> Real {
    near(BigInt::zero(), BigInt::one(), -(BigInt::from(1u8) << 64u32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exact::expr::ratio;

    /// Whether x is within its own bounds of `want`, and those are narrow.
    fn is_about(x: Option<Real>, want: f64) -> bool {
        let ball = x.and_then(|x| x.to_fixed(60)).expect("it is an ordinary size");
        let unit = 2f64.powi(60);
        let (lo, hi) = (ball.lo().to_f64().unwrap() / unit, ball.hi().to_f64().unwrap() / unit);
        lo <= want + 1e-12 && want <= hi + 1e-12 && hi - lo < 1e-12
    }

    #[test]
    fn bounds_hold_the_value() {
        for x in [-3.75, -1.0, -0.125, 0.25, 0.5, 1.0, 2.5, 40.0] {
            let real = Real::rational(&ratio((x * 8.0) as i64, 8), 100);
            assert!(is_about(Some(real.clone()), x), "{x}");
            assert!(is_about(real.sin(100), x.sin()) && is_about(real.cos(100), x.cos()), "{x}");
            assert!(is_about(real.atan(100), x.atan()) && is_about(real.inv(100), 1.0 / x), "{x}");
            if x < 4.0 {
                assert!(is_about(real.exp(100), x.exp()) && is_about(real.hyperbolic(1, 100), 2.0 * x.cosh() / 2.0), "{x}");
            }
            if x > 0.0 {
                assert!(is_about(real.ln(100), x.ln()) && is_about(real.root(3, 100), x.cbrt()), "{x}");
            } else {
                assert!(real.ln(100).is_none(), "{x}");
            }
            if x.abs() < 1.0 {
                assert!(is_about(real.asin(100), x.asin()), "{x}");
            }
        }
    }

    #[test]
    fn huge_and_tiny_keep_their_sign() {
        // e^e^10000 is far too long to hold, but its sign and size are still known.
        let huge = Real::int(10_000).exp(64).unwrap().exp(64).unwrap();
        assert!(matches!(huge, Far { .. }) && huge.sign() == Some(1));
        let tiny = huge.inv(64).unwrap().neg();
        assert_eq!(tiny.sign(), Some(-1));
        // Something that is only nearly zero is never said to be.
        assert_eq!(Real::int(1).add(&Real::int(-1), 64).unwrap().sign().filter(|s| *s != 0), None);
    }
}
