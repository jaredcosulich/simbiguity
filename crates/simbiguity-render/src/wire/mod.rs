//! Compact binary wire format for mirroring a [`crate::Scene`] and camera
//! across a module or process boundary so one shared frame module can run
//! [`crate::encode_frame`] for many engine bridges.
//!
//! ## Format overview
//!
//! Every wire message is a self-delimiting little-endian byte stream with
//! floats encoded via `to_bits()` so decoded values are bit-identical to the
//! source scene:
//!
//! ```text
//! [0..4]   u32   WIRE_MAGIC ("SBWR" = 0x5342_5752)
//! [4..8]   u32   WIRE_VERSION (1)
//! [8..12]  u32   section bitmask (which sections follow in fixed order)
//! ...            present sections in bit order (0..=8)
//! ```
//!
//! Sections (in bit order):
//! - `bit 0` (`SEC_CAMERA`): camera kind (`0` = [`OrbitCamera`], `1` = [`FirstPersonCamera`]) + fields.
//! - `bit 1` (`SEC_GLOBALS`): clear colour, floating origin, lighting globals, `Post`, `ScreenGi`, `Medium`.
//! - `bit 2` (`SEC_LIGHTS`): `Scene::lights` and `Scene::shadows`.
//! - `bit 3` (`SEC_MESHES`): total mesh count, `dynamic_meshes`, and only the meshes whose content changed
//!   since the previous [`SceneWriter::write`] call (detected via pointer/version fast-path plus
//!   `frame::hash_f32_slice`).
//! - `bit 4` (`SEC_NODES`): `Scene::nodes` (transforms, materials, visibility, LODs).
//! - `bit 5` (`SEC_INSTANCES`): `Scene::instances` (particle meshes and offsets).
//! - `bit 6` (`SEC_TERRAIN`): `Option<Terrain>` with version-delta'd clipmap atlas words.
//! - `bit 7` (`SEC_ATMOSPHERE`): `Option<Atmosphere>`.
//! - `bit 8` (`SEC_SKY_IBL`): `Option<SkyIbl>` with version-delta'd octahedral pyramid texels
//!   (plus compact uniform-texel run encoding when every texel is identical).
//!
//! When only the camera moves, only `SEC_CAMERA` is set (~117 bytes, zero
//! mesh/texture/atlas payload bytes). On the host side, [`SceneMirror`] keeps
//! a persistent [`crate::Scene`] and replaces only meshes carried in
//! `SEC_MESHES`, preserving pointer stability for [`crate::FrameBuf`]'s
//! mesh-bounds cache.
//!
//! Any scene layer the format does not yet carry (`ocean`, `grass`,
//! `instance_sets`, `clouds`, `probes`, `baked_light`, `motes`, `ies_profiles`,
//! `reflection_probes`, `skinning`, `surface_weather`, `texture_uploads`)
//! causes [`SceneWriter::write`] to return [`WireError::Unsupported`] rather
//! than silently dropping the layer.

mod camera_globals;
mod codec;
mod geometry;
mod lights;
mod material;
mod mirror;
mod outdoor;
mod writer;

#[cfg(test)]
mod tests;

use core::fmt;

use simbiguity_math::{Mat4, Vec3};

use crate::camera::{Camera, FirstPersonCamera, OrbitCamera};

pub use mirror::{wire_asset_payload_bytes, SceneMirror};
pub use writer::SceneWriter;

/// Four-byte little-endian magic header (`"SBWR"`).
pub const WIRE_MAGIC: u32 = 0x5342_5752;

/// Current scene-wire binary format version.
pub const WIRE_VERSION: u32 = 1;

pub(crate) const SEC_CAMERA: u32 = 1 << 0;
pub(crate) const SEC_GLOBALS: u32 = 1 << 1;
pub(crate) const SEC_LIGHTS: u32 = 1 << 2;
pub(crate) const SEC_MESHES: u32 = 1 << 3;
pub(crate) const SEC_NODES: u32 = 1 << 4;
pub(crate) const SEC_INSTANCES: u32 = 1 << 5;
pub(crate) const SEC_TERRAIN: u32 = 1 << 6;
pub(crate) const SEC_ATMOSPHERE: u32 = 1 << 7;
pub(crate) const SEC_SKY_IBL: u32 = 1 << 8;
pub(crate) const SEC_ALL_MASK: u32 = 0x1ff;

/// Errors produced when writing or applying a scene-wire byte stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireError {
    /// The scene contains a layer this wire version does not serialize;
    /// refusing prevents silently dropping visual content.
    Unsupported(&'static str),
    /// The wire buffer ended before a field or payload completed.
    Truncated,
    /// Leading magic word did not match [`WIRE_MAGIC`].
    BadMagic(u32),
    /// Wire version word did not match [`WIRE_VERSION`].
    UnsupportedVersion(u32),
    /// Unknown discriminant byte `tag` at byte offset `at`.
    BadTag {
        /// The unrecognised tag byte.
        tag: u8,
        /// Byte offset in the wire stream.
        at: usize,
    },
    /// Structural length or field invariant was violated.
    InvalidData(&'static str),
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            WireError::Unsupported(layer) => {
                write!(f, "scene wire format does not yet support layer `{layer}`")
            }
            WireError::Truncated => write!(f, "truncated scene wire buffer"),
            WireError::BadMagic(m) => write!(f, "invalid scene wire magic 0x{m:08x}"),
            WireError::UnsupportedVersion(v) => {
                write!(
                    f,
                    "unsupported scene wire version {v} (expected {WIRE_VERSION})"
                )
            }
            WireError::BadTag { tag, at } => {
                write!(f, "unknown scene wire tag {tag} at byte {at}")
            }
            WireError::InvalidData(msg) => write!(f, "invalid scene wire data: {msg}"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for WireError {}

/// Camera parameters transmitted over the scene wire so the host module
/// computes view-projection matrices for the actual viewport aspect ratio.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WireCamera {
    /// Perspective orbit camera around a target point.
    Orbit(OrbitCamera),
    /// Perspective first-person walking camera.
    FirstPerson(FirstPersonCamera),
}

impl Default for WireCamera {
    fn default() -> WireCamera {
        WireCamera::Orbit(OrbitCamera::default())
    }
}

impl From<OrbitCamera> for WireCamera {
    fn from(c: OrbitCamera) -> WireCamera {
        WireCamera::Orbit(c)
    }
}

impl From<FirstPersonCamera> for WireCamera {
    fn from(c: FirstPersonCamera) -> WireCamera {
        WireCamera::FirstPerson(c)
    }
}

impl Camera for WireCamera {
    fn eye(&self) -> Vec3 {
        match self {
            WireCamera::Orbit(c) => c.eye(),
            WireCamera::FirstPerson(c) => c.eye(),
        }
    }

    fn view_projection(&self, aspect: f64) -> Mat4 {
        match self {
            WireCamera::Orbit(c) => c.view_projection(aspect),
            WireCamera::FirstPerson(c) => c.view_projection(aspect),
        }
    }

    fn fov_y(&self) -> f64 {
        match self {
            WireCamera::Orbit(c) => c.fov_y,
            WireCamera::FirstPerson(c) => c.fov_y,
        }
    }
}
