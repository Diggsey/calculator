//! Turns expressions into their standard form.

use super::power::gather_powers;
use super::{Atom, Canon, Mono, Res};
use crate::Error;
use crate::exact::cache::{Cache, cached};
use crate::exact::expr::{Expr, Func, int, ratio};
use crate::exact::rules::algebraic;
use num_integer::Integer;

thread_local! {
    static KNOWN: Cache<Expr, Canon> = const { Cache::new() };
}

/// The standard form of an expression, as far as working it out shows. An error if that
/// depends on whether something is zero, and this isn't enough to tell.
pub(crate) fn canon_direct(x: &Expr) -> Res<Canon> {
    crate::stop::check();
    let find = |x: &Expr| Ok(finish(reduce(x)?));
    if x.children().is_empty() {
        return find(x);
    }
    cached(&KNOWN, x.clone(), |x| find(x))
}

/// The last steps for a value: joins powers, and recognises an algebraic number that is zero.
fn finish(x: Canon) -> Canon {
    let x = gather_powers(x);
    if algebraic::vanishes(&x) { Canon::default() } else { x }
}

fn reduce(x: &Expr) -> Res<Canon> {
    let go = canon_direct;
    match x {
        Expr::Num(q) => Ok(Canon::num(q.clone())),
        Expr::Pi => Ok(Canon::atom(Atom::Pi)),
        Expr::E => Ok(Canon::atom(Atom::Exp(Mono::new()))),
        Expr::Add(xs) => {
            let mut sum = Canon::default();
            for x in xs {
                sum = sum.add(&go(x)?);
            }
            sum.cancel()
        }
        Expr::Mul(xs) => xs.iter().try_fold(Canon::one(), |a, x| {
            let x = go(x)?;
            match a.mul(&x) {
                Err(Error::TooComplex) => a.beside(&x),
                product => product,
            }
        }),
        Expr::Pow(b, e) => {
            if let (Expr::Pow(inner, p), Expr::Num(q)) = (&**b, &**e)
                && let Expr::Num(p) = &**p
                && p.is_integer()
                && p.numer().is_even()
                && !q.is_integer()
            {
                // (x^2)^(1/2) is |x|, not x.
                let x = go(inner)?;
                let x = if x.sign()? < 0 { x.neg() } else { x };
                return x.pow(&(p * q));
            }
            let (base, e) = (go(b)?, go(e)?);
            match e.as_num() {
                Some(q) => base.pow(&q),
                None => match base.sign()? {
                    0 if e.sign()? > 0 => Ok(Canon::default()),
                    0 => Err(Error::DivisionByZero),
                    -1 => Err(Error::Domain("a negative number can't be raised to an irrational power")),
                    _ => base.ln()?.mul(&e)?.exp(),
                },
            }
        }
        Expr::Call(f, a) => {
            let a = go(a)?;
            let asin = |a: &Canon| -> Res<Canon> {
                let square = Canon::one().sub(&a.mul(a)?);
                let square = finish(square.cancel()?);
                match square.sign()? {
                    0 => Ok(Canon::num_pi(ratio(a.sign()? as i64, 2))),
                    1 => a.mul(&square.pow(&ratio(-1, 2))?)?.cancel()?.atan(),
                    _ => Err(Error::Domain("asin and acos need a number from -1 to 1")),
                }
            };
            match f {
                Func::Atan => a.atan(),
                Func::Sinh | Func::Cosh => {
                    let sign = if f == &Func::Cosh { 1 } else { -1 };
                    let sum = a.exp()?.add(&a.neg().exp()?.scale(&int(sign)));
                    Ok(sum.scale(&ratio(1, 2)))
                }
                Func::Tanh => {
                    let square = a.scale(&int(2)).exp()?;
                    let one = Canon::one();
                    square.sub(&one).mul(&square.add(&one).pow(&int(-1))?)
                }
                Func::Asin => asin(&a),
                Func::Acos => Ok(Canon::num_pi(ratio(1, 2)).sub(&asin(&a)?)),
                Func::Ln => a.ln(),
                // What these come to is for the rules to work out.
                Func::Cos => Ok(Canon::atom(Atom::Cos(a))),
                Func::Sin => Ok(Canon::atom(Atom::Sin(a))),
                Func::Tan => {
                    let c = finish(a.cos()?);
                    if c.0.is_empty() {
                        return Err(Error::Domain("tan is undefined at odd multiples of π/2"));
                    }
                    a.sin()?.mul(&c.pow(&int(-1))?)
                }
            }
        }
    }
}
