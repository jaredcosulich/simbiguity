//! Per-mesh local AABB cache, dynamic vertex hashing, and frame shadow
//! orchestration helpers for [`crate::frame`].

use alloc::vec::Vec;

use simbiguity_math::Vec3;

use crate::commands::CommandBuffer;
use crate::pick::Aabb;
use crate::portals::Visibility;
#[cfg(feature = "shadow-cache")]
use crate::scene::MeshId;
use crate::scene::Scene;
use crate::shadow::CascadeView;
use crate::shadow_pass::Shadows;

use super::FrameBuf;

/// Fast 64-bit FNV-1a hash of a mesh's vertex floats (normalizing `-0.0` to
/// `0.0`), used to detect in-place deformations of [`Scene::dynamic_meshes`]
/// without assuming static frames changed.
#[cfg(feature = "shadow-cache")]
#[inline(never)]
pub(crate) fn hash_f32_slice(slice: &[f32]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &v in slice {
        let bits = if v == 0.0 { 0u32 } else { v.to_bits() };
        h = (h ^ u64::from(bits)).wrapping_mul(0x1000_0000_01b3);
    }
    h
}

/// Cached local AABB and version fingerprint for one scene mesh, keyed on
/// buffer addresses, lengths, and vertex-update generation so static meshes
/// are not rescanned every frame while in-place dynamic edits invalidate
/// dependent shadow maps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CachedMeshBounds {
    pub(crate) ptr: usize,
    pub(crate) len: usize,
    #[cfg(feature = "shadow-cache")]
    pub(crate) idx_ptr: usize,
    #[cfg(feature = "shadow-cache")]
    pub(crate) idx_len: usize,
    #[cfg(feature = "shadow-cache")]
    pub(crate) scene_version: u32,
    #[cfg(feature = "shadow-cache")]
    pub(crate) vertex_hash: u64,
    #[cfg(feature = "shadow-cache")]
    pub(crate) version: u32,
    pub(crate) bounds: Aabb,
}

impl CachedMeshBounds {
    pub(crate) const EMPTY: CachedMeshBounds = CachedMeshBounds {
        ptr: 0,
        len: usize::MAX,
        #[cfg(feature = "shadow-cache")]
        idx_ptr: 0,
        #[cfg(feature = "shadow-cache")]
        idx_len: usize::MAX,
        #[cfg(feature = "shadow-cache")]
        scene_version: 0,
        #[cfg(feature = "shadow-cache")]
        vertex_hash: 0,
        #[cfg(feature = "shadow-cache")]
        version: 0,
        bounds: Aabb::EMPTY,
    };

    #[cfg(feature = "shadow-cache")]
    pub(crate) fn matches(self, mesh: &crate::mesh::Mesh, scene_version: u32) -> bool {
        self.ptr == mesh.vertices.as_ptr() as usize
            && self.len == mesh.vertices.len()
            && self.idx_ptr == mesh.indices.as_ptr() as usize
            && self.idx_len == mesh.indices.len()
            && self.scene_version == scene_version
    }

    #[cfg(not(feature = "shadow-cache"))]
    pub(crate) fn matches(self, mesh: &crate::mesh::Mesh) -> bool {
        self.ptr == mesh.vertices.as_ptr() as usize && self.len == mesh.vertices.len()
    }

    #[cfg(feature = "shadow-cache")]
    pub(crate) fn from_mesh(
        mesh: &crate::mesh::Mesh,
        scene_version: u32,
        version: u32,
    ) -> CachedMeshBounds {
        CachedMeshBounds {
            ptr: mesh.vertices.as_ptr() as usize,
            len: mesh.vertices.len(),
            idx_ptr: mesh.indices.as_ptr() as usize,
            idx_len: mesh.indices.len(),
            scene_version,
            vertex_hash: 0,
            version,
            bounds: mesh.bounds(),
        }
    }

    #[cfg(not(feature = "shadow-cache"))]
    pub(crate) fn from_mesh(mesh: &crate::mesh::Mesh) -> CachedMeshBounds {
        CachedMeshBounds {
            ptr: mesh.vertices.as_ptr() as usize,
            len: mesh.vertices.len(),
            bounds: mesh.bounds(),
        }
    }
}

/// Updates the cached per-mesh local AABBs for `scene`, recomputing only
/// meshes that were added, reallocated, resized, version-bumped, or whose
/// dynamic vertices actually changed.
#[cfg(feature = "shadow-cache")]
#[inline(never)]
pub(crate) fn refresh_mesh_bounds(mesh_bounds: &mut Vec<CachedMeshBounds>, scene: &Scene) {
    mesh_bounds.resize(scene.meshes.len(), CachedMeshBounds::EMPTY);
    for (i, (slot, m)) in mesh_bounds.iter_mut().zip(scene.meshes.iter()).enumerate() {
        let id = MeshId(i as u32);
        let sv = scene.mesh_version(id) as u32;
        if !slot.matches(m, sv) {
            let next_ver = slot.version.wrapping_add(1).max(1);
            let mut entry = CachedMeshBounds::from_mesh(m, sv, next_ver);
            if scene.dynamic_meshes.contains(&id) {
                entry.vertex_hash = hash_f32_slice(&m.vertices);
            }
            *slot = entry;
        }
    }
    for &id in &scene.dynamic_meshes {
        let idx = id.0 as usize;
        if let (Some(m), Some(slot)) = (scene.meshes.get(idx), mesh_bounds.get_mut(idx)) {
            let vhash = hash_f32_slice(&m.vertices);
            if slot.vertex_hash != vhash {
                let next_ver = slot.version.wrapping_add(1).max(1);
                let mut entry =
                    CachedMeshBounds::from_mesh(m, scene.mesh_version(id) as u32, next_ver);
                entry.vertex_hash = vhash;
                *slot = entry;
            }
        }
    }
}

/// Updates the cached per-mesh local AABBs for `scene`, recomputing only
/// meshes that were added, reallocated, resized, or marked dynamic.
#[cfg(not(feature = "shadow-cache"))]
pub(crate) fn refresh_mesh_bounds(mesh_bounds: &mut Vec<CachedMeshBounds>, scene: &Scene) {
    mesh_bounds.resize(scene.meshes.len(), CachedMeshBounds::EMPTY);
    for (slot, m) in mesh_bounds.iter_mut().zip(scene.meshes.iter()) {
        if !slot.matches(m) {
            *slot = CachedMeshBounds::from_mesh(m);
        }
    }
    for id in &scene.dynamic_meshes {
        let idx = id.0 as usize;
        if let (Some(m), Some(slot)) = (scene.meshes.get(idx), mesh_bounds.get_mut(idx)) {
            *slot = CachedMeshBounds::from_mesh(m);
        }
    }
}

/// Plans and encodes all shadow passes for one frame using `buf`'s cached mesh
/// bounds and cross-frame shadow-map cache.
#[inline(always)]
pub(crate) fn encode_frame_shadows(
    scene: &Scene,
    eye: Vec3,
    cascade_view: &CascadeView,
    viewport: (u32, u32),
    visible: Option<&Visibility>,
    buf: &mut FrameBuf,
    out: &mut CommandBuffer,
) -> Shadows {
    let shadows = if scene.shadows.len() > crate::MAX_SHADOWS || visible.is_some() {
        Shadows::plan_ranked_with_bounds_and_camera(
            scene,
            &buf.opaque,
            eye,
            visible.map(|v| v.lights.as_slice()),
            &crate::shadow_pass::ShadowBudget::default(),
            &buf.mesh_bounds,
            Some(cascade_view),
        )
    } else {
        Shadows::plan_with_bounds_and_camera(
            scene,
            &buf.opaque,
            &buf.mesh_bounds,
            Some(cascade_view),
        )
    };
    #[cfg(feature = "shadow-cache")]
    {
        let cache = if buf.shadow_cache.is_enabled() {
            Some(&mut buf.shadow_cache)
        } else {
            None
        };
        #[cfg(feature = "gpu-driven")]
        let segs = if buf.static_segments.is_enabled() {
            Some(&mut buf.static_segments)
        } else {
            None
        };
        shadows.encode_with_bounds_and_cache(
            scene,
            &buf.opaque,
            &buf.mesh_bounds,
            viewport,
            cache,
            #[cfg(feature = "gpu-driven")]
            segs,
            out,
        );
    }
    #[cfg(not(feature = "shadow-cache"))]
    {
        let _ = viewport;
        shadows.encode(scene, &buf.opaque, out);
    }
    shadows
}
