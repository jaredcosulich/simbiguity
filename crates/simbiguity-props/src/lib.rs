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
pub mod dress;
pub mod fixtures;
pub mod furniture;
pub mod mouldings;
pub mod preset;
pub mod room;
pub mod traffic;

pub use preset::{BuiltRoom, RoomKind, RoomPalette, RoomPreset};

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
    #[inline(never)]
    pub fn from_min_max(min: Vec3, max: Vec3) -> ConvexPart {
        ConvexPart {
            centre: (min + max) * 0.5,
            half_extents: (max - min) * 0.5,
            rotation: Quat::IDENTITY,
        }
    }

    /// An axis-aligned box collider at `centre` with full `size`.
    #[inline(never)]
    pub fn from_centre_size(centre: Vec3, size: Vec3) -> ConvexPart {
        ConvexPart {
            centre,
            half_extents: size * 0.5,
            rotation: Quat::IDENTITY,
        }
    }

    /// A copy of this collider moved and rotated by `t`.
    #[inline(never)]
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
    /// Creates a non-emissive part with natural tint `[1.0; 3]`, ensuring it
    /// carries deterministic non-overlapping lightmap UVs.
    #[inline(never)]
    pub fn new(mesh: TriMesh, material: &'static str, finish: Finish, seed: u64) -> PropPart {
        #[cfg(feature = "lightmap-uv")]
        let mesh = if mesh.has_lightmap_uvs() || mesh.triangle_count() == 0 {
            mesh
        } else {
            simbiguity_geometry::unwrap_lightmap_uvs(
                &mesh,
                simbiguity_geometry::LightmapAtlasConfig::default(),
            )
            .0
        };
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
    #[inline(never)]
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
    #[inline(never)]
    pub fn push_part(&mut self, part: PropPart) {
        self.parts.push(part);
    }

    /// Creates and appends a non-emissive visual part with natural tint.
    #[inline(never)]
    pub(crate) fn push_mesh(
        &mut self,
        mesh: TriMesh,
        material: &'static str,
        finish: Finish,
        seed: u64,
    ) {
        self.parts.push(PropPart::new(mesh, material, finish, seed));
    }

    /// Creates and appends a non-emissive visual part with `tint`.
    #[inline(never)]
    pub(crate) fn push_mesh_tinted(
        &mut self,
        mesh: TriMesh,
        material: &'static str,
        finish: Finish,
        seed: u64,
        tint: [f32; 3],
    ) {
        self.parts
            .push(PropPart::new(mesh, material, finish, seed).with_tint(tint));
    }

    /// Appends one convex box collider.
    #[inline(never)]
    pub fn push_collider(&mut self, collider: ConvexPart) {
        self.colliders.push(collider);
    }

    /// Appends all parts and colliders from `other`.
    #[inline(never)]
    pub fn append(&mut self, other: Prop) {
        self.parts.extend(other.parts);
        self.colliders.extend(other.colliders);
    }

    /// Returns a copy of this prop placed by `transform`.
    #[inline(never)]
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
    #[inline(never)]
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

/// A movable sub-prop mounted on a hinge (such as a writing-box lid, a folding
/// shutter leaf or a watch hand) that rotates about `axis` passing through
/// `pivot`.
#[derive(Debug, Clone, PartialEq)]
pub struct HingedPart {
    /// The moving part's visual meshes and convex colliders in its rest pose (`angle == 0`).
    pub prop: Prop,
    /// Pivot point in the parent assembly's local coordinates, metres.
    pub pivot: Vec3,
    /// Unit rotation axis in the parent assembly's local coordinates.
    pub axis: Vec3,
    /// Minimum allowed rotation angle from the rest pose, radians.
    pub min_angle: f64,
    /// Maximum allowed rotation angle from the rest pose, radians.
    pub max_angle: f64,
}

impl HingedPart {
    /// Rigid transform placing this part at `angle` radians (clamped to
    /// `[min_angle, max_angle]`) around `axis` through `pivot`.
    pub fn transform_at(&self, angle: f64) -> Transform {
        let clamped = simbiguity_math::clamp_f64(angle, self.min_angle, self.max_angle);
        pivot_transform(self.pivot, self.axis, clamped)
    }

    /// Returns a copy of `self.prop` rotated to `angle` radians (clamped to
    /// `[min_angle, max_angle]`).
    pub fn at_angle(&self, angle: f64) -> Prop {
        self.prop.transformed(&self.transform_at(angle))
    }
}

/// A movable sub-prop mounted on a linear slide (such as a chest drawer) that
/// translates along `axis` by `0..=max_travel` metres from its closed pose.
#[derive(Debug, Clone, PartialEq)]
pub struct SlidingPart {
    /// The moving part's visual meshes and convex colliders in its closed pose (`offset == 0`).
    pub prop: Prop,
    /// Unit slide direction in the parent assembly's local coordinates.
    pub axis: Vec3,
    /// Maximum outward travel from the closed pose, metres.
    pub max_travel: f64,
}

impl SlidingPart {
    /// Rigid translation placing this part at `distance` metres along `axis`
    /// (clamped to `[0.0, max_travel]`).
    pub fn transform_at(&self, distance: f64) -> Transform {
        let d = simbiguity_math::clamp_f64(distance, 0.0, self.max_travel);
        Transform::from_position(self.axis * d)
    }

    /// Returns a copy of `self.prop` slid outward by `distance` metres
    /// (clamped to `[0.0, max_travel]`).
    pub fn at_offset(&self, distance: f64) -> Prop {
        self.prop.transformed(&self.transform_at(distance))
    }
}

/// Rigid rotation by `angle` radians about `axis` passing through `pivot`.
#[inline(never)]
pub(crate) fn pivot_transform(pivot: Vec3, axis: Vec3, angle: f64) -> Transform {
    if angle.abs() <= 1e-12 {
        Transform::IDENTITY
    } else {
        let rot = Quat::from_axis_angle(axis.normalize().unwrap_or(Vec3::Y), angle);
        Transform {
            position: pivot - rot.rotate(pivot),
            rotation: rot,
            ..Transform::IDENTITY
        }
    }
}

/// Helper: appends one bevelled box `(centre, size)` to `mesh`.
#[inline(never)]
pub(crate) fn append_bevel_box(
    mesh: &mut TriMesh,
    centre: Vec3,
    size: Vec3,
    radius: f64,
    segs: u32,
) {
    mesh.append(&bevel_box(centre, size, radius, segs));
}

/// Helper: appends one transformed bevelled box to `mesh`.
#[inline(never)]
pub(crate) fn append_bevel_box_tf(
    mesh: &mut TriMesh,
    centre: Vec3,
    size: Vec3,
    radius: f64,
    segs: u32,
    tf: &Transform,
) {
    mesh.append(&bevel_box(centre, size, radius, segs).transformed(tf));
}

/// Helper: appends a transformed copy of `src` to `mesh`.
#[inline(never)]
pub(crate) fn append_transformed(mesh: &mut TriMesh, src: &TriMesh, tf: &Transform) {
    mesh.append(&src.transformed(tf));
}

/// Helper: appends a translated copy of `src` at `pos` to `mesh`.
#[inline(never)]
pub(crate) fn append_at(mesh: &mut TriMesh, src: &TriMesh, pos: Vec3) {
    mesh.append(&src.transformed(&Transform::from_position(pos)));
}

/// Helper: appends a rotated cylinder at `pos` to `mesh`.
#[inline(never)]
pub(crate) fn append_cyl_rot(
    mesh: &mut TriMesh,
    r: f64,
    h: f64,
    segs: u32,
    pos: Vec3,
    axis: Vec3,
    ang: f64,
) {
    let tf = Transform {
        position: pos,
        rotation: Quat::from_axis_angle(axis, ang),
        ..Transform::IDENTITY
    };
    mesh.append(&TriMesh::cylinder(r, h, segs).transformed(&tf));
}

/// Helper: pushes multiple `(min, max)` box colliders from compact `f32` tables.
#[inline(never)]
pub(crate) fn push_colliders_min_max_f32(prop: &mut Prop, boxes: &[([f32; 3], [f32; 3])]) {
    for &(lo, hi) in boxes {
        prop.push_collider(ConvexPart::from_min_max(
            Vec3::new(f64::from(lo[0]), f64::from(lo[1]), f64::from(lo[2])),
            Vec3::new(f64::from(hi[0]), f64::from(hi[1]), f64::from(hi[2])),
        ));
    }
}

/// Helper: pushes multiple `(centre, size)` box colliders from compact `f32` tables.
#[inline(never)]
pub(crate) fn push_colliders_cs_f32(prop: &mut Prop, boxes: &[([f32; 3], [f32; 3])]) {
    for &(c, s) in boxes {
        prop.push_collider(ConvexPart::from_centre_size(
            Vec3::new(f64::from(c[0]), f64::from(c[1]), f64::from(c[2])),
            Vec3::new(f64::from(s[0]), f64::from(s[1]), f64::from(s[2])),
        ));
    }
}

/// Helper: appends multiple bevelled boxes `(centre, size)` from a compact `f32` table.
#[inline(never)]
pub(crate) fn append_bevel_boxes_f32(
    mesh: &mut TriMesh,
    boxes: &[([f32; 3], [f32; 3])],
    radius: f64,
    segs: u32,
) {
    for &(c, s) in boxes {
        append_bevel_box(
            mesh,
            Vec3::new(f64::from(c[0]), f64::from(c[1]), f64::from(c[2])),
            Vec3::new(f64::from(s[0]), f64::from(s[1]), f64::from(s[2])),
            radius,
            segs,
        );
    }
}

/// Helper: builds a lathed mesh from a compact `f32` `(radius, y)` profile with optional `y_scale`.
#[inline(never)]
pub(crate) fn lathe_f32_scaled(profile: &[[f32; 2]], y_scale: f64, segs: u32) -> TriMesh {
    let mut pts = Vec::with_capacity(profile.len());
    for &[r, y] in profile {
        pts.push([f64::from(r), f64::from(y) * y_scale]);
    }
    TriMesh::lathe(&pts, segs)
}

/// Helper: builds a lathed mesh from a compact `f32` `(radius, y)` profile.
#[inline(never)]
pub(crate) fn lathe_f32(profile: &[[f32; 2]], segs: u32) -> TriMesh {
    lathe_f32_scaled(profile, 1.0, segs)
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
    #[inline(never)]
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
#[inline(never)]
pub(crate) fn check_material(id: &'static str) -> Result<(), PropError> {
    simbiguity_materials::find_optical(id)
        .map(|_| ())
        .map_err(|_| PropError::UnknownMaterial(id))
}

/// Validates that a dimension is finite and strictly positive.
#[inline(never)]
pub(crate) fn check_positive(val: f64, what: &'static str) -> Result<(), PropError> {
    if val.is_finite() && val > 0.0 {
        Ok(())
    } else {
        Err(PropError::InvalidDimension(what))
    }
}

/// Helper: a bevelled box of `size` centred at `centre`.
#[inline(never)]
pub(crate) fn bevel_box(centre: Vec3, size: Vec3, radius: f64, segs: u32) -> TriMesh {
    TriMesh::rounded_cuboid(size, radius, segs).transformed(&Transform::from_position(centre))
}

/// Helper: a closed bevelled cylinder along +Y centred at the origin, built via `TriMesh::lathe`.
#[inline(never)]
pub(crate) fn bevel_cyl(radius: f64, height: f64, bevel: f64, segs: u32) -> TriMesh {
    let hy = height * 0.5;
    let b = bevel.min(radius * 0.45).min(hy * 0.45);
    TriMesh::lathe(
        &[
            [0.0, -hy],
            [radius - b, -hy],
            [radius, -hy + b],
            [radius, hy - b],
            [radius - b, hy],
            [0.0, hy],
        ],
        segs,
    )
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

    /// `pivot_transform` keeps the pivot fixed while rotating other points, and
    /// `append_bevel_boxes` appends valid bevelled cuboids into a shared mesh.
    #[test]
    fn pivot_transform_and_append_bevel_boxes_helpers() {
        let pivot = Vec3::new(0.2, 0.5, -0.3);
        let id = pivot_transform(pivot, Vec3::Y, 0.0);
        assert_eq!(id, Transform::IDENTITY);

        let rot = pivot_transform(pivot, Vec3::Y, core::f64::consts::FRAC_PI_2);
        assert!((rot.transform_point(pivot) - pivot).length() < 1e-12);
        let probe = pivot + Vec3::new(1.0, 0.0, 0.0);
        let moved = rot.transform_point(probe);
        assert!((moved - (pivot + Vec3::new(0.0, 0.0, -1.0))).length() < 1e-12);

        let mut mesh = TriMesh::default();
        append_bevel_boxes_f32(
            &mut mesh,
            &[
                ([0.0, 0.1, 0.0], [0.2, 0.2, 0.2]),
                ([0.5, 0.1, 0.0], [0.2, 0.2, 0.2]),
            ],
            0.005,
            2,
        );
        assert_eq!(mesh.validate(), Ok(()));
        assert!(mesh.triangle_count() > 24);
    }

    /// Room shells and procedural props automatically receive non-overlapping
    /// lightmap UVs when built with the default `lightmap-uv` feature.
    #[cfg(feature = "lightmap-uv")]
    #[test]
    fn props_and_room_shell_generate_automatic_lightmap_uvs() {
        let chair = furniture::chair(101);
        assert!(!chair.parts.is_empty());
        for part in &chair.parts {
            assert!(part.mesh.has_lightmap_uvs());
            assert_eq!(
                simbiguity_geometry::count_overlapping_texels(&[&part.mesh], 128),
                0
            );
        }
        let spec = room::RoomSpec::default();
        let shell = room::room_shell(&spec, 101).expect("default room shell must build");
        assert!(!shell.parts.is_empty());
        for part in &shell.parts {
            assert!(part.mesh.has_lightmap_uvs());
        }
    }
}
