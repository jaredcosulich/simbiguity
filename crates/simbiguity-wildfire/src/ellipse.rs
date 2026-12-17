//! Anderson (1983) / Alexander (1985) elliptical fire shape geometry.
//!
//! Under uniform wind and slope, a point-source surface fire grows as an
//! ellipse with the ignition point at the rear focus and the major axis
//! aligned with the maximum-spread (head) direction.
//!
//! References:
//! - Anderson, H. E. (1983). *Predicting wind-driven wild land fire size and
//!   shape*. USDA Forest Service Research Paper INT-305.
//! - Alexander, M. E. (1985). *Estimating the length-to-breadth ratio of
//!   elliptical forest fire patterns*. Proc. 8th Conf. Fire & Forest Meteorol.
//! - Finney, M. A. (1998, 2002). *FARSITE: Fire Area Simulator* (RMRS-RP-4) &
//!   *Fire growth using minimum travel time methods* (CJFR 32:1420–1424).

use simbiguity_math::float::{clamp_f64, cos, exp, sqrt};
use simbiguity_math::F64x2;

/// Maximum length-to-breadth ratio clamped per Finney (1998) / BehavePlus so
/// extreme winds cannot collapse the flank axis to zero.
pub const MAX_LENGTH_TO_BREADTH: f64 = 8.0;

/// Parameters of a local elliptical fire expansion wavelet per unit time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FireEllipse {
    /// Head (maximum) spread rate along the major axis (m/s).
    pub head_rate_m_s: f64,
    /// Backing (minimum) spread rate opposite the head direction (m/s).
    pub back_rate_m_s: f64,
    /// Flank spread rate perpendicular to the major axis at the ellipse centre (m/s).
    pub flank_rate_m_s: f64,
    /// Length-to-breadth ratio `LB = length / width >= 1.0`.
    pub length_to_breadth: f64,
    /// Head-to-back ratio `HB = R_head / R_back >= 1.0`.
    pub head_to_back: f64,
    /// Eccentricity `e = sqrt(1 - 1 / LB^2)` in `[0, 1)`.
    pub eccentricity: f64,
    /// Semi-major axis rate `a = (R_head + R_back) / 2` (m/s).
    pub semi_major_m_s: f64,
    /// Semi-minor axis rate `b = a / LB` (m/s).
    pub semi_minor_m_s: f64,
    /// Focal offset rate `c = a * e = (R_head - R_back) / 2` (m/s).
    pub focal_offset_m_s: f64,
}

/// Computes the Anderson (1983) / Alexander (1985) length-to-breadth ratio
/// `LB` from effective midflame wind speed `effective_wind_m_s` (m/s):
///
/// `LB = 0.936 * exp(0.2566 * U) + 0.461 * exp(-0.1548 * U) - 0.397`
///
/// Returns `1.0` (exact circle) at `U = 0` and clamps to
/// `[1.0, MAX_LENGTH_TO_BREADTH]`.
#[inline]
pub fn length_to_breadth_ratio(effective_wind_m_s: f64) -> f64 {
    let u = clamp_f64(effective_wind_m_s, 0.0, 50.0);
    if u == 0.0 {
        return 1.0;
    }
    let lb = 0.936 * exp(0.2566 * u) + 0.461 * exp(-0.1548 * u) - 0.397;
    clamp_f64(lb, 1.0, MAX_LENGTH_TO_BREADTH)
}

/// Computes the head-to-back spread ratio `HB` from a length-to-breadth ratio
/// `lb >= 1.0`:
///
/// `HB = (LB + sqrt(LB² - 1)) / (LB - sqrt(LB² - 1))`
#[inline]
pub fn head_to_back_ratio(lb: f64) -> f64 {
    let lb = clamp_f64(lb, 1.0, MAX_LENGTH_TO_BREADTH);
    if lb <= 1.0 {
        return 1.0;
    }
    let root = sqrt((lb * lb - 1.0).max(0.0));
    let denom = (lb - root).max(1e-12);
    (lb + root) / denom
}

impl FireEllipse {
    /// Constructs a [`FireEllipse`] from head spread rate `head_rate_m_s` (m/s)
    /// and effective midflame wind speed `effective_wind_m_s` (m/s).
    #[inline]
    pub fn from_head_and_wind(head_rate_m_s: f64, effective_wind_m_s: f64) -> Self {
        let head = head_rate_m_s.max(0.0);
        let lb = length_to_breadth_ratio(effective_wind_m_s);
        let hb = head_to_back_ratio(lb);
        let back = head / hb;
        let semi_major = 0.5 * (head + back);
        let semi_minor = semi_major / lb;
        let focal_offset = 0.5 * (head - back);
        let eccentricity = if semi_major > 0.0 {
            clamp_f64(focal_offset / semi_major, 0.0, 0.999999)
        } else {
            0.0
        };
        Self {
            head_rate_m_s: head,
            back_rate_m_s: back,
            flank_rate_m_s: semi_minor,
            length_to_breadth: lb,
            head_to_back: hb,
            eccentricity,
            semi_major_m_s: semi_major,
            semi_minor_m_s: semi_minor,
            focal_offset_m_s: focal_offset,
        }
    }

    /// Ray spread speed (m/s) from the rear focus at angle `theta_rad` relative
    /// to the maximum-spread (head) direction (`0` = head, `π` = backing).
    ///
    /// Uses the exact focal polar equation of the Huygens ellipse:
    /// `R(θ) = R_head * (1 - e) / (1 - e * cos(θ))`.
    #[inline]
    pub fn rate_at_angle(&self, theta_rad: f64) -> f64 {
        self.rate_for_cos(cos(theta_rad))
    }

    /// Ray spread speed (m/s) from the rear focus given `cos_theta = dot(dir, head_dir)`.
    ///
    /// Avoids trigonometry in inner MTT loops.
    #[inline]
    pub fn rate_for_cos(&self, cos_theta: f64) -> f64 {
        if self.head_rate_m_s <= 0.0 {
            return 0.0;
        }
        let c = clamp_f64(cos_theta, -1.0, 1.0);
        let e = self.eccentricity;
        let denom = (1.0 - e * c).max(1e-9);
        self.head_rate_m_s * (1.0 - e) / denom
    }

    /// Two-lane SIMD [`Self::rate_for_cos`], bit-identical per lane.
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    pub fn rate_for_cos_x2(head_rate: F64x2, eccentricity: F64x2, cos_theta: F64x2) -> F64x2 {
        let zero = F64x2::splat(0.0);
        let one = F64x2::splat(1.0);
        let c = cos_theta.clamp(F64x2::splat(-1.0), one);
        let denom = (one - eccentricity * c).max(F64x2::splat(1e-9));
        let rate = head_rate * (one - eccentricity) / denom;
        F64x2::select(head_rate.le(zero), zero, rate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that FireEllipse::rate_for_cos_x2 matches rate_for_cos
    /// bit-for-bit across active, zero-rate, and out-of-range cosines.
    #[test]
    fn rate_for_cos_x2_matches_scalar_bit_for_bit() {
        let e0 = FireEllipse::from_head_and_wind(0.85, 4.2);
        let e1 = FireEllipse::from_head_and_wind(0.0, 2.0);
        let e2 = FireEllipse::from_head_and_wind(1.4, 9.5);
        for (a, b, c0, c1) in [
            (e0, e2, 1.0, -1.0),
            (e0, e1, 0.35, 0.7),
            (e2, e0, -1.25, 1.25),
            (e1, e2, 0.0, -0.4),
        ] {
            let [r0, r1] = FireEllipse::rate_for_cos_x2(
                F64x2::new(a.head_rate_m_s, b.head_rate_m_s),
                F64x2::new(a.eccentricity, b.eccentricity),
                F64x2::new(c0, c1),
            )
            .to_array();
            assert_eq!(r0.to_bits(), a.rate_for_cos(c0).to_bits());
            assert_eq!(r1.to_bits(), b.rate_for_cos(c1).to_bits());
        }
    }
}
