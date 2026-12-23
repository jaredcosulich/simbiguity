#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-geometry
//!
//! The shapes every simbiguity engine agrees on. A program that builds a
//! world hands the **same** room to several engines: the renderer draws it,
//! physics collides with it, acoustics and heat need its surface areas and
//! volume. So the room is loaded once, as one [`TriMesh`], and passed to all
//! of them.
//!
//! - [`TriMesh`] — positions, normals, UVs, tangents, triangle indices and a
//!   material slot per triangle, with builders (box, plane, cylinder,
//!   sphere, capsule, tube, a room shell with door and window openings) and
//!   measurements (surface area, enclosed volume, centroid, area per
//!   material).
//! - [`Aabb`] and [`Ray`] — axis-aligned boxes and half-lines, with
//!   ray–box (the slab method) and ray–triangle (Möller–Trumbore) tests.
//! - [`Transform`] — position, rotation and scale, the way a scene places
//!   a mesh.
//! - [`Bvh`] and [`MeshBvh`] — a bounding-volume hierarchy, so "what does
//!   this ray hit first?" and "what overlaps this box?" visit a handful of
//!   triangles instead of all of them. Shared by renderer picking, physics
//!   colliders and sound occlusion.
//! - [`sbmesh`] — the compact `.sbmesh` model file, decoded into
//!   [`TriMesh`]es so physics and acoustics read the very file the renderer
//!   draws.
//!
//! ## Conventions
//!
//! Every simbiguity crate uses the same units and axes (see
//! `CONVENTIONS.md` at the repository root):
//!
//! - **SI units**: metres, kilograms, seconds, kelvin, radians.
//! - **Right-handed, Y up, −Z forward.** Stand at the origin looking down
//!   −Z: +X is to your right and +Y is up. (The same frame as WebGL and
//!   glTF, so imported models need no axis swap.)
//! - **Counter-clockwise front faces.** Seen from the side a normal points
//!   to, a triangle's corners `a → b → c` run counter-clockwise, so
//!   `(b − a) × (c − a)` points along the normal.
//! - Closed solids face **outward**; a room shell, seen from inside, faces
//!   **inward** (its enclosed volume comes out negative, which is how you
//!   can tell).
//!
//! Everything is `f64`: the renderer converts to `f32` at its own boundary.
//!
//! `#![no_std]` with `alloc`; enable the `std` feature for
//! `std::error::Error` impls.
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod aabb;
pub mod acoustic_layout;
pub mod bevel;
pub mod bvh;
pub mod error;
mod extrude;
pub mod lightmap_uv;
pub mod measure;
pub mod ray;
pub mod room;
pub mod sbmesh;
pub mod shapes;
pub mod simplify;
pub mod tetmesh;
pub mod transform;
pub mod trimesh;

pub use aabb::Aabb;
pub use acoustic_layout::{
    material_id, material_index, Absorber, AcousticLayout, Emitter, EmitterKind, FloorPatch,
    LayoutPortal, LayoutRoom, ACOUSTIC_LAYOUT_VERSION, OUTSIDE_ROOM,
};
pub use bvh::{Bvh, BvhNode, MeshBvh, MeshHit};
pub use error::GeometryError;
pub use lightmap_uv::{
    count_overlapping_texels, pack_scene_lightmap_uvs, texel_density_bounds, unwrap_lightmap_uvs,
    LightmapAtlasConfig, LightmapAtlasStats,
};
pub use ray::{Ray, TriangleHit};
pub use room::{Opening, RoomMaterials, Wall};
pub use sbmesh::SbmeshError;
pub use simplify::{
    build_lod_chain, build_lowest_lod_collider, simplify_mesh, switch_pixels_for_error,
    GeneratedLod, LodSpec, SimplifiedMesh, SimplifyOptions,
};
pub use tetmesh::{SurfaceEmbedding, TetMesh};
pub use transform::Transform;
pub use trimesh::TriMesh;

use simbiguity_math::Vec3;

/// `a` and `b` multiplied axis by axis: `(a.x·b.x, a.y·b.y, a.z·b.z)`.
/// Scaling a point by a per-axis scale, or a unit axis by a box's
/// half-size, is this product (sometimes called the Hadamard product).
pub(crate) fn component_mul(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x * b.x, a.y * b.y, a.z * b.z)
}
