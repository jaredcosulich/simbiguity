//! Holes and stops: how bright an image is, and how sharp a pinhole can be.
//!
//! ## Brightness is photometry
//!
//! A screen behind an aperture of area `A` at distance `f` receives light
//! from each patch of the scene through the solid angle the aperture fills
//! as seen from the screen. For a small aperture on the axis that gives
//!
//! ```text
//! E = L · A / f²      (lux, from luminance L in cd/m²)
//! ```
//!
//! and off the axis, at angle `θ`, the fall-off `cos⁴ θ`: one `cos θ` for
//! the light arriving slantwise on the screen, one for the aperture looking
//! smaller from the side, and two for the screen point being farther away.
//! With a lens of f-number `N = f/D` this is the photographer's
//! `E = π·L / (4·N²)`. A 2.4 mm pinhole 3 m from the wall of a dark room
//! turns a 1000 cd/m² garden into about half a millilux: an image you can
//! only see once your eyes have adjusted to the dark.
//!
//! ## How sharp a pinhole is
//!
//! A pinhole has no focus. Each point of the scene paints a disc on the
//! screen, and two effects set its size:
//!
//! - **Geometry.** Light through a hole of diameter `d` spreads into a disc
//!   at least `d` across (a little more for a near object).
//! - **Diffraction.** Light bends at the hole's edge, spreading into an
//!   *Airy disc* whose dark first ring is `2.44 · λ · f / d` across. A
//!   smaller hole makes this *bigger*.
//!
//! The best hole balances the two. Lord Rayleigh's optimum (1891) is
//! `d = 1.9 · √(f · λ)`: for a 3 m room in green light (550 nm), 2.44 mm.

use simbiguity_math::float;

use crate::error::{positive, OpticsError};

/// Green light, where the eye is most sensitive, metres (550 nm). The
/// default wavelength for blur when none is given.
pub const GREEN: f64 = 550e-9;

/// The illuminance (lux) an aperture of diameter `aperture` (metres) puts
/// on a screen `distance` metres behind it, from a scene of `luminance`
/// cd/m², at `off_axis` radians from the axis:
/// `E = L · π(d/2)² / f² · cos⁴ θ`. A small-aperture formula: it assumes
/// the aperture is much smaller than its distance.
pub fn image_illuminance(
    luminance: f64,
    aperture: f64,
    distance: f64,
    off_axis: f64,
) -> Result<f64, OpticsError> {
    if !(luminance.is_finite() && luminance >= 0.0) {
        return Err(OpticsError::InvalidParameter("luminance"));
    }
    let d = positive(aperture, "aperture")?;
    let f = positive(distance, "distance")?;
    if !off_axis.is_finite() {
        return Err(OpticsError::InvalidParameter("off-axis angle"));
    }
    let area = core::f64::consts::PI * d * d / 4.0;
    let c = float::cos(off_axis).max(0.0);
    Ok(luminance * area / (f * f) * c * c * c * c)
}

/// The f-number `N = f / D`: a pinhole 2.44 mm across 3 m from the wall
/// is f/1230; a camera lens is f/1.4 to f/22.
pub fn f_number(distance: f64, aperture: f64) -> Result<f64, OpticsError> {
    Ok(positive(distance, "distance")? / positive(aperture, "aperture")?)
}

/// A round hole in an opaque sheet, with no lens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pinhole {
    /// The hole's diameter, metres.
    pub diameter: f64,
}

impl Pinhole {
    /// A pinhole `diameter` metres across.
    pub fn new(diameter: f64) -> Result<Pinhole, OpticsError> {
        Ok(Pinhole {
            diameter: positive(diameter, "pinhole diameter")?,
        })
    }

    /// The disc of light (diameter, metres) a point `object_distance` in
    /// front of the hole paints on a screen `screen_distance` behind it,
    /// from geometry alone: the hole projected through the point,
    /// `d · (1 + s/u)`. For a faraway object (`f64::INFINITY`) it is the
    /// hole itself.
    pub fn geometric_blur(
        &self,
        screen_distance: f64,
        object_distance: f64,
    ) -> Result<f64, OpticsError> {
        let s = positive(screen_distance, "screen distance")?;
        // Unlike most distances here, infinity is allowed: a faraway scene.
        let u = object_distance;
        if u.is_nan() || u <= 0.0 {
            return Err(OpticsError::InvalidParameter("object distance"));
        }
        let spread = if u.is_infinite() { 0.0 } else { s / u };
        Ok(self.diameter * (1.0 + spread))
    }

    /// The Airy disc (diameter to the first dark ring, metres) that
    /// diffraction spreads each point into on a screen `screen_distance`
    /// behind the hole, in light of `wavelength` metres:
    /// `2.44 · λ · s / d`.
    pub fn diffraction_blur(
        &self,
        screen_distance: f64,
        wavelength: f64,
    ) -> Result<f64, OpticsError> {
        let s = positive(screen_distance, "screen distance")?;
        let l = positive(wavelength, "wavelength")?;
        Ok(2.44 * l * s / self.diameter)
    }

    /// The total blur (metres), combining geometry and diffraction in
    /// quadrature, `√(g² + a²)`: a common engineering estimate. It is
    /// smallest near [`rayleigh_optimum`].
    pub fn blur(
        &self,
        screen_distance: f64,
        object_distance: f64,
        wavelength: f64,
    ) -> Result<f64, OpticsError> {
        let g = self.geometric_blur(screen_distance, object_distance)?;
        let a = self.diffraction_blur(screen_distance, wavelength)?;
        Ok(float::sqrt(g * g + a * a))
    }
}

/// Lord Rayleigh's optimum pinhole diameter (metres) for a screen
/// `screen_distance` metres away in light of `wavelength`:
/// `1.9 · √(s · λ)`. A bigger hole blurs by its size; a smaller one by
/// diffraction.
pub fn rayleigh_optimum(screen_distance: f64, wavelength: f64) -> Result<f64, OpticsError> {
    let s = positive(screen_distance, "screen distance")?;
    let l = positive(wavelength, "wavelength")?;
    Ok(1.9 * float::sqrt(s * l))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    /// Rayleigh's best pinhole for a 3 m room in green light: 1.9 ·
    /// √(3 × 550 nm) = 1.9 × 1.285 mm = 2.44 mm.
    #[test]
    fn rayleigh_pinhole_diameter() {
        let d_mm = rayleigh_optimum(3.0, GREEN).unwrap() * 1e3;
        assert!(close(d_mm, 2.44, 0.01), "{d_mm} mm");
    }

    /// The brightness of that pinhole's image of a 1000 cd/m² garden on
    /// the wall 3 m away: E = 1000 × π × (1.22 mm)² / 9 m² = 5.20 × 10⁻⁴
    /// lux. That is darker than starlight, so a camera obscura needs a
    /// very dark room and well-adapted eyes.
    #[test]
    fn pinhole_image_illuminance() {
        let e = image_illuminance(1000.0, 2.44e-3, 3.0, 0.0).unwrap();
        assert!(close(e, 5.20e-4, 5.20e-4 * 0.01), "{e}");
    }

    /// Doubling the hole's diameter quadruples its area and so the image's
    /// brightness; doubling the distance to the wall quarters it (the
    /// inverse-square law).
    #[test]
    fn brightness_goes_with_area_and_inverse_square() {
        let e = |d, f| image_illuminance(1000.0, d, f, 0.0).unwrap();
        assert!(close(e(4e-3, 3.0) / e(2e-3, 3.0), 4.0, 1e-12));
        assert!(close(e(2e-3, 6.0) / e(2e-3, 3.0), 0.25, 1e-12));
    }

    /// Off the axis the image dims as cos⁴ θ: at 60° it is 1/16 as bright,
    /// which is why the corners of a pinhole photograph go dark.
    #[test]
    fn cos_fourth_fall_off() {
        let on = image_illuminance(1000.0, 2e-3, 3.0, 0.0).unwrap();
        let off = image_illuminance(1000.0, 2e-3, 3.0, core::f64::consts::FRAC_PI_3).unwrap();
        assert!(close(off / on, 1.0 / 16.0, 1e-12), "{}", off / on);
    }

    /// The photographer's formula falls out: with f-number N = f/D,
    /// E = π·L / (4·N²). At f/8 a 1000 cd/m² scene gives 12.27 lux.
    #[test]
    fn photographers_f_number_formula() {
        let n = f_number(0.05, 0.05 / 8.0).unwrap();
        assert!(close(n, 8.0, 1e-12));
        let e = image_illuminance(1000.0, 0.05 / 8.0, 0.05, 0.0).unwrap();
        assert!(close(
            e,
            core::f64::consts::PI * 1000.0 / (4.0 * 64.0),
            1e-9
        ));
    }

    /// The geometric blur of a faraway scene is the hole itself; a near
    /// object, as far in front as the screen is behind, blurs twice as
    /// much.
    #[test]
    fn geometric_blur_is_the_hole_projected() {
        let p = Pinhole::new(2e-3).unwrap();
        assert!(close(
            p.geometric_blur(3.0, f64::INFINITY).unwrap(),
            2e-3,
            1e-15
        ));
        assert!(close(p.geometric_blur(3.0, 3.0).unwrap(), 4e-3, 1e-15));
    }

    /// Diffraction grows as the hole shrinks: a 0.5 mm hole 3 m from the
    /// wall spreads green light into an Airy disc 2.44 × 550 nm × 3 / 0.5
    /// mm = 8.05 mm across, far blurrier than the hole itself.
    #[test]
    fn small_holes_blur_by_diffraction() {
        let p = Pinhole::new(0.5e-3).unwrap();
        let a = p.diffraction_blur(3.0, GREEN).unwrap();
        assert!(close(a, 8.052e-3, 1e-6), "{a}");
        assert!(a > p.geometric_blur(3.0, f64::INFINITY).unwrap());
    }

    /// Rayleigh's hole really is near the sharpest: half as big or twice
    /// as big both blur more, the first by diffraction, the second by
    /// geometry.
    #[test]
    fn the_rayleigh_hole_is_near_the_sharpest() {
        let best = rayleigh_optimum(3.0, GREEN).unwrap();
        let blur = |d: f64| {
            Pinhole::new(d)
                .unwrap()
                .blur(3.0, f64::INFINITY, GREEN)
                .unwrap()
        };
        assert!(blur(best) < blur(best / 2.0));
        assert!(blur(best) < blur(best * 2.0));
    }

    /// Nonsense is refused: no negative holes, no zero distances, no
    /// negative luminance.
    #[test]
    fn nonsense_is_refused() {
        assert!(Pinhole::new(-1e-3).is_err());
        assert!(image_illuminance(-1.0, 1e-3, 1.0, 0.0).is_err());
        assert!(image_illuminance(1.0, 1e-3, 0.0, 0.0).is_err());
        assert!(rayleigh_optimum(3.0, 0.0).is_err());
    }
}
