//! Mirrors: flat, curved, and the cylinders and cones of anamorphic art.
//!
//! ## The law of reflection
//!
//! A mirror sends light away at the same angle it arrived, on the other
//! side of the surface's normal. As vectors, a ray travelling along `d`
//! that meets a surface with unit normal `n` leaves along
//! `r = d − 2(d·n)n` ([`reflect`]). Everything below follows from that.
//!
//! ## Flat and spherical mirrors
//!
//! A flat mirror's image is as far behind the glass as the object is in
//! front ([`PlaneMirror::image_of`]). A spherical mirror of radius `R`
//! focuses like a lens of focal length `f = R/2` and obeys the same
//! equation, `1/u + 1/v = 1/f` ([`SphericalMirror`]): a shaving mirror
//! (concave) magnifies a face held inside its focal length; a car's wing
//! mirror (convex) shows a wide, small, upright view.
//!
//! ## Anamorphosis
//!
//! A shiny cylinder or cone stood on a table reflects the table top into a
//! picture you see from above. Artists since the 1600s have painted
//! pictures smeared into a fan around the spot where the mirror stands, so
//! the smear looks like nonsense until the mirror puts it right.
//! [`CylinderMirror::table_point`] and [`ConeMirror::table_point`] answer
//! the artist's question: looking from here at this point on the mirror,
//! which point of the table do I see?

use simbiguity_math::{float, Vec3};

use crate::error::{nonzero, positive, OpticsError};
use crate::lens::Image;

/// Reflects direction `d` off a surface with unit normal `n`:
/// `r = d − 2(d·n)n`. The angle out equals the angle in.
pub fn reflect(d: Vec3, n: Vec3) -> Vec3 {
    d - n * (2.0 * d.dot(n))
}

/// A flat mirror through `point` with unit `normal`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaneMirror {
    /// Any point on the mirror, metres.
    pub point: Vec3,
    /// Unit normal, pointing out of the shiny side.
    pub normal: Vec3,
}

impl PlaneMirror {
    /// A flat mirror through `point` facing `normal` (normalised here).
    pub fn new(point: Vec3, normal: Vec3) -> Result<PlaneMirror, OpticsError> {
        Ok(PlaneMirror {
            point,
            normal: normal
                .normalize()
                .ok_or(OpticsError::InvalidParameter("mirror normal"))?,
        })
    }

    /// Where `p`'s image appears: reflected straight through the mirror's
    /// plane, as far behind as `p` is in front.
    pub fn image_of(&self, p: Vec3) -> Vec3 {
        p - self.normal * (2.0 * (p - self.point).dot(self.normal))
    }

    /// How far `p` is in front of the mirror (negative behind it), metres.
    pub fn distance_to(&self, p: Vec3) -> f64 {
        (p - self.point).dot(self.normal)
    }
}

/// A spherical mirror described by its radius of curvature, metres:
/// positive for concave (a shaving mirror, a telescope's mirror),
/// negative for convex (a wing mirror). Distances follow the same
/// real-is-positive rule as [`crate::lens`], with real images in front.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SphericalMirror {
    /// Radius of curvature, metres: positive concave, negative convex.
    pub radius: f64,
}

impl SphericalMirror {
    /// A mirror of radius `radius` (positive concave, negative convex).
    pub fn new(radius: f64) -> Result<SphericalMirror, OpticsError> {
        Ok(SphericalMirror {
            radius: nonzero(radius, "mirror radius")?,
        })
    }

    /// The focal length, `R / 2`.
    pub fn focal_length(&self) -> f64 {
        self.radius / 2.0
    }

    /// The image of an object `object_distance` metres in front:
    /// `1/u + 1/v = 2/R`, magnification `−v/u`.
    pub fn image(&self, object_distance: f64) -> Result<Image, OpticsError> {
        let u = positive(object_distance, "object distance")?;
        let inv_v = 1.0 / self.focal_length() - 1.0 / u;
        if inv_v == 0.0 {
            return Err(OpticsError::ImageAtInfinity);
        }
        let v = 1.0 / inv_v;
        Ok(Image {
            distance: v,
            magnification: -v / u,
        })
    }
}

/// Where a ray meets a curved mirror, and which way the mirror faces there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// The point on the mirror, metres.
    pub point: Vec3,
    /// The mirror's unit outward normal there.
    pub normal: Vec3,
    /// The reflected ray's unit direction.
    pub reflected: Vec3,
}

/// Follows a reflected ray from `hit` down to the table top (`y = 0`).
fn onto_table(hit: &Hit) -> Result<Vec3, OpticsError> {
    if hit.reflected.y >= 0.0 {
        return Err(OpticsError::RayMissed);
    }
    let t = -hit.point.y / hit.reflected.y;
    Ok(hit.point + hit.reflected * t)
}

fn unit(d: Vec3) -> Result<Vec3, OpticsError> {
    d.normalize()
        .ok_or(OpticsError::InvalidParameter("ray direction"))
}

/// A polished upright cylinder standing on the table (`y = 0`): its axis
/// is vertical through `base`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CylinderMirror {
    /// The centre of its foot on the table, metres.
    pub base: Vec3,
    /// Radius, metres.
    pub radius: f64,
    /// Height, metres.
    pub height: f64,
}

impl CylinderMirror {
    /// A cylinder of `radius` and `height` standing at `base`.
    pub fn new(base: Vec3, radius: f64, height: f64) -> Result<CylinderMirror, OpticsError> {
        Ok(CylinderMirror {
            base,
            radius: positive(radius, "cylinder radius")?,
            height: positive(height, "cylinder height")?,
        })
    }

    /// Where a ray from `origin` along `direction` first meets the shiny
    /// outside, and how it bounces.
    pub fn hit(&self, origin: Vec3, direction: Vec3) -> Result<Hit, OpticsError> {
        let d = unit(direction)?;
        let o = origin - self.base;
        // (ox + t dx)² + (oz + t dz)² = r², a quadratic in t.
        let a = d.x * d.x + d.z * d.z;
        if a == 0.0 {
            return Err(OpticsError::RayMissed);
        }
        let b = o.x * d.x + o.z * d.z;
        let c = o.x * o.x + o.z * o.z - self.radius * self.radius;
        let disc = b * b - a * c;
        if disc < 0.0 || c < 0.0 {
            return Err(OpticsError::RayMissed);
        }
        let t = (-b - float::sqrt(disc)) / a;
        if t <= 0.0 {
            return Err(OpticsError::RayMissed);
        }
        let p = origin + d * t;
        let y = p.y - self.base.y;
        if !(0.0..=self.height).contains(&y) {
            return Err(OpticsError::RayMissed);
        }
        let normal = Vec3::new(p.x - self.base.x, 0.0, p.z - self.base.z) / self.radius;
        Ok(Hit {
            point: p,
            normal,
            reflected: reflect(d, normal),
        })
    }

    /// The point of the table an eye at `eye` sees when it looks along
    /// `direction` into the cylinder: the anamorphic artist's map.
    pub fn table_point(&self, eye: Vec3, direction: Vec3) -> Result<Vec3, OpticsError> {
        onto_table(&self.hit(eye, direction)?)
    }
}

/// A polished cone standing point-up on the table: its apex at `apex`,
/// its sides at `half_angle` radians from the vertical, `height` tall.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConeMirror {
    /// The tip, metres.
    pub apex: Vec3,
    /// Angle between the axis and the side, radians.
    pub half_angle: f64,
    /// From the tip down to the table, metres.
    pub height: f64,
}

impl ConeMirror {
    /// A cone with its tip at `apex`, sides `half_angle` from the vertical.
    pub fn new(apex: Vec3, half_angle: f64, height: f64) -> Result<ConeMirror, OpticsError> {
        if !(half_angle.is_finite()
            && half_angle > 0.0
            && half_angle < core::f64::consts::FRAC_PI_2)
        {
            return Err(OpticsError::InvalidParameter("cone half-angle"));
        }
        Ok(ConeMirror {
            apex,
            half_angle,
            height: positive(height, "cone height")?,
        })
    }

    /// Where a ray from `origin` along `direction` first meets the cone's
    /// shiny side, and how it bounces.
    pub fn hit(&self, origin: Vec3, direction: Vec3) -> Result<Hit, OpticsError> {
        let d = unit(direction)?;
        let o = origin - self.apex;
        let tan = float::tan(self.half_angle);
        let k = tan * tan;
        // x² + z² = k·y² (below the tip, y ≤ 0), a quadratic in t.
        let a = d.x * d.x + d.z * d.z - k * d.y * d.y;
        let b = o.x * d.x + o.z * d.z - k * o.y * d.y;
        let c = o.x * o.x + o.z * o.z - k * o.y * o.y;
        let mut ts = [f64::INFINITY; 2];
        if a.abs() < 1e-15 {
            if b != 0.0 {
                ts[0] = -c / (2.0 * b);
            }
        } else {
            let disc = b * b - a * c;
            if disc < 0.0 {
                return Err(OpticsError::RayMissed);
            }
            let root = float::sqrt(disc);
            ts = [(-b - root) / a, (-b + root) / a];
            if ts[0] > ts[1] {
                ts.swap(0, 1);
            }
        }
        for t in ts {
            if !(t.is_finite() && t > 1e-12) {
                continue;
            }
            let p = o + d * t;
            if p.y <= 0.0 && p.y >= -self.height {
                let normal = unit(Vec3::new(p.x, -k * p.y, p.z))?;
                return Ok(Hit {
                    point: p + self.apex,
                    normal,
                    reflected: reflect(d, normal),
                });
            }
        }
        Err(OpticsError::RayMissed)
    }

    /// The point of the table an eye at `eye` sees looking along
    /// `direction` into the cone.
    pub fn table_point(&self, eye: Vec3, direction: Vec3) -> Result<Vec3, OpticsError> {
        onto_table(&self.hit(eye, direction)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    /// A flat mirror's image is exactly as far behind the glass as the
    /// object is in front: a lamp 2 m from a mirror on the wall appears 2
    /// m beyond it, so the difference of the two distances is zero.
    #[test]
    fn plane_mirror_image_is_as_far_behind() {
        let m = PlaneMirror::new(Vec3::new(0.0, 0.0, -1.0), Vec3::Z).unwrap();
        let lamp = Vec3::new(0.3, 1.5, 1.0);
        let image = m.image_of(lamp);
        let diff = m.distance_to(lamp) + m.distance_to(image);
        assert!(diff.abs() <= 1e-12, "{diff}");
        assert!(close(m.distance_to(lamp), 2.0, 1e-12));
        // Sideways and up the image stays put: no magnification.
        assert!(close(image.x, 0.3, 1e-12) && close(image.y, 1.5, 1e-12));
    }

    /// The law of reflection: a ray coming down at 45° onto a floor
    /// leaves going up at 45°.
    #[test]
    fn reflection_mirrors_the_angle() {
        let s = 0.5f64.sqrt();
        let r = reflect(Vec3::new(s, -s, 0.0), Vec3::Y);
        assert!(close(r.x, s, 1e-15) && close(r.y, s, 1e-15));
    }

    /// A concave mirror of radius 1 m has f = 0.5 m. An object 1.5 m away
    /// images at 1/v = 2 − 0.667, v = 0.75 m: real, in front, half size
    /// and upside down (m = −0.5).
    #[test]
    fn concave_mirror_forms_a_real_inverted_image() {
        let img = SphericalMirror::new(1.0).unwrap().image(1.5).unwrap();
        assert!(close(img.distance, 0.75, 1e-12));
        assert!(close(img.magnification, -0.5, 1e-12));
    }

    /// A convex wing mirror (R = −1 m) shows a car 1 m behind as a
    /// virtual, upright image a third the size (v = −1/3 m, m = +1/3):
    /// "objects in mirror are closer than they appear".
    #[test]
    fn convex_mirror_shows_small_upright_images() {
        let img = SphericalMirror::new(-1.0).unwrap().image(1.0).unwrap();
        assert!(close(img.distance, -1.0 / 3.0, 1e-12));
        assert!(close(img.magnification, 1.0 / 3.0, 1e-12));
        assert!(!img.is_real() && !img.is_inverted());
    }

    /// A shaving mirror: a face 0.2 m from a concave mirror with f = 0.5 m
    /// is inside the focal length, so its image is virtual, upright and
    /// magnified 1.67×.
    #[test]
    fn a_shaving_mirror_magnifies() {
        let img = SphericalMirror::new(1.0).unwrap().image(0.2).unwrap();
        assert!(!img.is_real());
        assert!(close(img.magnification, 1.0 / 0.6, 1e-12), "{img:?}");
    }

    fn cylinder() -> CylinderMirror {
        CylinderMirror::new(Vec3::ZERO, 0.04, 0.12).unwrap()
    }

    /// A ray aimed straight at the cylinder's axis meets the surface head
    /// on and comes straight back.
    #[test]
    fn a_ray_at_the_axis_comes_straight_back() {
        let h = cylinder().hit(Vec3::new(0.0, 0.05, 1.0), -Vec3::Z).unwrap();
        assert!(close(h.point.z, 0.04, 1e-12));
        assert!(close(h.reflected.z, 1.0, 1e-12));
    }

    /// Looking down into the cylinder from 40 cm up and 50 cm away, a
    /// point low on the mirror shows a bit of table close to its foot,
    /// and a point higher up shows table farther out: the picture on the
    /// table is stretched radially, which the artist must paint in.
    #[test]
    fn higher_on_the_cylinder_sees_farther_out() {
        let eye = Vec3::new(0.0, 0.4, 0.5);
        let at = |h: f64| {
            cylinder()
                .table_point(eye, Vec3::new(0.0, h, 0.04) - eye)
                .unwrap()
        };
        let (low, high) = (at(0.02), at(0.08));
        assert!(close(low.z, 0.04 + 0.46 * 0.02 / 0.38, 1e-9), "{low:?}");
        assert!(high.z > low.z + 0.05, "{low:?} {high:?}");
    }

    /// Around the cylinder the picture fans out: a point on the mirror 30°
    /// round from the viewer shows table more than 40° round, because a
    /// curved mirror turns a ray by twice the angle of its surface.
    #[test]
    fn around_the_cylinder_the_picture_fans_out() {
        let eye = Vec3::new(0.0, 0.4, 0.5);
        let phi = core::f64::consts::FRAC_PI_6;
        let on = Vec3::new(0.04 * float::sin(phi), 0.05, 0.04 * float::cos(phi));
        let p = cylinder().table_point(eye, on - eye).unwrap();
        let round = float::atan2(p.x, p.z);
        assert!(round > 1.4 * phi, "{} degrees", round.to_degrees());
    }

    /// A 45° cone seen from straight above turns a downward ray to run
    /// flat across the table, outward: the trick that lets a cone mirror
    /// gather a whole ring of picture.
    #[test]
    fn a_45_degree_cone_turns_rays_horizontal() {
        let cone = ConeMirror::new(
            Vec3::new(0.0, 0.05, 0.0),
            core::f64::consts::FRAC_PI_4,
            0.05,
        )
        .unwrap();
        let h = cone.hit(Vec3::new(0.02, 1.0, 0.0), -Vec3::Y).unwrap();
        assert!(close(h.point.y, 0.03, 1e-12), "{h:?}");
        assert!(close(h.reflected.x, 1.0, 1e-12) && h.reflected.y.abs() < 1e-12);
    }

    /// A slimmer cone (30° sides) sends a downward ray outward and down,
    /// so it lands on the table; the steeper the sides, the closer in.
    #[test]
    fn a_cone_maps_the_table_into_a_ring() {
        let cone =
            ConeMirror::new(Vec3::new(0.0, 0.1, 0.0), core::f64::consts::FRAC_PI_6, 0.1).unwrap();
        let p = cone
            .table_point(Vec3::new(0.02, 1.0, 0.0), -Vec3::Y)
            .unwrap();
        assert!(p.y.abs() < 1e-12 && p.x > 0.02, "{p:?}");
    }

    /// Rays that miss are reported, not guessed: one passing beside the
    /// cylinder, one aimed over the top, one rising off a mirror that
    /// never reaches the table.
    #[test]
    fn misses_are_reported() {
        let c = cylinder();
        assert_eq!(
            c.hit(Vec3::new(1.0, 0.05, 1.0), -Vec3::Z),
            Err(OpticsError::RayMissed)
        );
        assert_eq!(
            c.hit(Vec3::new(0.0, 0.5, 1.0), -Vec3::Z),
            Err(OpticsError::RayMissed)
        );
        let up = Vec3::new(0.0, 0.01, 1.0);
        assert_eq!(
            c.table_point(up, Vec3::new(0.0, 0.05, 0.04) - up),
            Err(OpticsError::RayMissed)
        );
        assert!(ConeMirror::new(Vec3::ZERO, 2.0, 0.1).is_err());
        assert!(PlaneMirror::new(Vec3::ZERO, Vec3::ZERO).is_err());
    }
}
