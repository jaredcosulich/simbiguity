//! Retinotopic mapping of the visual field onto primary visual cortex (V1).
//!
//! Uses the complex-log monopole model (Schwartz 1977) with Horton & Hoyt's
//! (1991) human V1 cortical magnification factor:
//!
//! ```text
//! M(E) = A / (E + a)     with A = 17.3 mm,  a = 0.75°
//! ```
//!
//! Integrating along the horizontal meridian gives the distance from the
//! foveal representation at the occipital pole:
//!
//! ```text
//! u(E) = A · ln((E + a) / a)
//! ```
//!
//! At `E = 10°`, `u(10°) = 17.3 · ln((10 + 0.75) / 0.75) ≈ 46.06 mm`: the
//! central 10° of vision occupies roughly half the length of striate cortex.
//!
//! Geometry follows Gordon Holmes's (1918) map:
//! - **Contralateral**: the right visual hemifield (`x > 0`) maps to **Left V1**,
//!   and the left visual hemifield (`x < 0`) maps to **Right V1**.
//! - **Inverted vertically**: the upper visual field (`y > 0`) maps to the
//!   lower (ventral) bank of the calcarine sulcus (`v < 0`), and the lower
//!   visual field (`y < 0`) maps to the upper (dorsal) bank (`v > 0`).
//!
//! Also models the monocular physiological blind spot (optic disc) and the
//! inverse problem from a visual-field scotoma back to cortical lesions —
//! including distinct cortical lesions that produce the same observable blind
//! patch (e.g. a lesion extending past the V1 vertical-meridian border or into
//! the physiological blind spot).
//!
//! Reference: J. C. Horton & W. F. Hoyt, "The Representation of the Visual
//! Field in Human Striate Cortex: A Revision of the Classic Holmes Map",
//! *Arch. Ophthalmol.* 109(6):816–824 (1991).

use simbiguity_math::float;

use crate::error::{check_finite, check_positive, PerceptionError};
pub use crate::retinotopy_lesions::{
    find_equivalent_lesions, lesions_from_scotoma, scotoma_iou, scotoma_mask, CorticalLesion,
    LesionCandidate,
};

/// Horton & Hoyt (1991) linear magnification constant `A = 17.3 mm`.
pub const HORTON_HOYT_A_MM: f64 = 17.3;
/// Horton & Hoyt (1991) foveal offset `a = 0.75°`.
pub const HORTON_HOYT_OFFSET_DEG: f64 = 0.75;
/// Maximum visual-field eccentricity modelled on V1, in degrees.
pub const MAX_ECCENTRICITY_DEG: f64 = 90.0;

/// Cortical hemisphere hosting V1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Hemisphere {
    /// Left occipital cortex — represents the **right** visual hemifield (`x >= 0`).
    Left,
    /// Right occipital cortex — represents the **left** visual hemifield (`x <= 0`).
    Right,
}

/// Which eye is open for monocular blind-spot calculations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Eye {
    /// Left eye: physiological blind spot sits in the **left** (temporal) visual field (`x ≈ -15°`).
    Left,
    /// Right eye: physiological blind spot sits in the **right** (temporal) visual field (`x ≈ +15°`).
    Right,
}

/// A point in the visual field in Cartesian degrees relative to fixation `(0, 0)`.
///
/// `+x_deg` is right, `+y_deg` is up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VisualPoint {
    /// Horizontal visual angle in degrees (`> 0` right, `< 0` left).
    pub x_deg: f64,
    /// Vertical visual angle in degrees (`> 0` upper field, `< 0` lower field).
    pub y_deg: f64,
}

impl VisualPoint {
    /// Creates a visual-field point `(x_deg, y_deg)`.
    pub const fn new(x_deg: f64, y_deg: f64) -> Self {
        Self { x_deg, y_deg }
    }

    /// Creates a visual-field point from polar `(eccentricity_deg, angle_rad)`,
    /// where `0` is right horizontal meridian and `+π/2` is upper vertical meridian.
    pub fn from_polar(eccentricity_deg: f64, angle_rad: f64) -> Self {
        let (s, c) = float::sin_cos(angle_rad);
        Self {
            x_deg: eccentricity_deg * c,
            y_deg: eccentricity_deg * s,
        }
    }

    /// Radial eccentricity `√(x² + y²)` in degrees from fixation.
    pub fn eccentricity_deg(self) -> f64 {
        float::sqrt(self.x_deg * self.x_deg + self.y_deg * self.y_deg)
    }

    /// Polar angle `atan2(y, x)` in radians.
    pub fn polar_angle_rad(self) -> f64 {
        float::atan2(self.y_deg, self.x_deg)
    }
}

/// A point on the flattened 2D V1 cortical sheet in millimetres.
///
/// `u_mm = 0` is the foveal representation at the occipital pole and increases
/// anteriorly along the calcarine sulcus. `v_mm = 0` is the horizontal
/// meridian; `v_mm > 0` is the dorsal (upper) bank representing the lower
/// visual field, and `v_mm < 0` is the ventral (lower) bank representing the
/// upper visual field.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CorticalPoint {
    /// Posterior-to-anterior distance from the occipital pole, in millimetres.
    pub u_mm: f64,
    /// Dorsal-ventral coordinate perpendicular to the calcarine sulcus, in millimetres.
    pub v_mm: f64,
}

impl CorticalPoint {
    /// Creates a cortical point `(u_mm, v_mm)`.
    pub const fn new(u_mm: f64, v_mm: f64) -> Self {
        Self { u_mm, v_mm }
    }

    /// Euclidean cortical distance in millimetres between two points on the same sheet.
    pub fn distance_mm(self, other: Self) -> f64 {
        let du = self.u_mm - other.u_mm;
        let dv = self.v_mm - other.v_mm;
        float::sqrt(du * du + dv * dv)
    }
}

/// Parameters of the Horton & Hoyt complex-log V1 map.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RetinotopyParams {
    /// Linear magnification scale `A` in millimetres (default `17.3 mm`).
    pub scale_mm: f64,
    /// Foveal offset `a` in degrees (default `0.75°`).
    pub offset_deg: f64,
    /// Outer visual-field eccentricity bound in degrees (default `90.0°`).
    pub max_eccentricity_deg: f64,
}

impl Default for RetinotopyParams {
    fn default() -> Self {
        Self::horton_hoyt()
    }
}

impl RetinotopyParams {
    /// Horton & Hoyt (1991) human V1 parameters (`A = 17.3 mm`, `a = 0.75°`).
    pub const fn horton_hoyt() -> Self {
        Self {
            scale_mm: HORTON_HOYT_A_MM,
            offset_deg: HORTON_HOYT_OFFSET_DEG,
            max_eccentricity_deg: MAX_ECCENTRICITY_DEG,
        }
    }

    /// Creates validated custom retinotopy parameters.
    pub fn try_new(
        scale_mm: f64,
        offset_deg: f64,
        max_eccentricity_deg: f64,
    ) -> Result<Self, PerceptionError> {
        let scale_mm = check_positive("scale_mm", scale_mm)?;
        let offset_deg = check_positive("offset_deg", offset_deg)?;
        let max_eccentricity_deg = check_positive("max_eccentricity_deg", max_eccentricity_deg)?;
        Ok(Self {
            scale_mm,
            offset_deg,
            max_eccentricity_deg,
        })
    }

    /// Linear cortical magnification `M(E) = A / (E + a)` in mm/deg.
    pub fn magnification_mm_per_deg(self, eccentricity_deg: f64) -> Result<f64, PerceptionError> {
        let e = check_eccentricity(eccentricity_deg, self.max_eccentricity_deg)?;
        Ok(self.scale_mm / (e + self.offset_deg))
    }

    /// Cortical distance from the fovea along the horizontal meridian:
    /// `u(E) = A · ln((E + a) / a)` in millimetres.
    pub fn cortical_distance_mm(self, eccentricity_deg: f64) -> Result<f64, PerceptionError> {
        let e = check_eccentricity(eccentricity_deg, self.max_eccentricity_deg)?;
        Ok(self.scale_mm * float::ln((e + self.offset_deg) / self.offset_deg))
    }

    /// Maximum `u_mm` coordinate on V1 (reached at `E = max_eccentricity_deg` along the horizontal meridian).
    pub fn max_u_mm(self) -> f64 {
        self.scale_mm * float::ln((self.max_eccentricity_deg + self.offset_deg) / self.offset_deg)
    }

    /// Vertical-meridian boundary `|v_mm|` at a given anterior coordinate `u_mm >= 0`:
    /// `v_max(u) = A · arccos(exp(-u / A))`.
    ///
    /// Points with `|v_mm| <= v_max(u)` satisfy `Re(z) >= 0` (lie inside the V1
    /// hemifield sheet); points beyond `v_max(u)` cross the V1/V2 vertical-meridian
    /// border into extrastriate cortex.
    pub fn v1_v_bound_mm(self, u_mm: f64) -> f64 {
        if u_mm <= 0.0 || !u_mm.is_finite() {
            return 0.0;
        }
        let ratio = float::exp(-u_mm / self.scale_mm).clamp(-1.0, 1.0);
        self.scale_mm * float::acos(ratio)
    }

    /// Maps a visual-field point to its contralateral V1 hemisphere and
    /// cortical coordinates `(u_mm, v_mm)`.
    pub fn visual_to_cortical(
        self,
        point: VisualPoint,
    ) -> Result<(Hemisphere, CorticalPoint), PerceptionError> {
        check_finite("x_deg", point.x_deg)?;
        check_finite("y_deg", point.y_deg)?;
        let ecc = point.eccentricity_deg();
        check_eccentricity(ecc, self.max_eccentricity_deg)?;

        let hemisphere = if point.x_deg >= 0.0 {
            Hemisphere::Left
        } else {
            Hemisphere::Right
        };
        let rx = float::abs(point.x_deg);
        let shifted_x = rx + self.offset_deg;
        let ry = -point.y_deg; // upper visual field -> ventral bank (v < 0)
        let r = float::sqrt(shifted_x * shifted_x + ry * ry);
        let u_mm = self.scale_mm * float::ln(r / self.offset_deg);
        let v_mm = self.scale_mm * float::atan2(ry, shifted_x);
        Ok((hemisphere, CorticalPoint { u_mm, v_mm }))
    }

    /// Maps a cortical point on `hemisphere` back to the visual field.
    ///
    /// Returns [`PerceptionError::CorticalPointOutOfRange`] if `(u_mm, v_mm)`
    /// lies outside the V1 sheet (`u < 0`, `Re(z) < 0`, or eccentricity above
    /// `max_eccentricity_deg`).
    pub fn cortical_to_visual(
        self,
        hemisphere: Hemisphere,
        point: CorticalPoint,
    ) -> Result<VisualPoint, PerceptionError> {
        check_finite("u_mm", point.u_mm)?;
        check_finite("v_mm", point.v_mm)?;
        if point.u_mm < -1e-9 {
            return Err(PerceptionError::CorticalPointOutOfRange {
                u_mm: point.u_mm,
                v_mm: point.v_mm,
            });
        }
        let mag = self.offset_deg * float::exp(point.u_mm / self.scale_mm);
        let (s, c) = float::sin_cos(point.v_mm / self.scale_mm);
        let rx = mag * c - self.offset_deg;
        let ry = mag * s;
        if rx < -1e-6 {
            return Err(PerceptionError::CorticalPointOutOfRange {
                u_mm: point.u_mm,
                v_mm: point.v_mm,
            });
        }
        let rx = rx.max(0.0);
        let ecc = float::sqrt(rx * rx + ry * ry);
        if ecc > self.max_eccentricity_deg + 1e-6 {
            return Err(PerceptionError::CorticalPointOutOfRange {
                u_mm: point.u_mm,
                v_mm: point.v_mm,
            });
        }
        let x_deg = match hemisphere {
            Hemisphere::Left => rx,
            Hemisphere::Right => -rx,
        };
        let y_deg = -ry;
        Ok(VisualPoint { x_deg, y_deg })
    }

    /// Reports whether `point` lies inside the valid V1 cortical domain.
    pub fn is_inside_v1(self, point: CorticalPoint) -> bool {
        self.cortical_to_visual(Hemisphere::Left, point).is_ok()
    }
}

/// Linear cortical magnification `17.3 / (E + 0.75)` mm/deg under Horton & Hoyt (1991).
pub fn magnification_mm_per_deg(eccentricity_deg: f64) -> Result<f64, PerceptionError> {
    RetinotopyParams::horton_hoyt().magnification_mm_per_deg(eccentricity_deg)
}

/// Cortical distance from the fovea along the horizontal meridian:
/// `17.3 · ln((E + 0.75) / 0.75)` mm under Horton & Hoyt (1991).
pub fn cortical_distance_mm(eccentricity_deg: f64) -> Result<f64, PerceptionError> {
    RetinotopyParams::horton_hoyt().cortical_distance_mm(eccentricity_deg)
}

/// Maps a visual-field point onto Horton & Hoyt V1.
pub fn visual_to_cortical(
    point: VisualPoint,
) -> Result<(Hemisphere, CorticalPoint), PerceptionError> {
    RetinotopyParams::horton_hoyt().visual_to_cortical(point)
}

/// Maps a Horton & Hoyt V1 point back to the visual field.
pub fn cortical_to_visual(
    hemisphere: Hemisphere,
    point: CorticalPoint,
) -> Result<VisualPoint, PerceptionError> {
    RetinotopyParams::horton_hoyt().cortical_to_visual(hemisphere, point)
}

fn check_eccentricity(e: f64, max_deg: f64) -> Result<f64, PerceptionError> {
    if e.is_finite() && e >= 0.0 && e <= max_deg {
        Ok(e)
    } else {
        Err(PerceptionError::EccentricityOutOfRange {
            value_deg: e,
            max_deg,
        })
    }
}

/// The physiological blind spot (optic disc) for one eye.
///
/// Standard human values: centred `15°` temporally and `1.5°` below the
/// horizontal meridian, spanning roughly `5.5°` horizontally by `7.5°`
/// vertically (semi-axes `2.75° × 3.75°`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlindSpot {
    /// Eye whose optic disc this represents.
    pub eye: Eye,
    /// Centre of the blind spot in visual-field degrees.
    pub center: VisualPoint,
    /// Horizontal semi-axis in degrees.
    pub radius_x_deg: f64,
    /// Vertical semi-axis in degrees.
    pub radius_y_deg: f64,
}

impl BlindSpot {
    /// Standard human monocular blind spot for `eye`.
    pub const fn standard(eye: Eye) -> Self {
        let cx = match eye {
            Eye::Right => 15.0,
            Eye::Left => -15.0,
        };
        Self {
            eye,
            center: VisualPoint {
                x_deg: cx,
                y_deg: -1.5,
            },
            radius_x_deg: 2.75,
            radius_y_deg: 3.75,
        }
    }

    /// Reports whether `point` falls inside this physiological blind spot.
    pub fn contains(self, point: VisualPoint) -> bool {
        let dx = (point.x_deg - self.center.x_deg) / self.radius_x_deg;
        let dy = (point.y_deg - self.center.y_deg) / self.radius_y_deg;
        dx * dx + dy * dy <= 1.0
    }
}
