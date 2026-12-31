//! Collision and inertia shapes for rigid bodies ([`Shape`]).

use alloc::vec::Vec;
use core::f64::consts::PI;
use simbiguity_math::Vec3;

/// The solid a rigid body is made of, in the body's own frame (centred on
/// its centre of mass).
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// A ball of radius `r`.
    Sphere {
        /// Radius, in metres.
        r: f64,
    },
    /// A box reaching `half_extents` from its centre along each axis.
    Box {
        /// Half the box's width, height and depth along its own axes, in
        /// metres.
        half_extents: Vec3,
    },
    /// A capsule: every point within `r` of the segment from
    /// `(0, −half_height, 0)` to `(0, half_height, 0)`. Bottles, rolled
    /// rugs and table legs.
    Capsule {
        /// Half the length of the core segment along the body's Y axis, m
        /// (0 makes a sphere).
        half_height: f64,
        /// Radius around the segment, in metres.
        r: f64,
    },
    /// The convex hull of `points` (centred on their average). For props
    /// imported as meshes: a vase, a chair seat, a rock.
    Hull {
        /// The hull's corner points in the body's frame, in metres.
        points: Vec<Vec3>,
    },
}

impl Shape {
    /// The shape's core corners in its own frame and the radius around
    /// them (see [`crate::contacts::ConvexCore`]).
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn local_core(&self) -> (Vec<Vec3>, f64) {
        match self {
            Shape::Sphere { r } => (alloc::vec![Vec3::ZERO], *r),
            Shape::Box { half_extents: h } => {
                let mut pts = Vec::with_capacity(8);
                for x in [-1.0, 1.0] {
                    for y in [-1.0, 1.0] {
                        for z in [-1.0, 1.0] {
                            pts.push(Vec3::new(h.x * x, h.y * y, h.z * z));
                        }
                    }
                }
                (pts, 0.0)
            }
            Shape::Capsule { half_height, r } => (
                alloc::vec![
                    Vec3::new(0.0, -*half_height, 0.0),
                    Vec3::new(0.0, *half_height, 0.0)
                ],
                *r,
            ),
            Shape::Hull { points } => (points.clone(), 0.0),
        }
    }

    /// Maximum linear speed `|ω × p|` (m/s) across the shape's local core
    /// corners for body-frame angular velocity `w`, computed without allocating.
    pub(crate) fn max_spin_speed(&self, w: Vec3) -> f64 {
        #[cfg(target_arch = "wasm32")]
        {
            self.local_core()
                .0
                .into_iter()
                .map(|p| w.cross(p).length())
                .fold(0.0_f64, f64::max)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if w.x == 0.0 && w.y == 0.0 && w.z == 0.0 {
                return 0.0;
            }
            use crate::vec_inline::{cross, dot};
            let speed2 = |p: Vec3| {
                let v = cross(w, p);
                dot(v, v)
            };
            let max2 = match self {
                Shape::Sphere { .. } => 0.0,
                Shape::Box { half_extents: h } => {
                    let mut m = 0.0_f64;
                    for sx in [-1.0, 1.0] {
                        for sy in [-1.0, 1.0] {
                            for sz in [-1.0, 1.0] {
                                m = m.max(speed2(Vec3::new(h.x * sx, h.y * sy, h.z * sz)));
                            }
                        }
                    }
                    m
                }
                Shape::Capsule { half_height, .. } => speed2(Vec3::new(0.0, *half_height, 0.0)),
                Shape::Hull { points } => points.iter().map(|&p| speed2(p)).fold(0.0_f64, f64::max),
            };
            simbiguity_math::float::sqrt(max2)
        }
    }

    /// Volume, m³. A hull uses its bounding box (an overestimate; see the
    /// rigid-body contacts model card).
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn volume(&self) -> f64 {
        match self {
            Shape::Sphere { r } => 4.0 / 3.0 * PI * r * r * r,
            Shape::Box { half_extents: h } => 8.0 * h.x * h.y * h.z,
            Shape::Capsule { half_height, r } => {
                PI * r * r * 2.0 * half_height + 4.0 / 3.0 * PI * r * r * r
            }
            Shape::Hull { points } => {
                let h = half_extents_of(points);
                8.0 * h.x * h.y * h.z
            }
        }
    }

    /// The half-size of the smallest box (in the body frame) around it.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn half_extents(&self) -> Vec3 {
        match self {
            Shape::Sphere { r } => Vec3::new(*r, *r, *r),
            Shape::Box { half_extents } => *half_extents,
            Shape::Capsule { half_height, r } => Vec3::new(*r, half_height + r, *r),
            Shape::Hull { points } => half_extents_of(points),
        }
    }

    /// The shape's thinnest dimension, metres: a sheet of paper's
    /// thickness, a coin's, a pin's diameter. Anything moving further than
    /// this in one step could pass through a sheet as thin as itself
    /// between two looks (see [`crate::ccd`]).
    pub fn thinnest(&self) -> f64 {
        let h = self.half_extents();
        2.0 * h.x.min(h.y).min(h.z)
    }

    /// The diagonal of the moment of inertia for a body of `mass`, kg·m².
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(super) fn inertia(&self, mass: f64) -> Vec3 {
        match self {
            Shape::Sphere { r } => {
                let i = 0.4 * mass * r * r;
                Vec3::new(i, i, i)
            }
            Shape::Box { .. } | Shape::Hull { .. } => {
                // A hull is given the inertia of its bounding box.
                let d = self.half_extents() * 2.0;
                Vec3::new(
                    mass / 12.0 * (d.y * d.y + d.z * d.z),
                    mass / 12.0 * (d.x * d.x + d.z * d.z),
                    mass / 12.0 * (d.x * d.x + d.y * d.y),
                )
            }
            Shape::Capsule { half_height, r } => {
                // A cylinder of length 2h plus two hemispherical caps,
                // sharing the mass by volume.
                let (h, r) = (*half_height, *r);
                let vc = PI * r * r * 2.0 * h;
                let vs = 4.0 / 3.0 * PI * r * r * r;
                let mc = mass * vc / (vc + vs);
                let ms = mass - mc;
                let axial = mc * r * r / 2.0 + ms * 0.4 * r * r;
                let across =
                    mc * (h * h / 3.0 + r * r / 4.0) + ms * (0.4 * r * r + h * h + 0.75 * h * r);
                Vec3::new(across, axial, across)
            }
        }
    }
}

/// Component-wise maximum absolute extent of a set of body-frame points.
fn half_extents_of(points: &[Vec3]) -> Vec3 {
    let mut h = Vec3::ZERO;
    for p in points {
        h.x = h.x.max(p.x.abs());
        h.y = h.y.max(p.y.abs());
        h.z = h.z.max(p.z.abs());
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that the zero-allocation `Shape::max_spin_speed` matches the
    /// exact maximum `|w × p|` over `local_core()` for every shape variant and
    /// for zero angular velocity.
    #[test]
    fn max_spin_speed_matches_local_core_corners() {
        let shapes = [
            Shape::Sphere { r: 0.25 },
            Shape::Box {
                half_extents: Vec3::new(0.03, 0.0015, 0.01),
            },
            Shape::Capsule {
                half_height: 0.4,
                r: 0.08,
            },
            Shape::Hull {
                points: alloc::vec![
                    Vec3::new(0.2, 0.1, -0.3),
                    Vec3::new(-0.4, 0.0, 0.1),
                    Vec3::new(0.0, 0.5, 0.2),
                    Vec3::new(0.1, -0.2, -0.1),
                ],
            },
        ];
        let w = Vec3::new(3.0, -5.0, 2.0);
        for s in &shapes {
            assert_eq!(s.max_spin_speed(Vec3::ZERO), 0.0);
            let (pts, _) = s.local_core();
            let expected = pts
                .iter()
                .map(|&p| w.cross(p).length())
                .fold(0.0_f64, f64::max);
            assert!((s.max_spin_speed(w) - expected).abs() < 1e-12);
        }
    }
}
