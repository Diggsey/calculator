//! Complex numbers, whose angles are what combinations of waves and of arctangents come to.

use crate::exact::canon::{Canon, Res};

#[derive(Clone, Default)]
pub(crate) struct Complex {
    pub re: Canon,
    pub im: Canon,
}

/// Simplifies each part of a result.
pub(crate) type Tidy = fn(Canon) -> Res<Canon>;

impl Complex {
    pub(crate) fn one() -> Complex {
        Complex { re: Canon::one(), im: Canon::default() }
    }

    pub(crate) fn add(&self, o: &Complex, tidy: Tidy) -> Res<Complex> {
        Ok(Complex { re: tidy(self.re.add(&o.re))?, im: tidy(self.im.add(&o.im))? })
    }

    pub(crate) fn times(&self, o: &Complex, tidy: Tidy) -> Res<Complex> {
        let re = self.re.mul(&o.re)?.sub(&self.im.mul(&o.im)?);
        let im = self.re.mul(&o.im)?.add(&self.im.mul(&o.re)?);
        Ok(Complex { re: tidy(re)?, im: tidy(im)? })
    }

    pub(crate) fn power(&self, n: i64, tidy: Tidy) -> Res<Complex> {
        (0..n).try_fold(Complex::one(), |z, _| z.times(self, tidy))
    }

    pub(crate) fn times_i(&self) -> Complex {
        Complex { re: self.im.neg(), im: self.re.clone() }
    }

    pub(crate) fn is_zero(&self) -> bool {
        self.re.0.is_empty() && self.im.0.is_empty()
    }
}
