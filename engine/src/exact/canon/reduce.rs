//! Turns expressions into their standard form.

use super::power::gather_powers;
use super::prove::{is_zero, proving};
use super::{Atom, Canon, IsZero, Mono, Res};
use crate::Error;
use crate::exact::cache::{Cache, cached};
use crate::exact::expr::{Expr, Func, int, ratio};
use crate::exact::rules::{algebraic, arctan, congruence, logs, roots, trig};
use num_integer::Integer;

/// How much to do to recognise what is equal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Effort {
    /// Only what follows from working it out.
    Direct,
    /// Every proof there is.
    Full,
}

/// The standard form of an expression. A value that can be shown to be zero by any means
/// the calculator has comes back as exactly zero, wherever it is in the expression, so a
/// divisor is judged just as it would be on its own.
pub(crate) fn canon(x: &Expr) -> Res<Canon> {
    normalize(x, Effort::Full)
}

/// As `canon`, but without the proofs. Used on what the search for other forms finds.
pub(crate) fn canon_direct(x: &Expr) -> Res<Canon> {
    normalize(x, Effort::Direct)
}

thread_local! {
    static KNOWN: Cache<(Expr, Effort), Canon> = const { Cache::new() };
}

fn normalize(x: &Expr, effort: Effort) -> Res<Canon> {
    crate::stop::check();
    let find = |x: &Expr| Ok(finish(algebraic::resolve(reduce(x, effort)?)?, effort));
    // Fewer proofs are tried within another proof, so that isn't the last word.
    if x.children().is_empty() || proving() {
        return find(x);
    }
    cached(&KNOWN, (x.clone(), effort), |(x, _)| find(x))
}

/// The last steps for a value: combines what is proved equal, and recognises zero.
fn finish(x: Canon, effort: Effort) -> Canon {
    let full = effort == Effort::Full;
    let mut x = trig::simplify(gather_powers(x));
    if let Some(q) = logs::quotient(&x) {
        return Canon::num(q);
    }
    if let Some(y) = roots::three_cube_roots(&x) {
        x = y;
    }
    let proof: IsZero = if full { is_zero } else { algebraic::vanishes };
    if let Some(y) = arctan::combine(&x, proof) {
        x = trig::simplify(y);
    }
    if full && let Some(y) = congruence::unify(&x, is_zero) {
        x = trig::simplify(y);
    }
    if full && x.as_num().is_none() && is_zero(&x) { Canon::default() } else { x }
}

fn reduce(x: &Expr, effort: Effort) -> Res<Canon> {
    let go = |x: &Expr| normalize(x, effort);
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
                let square = finish(algebraic::resolve(square.cancel()?)?, effort);
                match square.sign()? {
                    0 => Ok(Canon::num_pi(ratio(a.sign()? as i64, 2))),
                    1 if let Some(r) = arctan::acos_fraction(a) => Ok(Canon::num_pi(ratio(1, 2) - r)),
                    1 => arctan::atan(&a.mul(&square.pow(&ratio(-1, 2))?)?.cancel()?),
                    _ => Err(Error::Domain("asin and acos need a number from -1 to 1")),
                }
            };
            match f {
                Func::Atan => arctan::atan(&a),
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
                Func::Cos => a.cos(),
                Func::Sin => a.sin(),
                Func::Tan => {
                    let c = finish(a.cos()?, effort);
                    if c.0.is_empty() {
                        return Err(Error::Domain("tan is undefined at odd multiples of π/2"));
                    }
                    a.sin()?.mul(&c.pow(&int(-1))?)
                }
            }
        }
    }
}
