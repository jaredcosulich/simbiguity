#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-props
//!
//! A zero-dependency, `#![no_std]` procedural prop kit for furnishing rooms
//! like real rooms: architectural mouldings, parametric furniture, fixtures,
//! clutter and complete room shells with openings, windows and doors.
//!
//! Every part is built to real architectural and ergonomic dimensions (see
//! [`dimensions`]), surfaced with ids from `simbiguity-materials`, bevelled or
//! turned with `simbiguity-geometry` (`rounded_cuboid`, `sweep`, `lathe`), and
//! given deterministic seeded imperfection from `simbiguity-core`'s [`Rng`].
//!
//! Each generated [`Prop`] carries both:
//! - [`Prop::parts`]: visual meshes tagged with catalog material ids, finishes,
//!   tints and per-part variation seeds (or combined into one multi-material
//!   [`TriMesh`] via [`Prop::to_trimesh`]);
//! - [`Prop::colliders`]: simple convex box parts ([`ConvexPart`]) so a world
//!   builder can both draw and collide with any prop without pulling a physics
//!   engine into this presentation crate.
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

use alloc::vec::Vec;
use core::fmt;

use simbiguity_core::Rng;
use simbiguity_geometry::{Aabb, Transform, TriMesh};
use simbiguity_materials::Finish;
use simbiguity_math::{Quat, Vec3};

pub mod clutter;
pub mod dimensions;
pub mod fixtures;
pub mod furniture;
pub mod mouldings;
pub mod room;

/// Errors returned by fallible prop builders when a caller passes invalid
/// dimensions or an unknown material id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropError {
    /// A geometric dimension was non-finite, non-positive, or outside a
    /// building-regulation range.
    InvalidDimension(&'static str),
    /// A material id was not found in `simbiguity-materials`.
    UnknownMaterial(&'static str),
}

impl fmt::Display for PropError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PropError::InvalidDimension(what) => write!(f, "invalid prop dimension: {what}"),
            PropError::UnknownMaterial(id) => write!(f, "unknown catalog material: {id}"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for PropError {}

/// A simple oriented box collider produced alongside a prop's visual geometry.
///
/// World builders convert each `ConvexPart` into physics `Shape::Box` /
/// `RigidBody` / `StaticBody` colliders without coupling `simbiguity-props` to
/// `simbiguity-physics`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConvexPart {
    /// Centre of the box in prop-local (or world) coordinates, metres.
    pub centre: Vec3,
    /// Half-extents `(hx, hy, hz)` along the box's local axes, metres.
    pub half_extents: Vec3,
    /// Orientation of the box.
    pub rotation: Quat,
}

impl ConvexPart {
    /// An axis-aligned box collider spanning `min..max`.
    pub fn from_min_max(min: Vec3, max: Vec3) -> ConvexPart {
        ConvexPart {
            centre: (min + max) * 0.5,
            half_extents: (max - min) * 0.5,
            rotation: Quat::IDENTITY,
        }
    }

    /// An axis-aligned box collider at `centre` with full `size`.
    pub fn from_centre_size(centre: Vec3, size: Vec3) -> ConvexPart {
        ConvexPart {
            centre,
            half_extents: size * 0.5,
            rotation: Quat::IDENTITY,
        }
    }

    /// A copy of this collider moved and rotated by `t`.
    pub fn transformed(&self, t: &Transform) -> ConvexPart {
        let abs_scale = Vec3::new(t.scale.x.abs(), t.scale.y.abs(), t.scale.z.abs());
        ConvexPart {
            centre: t.transform_point(self.centre),
            half_extents: Vec3::new(
                self.half_extents.x * abs_scale.x,
                self.half_extents.y * abs_scale.y,
                self.half_extents.z * abs_scale.z,
            ),
            rotation: (t.rotation * self.rotation).normalize(),
        }
    }

    /// Converts this box collider into an outward-facing [`TriMesh`] box.
    pub fn to_trimesh(&self) -> TriMesh {
        TriMesh::cuboid(self.half_extents * 2.0).transformed(&Transform {
            position: self.centre,
            rotation: self.rotation,
            ..Transform::IDENTITY
        })
    }
}

/// One visual piece of a [`Prop`] carrying a single catalog material.
#[derive(Debug, Clone, PartialEq)]
pub struct PropPart {
    /// Triangle mesh in metres with outward normals, UVs and tangents.
    pub mesh: TriMesh,
    /// Stable id in `simbiguity-materials` (e.g. `"oak"`, `"brass"`, `"linen"`).
    pub material: &'static str,
    /// Surface finish applied to the catalog material.
    pub finish: Finish,
    /// Linear RGB tint multiplier (`[1.0; 3]` for natural material colour).
    pub tint: [f32; 3],
    /// Deterministic per-part variation seed for texture phase and wear.
    pub seed: u64,
    /// Optional emissive multiplier (`0.0` for non-emitting solids).
    pub emissive: f32,
}

impl PropPart {
    /// Creates a non-emissive part with natural tint `[1.0; 3]`.
    pub fn new(mesh: TriMesh, material: &'static str, finish: Finish, seed: u64) -> PropPart {
        PropPart {
            mesh: mesh.with_material(material),
            material,
            finish,
            tint: [1.0, 1.0, 1.0],
            seed,
            emissive: 0.0,
        }
    }

    /// Applies a linear RGB tint multiplier to this part.
    pub fn with_tint(mut self, tint: [f32; 3]) -> PropPart {
        self.tint = tint;
        self
    }

    /// Sets an emissive radiance multiplier on this part (for bulbs and lamp shades).
    pub fn with_emissive(mut self, emissive: f32) -> PropPart {
        self.emissive = emissive;
        self
    }

    /// Returns a transformed copy of this part.
    pub fn transformed(&self, t: &Transform) -> PropPart {
        PropPart {
            mesh: self.mesh.transformed(t),
            material: self.material,
            finish: self.finish,
            tint: self.tint,
            seed: self.seed,
            emissive: self.emissive,
        }
    }
}

/// A complete procedural prop: visual parts with catalog materials plus simple
/// convex colliders for physics.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Prop {
    /// Visual parts, one per material / finish group.
    pub parts: Vec<PropPart>,
    /// Simple convex box colliders approximating the prop's solid volume.
    pub colliders: Vec<ConvexPart>,
}

impl Prop {
    /// An empty prop with no parts or colliders.
    pub fn new() -> Prop {
        Prop::default()
    }

    /// Appends one visual part.
    pub fn push_part(&mut self, part: PropPart) {
        self.parts.push(part);
    }

    /// Appends one convex box collider.
    pub fn push_collider(&mut self, collider: ConvexPart) {
        self.colliders.push(collider);
    }

    /// Appends all parts and colliders from `other`.
    pub fn append(&mut self, other: Prop) {
        self.parts.extend(other.parts);
        self.colliders.extend(other.colliders);
    }

    /// Returns a copy of this prop placed by `transform`.
    pub fn transformed(&self, transform: &Transform) -> Prop {
        Prop {
            parts: self
                .parts
                .iter()
                .map(|p| p.transformed(transform))
                .collect(),
            colliders: self
                .colliders
                .iter()
                .map(|c| c.transformed(transform))
                .collect(),
        }
    }

    /// Merges every visual part into one multi-material [`TriMesh`] whose
    /// `palette` holds the catalog material ids.
    pub fn to_trimesh(&self) -> TriMesh {
        let mut combined = TriMesh::default();
        for part in &self.parts {
            combined.append(&part.mesh);
        }
        combined
    }

    /// Axis-aligned bounding box around all visual parts.
    pub fn bounds(&self) -> Aabb {
        let mut b = Aabb::EMPTY;
        for part in &self.parts {
            if part.mesh.vertex_count() > 0 {
                let pb = part.mesh.bounds();
                b = b.including(pb.min).including(pb.max);
            }
        }
        if b.is_empty() {
            Aabb::point(Vec3::ZERO)
        } else {
            b
        }
    }

    /// Total triangle count across all visual parts.
    pub fn triangle_count(&self) -> usize {
        self.parts.iter().map(|p| p.mesh.triangle_count()).sum()
    }
}

/// Deterministic micro-imperfections drawn from `simbiguity-core`'s [`Rng`].
///
/// Nothing in a lived-in room sits on an exact millimetre grid: chairs sit
/// turned by a degree or two, cups drift a centimetre off-centre, picture
/// frames hang half a degree out of level, and adjacent books vary in height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Imperfection {
    /// Small rotation around `+Y` (radians).
    pub yaw: f64,
    /// Small planar offset `(dx, dz)` on the supporting surface (metres).
    pub offset_xz: [f64; 2],
    /// Small tilt / crookedness angle (radians).
    pub tilt: f64,
    /// Derived wear / texture phase seed.
    pub wear_seed: u64,
}

impl Imperfection {
    /// Draws a deterministic imperfection from `seed` with bounded yaw
    /// (`max_yaw_rad`), planar offset (`max_offset_m`) and tilt
    /// (`max_tilt_rad`).
    pub fn from_seed(
        seed: u64,
        max_yaw_rad: f64,
        max_offset_m: f64,
        max_tilt_rad: f64,
    ) -> Imperfection {
        let mut rng = Rng::with_stream(seed, 31);
        let sym = |r: &mut Rng| r.next_f64() * 2.0 - 1.0;
        Imperfection {
            yaw: sym(&mut rng) * max_yaw_rad,
            offset_xz: [sym(&mut rng) * max_offset_m, sym(&mut rng) * max_offset_m],
            tilt: sym(&mut rng) * max_tilt_rad,
            wear_seed: rng.next_u64() | 1,
        }
    }

    /// Converts the planar offset and yaw into a [`Transform`] that keeps the
    /// prop resting on `y = 0`.
    pub fn floor_transform(&self) -> Transform {
        Transform {
            position: Vec3::new(self.offset_xz[0], 0.0, self.offset_xz[1]),
            rotation: Quat::from_axis_angle(Vec3::Y, self.yaw),
            ..Transform::IDENTITY
        }
    }
}

/// Validates that a catalog material id exists in `simbiguity-materials`.
pub(crate) fn check_material(id: &'static str) -> Result<(), PropError> {
    simbiguity_materials::find(id)
        .map(|_| ())
        .map_err(|_| PropError::UnknownMaterial(id))
}

/// Validates that a dimension is finite and strictly positive.
pub(crate) fn check_positive(val: f64, what: &'static str) -> Result<(), PropError> {
    if val.is_finite() && val > 0.0 {
        Ok(())
    } else {
        Err(PropError::InvalidDimension(what))
    }
}

/// Helper: a bevelled box of `size` centred at `centre`.
pub(crate) fn bevel_box(centre: Vec3, size: Vec3, radius: f64, segs: u32) -> TriMesh {
    TriMesh::rounded_cuboid(size, radius, segs).transformed(&Transform::from_position(centre))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dimensions::TABLE_HEIGHT;

    /// Required acceptance test: building every procedural prop twice with the
    /// same seed produces 0 difference in vertices, normals, UVs, indices,
    /// materials, tints and colliders.
    #[test]
    fn props_deterministic_for_seed() {
        let seed = 101;
        let pairs = [
            (
                furniture::table(1.36, 0.72, TABLE_HEIGHT, seed).unwrap(),
                furniture::table(1.36, 0.72, TABLE_HEIGHT, seed).unwrap(),
            ),
            (furniture::chair(seed), furniture::chair(seed)),
            (
                furniture::shelf(1.2, 0.32, 2.04, 4, true, seed).unwrap(),
                furniture::shelf(1.2, 0.32, 2.04, 4, true, seed).unwrap(),
            ),
            (
                furniture::bed(1.5, 2.0, seed).unwrap(),
                furniture::bed(1.5, 2.0, seed).unwrap(),
            ),
            (
                furniture::sofa_frame(1.52, 0.80, seed).unwrap(),
                furniture::sofa_frame(1.52, 0.80, seed).unwrap(),
            ),
            (
                fixtures::pendant(0.58, true, seed).unwrap(),
                fixtures::pendant(0.58, true, seed).unwrap(),
            ),
            (
                fixtures::desk_lamp(true, seed),
                fixtures::desk_lamp(true, seed),
            ),
            (
                fixtures::radiator(10, 0.66, seed).unwrap(),
                fixtures::radiator(10, 0.66, seed).unwrap(),
            ),
            (clutter::cup(seed), clutter::cup(seed)),
            (clutter::bottle(seed), clutter::bottle(seed)),
            (
                clutter::book_row(1.10, 0.24, seed).unwrap(),
                clutter::book_row(1.10, 0.24, seed).unwrap(),
            ),
            (
                clutter::picture_frame(0.76, 0.54, seed).unwrap(),
                clutter::picture_frame(0.76, 0.54, seed).unwrap(),
            ),
            (
                room::door(room::DoorSpec::default(), seed).unwrap(),
                room::door(room::DoorSpec::default(), seed).unwrap(),
            ),
            (
                room::window(room::WindowSpec::default(), seed).unwrap(),
                room::window(room::WindowSpec::default(), seed).unwrap(),
            ),
            (
                room::room_shell(&room::RoomSpec::default(), seed).unwrap(),
                room::room_shell(&room::RoomSpec::default(), seed).unwrap(),
            ),
        ];
        let diff_count = pairs.iter().filter(|(a, b)| a != b).count();
        assert_eq!(diff_count, 0);
    }

    /// Prop builders (`push_part`, `push_collider`) and convex part constructors
    /// (`from_min_max`, `from_centre_size`) compose meshes and bounds cleanly.
    #[test]
    fn prop_and_convex_part_constructors() {
        let mut prop = Prop::new();
        prop.push_part(PropPart::new(
            TriMesh::cuboid(Vec3::new(0.4, 0.2, 0.3)),
            "oak",
            Finish::Raw,
            7,
        ));
        let c1 = ConvexPart::from_min_max(Vec3::ZERO, Vec3::new(0.4, 0.2, 0.3));
        let c2 = ConvexPart::from_centre_size(Vec3::new(0.2, 0.1, 0.15), Vec3::new(0.4, 0.2, 0.3));
        assert!((c1.centre - c2.centre).length() < 1e-12);
        assert!((c1.half_extents - c2.half_extents).length() < 1e-12);
        prop.push_collider(c1);
        assert_eq!(prop.parts.len(), 1);
        assert_eq!(prop.colliders.len(), 1);
        assert_eq!(prop.triangle_count(), 12);
    }

    /// Imperfection draws bounded yaw, planar offset and tilt, and floor_transform
    /// keeps props resting on y = 0.
    #[test]
    fn imperfection_bounds_and_floor_transform() {
        let imp = Imperfection::from_seed(42, 0.15, 0.03, 0.02);
        assert!(imp.yaw.abs() <= 0.15);
        assert!(imp.offset_xz[0].abs() <= 0.03);
        assert!(imp.offset_xz[1].abs() <= 0.03);
        assert!(imp.tilt.abs() <= 0.02);
        assert_eq!(imp.floor_transform().position.y, 0.0);
        assert_eq!(imp, Imperfection::from_seed(42, 0.15, 0.03, 0.02));
    }
}
