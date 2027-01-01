//! Logarithms, powers of e, sines and cosines.

use super::power::atoms_positive;
use super::{Atom, Canon, Res, canon_direct, factor, single};
use crate::Error;
use crate::exact::expr::{Expr, Q, int, ratio};
use crate::exact::rules::field;
use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};

impl Canon {
    pub(crate) fn ln(&self) -> Res<Canon> {
        if self.sign()? <= 0 {
            return Err(Error::Domain("ln needs a number greater than zero"));
        }
        let whole = || Canon::atom(Atom::Ln(self.clone()));
        let (m, c) = match self.0.len() {
            1 => self.0.iter().next().expect("one term"),
            _ => {
                let (base, n) = field::primitive(self, &Canon::default());
                if n > 1 {
                    return Ok(base.ln()?.scale(&int(n)));
                }
                let (scale, sum) = self.positive_part()?;
                if let Some(root) = sum.half_angle_root()? {
                    return Ok(ln_rational(&scale).add(&root.size()?.ln()?.scale(&int(2))));
                }
                if let Some(factors) = sum.factors()? {
                    let mut out = ln_rational(&scale).add(&factors.outer.ln()?);
                    for (part, k) in factors.sums {
                        out = out.add(&part.ln()?.scale(&int(k)));
                    }
                    return Ok(out);
                }
                if !scale.is_one() {
                    let (base, n) = field::primitive(&sum, &Canon::default());
                    if n > 1 {
                        return Ok(ln_rational(&scale).add(&base.ln()?.scale(&int(n))));
                    }
                }
                if scale.is_one() {
                    return Ok(whole());
                }
                return Ok(ln_rational(&scale).add(&Canon::atom(Atom::Ln(sum))));
            }
        };
        if m.len() == 1 && c.is_one() && !atoms_positive(m) && m.values().all(|e| e.is_one()) {
            return Ok(whole());
        }
        let mut out = ln_rational(&c.abs());
        for (atom, e) in m {
            let part = match atom {
                Atom::Exp(inner) => Canon::term(Q::one(), inner.clone()),
                Atom::Int(n) => ln_rational(&Q::from_integer(n.clone())),
                Atom::Sum(sum) => Canon::atom(Atom::Ln(sum.clone())),
                other => Canon::atom(Atom::Ln(Canon::atom(other.clone()).size()?)),
            };
            out = out.add(&part.scale(e));
        }
        Ok(out)
    }

    pub(crate) fn exp(&self) -> Res<Canon> {
        let mut out = Canon::one();
        for (m, c) in &self.0 {
            let part = match m.iter().next() {
                Some((Atom::Ln(x), e)) if m.len() == 1 && e.is_one() => x.pow(c)?,
                _ => Canon::term(Q::one(), single(Atom::Exp(m.clone()), c.clone())),
            };
            out = out.mul(&part)?;
        }
        Ok(out)
    }

    /// The arctangent of something negative is written as minus that of the opposite.
    pub(crate) fn atan(&self) -> Res<Canon> {
        Ok(match self.sign()? {
            0 => Canon::default(),
            -1 => Canon::atom(Atom::Atan(self.neg())).neg(),
            _ => Canon::atom(Atom::Atan(self.clone())),
        })
    }

    /// Splits off the rational multiple of π: self = r·π + rest.
    pub(crate) fn split_pi(&self) -> (Q, Canon) {
        let mut rest = self.clone();
        let r = rest.0.remove(&single(Atom::Pi, Q::one())).unwrap_or_else(Q::zero);
        (r, rest)
    }

    pub(crate) fn sin(&self) -> Res<Canon> {
        // sin x = cos(x − π/2)
        self.add(&Canon::term(ratio(-1, 2), single(Atom::Pi, Q::one()))).cos()
    }

    pub(crate) fn cos(&self) -> Res<Canon> {
        let (r, rest) = self.split_pi();
        let two = int(2);
        let r = &r - (&r / &two).floor() * &two;
        if rest.0.is_empty() {
            return cos_pi(&r);
        }
        // Reduce the π part to [0, 1/2) in quarter turns, then make the rest start positive.
        let flip = rest.0.values().next_back().is_some_and(|q| q.is_negative());
        let (r, rest) = if flip { (-r, rest.neg()) } else { (r, rest) };
        let turns = (&r * &two).floor();
        let left = r - &turns / &two;
        let arg = rest.add(&Canon::term(left, single(Atom::Pi, Q::one())));
        Ok(match turns.to_integer().mod_floor(&BigInt::from(4)).to_i32() {
            Some(0) => Canon::atom(Atom::Cos(arg)),
            Some(1) => Canon::atom(Atom::Sin(arg)).neg(),
            Some(2) => Canon::atom(Atom::Cos(arg)).neg(),
            _ => Canon::atom(Atom::Sin(arg)),
        })
    }
}

fn ln_rational(c: &Q) -> Canon {
    let mut out = Canon::default();
    for (n, sign) in [(c.numer(), 1), (c.denom(), -1)] {
        for (prime, k) in factor(n) {
            let log = Atom::Ln(Canon::num(Q::from_integer(prime)));
            out = out.add(&Canon::atom(log).scale(&int(sign * k as i64)));
        }
    }
    out
}

/// cos(r·π) for r in [0, 2).
fn cos_pi(r: &Q) -> Res<Canon> {
    let one = Q::one();
    let r = if *r > one { int(2) - r } else { r.clone() };
    if r > ratio(1, 2) {
        return Ok(cos_pi(&(one - r))?.neg());
    }
    let root = |x: Expr| x.powq(ratio(1, 2));
    let sqrt = |n: i64| root(Expr::int(n));
    let over = |d: i64, x: Expr| Expr::Mul(vec![Expr::Num(ratio(1, d)), x]);
    let sum = |a: Expr, k: i64, b: Expr| Expr::Add(vec![a, Expr::Mul(vec![Expr::int(k), b])]);
    let key = (r.numer().to_i64().unwrap_or(0), r.denom().to_i64().unwrap_or(0));
    let exact = match key {
        (0, _) => Expr::int(1),
        (1, 2) => Expr::int(0),
        (1, 3) => Expr::Num(ratio(1, 2)),
        (1, 4) => over(2, sqrt(2)),
        (1, 6) => over(2, sqrt(3)),
        (1, 5) => over(4, sum(sqrt(5), 1, Expr::int(1))),
        (2, 5) => over(4, sum(sqrt(5), -1, Expr::int(1))),
        (1, 8) => over(2, root(sum(Expr::int(2), 1, sqrt(2)))),
        (3, 8) => over(2, root(sum(Expr::int(2), -1, sqrt(2)))),
        (1, 10) => over(4, root(sum(Expr::int(10), 2, sqrt(5)))),
        (3, 10) => over(4, root(sum(Expr::int(10), -2, sqrt(5)))),
        (1, 12) => over(4, sum(sqrt(6), 1, sqrt(2))),
        (5, 12) => over(4, sum(sqrt(6), -1, sqrt(2))),
        _ => return Ok(Canon::atom(Atom::Cos(Canon::term(r, single(Atom::Pi, Q::one()))))),
    };
    canon_direct(&exact)
}
