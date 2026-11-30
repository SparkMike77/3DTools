//! Intervals with outward rounding: a cheap first try at a predicate's sign. When the interval of
//! the result does not contain zero, the sign is certain; otherwise the exact path decides.

use std::ops::{Add, Mul, Sub};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interval {
    pub lo: f64,
    pub hi: f64,
}

impl Interval {
    pub fn point(x: f64) -> Interval {
        Interval { lo: x, hi: x }
    }

    /// `x` give or take `err` (absolute), widened by one more step each way.
    pub fn around(x: f64, err: f64) -> Interval {
        Interval { lo: (x - err).next_down(), hi: (x + err).next_up() }
    }

    /// `Some(sign)` when the interval is clear of zero.
    pub fn sign(self) -> Option<std::cmp::Ordering> {
        if self.lo > 0.0 {
            Some(std::cmp::Ordering::Greater)
        } else if self.hi < 0.0 {
            Some(std::cmp::Ordering::Less)
        } else {
            None
        }
    }

    fn finite(self) -> bool {
        self.lo.is_finite() && self.hi.is_finite()
    }
}

impl Add for Interval {
    type Output = Interval;
    fn add(self, r: Interval) -> Interval {
        Interval { lo: (self.lo + r.lo).next_down(), hi: (self.hi + r.hi).next_up() }
    }
}

impl Sub for Interval {
    type Output = Interval;
    fn sub(self, r: Interval) -> Interval {
        Interval { lo: (self.lo - r.hi).next_down(), hi: (self.hi - r.lo).next_up() }
    }
}

impl Mul for Interval {
    type Output = Interval;
    fn mul(self, r: Interval) -> Interval {
        let p = [self.lo * r.lo, self.lo * r.hi, self.hi * r.lo, self.hi * r.hi];
        let lo = p.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = p.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let out = Interval { lo: lo.next_down(), hi: hi.next_up() };
        if out.finite() { out } else { Interval { lo: f64::NEG_INFINITY, hi: f64::INFINITY } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_goes_outward() {
        let a = Interval::point(0.1) + Interval::point(0.2);
        assert!(a.lo <= 0.30000000000000004 && a.hi >= 0.30000000000000004);
        assert!(a.lo < a.hi);
        assert_eq!((Interval::point(1.0) - Interval::point(1.0)).sign(), None);
        assert_eq!(Interval::point(2.0).sign(), Some(std::cmp::Ordering::Greater));
    }
}
