//! Lenses: where they form an image, how big, and how sharp.
//!
//! ## The thin-lens equation
//!
//! A converging lens bends every ray from one point of an object so that
//! they meet again at one point behind it: the image. For a lens whose
//! thickness is small next to the distances involved, the object distance
//! `u`, the image distance `v` and the focal length `f` obey
//!
//! ```text
//! 1/u + 1/v = 1/f            magnification m = −v/u
//! ```
//!
//! This module uses the **real-is-positive** convention taught in most
//! schools: `u` is positive for a real object in front of the lens, `v` is
//! positive for a real image behind it (one you could catch on a screen)
//! and negative for a virtual image on the object's side (one you can only
//! look at through the lens, as with a magnifying glass). `f` is positive
//! for a converging lens and negative for a diverging one. A negative
//! magnification means the image is upside down.
//!
//! ## Power, spectacles and magnifiers
//!
//! Opticians count in **dioptres**, the reciprocal of the focal length in
//! metres: a +2 D lens has `f = 0.5 m`. Powers of thin lenses in contact
//! add, which is why the number on a prescription is a power and not a
//! focal length.
//!
//! Chains of lenses with gaps between them are in [`crate::ray_matrix`];
//! exact (non-paraxial) refraction is in [`crate::trace`](mod@crate::trace).

use simbiguity_math::float;

use crate::error::{nonzero, positive, OpticsError};
use crate::ray_matrix::RayMatrix;

/// The conventional near point of a young adult eye, metres: the closest
/// distance at which it focuses comfortably (25 cm).
pub const NEAR_POINT: f64 = 0.25;

/// A thin lens: all its bending happens in one plane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThinLens {
    /// Focal length, metres: positive converging, negative diverging.
    pub focal_length: f64,
}

/// Where and how big an image is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Image {
    /// Image distance from the lens (or mirror), metres: positive for a
    /// real image (it forms on a screen), negative for a virtual one.
    pub distance: f64,
    /// Image height over object height; negative means upside down.
    pub magnification: f64,
}

impl Image {
    /// Whether light really converges to this image, so a screen placed
    /// there would show it.
    pub fn is_real(&self) -> bool {
        self.distance > 0.0
    }

    /// Whether the image is upside down.
    pub fn is_inverted(&self) -> bool {
        self.magnification < 0.0
    }
}

impl ThinLens {
    /// A thin lens of focal length `focal_length` metres (positive
    /// converging, negative diverging). Zero, NaN and infinity are refused.
    pub fn new(focal_length: f64) -> Result<ThinLens, OpticsError> {
        Ok(ThinLens {
            focal_length: nonzero(focal_length, "focal length")?,
        })
    }

    /// A thin lens of `dioptres` power (1 / focal length in metres).
    pub fn from_power(dioptres: f64) -> Result<ThinLens, OpticsError> {
        ThinLens::new(1.0 / nonzero(dioptres, "power")?)
    }

    /// The lens's power, dioptres.
    pub fn power(&self) -> f64 {
        1.0 / self.focal_length
    }

    /// The image of an object `object_distance` metres in front of the
    /// lens, from `1/u + 1/v = 1/f`. An object exactly at the focal point
    /// has no image ([`OpticsError::ImageAtInfinity`]).
    pub fn image(&self, object_distance: f64) -> Result<Image, OpticsError> {
        let u = positive(object_distance, "object distance")?;
        let inv_v = 1.0 / self.focal_length - 1.0 / u;
        if inv_v == 0.0 {
            return Err(OpticsError::ImageAtInfinity);
        }
        let v = 1.0 / inv_v;
        Ok(Image {
            distance: v,
            magnification: -v / u,
        })
    }

    /// Where an object must be to come into focus on a screen
    /// `image_distance` metres behind the lens (the same equation solved
    /// the other way): how far to hold a magnifying glass above a page.
    pub fn object_distance_for(&self, image_distance: f64) -> Result<f64, OpticsError> {
        let v = nonzero(image_distance, "image distance")?;
        let inv_u = 1.0 / self.focal_length - 1.0 / v;
        if inv_u == 0.0 {
            return Err(OpticsError::ImageAtInfinity);
        }
        Ok(1.0 / inv_u)
    }

    /// The lens as a ray-transfer matrix.
    pub fn matrix(&self) -> RayMatrix {
        RayMatrix::thin_lens(self.focal_length)
    }
}

/// Two thin lenses in contact act as one whose power is the sum of theirs.
pub fn in_contact(a: ThinLens, b: ThinLens) -> Result<ThinLens, OpticsError> {
    ThinLens::from_power(a.power() + b.power())
}

/// The focal length (metres) of a lens of refractive index `n`, surface
/// radii `r1` and `r2` (metres, positive when the surface's centre lies
/// beyond it in the direction light travels; `f64::INFINITY` for a flat
/// face) and centre thickness `thickness`: the lensmaker's equation
///
/// ```text
/// 1/f = (n − 1) · [1/R₁ − 1/R₂ + (n − 1)·d / (n·R₁·R₂)]
/// ```
///
/// With `thickness = 0` it is the thin-lens lensmaker's equation. A
/// symmetric biconvex lens of crown glass (n = 1.5) with both radii 10 cm
/// has `f = 10 cm`.
pub fn lensmaker(n: f64, r1: f64, r2: f64, thickness: f64) -> Result<f64, OpticsError> {
    let n = positive(n, "refractive index")?;
    let thickness = if thickness.is_finite() && thickness >= 0.0 {
        thickness
    } else {
        return Err(OpticsError::InvalidParameter("thickness"));
    };
    let curv = |r: f64| -> Result<f64, OpticsError> {
        if r.is_infinite() {
            Ok(0.0)
        } else {
            Ok(1.0 / nonzero(r, "surface radius")?)
        }
    };
    let (c1, c2) = (curv(r1)?, curv(r2)?);
    let power = (n - 1.0) * (c1 - c2 + (n - 1.0) * thickness * c1 * c2 / n);
    if power == 0.0 {
        return Err(OpticsError::ImageAtInfinity);
    }
    Ok(1.0 / power)
}

/// The angular magnification of a magnifying glass of focal length `f`
/// metres. Held so the image is at infinity (the relaxed eye) it is
/// `0.25 / f`; pushed until the image sits at the near point (the most it
/// can give) it is `1 + 0.25 / f`. Returns `(relaxed, at_near_point)`.
/// A 5 cm loupe gives 5× and 6×.
pub fn magnifier(f: f64) -> Result<(f64, f64), OpticsError> {
    let f = positive(f, "focal length")?;
    Ok((NEAR_POINT / f, 1.0 + NEAR_POINT / f))
}

/// The reading glasses (dioptres) that let an eye whose nearest sharp
/// distance is `near_point` metres read at 25 cm: the lens must put the
/// page's image at the near point, so `P = 1/0.25 − 1/near_point`. A
/// long-sighted eye with a 1 m near point needs +3 D.
pub fn reading_glasses(near_point: f64) -> Result<f64, OpticsError> {
    let n = positive(near_point, "near point")?;
    Ok(1.0 / NEAR_POINT - 1.0 / n)
}

/// The distance glasses (dioptres) for a short-sighted eye that sees
/// sharply no further than `far_point` metres: a diverging lens that puts
/// the image of a faraway object at the far point, `P = −1/far_point`.
/// A far point of 50 cm needs −2 D.
pub fn distance_glasses(far_point: f64) -> Result<f64, OpticsError> {
    let f = positive(far_point, "far point")?;
    Ok(-1.0 / f)
}

/// The diameter (metres) of the blur circle a point makes on a screen
/// `screen_distance` behind a lens of aperture `aperture` when its sharp
/// image is at `image_distance`. The cone of light that would converge to
/// the image is cut by the screen before (or after) its tip, so by similar
/// triangles `c = A · |s − v| / v`. Zero when the screen is in focus.
pub fn defocus_blur(
    aperture: f64,
    image_distance: f64,
    screen_distance: f64,
) -> Result<f64, OpticsError> {
    let a = positive(aperture, "aperture")?;
    let v = positive(image_distance, "image distance")?;
    let s = positive(screen_distance, "screen distance")?;
    Ok(a * float::abs(s - v) / v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    /// The textbook case: a 0.4 m converging lens and an object 2 m away.
    /// 1/v = 1/0.4 − 1/2 = 2.5 − 0.5 = 2, so the image forms 0.5 m behind
    /// the lens, where a screen would catch it.
    #[test]
    fn thin_lens_image_distance() {
        let img = ThinLens::new(0.4).unwrap().image(2.0).unwrap();
        assert!(close(img.distance, 0.5, 1e-12), "{img:?}");
        assert!(img.is_real());
    }

    /// The same image is a quarter the size of the object (0.5 / 2) and
    /// upside down: m = −v/u = −0.25. Every real image from a single lens
    /// is inverted; that is why a camera obscura shows the garden upside
    /// down.
    #[test]
    fn thin_lens_magnification() {
        let img = ThinLens::new(0.4).unwrap().image(2.0).unwrap();
        assert!(close(img.magnification, -0.25, 1e-12), "{img:?}");
        assert!(img.is_inverted());
    }

    /// A magnifying glass: a 10 cm lens held 5 cm above a page. 1/v =
    /// 10 − 20 = −10, so v = −0.1 m: a virtual image on the page's side,
    /// upright and twice as large (m = +2). You can see it but not catch
    /// it on a screen.
    #[test]
    fn a_magnifying_glass_makes_a_virtual_upright_image() {
        let img = ThinLens::new(0.1).unwrap().image(0.05).unwrap();
        assert!(close(img.distance, -0.1, 1e-12));
        assert!(close(img.magnification, 2.0, 1e-12));
        assert!(!img.is_real() && !img.is_inverted());
    }

    /// An object exactly at the focal point sends out parallel rays: the
    /// image is at infinity, and the lens says so rather than dividing by
    /// zero. Nonsense focal lengths and distances are refused.
    #[test]
    fn an_object_at_the_focal_point_has_no_image() {
        let lens = ThinLens::new(0.4).unwrap();
        assert_eq!(lens.image(0.4), Err(OpticsError::ImageAtInfinity));
        assert!(ThinLens::new(0.0).is_err());
        assert!(lens.image(-1.0).is_err());
        assert!(lens.image(f64::NAN).is_err());
    }

    /// Focusing a magnifying glass on a screen: with a 0.2 m lens and the
    /// screen 0.3 m behind it, the object must be 0.6 m in front (1/u =
    /// 5 − 3.33 = 1.67). Solving the equation backwards gives back the
    /// distance we started from.
    #[test]
    fn object_distance_for_a_screen_inverts_the_equation() {
        let lens = ThinLens::new(0.2).unwrap();
        let u = lens.object_distance_for(0.3).unwrap();
        assert!(close(u, 0.6, 1e-12), "{u}");
        assert!(close(lens.image(u).unwrap().distance, 0.3, 1e-12));
    }

    /// Powers in dioptres add for lenses in contact: +2 D and +3 D make
    /// +5 D, a 20 cm focal length.
    #[test]
    fn powers_of_lenses_in_contact_add() {
        let a = ThinLens::from_power(2.0).unwrap();
        let b = ThinLens::from_power(3.0).unwrap();
        let both = in_contact(a, b).unwrap();
        assert!(close(both.power(), 5.0, 1e-12));
        assert!(close(both.focal_length, 0.2, 1e-12));
    }

    /// The lensmaker's equation for a symmetric biconvex crown-glass lens
    /// (n = 1.5, R₁ = +10 cm, R₂ = −10 cm, thin): 1/f = 0.5 · (10 + 10) =
    /// 10, so f = 10 cm. A plano-convex lens of the same glass and radius
    /// has half the power, f = 20 cm.
    #[test]
    fn lensmaker_for_biconvex_and_plano_convex() {
        assert!(close(lensmaker(1.5, 0.1, -0.1, 0.0).unwrap(), 0.1, 1e-12));
        assert!(close(
            lensmaker(1.5, f64::INFINITY, -0.1, 0.0).unwrap(),
            0.2,
            1e-12
        ));
    }

    /// Thickness matters for a thick lens: the same biconvex lens 2 cm
    /// thick has 1/f = 0.5 · (20 − 0.5 · 0.02 / (1.5 · 0.01)) = 9.667,
    /// f ≈ 10.34 cm. The ray-transfer matrices of its two surfaces and the
    /// glass between give the same answer, so the two methods check each
    /// other.
    #[test]
    fn thick_lens_agrees_with_ray_matrices() {
        let f = lensmaker(1.5, 0.1, -0.1, 0.02).unwrap();
        assert!(close(
            f,
            1.0 / (10.0 - 0.5 * 0.5 * 0.02 / (1.5 * 0.01)),
            1e-12
        ));
        let m = RayMatrix::system(&[
            RayMatrix::surface(1.0, 1.5, 0.1),
            RayMatrix::gap(0.02),
            RayMatrix::surface(1.5, 1.0, -0.1),
        ]);
        assert!(close(m.focal_length().unwrap(), f, 1e-12));
    }

    /// A 5 cm loupe magnifies 5× held for a relaxed eye and 6× with the
    /// image pushed to the near point (0.25 / 0.05 and 1 + 0.25 / 0.05).
    #[test]
    fn a_five_centimetre_loupe_magnifies_five_or_six_times() {
        let (relaxed, near) = magnifier(0.05).unwrap();
        assert!(close(relaxed, 5.0, 1e-12) && close(near, 6.0, 1e-12));
    }

    /// Spectacles: a long-sighted eye with its near point at 1 m needs +3
    /// D reading glasses (4 − 1); a short-sighted eye that sees no further
    /// than 50 cm needs −2 D.
    #[test]
    fn spectacle_prescriptions() {
        assert!(close(reading_glasses(1.0).unwrap(), 3.0, 1e-12));
        assert!(close(distance_glasses(0.5).unwrap(), -2.0, 1e-12));
    }

    /// The reading glasses really work: a +3 D lens takes a page 25 cm
    /// away and makes a virtual image 1 m away, at that eye's near point.
    #[test]
    fn reading_glasses_move_the_page_to_the_near_point() {
        let lens = ThinLens::from_power(reading_glasses(1.0).unwrap()).unwrap();
        let img = lens.image(NEAR_POINT).unwrap();
        assert!(close(img.distance, -1.0, 1e-12), "{img:?}");
    }

    /// Out of focus, a point becomes a disc: a 2 cm aperture whose sharp
    /// image is 10 cm behind it, with the screen at 11 cm, blurs a point
    /// into a 2 mm circle (0.02 · 0.01 / 0.1). In focus the blur is zero.
    #[test]
    fn defocus_blur_follows_similar_triangles() {
        assert!(close(defocus_blur(0.02, 0.1, 0.11).unwrap(), 0.002, 1e-15));
        assert_eq!(defocus_blur(0.02, 0.1, 0.1).unwrap(), 0.0);
        assert!(defocus_blur(0.0, 0.1, 0.1).is_err());
    }

    /// A thin lens's matrix carries its focal length: a 0.25 m lens has
    /// C = −4 per metre, and reading the focal length back gives 0.25 m.
    #[test]
    fn a_thin_lens_matrix_carries_its_focal_length() {
        let m = ThinLens::new(0.25).unwrap().matrix();
        assert!(close(m.c, -4.0, 1e-12));
        assert!(close(m.focal_length().unwrap(), 0.25, 1e-12));
    }
}
