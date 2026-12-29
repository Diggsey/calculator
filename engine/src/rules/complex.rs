//! Complex numbers, whose angles are what combinations of waves and of arctangents come to.

use crate::canon::{Canon, Res};

#[derive(Clone, Default)]
pub struct Complex {
    pub re: Canon,
    pub im: Canon,
}

/// Simplifies each part of a result.
pub type Tidy = fn(Canon) -> Res<Canon>;

impl Complex {
    pub fn one() -> Complex {
        Complex { re: Canon::one(), im: Canon::default() }
    }

    pub fn add(&self, o: &Complex, tidy: Tidy) -> Res<Complex> {
        Ok(Complex { re: tidy(self.re.add(&o.re))?, im: tidy(self.im.add(&o.im))? })
    }

    pub fn times(&self, o: &Complex, tidy: Tidy) -> Res<Complex> {
        let re = self.re.mul(&o.re)?.sub(&self.im.mul(&o.im)?);
        let im = self.re.mul(&o.im)?.add(&self.im.mul(&o.re)?);
        Ok(Complex { re: tidy(re)?, im: tidy(im)? })
    }

    pub fn power(&self, n: i64, tidy: Tidy) -> Res<Complex> {
        (0..n).try_fold(Complex::one(), |z, _| z.times(self, tidy))
    }

    pub fn times_i(&self) -> Complex {
        Complex { re: self.im.neg(), im: self.re.clone() }
    }

    pub fn is_zero(&self) -> bool {
        self.re.0.is_empty() && self.im.0.is_empty()
    }
}
