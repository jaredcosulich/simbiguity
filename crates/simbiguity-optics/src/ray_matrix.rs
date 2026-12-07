//! Ray-transfer matrices: a whole optical system as one 2 × 2 matrix.
//!
//! For rays close to the axis (the *paraxial* approximation, where
//! `sin θ ≈ θ`), each piece of an optical system acts on a ray's height `y`
//! and angle `θ` as a 2 × 2 matrix ([`RayMatrix`]). Multiply the matrices
//! of a telescope's lenses and gaps together and the one matrix tells you
//! the whole instrument's focal length.

use crate::error::OpticsError;

/// A paraxial ray: its height above the axis (metres) and its angle to
/// the axis (radians, small), travelling in +z.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ray {
    /// Height above the axis, metres.
    pub height: f64,
    /// Angle to the axis, radians; positive climbs.
    pub angle: f64,
}

/// A ray-transfer ("ABCD") matrix: `[y', θ'] = [[A, B], [C, D]] · [y, θ]`.
///
/// Matrices compose right to left: light meeting `first` then `second` is
/// `second.then_after(first)`; [`RayMatrix::system`] does the bookkeeping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RayMatrix {
    /// Height from height.
    pub a: f64,
    /// Height from angle (metres per radian).
    pub b: f64,
    /// Angle from height (radians per metre): `−1/f` for a system in air.
    pub c: f64,
    /// Angle from angle.
    pub d: f64,
}

impl RayMatrix {
    /// Doing nothing.
    pub const IDENTITY: RayMatrix = RayMatrix {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
    };

    /// Travelling `distance` metres in a straight line: the angle stays,
    /// the height grows by `distance · θ`.
    pub fn gap(distance: f64) -> RayMatrix {
        RayMatrix {
            b: distance,
            ..RayMatrix::IDENTITY
        }
    }

    /// Passing through a thin lens of focal length `f`: the height stays,
    /// the angle drops by `y / f`.
    pub fn thin_lens(f: f64) -> RayMatrix {
        RayMatrix {
            c: -1.0 / f,
            ..RayMatrix::IDENTITY
        }
    }

    /// Crossing a spherical surface of radius `r` (positive when its
    /// centre is beyond it; infinite for flat) from index `n1` into `n2`:
    /// Snell's law with `sin θ ≈ θ`.
    pub fn surface(n1: f64, n2: f64, r: f64) -> RayMatrix {
        let c = if r.is_infinite() {
            0.0
        } else {
            (n1 - n2) / (n2 * r)
        };
        RayMatrix {
            a: 1.0,
            b: 0.0,
            c,
            d: n1 / n2,
        }
    }

    /// This matrix applied after `first`: the product `self · first`.
    pub fn then_after(self, first: RayMatrix) -> RayMatrix {
        RayMatrix {
            a: self.a * first.a + self.b * first.c,
            b: self.a * first.b + self.b * first.d,
            c: self.c * first.a + self.d * first.c,
            d: self.c * first.b + self.d * first.d,
        }
    }

    /// The whole system for elements met in order `elements[0]`,
    /// `elements[1]`, …
    pub fn system(elements: &[RayMatrix]) -> RayMatrix {
        elements
            .iter()
            .fold(RayMatrix::IDENTITY, |m, e| e.then_after(m))
    }

    /// Applies the matrix to `ray`.
    pub fn apply(&self, ray: Ray) -> Ray {
        Ray {
            height: self.a * ray.height + self.b * ray.angle,
            angle: self.c * ray.height + self.d * ray.angle,
        }
    }

    /// The system's effective focal length, metres (`−1/C`, for a system
    /// that starts and ends in air). A system with `C = 0` (a telescope
    /// focused at infinity) has no focal length:
    /// [`OpticsError::ImageAtInfinity`].
    pub fn focal_length(&self) -> Result<f64, OpticsError> {
        if self.c == 0.0 || !self.c.is_finite() {
            Err(OpticsError::ImageAtInfinity)
        } else {
            Ok(-1.0 / self.c)
        }
    }

    /// The back focal distance, metres: how far behind the last element
    /// rays that arrived parallel to the axis cross it (`−A/C`).
    pub fn back_focal_distance(&self) -> Result<f64, OpticsError> {
        if self.c == 0.0 || !self.c.is_finite() {
            Err(OpticsError::ImageAtInfinity)
        } else {
            Ok(-self.a / self.c)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    /// Two thin lenses a distance d apart: 1/f = 1/f₁ + 1/f₂ − d/(f₁f₂).
    /// Two 10 cm lenses 5 cm apart give 1/f = 10 + 10 − 5 = 15, f = 6.67
    /// cm, and the matrix method agrees.
    #[test]
    fn two_separated_lenses_by_matrices() {
        let m = RayMatrix::system(&[
            RayMatrix::thin_lens(0.1),
            RayMatrix::gap(0.05),
            RayMatrix::thin_lens(0.1),
        ]);
        assert!(close(m.focal_length().unwrap(), 1.0 / 15.0, 1e-12));
        // Parallel rays cross the axis at the back focal distance.
        let bfd = m.back_focal_distance().unwrap();
        let out = RayMatrix::gap(bfd).then_after(m).apply(Ray {
            height: 0.01,
            angle: 0.0,
        });
        assert!(out.height.abs() < 1e-15, "{out:?}");
    }

    /// A Keplerian telescope (objective 1 m, eyepiece 5 cm, 1.05 m apart)
    /// is afocal: parallel light in, parallel light out, C = 0, no focal
    /// length. Its angular magnification is −D = −f₁/f₂ = −20: twenty
    /// times bigger, upside down.
    #[test]
    fn a_telescope_is_afocal_and_magnifies_twenty_times() {
        let m = RayMatrix::system(&[
            RayMatrix::thin_lens(1.0),
            RayMatrix::gap(1.05),
            RayMatrix::thin_lens(0.05),
        ]);
        assert!(m.c.abs() < 1e-12);
        assert_eq!(
            RayMatrix { c: 0.0, ..m }.focal_length(),
            Err(OpticsError::ImageAtInfinity)
        );
        assert!(close(m.d, -20.0, 1e-9), "{m:?}");
    }

    /// A gap moves a climbing ray up without turning it: 2 m at 0.01 rad
    /// lifts a ray on the axis to 2 cm, still at 0.01 rad. The identity
    /// matrix leaves any ray exactly as it was.
    #[test]
    fn a_gap_lifts_a_ray_without_turning_it() {
        let out = RayMatrix::gap(2.0).apply(Ray {
            height: 0.0,
            angle: 0.01,
        });
        assert!(close(out.height, 0.02, 1e-15) && close(out.angle, 0.01, 1e-15));
        let r = Ray {
            height: 0.3,
            angle: -0.2,
        };
        assert_eq!(RayMatrix::IDENTITY.apply(r), r);
    }

    /// A ray parallel to the axis at height 1 cm through a 0.5 m lens is
    /// bent down by y/f = 0.02 rad, so after 0.5 m it reaches the axis:
    /// the focal point. A flat glass face leaves the angle scaled by
    /// n₁/n₂ (Snell's law for small angles) and does not focus.
    #[test]
    fn a_thin_lens_bends_parallel_rays_to_its_focus() {
        let m = RayMatrix::system(&[RayMatrix::thin_lens(0.5), RayMatrix::gap(0.5)]);
        let out = m.apply(Ray {
            height: 0.01,
            angle: 0.0,
        });
        assert!(out.height.abs() < 1e-15 && close(out.angle, -0.02, 1e-15));
        let flat = RayMatrix::surface(1.0, 1.5, f64::INFINITY);
        assert_eq!(flat.c, 0.0);
        assert!(close(flat.d, 1.0 / 1.5, 1e-15));
        assert_eq!(flat.focal_length(), Err(OpticsError::ImageAtInfinity));
    }
}
