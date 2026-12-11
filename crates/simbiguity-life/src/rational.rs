//! Exact non-negative rational fractions for Punnett-square probability ratios.

use crate::error::LifeError;

/// Exact non-negative rational fraction `num / den` (`den > 0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rational {
    /// Numerator.
    pub num: u64,
    /// Denominator (`> 0`).
    pub den: u64,
}

impl Rational {
    /// Constructs a rational reduced to lowest terms by `gcd(num, den)`.
    pub fn new(num: u64, den: u64) -> Result<Rational, LifeError> {
        if den == 0 {
            return Err(LifeError::InvalidParameter("rational denominator"));
        }
        let g = gcd(num, den);
        Ok(Rational {
            num: num / g,
            den: den / g,
        })
    }

    /// Constructs an unreduced rational with the given Punnett-grid denominator
    /// (e.g. `9/16` or `2/4`).
    pub const fn raw(num: u64, den: u64) -> Rational {
        Rational { num, den }
    }

    /// Returns the reduced form (`num / gcd`, `den / gcd`).
    pub fn reduced(self) -> Rational {
        let g = gcd(self.num, self.den).max(1);
        Rational {
            num: self.num / g,
            den: self.den / g,
        }
    }

    /// Converts the exact rational into an `f64` probability/proportion.
    pub fn as_f64(self) -> f64 {
        (self.num as f64) / (self.den as f64)
    }
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}
