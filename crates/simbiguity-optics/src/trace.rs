//! Beyond paraxial: tracing real rays.
//!
//! Real spherical surfaces do not bring every ray to the same point. Rays
//! through the edge of a lens cross the axis a little nearer than rays
//! through the middle: *spherical aberration*, the blurry edge of a cheap
//! magnifying glass. [`trace_surface`] refracts a ray exactly with Snell's
//! law, so [`axis_crossing`] can show it.

use simbiguity_math::{float, Vec2};

use crate::error::{nonzero, OpticsError};

/// One refracting spherical surface for exact ray tracing: its vertex on
/// the axis at `z`, its radius (positive when the centre is at larger z;
/// infinite for flat) and the refractive indices before and after.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Surface {
    /// Where the surface crosses the axis, metres.
    pub z: f64,
    /// Radius of curvature, metres; `f64::INFINITY` for a flat face.
    pub radius: f64,
    /// Refractive index the ray arrives in.
    pub n_before: f64,
    /// Refractive index the ray leaves into.
    pub n_after: f64,
}

/// A ray in a meridional plane for exact tracing: a point `(z, y)` and a
/// unit direction `(dz, dy)`, packed as [`Vec2`]s with `x` = z, `y` = y.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExactRay {
    /// A point on the ray, metres (`x` along the axis, `y` the height).
    pub origin: Vec2,
    /// Unit direction.
    pub direction: Vec2,
}

/// Refracts unit direction `d` across an interface with unit normal `n`
/// facing the incoming ray (`n · d ≤ 0`) and index ratio `eta = n_before / n_after`
/// using Snell's law in vector form.
pub(crate) fn refract_direction(d: Vec2, n: Vec2, eta: f64) -> Result<Vec2, OpticsError> {
    let cos_i = -n.dot(d);
    let k = 1.0 - eta * eta * (1.0 - cos_i * cos_i);
    if k < 0.0 {
        return Err(OpticsError::TotalInternalReflection);
    }
    let t = d * eta + n * (eta * cos_i - float::sqrt(k));
    t.normalize()
        .ok_or(OpticsError::InvalidParameter("ray direction"))
}

/// Reflects direction `d` off a surface with unit normal `n` in the meridional
/// plane: `r = d − 2(d · n)n`.
pub(crate) fn reflect_direction(d: Vec2, n: Vec2) -> Vec2 {
    d - n * (2.0 * d.dot(n))
}

/// Refracts `ray` exactly at `surface` with Snell's law in vector form
/// (`n₁ sin θ₁ = n₂ sin θ₂`, no small-angle approximation). Returns the
/// refracted ray starting at the hit point.
pub fn trace_surface(ray: ExactRay, surface: &Surface) -> Result<ExactRay, OpticsError> {
    let d = ray
        .direction
        .normalize()
        .ok_or(OpticsError::InvalidParameter("ray direction"))?;
    let (hit, normal) = if surface.radius.is_infinite() {
        if d.x == 0.0 {
            return Err(OpticsError::RayMissed);
        }
        let t = (surface.z - ray.origin.x) / d.x;
        if t < 0.0 {
            return Err(OpticsError::RayMissed);
        }
        (ray.origin + d * t, Vec2::new(-1.0, 0.0))
    } else {
        let r = nonzero(surface.radius, "surface radius")?;
        let centre = Vec2::new(surface.z + r, 0.0);
        let oc = ray.origin - centre;
        let b = oc.dot(d);
        let disc = b * b - (oc.dot(oc) - r * r);
        if disc < 0.0 {
            return Err(OpticsError::RayMissed);
        }
        let root = float::sqrt(disc);
        // Of the two crossings with the full sphere, the one on the
        // vertex's side: the nearer for a convex face (r > 0) met from
        // the left, the farther for a concave one.
        let t = if r > 0.0 { -b - root } else { -b + root };
        if t < 0.0 {
            return Err(OpticsError::RayMissed);
        }
        let p = ray.origin + d * t;
        let n = (p - centre) / r;
        (p, n * -1.0)
    };
    // Make the normal face the incoming ray.
    let n = if normal.dot(d) > 0.0 {
        normal * -1.0
    } else {
        normal
    };
    let eta = surface.n_before / surface.n_after;
    let direction = refract_direction(d, n, eta)?;
    Ok(ExactRay {
        origin: hit,
        direction,
    })
}

/// Traces `ray` through `surfaces` in order.
pub fn trace(ray: ExactRay, surfaces: &[Surface]) -> Result<ExactRay, OpticsError> {
    surfaces.iter().try_fold(ray, trace_surface)
}

/// Where `ray` crosses the axis (`y = 0`), as a z in metres; `None` if it
/// runs parallel to it.
pub fn axis_crossing(ray: ExactRay) -> Option<f64> {
    if ray.direction.y == 0.0 {
        return None;
    }
    let t = -ray.origin.y / ray.direction.y;
    Some(ray.origin.x + ray.direction.x * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ray_matrix::RayMatrix;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    fn flat(n_before: f64, n_after: f64) -> Surface {
        Surface {
            z: 0.0,
            radius: f64::INFINITY,
            n_before,
            n_after,
        }
    }

    /// Snell's law at a flat glass face: a ray arriving at 30° from air
    /// into n = 1.5 leaves at asin(sin 30° / 1.5) = 19.47°.
    #[test]
    fn exact_refraction_at_a_flat_face_obeys_snell() {
        let s30 = 0.5;
        let c30 = (1.0f64 - 0.25).sqrt();
        let ray = ExactRay {
            origin: Vec2::new(-1.0, 0.0),
            direction: Vec2::new(c30, s30),
        };
        let out = trace_surface(ray, &flat(1.0, 1.5)).unwrap();
        assert!(close(out.direction.y, s30 / 1.5, 1e-12), "{out:?}");
    }

    /// Going the other way, glass to air past the critical angle
    /// (41.8° for n = 1.5), light cannot get out: at 60° it is totally
    /// internally reflected, the trick inside binoculars' prisms.
    #[test]
    fn steep_rays_are_totally_internally_reflected() {
        let ray = ExactRay {
            origin: Vec2::new(-1.0, 0.0),
            direction: Vec2::new(0.5, (0.75f64).sqrt()),
        };
        assert_eq!(
            trace_surface(ray, &flat(1.5, 1.0)),
            Err(OpticsError::TotalInternalReflection)
        );
    }

    /// Spherical aberration: through a plano-convex lens (flat face first,
    /// n = 1.5, R = 5 cm, 5 mm thick), a ray 1 mm off the axis crosses it
    /// almost exactly at the paraxial focus, but a ray 15 mm out crosses
    /// noticeably nearer the lens. That spread is the blurry edge of a
    /// cheap magnifying glass.
    #[test]
    fn edge_rays_focus_short_spherical_aberration() {
        let surfaces = [
            flat(1.0, 1.5),
            Surface {
                z: 0.005,
                radius: -0.05,
                n_before: 1.5,
                n_after: 1.0,
            },
        ];
        let paraxial = RayMatrix::system(&[
            RayMatrix::surface(1.0, 1.5, f64::INFINITY),
            RayMatrix::gap(0.005),
            RayMatrix::surface(1.5, 1.0, -0.05),
        ]);
        let focus = 0.005 + paraxial.back_focal_distance().unwrap();
        let cross = |h: f64| {
            let r = ExactRay {
                origin: Vec2::new(-0.1, h),
                direction: Vec2::new(1.0, 0.0),
            };
            axis_crossing(trace(r, &surfaces).unwrap()).unwrap()
        };
        let near_axis = cross(0.001);
        let edge = cross(0.015);
        assert!(close(near_axis, focus, 1e-4), "{near_axis} vs {focus}");
        assert!(edge < focus - 0.002, "edge {edge} vs paraxial {focus}");
    }

    /// A ray along the axis hits a face straight on and goes straight
    /// through, whatever the glass. A ray that starts beyond a face, or
    /// runs parallel to it, never meets it: the tracer says it missed
    /// rather than inventing a hit behind the ray.
    #[test]
    fn straight_on_rays_pass_and_rays_behind_a_face_miss() {
        let on_axis = ExactRay {
            origin: Vec2::new(-1.0, 0.0),
            direction: Vec2::new(1.0, 0.0),
        };
        let out = trace_surface(on_axis, &flat(1.0, 1.5)).unwrap();
        assert!(close(out.direction.x, 1.0, 1e-15) && out.direction.y == 0.0);
        let behind = ExactRay {
            origin: Vec2::new(1.0, 0.0),
            direction: Vec2::new(1.0, 0.0),
        };
        assert_eq!(
            trace_surface(behind, &flat(1.0, 1.5)),
            Err(OpticsError::RayMissed)
        );
        let parallel = ExactRay {
            origin: Vec2::new(-1.0, 0.0),
            direction: Vec2::new(0.0, 1.0),
        };
        assert_eq!(
            trace_surface(parallel, &flat(1.0, 1.5)),
            Err(OpticsError::RayMissed)
        );
    }

    /// A ray flying past a small curved surface well above it misses the
    /// sphere entirely. A ray with no direction at all is refused.
    #[test]
    fn rays_that_miss_a_sphere_or_have_no_direction_are_refused() {
        let ball = Surface {
            z: 0.0,
            radius: 0.01,
            n_before: 1.0,
            n_after: 1.5,
        };
        let high = ExactRay {
            origin: Vec2::new(-1.0, 0.5),
            direction: Vec2::new(1.0, 0.0),
        };
        assert_eq!(trace_surface(high, &ball), Err(OpticsError::RayMissed));
        let stuck = ExactRay {
            origin: Vec2::new(-1.0, 0.0),
            direction: Vec2::new(0.0, 0.0),
        };
        assert!(matches!(
            trace_surface(stuck, &ball),
            Err(OpticsError::InvalidParameter(_))
        ));
    }

    /// A ray climbing at 45° from 1 m below the axis crosses it 1 m
    /// further on; a ray running level never crosses it.
    #[test]
    fn axis_crossing_by_similar_triangles() {
        let climbing = ExactRay {
            origin: Vec2::new(0.0, -1.0),
            direction: Vec2::new(1.0, 1.0),
        };
        assert!(close(axis_crossing(climbing).unwrap(), 1.0, 1e-15));
        let level = ExactRay {
            origin: Vec2::new(0.0, 0.3),
            direction: Vec2::new(1.0, 0.0),
        };
        assert_eq!(axis_crossing(level), None);
    }

    /// With no surfaces, tracing leaves the ray exactly as it was.
    #[test]
    fn tracing_through_nothing_changes_nothing() {
        let r = ExactRay {
            origin: Vec2::new(0.2, 0.1),
            direction: Vec2::new(1.0, 0.0),
        };
        assert_eq!(trace(r, &[]), Ok(r));
    }
}
