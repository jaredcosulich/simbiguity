//! Monotonic global and per-resource revision counters for selective GPU
//! mesh and texture uploads.

use std::vec;
use std::vec::Vec;

use simbiguity_render::{MeshId, TextureId};

/// Tracks global, per-mesh, and per-texture revision counters so browser
/// renderers upload only the buffers whose contents actually changed.
#[derive(Debug, Clone)]
pub(crate) struct ResourceVersions {
    global: u32,
    meshes: Vec<u32>,
    textures: Vec<u32>,
}

impl ResourceVersions {
    /// Creates an empty version table starting at global version `1`.
    pub(crate) fn new() -> Self {
        Self {
            global: 1,
            meshes: Vec::new(),
            textures: Vec::new(),
        }
    }

    /// Initializes per-mesh and per-texture slots to version `1`.
    pub(crate) fn init(&mut self, mesh_count: usize, texture_count: usize) {
        self.meshes = vec![1; mesh_count];
        self.textures = vec![1; texture_count];
    }

    fn bump_slot(slot: &mut u32) {
        *slot = slot.wrapping_add(1).max(1);
    }

    /// Advances the global revision counter, skipping `0` on wraparound.
    pub(crate) fn bump_global(&mut self) {
        Self::bump_slot(&mut self.global);
    }

    /// Advances the revision counter for `id` if it is in bounds.
    pub(crate) fn bump_mesh(&mut self, id: MeshId) {
        if let Some(slot) = self.meshes.get_mut(id.0 as usize) {
            Self::bump_slot(slot);
        }
    }

    /// Advances the revision counter for `id` if it is in bounds.
    pub(crate) fn bump_texture(&mut self, id: TextureId) {
        if let Some(slot) = self.textures.get_mut(id.0 as usize) {
            Self::bump_slot(slot);
        }
    }

    /// Global revision counter.
    pub(crate) fn global(&self) -> u32 {
        self.global
    }

    /// Per-mesh revision counter (`0` if `id` is out of range).
    pub(crate) fn mesh(&self, id: u32) -> u32 {
        self.meshes.get(id as usize).copied().unwrap_or(0)
    }

    /// Per-texture revision counter (`0` if `id` is out of range).
    pub(crate) fn texture(&self, id: u32) -> u32 {
        self.textures.get(id as usize).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ResourceVersions::init` seeds every mesh and texture slot at `1` while
    /// out-of-range queries return `0`.
    #[test]
    fn resource_versions_initializes_slots_and_guards_bounds() {
        let mut rv = ResourceVersions::new();
        assert_eq!(rv.global(), 1);
        assert_eq!(rv.mesh(0), 0);
        assert_eq!(rv.texture(0), 0);

        rv.init(4, 3);
        assert_eq!(rv.mesh(0), 1);
        assert_eq!(rv.mesh(3), 1);
        assert_eq!(rv.mesh(4), 0);
        assert_eq!(rv.texture(2), 1);
        assert_eq!(rv.texture(3), 0);
    }

    /// Bumping one mesh or texture advances only that slot and leaves sibling
    /// resources untouched.
    #[test]
    fn resource_versions_bumps_only_targeted_ids() {
        let mut rv = ResourceVersions::new();
        rv.init(3, 2);

        rv.bump_mesh(MeshId(1));
        rv.bump_texture(TextureId(0));
        rv.bump_global();

        assert_eq!(rv.global(), 2);
        assert_eq!(rv.mesh(0), 1);
        assert_eq!(rv.mesh(1), 2);
        assert_eq!(rv.mesh(2), 1);
        assert_eq!(rv.texture(0), 2);
        assert_eq!(rv.texture(1), 1);
    }

    /// Bumping out-of-range mesh or texture ids is a safe no-op that leaves
    /// valid slots unchanged.
    #[test]
    fn resource_versions_ignores_out_of_range_bumps() {
        let mut rv = ResourceVersions::new();
        rv.init(2, 1);

        rv.bump_mesh(MeshId(99));
        rv.bump_texture(TextureId(42));
        assert_eq!(rv.global(), 1);
        assert_eq!(rv.mesh(0), 1);
        assert_eq!(rv.mesh(1), 1);
        assert_eq!(rv.texture(0), 1);
    }

    /// Counter wraparound from `u32::MAX` skips `0` so valid resource revisions
    /// can never collide with the invalid-id sentinel `0`.
    #[test]
    fn resource_versions_wraparound_never_hits_zero() {
        let mut slot = u32::MAX;
        ResourceVersions::bump_slot(&mut slot);
        assert_eq!(slot, 1);
    }
}
