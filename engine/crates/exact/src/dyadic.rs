//! Exact dyadic rationals: `m * 2^e` with an arbitrary-size integer `m`.
//!
//! Every finite `f64` is one of these, and sums, differences and products of them stay dyadic, so
//! any polynomial in input coordinates is computed with no rounding at all. Division never
//! happens here: points that would need it are kept homogeneous (see `point`).

use std::cmp::Ordering;
use std::ops::{Add, Mul, Neg, Sub};

use num_bigint::{BigInt, Sign};
use num_traits::{Signed, Zero};

#[derive(Clone, Debug)]
pub struct Dyadic {
    m: BigInt,
    e: i64,
}

impl Dyadic {
    pub fn zero() -> Self {
        Dyadic { m: BigInt::zero(), e: 0 }
    }

    /// The exact value of a finite `f64`.
    pub fn from_f64(x: f64) -> Self {
        assert!(x.is_finite(), "coordinates must be finite");
        if x == 0.0 {
            return Self::zero();
        }
        let bits = x.to_bits();
        let negative = bits >> 63 == 1;
        let exp_bits = ((bits >> 52) & 0x7ff) as i64;
        let frac = bits & ((1u64 << 52) - 1);
        let (mut mant, exp) = if exp_bits == 0 {
            (frac, -1074) // subnormal
        } else {
            (frac | (1u64 << 52), exp_bits - 1075)
        };
        let shift = mant.trailing_zeros() as i64; // keep the mantissa odd, so values compare cheaply
        mant >>= shift;
        let m = BigInt::from(mant);
        Dyadic { m: if negative { -m } else { m }, e: exp + shift }
    }

    pub fn from_bigint(m: BigInt) -> Self {
        Self::normalised(m, 0)
    }

    pub fn sign(&self) -> Ordering {
        match self.m.sign() {
            Sign::Minus => Ordering::Less,
            Sign::NoSign => Ordering::Equal,
            Sign::Plus => Ordering::Greater,
        }
    }

    pub fn is_zero(&self) -> bool {
        self.m.is_zero()
    }

    /// Nearest `f64` (for display and float filters only; never used to decide anything).
    pub fn to_f64(&self) -> f64 {
        if self.m.is_zero() {
            return 0.0;
        }
        let bits = self.m.bits() as i64;
        let keep = 60.min(bits);
        let top: BigInt = &self.m >> (bits - keep) as usize;
        let top: i64 = top.try_into().expect("60 bits fit");
        (top as f64) * 2f64.powi((self.e + bits - keep).clamp(-1100, 1100) as i32)
    }

    fn aligned(a: &Dyadic, b: &Dyadic) -> (BigInt, BigInt, i64) {
        match a.e.cmp(&b.e) {
            Ordering::Equal => (a.m.clone(), b.m.clone(), a.e),
            Ordering::Greater => (&a.m << (a.e - b.e) as usize, b.m.clone(), b.e),
            Ordering::Less => (a.m.clone(), &b.m << (b.e - a.e) as usize, a.e),
        }
    }

    fn normalised(m: BigInt, e: i64) -> Dyadic {
        if m.is_zero() {
            return Self::zero();
        }
        let tz = m.trailing_zeros().unwrap_or(0);
        Dyadic { m: m >> tz as usize, e: e + tz as i64 }
    }

    pub fn abs(&self) -> Dyadic {
        Dyadic { m: self.m.abs(), e: self.e }
    }

    /// `(t, k)` with `self ≈ t * 2^k`, `t` holding the top 60 bits of the mantissa, accurate to a
    /// relative 2^-52 (truncation plus one rounding). Zero gives `(0, 0)`.
    pub fn top(&self) -> (f64, i64) {
        if self.m.is_zero() {
            return (0.0, 0);
        }
        let bits = self.m.bits() as i64;
        let drop = (bits - 60).max(0);
        let t: BigInt = &self.m >> drop as usize;
        let t: i64 = t.try_into().expect("60 bits fit");
        (t as f64, self.e + drop)
    }

    /// The exact value as `(numerator, denominator, exponent)`: `num / den * 2^exp`, reduced, with
    /// `den > 0`; a canonical form, so equal values give equal parts.
    pub fn ratio(&self, den: &Dyadic) -> (BigInt, BigInt, i64) {
        use num_integer::Integer;
        assert!(!den.m.is_zero(), "zero denominator");
        if self.m.is_zero() {
            return (BigInt::zero(), BigInt::from(1), 0);
        }
        let g = self.m.gcd(&den.m);
        let (mut n, mut d) = (&self.m / &g, &den.m / &g);
        if d.sign() == Sign::Minus {
            n = -n;
            d = -d;
        }
        (n, d, self.e - den.e)
    }
}

/// `m * 2^e` in floats, or None when that would overflow or lose precision as a subnormal.
pub fn scaled(m: f64, mut e: i64) -> Option<f64> {
    if m == 0.0 {
        return Some(0.0);
    }
    let mut x = m;
    while e > 900 {
        x *= 2f64.powi(900);
        e -= 900;
    }
    while e < -900 {
        x *= 2f64.powi(-900);
        e += 900;
    }
    x *= 2f64.powi(e as i32);
    (x.is_finite() && x.abs() >= f64::MIN_POSITIVE * 2f64.powi(60) && x != 0.0).then_some(x)
}

impl PartialEq for Dyadic {
    fn eq(&self, other: &Self) -> bool {
        // Both are normalised (odd mantissa or zero), so equal values have equal parts.
        self.m == other.m && (self.m.is_zero() || self.e == other.e)
    }
}

impl Eq for Dyadic {}

impl PartialOrd for Dyadic {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Dyadic {
    fn cmp(&self, other: &Self) -> Ordering {
        (self - other).sign()
    }
}

impl Add for &Dyadic {
    type Output = Dyadic;
    fn add(self, rhs: &Dyadic) -> Dyadic {
        let (a, b, e) = Dyadic::aligned(self, rhs);
        Dyadic::normalised(a + b, e)
    }
}

impl Sub for &Dyadic {
    type Output = Dyadic;
    fn sub(self, rhs: &Dyadic) -> Dyadic {
        let (a, b, e) = Dyadic::aligned(self, rhs);
        Dyadic::normalised(a - b, e)
    }
}

impl Mul for &Dyadic {
    type Output = Dyadic;
    fn mul(self, rhs: &Dyadic) -> Dyadic {
        if self.m.is_zero() || rhs.m.is_zero() {
            return Dyadic::zero();
        }
        // Odd times odd is odd: already normalised.
        Dyadic { m: &self.m * &rhs.m, e: self.e + rhs.e }
    }
}

impl Neg for &Dyadic {
    type Output = Dyadic;
    fn neg(self) -> Dyadic {
        Dyadic { m: -&self.m, e: self.e }
    }
}

macro_rules! by_value {
    ($tr:ident, $f:ident) => {
        impl $tr for Dyadic {
            type Output = Dyadic;
            fn $f(self, rhs: Dyadic) -> Dyadic {
                (&self).$f(&rhs)
            }
        }
    };
}
by_value!(Add, add);
by_value!(Sub, sub);
by_value!(Mul, mul);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_floats_exactly() {
        for x in [0.0, 1.0, -2.5, 0.1, 1e-300, 5e-324, 1.7976931348623157e308, -3.0e-7] {
            assert_eq!(Dyadic::from_f64(x).to_f64(), x, "{x}");
        }
    }

    #[test]
    fn sums_that_round_in_floats_are_exact() {
        // 0.1 + 0.2 != 0.3 in floats; here the comparison is about the actual binary values.
        let (a, b, c) = (Dyadic::from_f64(0.1), Dyadic::from_f64(0.2), Dyadic::from_f64(0.3));
        assert_ne!(&a + &b, c);
        // (1e16 + 1) - 1e16 is 0 in floats, 1 exactly.
        let big = Dyadic::from_f64(1e16);
        let one = Dyadic::from_f64(1.0);
        assert_eq!(&(&big + &one) - &big, one);
    }

    #[test]
    fn products_and_order() {
        let a = Dyadic::from_f64(3.0);
        let b = Dyadic::from_f64(-0.5);
        assert_eq!(&a * &b, Dyadic::from_f64(-1.5));
        assert!(b < a);
        assert_eq!((&a - &a).sign(), Ordering::Equal);
    }
}
