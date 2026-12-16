//! Earth's magnetic dipole field, McIlwain L-shell geometry, mirror latitudes,
//! and analytical pitch-angle loss cone.
//!
//! Coordinates are right-handed geomagnetic Cartesian with magnetic north
//! along `+z`, magnetic equator in the `x–y` plane, and distances measured in
//! metres (with helper constructors in Earth radii `R_E`). Earth's magnetic
//! dipole moment points southward (`-z`), so field lines emerge from the
//! Southern Hemisphere, arch over the equator pointing northward (`+z`), and
//! converge downward into the Northern polar cap.

use core::f64::consts::{FRAC_PI_2, PI};

use simbiguity_math::{float, Vec3};

use crate::error::AuroraError;

/// Mean Earth radius in metres (`6371 km`).
pub const EARTH_RADIUS_M: f64 = 6_371_000.0;

/// Mean Earth equatorial surface magnetic field strength in Tesla (`31.2 µT`).
pub const EARTH_EQUATORIAL_B0_T: f64 = 3.12e-5;

/// Nominal top-of-atmosphere precipitation altitude in kilometres (`100 km`).
pub const DEFAULT_ATMOSPHERE_ALT_KM: f64 = 100.0;

/// Elementary charge magnitude in Coulombs (`1.602176634 × 10⁻¹⁹ C`).
pub const ELEMENTARY_CHARGE_C: f64 = 1.602_176_634e-19;

/// Electron rest mass in kilograms (`9.1093837015 × 10⁻³¹ kg`).
pub const ELECTRON_MASS_KG: f64 = 9.109_383_701_5e-31;

/// Electron charge-to-mass ratio `q / m` in `C / kg` (negative).
pub const ELECTRON_CHARGE_OVER_MASS: f64 = -ELEMENTARY_CHARGE_C / ELECTRON_MASS_KG;

/// Planet-centered magnetic dipole field model.
///
/// The dipole moment axis is aligned with `-z` (matching Earth's present
/// geomagnetic polarity), so at the magnetic equator `(R_E, 0, 0)` the field
/// points northward `(0, 0, +B0)` with magnitude `B0`, and at the magnetic
/// north pole `(0, 0, +R_E)` it points straight downward `(0, 0, -2 B0)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DipoleField {
    /// Equatorial magnetic field magnitude at `r = radius_m` (Tesla).
    pub b0_t: f64,
    /// Planet radius in metres.
    pub radius_m: f64,
}

impl Default for DipoleField {
    fn default() -> Self {
        Self::earth()
    }
}

impl DipoleField {
    /// Standard Earth geomagnetic dipole (`B0 = 31.2 µT`, `R_E = 6371 km`).
    pub const fn earth() -> Self {
        Self {
            b0_t: EARTH_EQUATORIAL_B0_T,
            radius_m: EARTH_RADIUS_M,
        }
    }

    /// Creates a custom magnetic dipole with equatorial surface field `b0_t`
    /// (Tesla) and planetary radius `radius_m` (metres).
    pub fn new(b0_t: f64, radius_m: f64) -> Result<Self, AuroraError> {
        if !(b0_t.is_finite() && b0_t > 0.0) {
            return Err(AuroraError::InvalidParameter {
                name: "b0_t",
                reason: "must be finite and positive",
            });
        }
        if !(radius_m.is_finite() && radius_m > 0.0) {
            return Err(AuroraError::InvalidParameter {
                name: "radius_m",
                reason: "must be finite and positive",
            });
        }
        Ok(Self { b0_t, radius_m })
    }

    /// Evaluates the magnetic field vector `B(r)` in Tesla at position `pos_m`
    /// (metres from planet centre).
    ///
    /// Uses the exact dipole formula with southward unit moment `m_hat = (0, 0, -1)`:
    /// `B(r) = (B0 * R_E^3 / r^5) * (3 * (m_hat · r) * r - r^2 * m_hat)`.
    pub fn field_at_m(&self, pos_m: Vec3) -> Vec3 {
        let inv_re = 1.0 / self.radius_m;
        let rx = pos_m.x * inv_re;
        let ry = pos_m.y * inv_re;
        let rz = pos_m.z * inv_re;
        self.field_at_re(Vec3::new(rx, ry, rz))
    }

    /// Evaluates the magnetic field vector `B(r)` in Tesla at position `pos_re`
    /// measured in planetary radii (`R_E`).
    pub fn field_at_re(&self, pos_re: Vec3) -> Vec3 {
        let r2 = pos_re.dot(pos_re);
        if !(r2.is_finite() && r2 > 1e-18) {
            return Vec3::ZERO;
        }
        let r = float::sqrt(r2);
        let inv_r5 = 1.0 / (r2 * r2 * r);
        let scale = self.b0_t * inv_r5;
        // m_hat = (0, 0, -1) => m_hat · r = -r.z
        let three_m_dot_r = -3.0 * pos_re.z;
        Vec3::new(
            scale * three_m_dot_r * pos_re.x,
            scale * three_m_dot_r * pos_re.y,
            scale * (three_m_dot_r * pos_re.z + r2),
        )
    }

    /// Exact point on a dipole L-shell field line in planetary radii (`R_E`):
    /// `r(lat) = L * cos^2(lat)`.
    pub fn field_line_point_re(&self, l_shell: f64, lon_rad: f64, lat_rad: f64) -> Vec3 {
        let (sin_lat, cos_lat) = float::sin_cos(lat_rad);
        let (sin_lon, cos_lon) = float::sin_cos(lon_rad);
        let r = l_shell * cos_lat * cos_lat;
        let r_xy = r * cos_lat;
        Vec3::new(r_xy * cos_lon, r_xy * sin_lon, r * sin_lat)
    }

    /// Exact point on a dipole L-shell field line in metres.
    pub fn field_line_point_m(&self, l_shell: f64, lon_rad: f64, lat_rad: f64) -> Vec3 {
        self.field_line_point_re(l_shell, lon_rad, lat_rad) * self.radius_m
    }

    /// Exact magnetic field magnitude `|B|` (Tesla) on shell `l_shell` at
    /// geomagnetic latitude `lat_rad`.
    pub fn field_magnitude_on_shell(&self, l_shell: f64, lat_rad: f64) -> f64 {
        let (sin_lat, cos_lat) = float::sin_cos(lat_rad);
        let c2 = cos_lat * cos_lat;
        let c6 = c2 * c2 * c2;
        if c6 <= 1e-18 || l_shell <= 0.0 {
            return 0.0;
        }
        let b_eq = self.b0_t / (l_shell * l_shell * l_shell);
        b_eq * float::sqrt(1.0 + 3.0 * sin_lat * sin_lat) / c6
    }

    /// Equatorial magnetic field strength `B_eq = B0 / L^3` (Tesla) on L-shell `l_shell`.
    pub fn equatorial_field_t(&self, l_shell: f64) -> f64 {
        if !(l_shell.is_finite() && l_shell > 0.0) {
            return 0.0;
        }
        self.b0_t / (l_shell * l_shell * l_shell)
    }

    /// Geomagnetic footprint latitude (radians, northern hemisphere `>= 0`)
    /// where dipole field line `l_shell` intersects altitude `alt_km` above the surface.
    pub fn footprint_latitude_rad(&self, l_shell: f64, alt_km: f64) -> Result<f64, AuroraError> {
        let r_atm_re = 1.0 + (alt_km * 1000.0) / self.radius_m;
        if !(l_shell.is_finite() && r_atm_re.is_finite() && l_shell > r_atm_re) {
            return Err(AuroraError::InvalidParameter {
                name: "l_shell",
                reason: "must exceed atmospheric footprint radius in R_E",
            });
        }
        let cos_lat = float::sqrt(r_atm_re / l_shell);
        Ok(float::acos(float::clamp_f64(cos_lat, -1.0, 1.0)))
    }

    /// Exact analytical equatorial loss-cone pitch angle `alpha_lc` (radians)
    /// for dipole shell `l_shell` and atmospheric precipitation altitude `alt_km`:
    ///
    /// `sin^2(alpha_lc) = B_eq / B_atm = r_atm^3 / (L^3 * sqrt(4 - 3 * r_atm / L))`.
    ///
    /// Particles with equatorial pitch angle `alpha_eq < alpha_lc` reach the
    /// thermosphere and precipitate to excite aurora; particles with
    /// `alpha_eq > alpha_lc` mirror above `alt_km` and remain trapped.
    pub fn loss_cone_angle_rad(&self, l_shell: f64, alt_km: f64) -> Result<f64, AuroraError> {
        let r_atm = 1.0 + (alt_km * 1000.0) / self.radius_m;
        if !(l_shell.is_finite() && r_atm.is_finite() && l_shell > r_atm && r_atm > 0.0) {
            return Err(AuroraError::InvalidParameter {
                name: "l_shell",
                reason: "must exceed atmospheric radius r_atm in R_E",
            });
        }
        let ratio = r_atm / l_shell;
        let sin2 = (ratio * ratio * ratio) / float::sqrt(4.0 - 3.0 * ratio);
        Ok(float::asin(float::sqrt(float::clamp_f64(sin2, 0.0, 1.0))))
    }

    /// Solves for the geomagnetic mirror latitude `lambda_m >= 0` (radians) of
    /// a trapped particle with equatorial pitch angle `pitch_eq_rad` in `(0, pi/2]`:
    ///
    /// `cos^6(lambda_m) / sqrt(1 + 3 sin^2(lambda_m)) = sin^2(pitch_eq)`.
    pub fn mirror_latitude_rad(&self, pitch_eq_rad: f64) -> Result<f64, AuroraError> {
        if !(pitch_eq_rad.is_finite() && pitch_eq_rad > 0.0 && pitch_eq_rad <= FRAC_PI_2 + 1e-12) {
            return Err(AuroraError::InvalidParameter {
                name: "pitch_eq_rad",
                reason: "must be in (0, pi/2]",
            });
        }
        let alpha = float::clamp_f64(pitch_eq_rad, 1e-9, FRAC_PI_2);
        let sin_a = float::sin(alpha);
        let target = sin_a * sin_a;
        if target >= 1.0 - 1e-15 {
            return Ok(0.0);
        }
        // Monotonically decreasing function f(lat) = cos^6(lat) / sqrt(1 + 3 sin^2(lat))
        // from f(0) = 1 down to f(pi/2) = 0. Bisection converges to < 1e-14 rad in 60 steps.
        let mut lo = 0.0_f64;
        let mut hi = FRAC_PI_2;
        for _ in 0..64 {
            let mid = 0.5 * (lo + hi);
            let (s, c) = float::sin_cos(mid);
            let c2 = c * c;
            let f = (c2 * c2 * c2) / float::sqrt(1.0 + 3.0 * s * s);
            if f > target {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        Ok(0.5 * (lo + hi))
    }

    /// Empirical equatorward boundary latitude (degrees) of the statistical
    /// auroral oval as a function of geomagnetic `kp` index (`0..=9`,
    /// Feldstein–Starkov approximation).
    pub fn auroral_oval_latitude_deg(kp: f64) -> f64 {
        let k = float::clamp_f64(kp, 0.0, 9.0);
        67.5 - 1.35 * k
    }

    /// Corresponding McIlwain L-shell of the auroral oval boundary for `kp` (`0..=9`).
    pub fn auroral_oval_l_shell(kp: f64) -> f64 {
        let lat_rad = Self::auroral_oval_latitude_deg(kp) * (PI / 180.0);
        let c = float::cos(lat_rad);
        1.0 / (c * c).max(1e-6)
    }
}
