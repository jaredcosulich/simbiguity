//! Stateful persistent GPU ray-tracing scene backing live WebGPU ReSTIR GI.
//!
//! Builds the initial `WGPT` triangle BVH once, then performs `O(N)` in-place
//! BVH refits emitting compact `WGRF` delta packets whenever animated geometry
//! or lights move, falling back automatically to a full `WGPT` rebuild on
//! topology changes.

use alloc::vec::Vec;

use crate::scene::Scene;
use crate::trace::gpu_pack::{pack_trace_scene_only, pack_trace_scene_refit_dirty};
use crate::trace::scene::{SpectralMode, TraceScene};

/// Persistent GPU ray-tracing scene backing live WebGPU ReSTIR GI: builds the
/// initial `WGPT` triangle BVH once, then performs `O(N)` in-place BVH refits
/// emitting compact `WGRF` delta packets whenever animated geometry or lights
/// move, falling back automatically to a full `WGPT` rebuild on topology change.
#[derive(Debug, Clone)]
pub struct LiveGpuScene {
    trace: TraceScene,
    refit_count: u64,
    rebuild_count: u64,
}

impl LiveGpuScene {
    /// Builds the initial triangle BVH from `scene`.
    #[inline(never)]
    pub fn from_scene(scene: &Scene) -> Self {
        Self::from_scene_spectral(scene, SpectralMode::Rgb)
    }

    /// Builds the initial triangle BVH from `scene` with an explicit [`SpectralMode`].
    #[inline(never)]
    pub fn from_scene_spectral(scene: &Scene, spectral: SpectralMode) -> Self {
        let mut trace = TraceScene::from_scene(scene);
        trace.spectral = spectral;
        Self {
            trace,
            refit_count: 0,
            rebuild_count: 1,
        }
    }

    /// Serializes the full `WGPT` scene buffer for initial GPU upload.
    #[inline(never)]
    pub fn pack_full(&self) -> Vec<u8> {
        pack_trace_scene_only(&self.trace)
    }

    /// Synchronizes geometry and lights from `scene` and returns either a
    /// sparse run-encoded `WGRF` dirty-node refit packet or a full `WGPT`
    /// buffer if triangle topology changed.
    #[inline(never)]
    pub fn sync_scene(&mut self, scene: &Scene) -> Vec<u8> {
        if self.trace.refit_from_scene(scene) {
            self.refit_count += 1;
            let dirty_bvh = self.trace.last_dirty_bvh_nodes();
            let dirty_tris = self.trace.last_dirty_tri_slots();
            pack_trace_scene_refit_dirty(&self.trace, dirty_bvh, dirty_tris)
        } else {
            self.rebuild_count += 1;
            pack_trace_scene_only(&self.trace)
        }
    }

    /// Read-only access to the underlying [`TraceScene`].
    pub fn trace(&self) -> &TraceScene {
        &self.trace
    }

    /// Number of successful in-place BVH refits since creation.
    pub fn refit_count(&self) -> u64 {
        self.refit_count
    }

    /// Number of full BVH builds (including initial construction).
    pub fn rebuild_count(&self) -> u64 {
        self.rebuild_count
    }
}

#[cfg(test)]
mod tests {
    use simbiguity_math::{Mat4, Vec3};

    use super::*;
    use crate::mesh::Mesh;
    use crate::scene::{LightSource, Material, Scene};
    use crate::trace::gpu_pack::{
        WGPT_HEADER_BYTES, WGPT_MAGIC, WGPT_REFIT_MAGIC, WGPT_VERSION, WGRF_FLAG_SPARSE,
    };

    fn read_u32(buf: &[u8], off: usize) -> u32 {
        u32::from_le_bytes(buf[off..off + 4].try_into().unwrap())
    }

    fn test_room() -> Scene {
        let mut s = Scene::new();
        let cube = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        s.add_node(
            cube,
            Mat4::translation(Vec3::new(0.0, 0.5, 0.0)),
            Material::pbr([0.8, 0.8, 0.8], 0.8, 0.0),
        );
        s.add_node(
            cube,
            Mat4::translation(Vec3::new(2.0, 0.5, 0.0)),
            Material::pbr([0.7, 0.1, 0.1], 0.8, 0.0),
        );
        s.lights.push(LightSource::Point {
            position: Vec3::new(0.0, 2.5, 0.0),
            lumens: 1200.0,
            range: 0.0,
            color: [1.0, 0.95, 0.9],
        });
        s
    }

    /// LiveGpuScene emits WGPT on initial pack, compact 16-byte-aligned WGRF on
    /// motion/light refits, and falls back to WGPT when node visibility changes.
    #[test]
    fn live_gpu_scene_packs_full_refits_in_place_and_rebuilds_on_topology_change() {
        let mut s = test_room();
        let mut live = LiveGpuScene::from_scene(&s);
        assert_eq!(live.rebuild_count(), 1);
        assert_eq!(live.refit_count(), 0);
        assert!(!live.trace().triangles.is_empty());

        let full = live.pack_full();
        assert_eq!(read_u32(&full, 0), WGPT_MAGIC);
        assert_eq!(read_u32(&full, 4), WGPT_VERSION);

        // Move a node and light without changing topology -> WGRF refit.
        s.nodes[1].transform = Mat4::translation(Vec3::new(-2.0, 0.5, 0.0));
        s.lights[0] = LightSource::Point {
            position: Vec3::new(-1.0, 2.5, 0.0),
            lumens: 1200.0,
            range: 0.0,
            color: [1.0, 0.95, 0.9],
        };
        let refit = live.sync_scene(&s);
        assert_eq!(live.refit_count(), 1);
        assert_eq!(live.rebuild_count(), 1);
        assert_eq!(read_u32(&refit, 0), WGPT_REFIT_MAGIC);
        assert_eq!(read_u32(&refit, 4), WGPT_VERSION);
        assert_eq!(read_u32(&refit, 72) as usize, refit.len());
        assert!(refit.len() >= WGPT_HEADER_BYTES);
        assert!(
            refit.len() < full.len(),
            "WGRF ({}) should be smaller than WGPT ({})",
            refit.len(),
            full.len()
        );
        for word_idx in [10, 11, 13, 14, 18] {
            assert_eq!(read_u32(&refit, word_idx * 4) % 16, 0);
        }

        // Toggle visibility -> topology change forces full WGPT rebuild.
        s.nodes[1].visible = false;
        let rebuilt = live.sync_scene(&s);
        assert_eq!(live.rebuild_count(), 2);
        assert_eq!(live.refit_count(), 1);
        assert_eq!(read_u32(&rebuilt, 0), WGPT_MAGIC);
    }

    /// `LiveGpuScene::sync_scene` emits minimal sparse `WGRF` packets proportional
    /// to the number of moving nodes (empty runs when static, small runs for one
    /// moving cube, larger runs when multiple cubes move).
    #[test]
    fn live_gpu_scene_emits_sparse_wgrf_scaled_by_dirty_nodes() {
        let mut s = test_room();
        let cube = s.nodes[0].mesh;
        s.add_node(
            cube,
            Mat4::translation(Vec3::new(6.0, 0.5, 0.0)),
            Material::pbr([0.2, 0.2, 0.8], 0.8, 0.0),
        );
        let mut live = LiveGpuScene::from_scene(&s);

        // Static sync -> 0 dirty BVH / triangle runs.
        let static_pkt = live.sync_scene(&s);
        assert_eq!(read_u32(&static_pkt, 0), WGPT_REFIT_MAGIC);
        assert_eq!(read_u32(&static_pkt, 76), WGRF_FLAG_SPARSE);
        assert_eq!(read_u32(&static_pkt, 48), 0);
        assert_eq!(read_u32(&static_pkt, 60), 0);

        // Move 1 of 3 cubes -> small sparse WGRF.
        s.nodes[0].transform = Mat4::translation(Vec3::new(-1.0, 0.5, 0.0));
        let one_cube = live.sync_scene(&s);
        assert_eq!(read_u32(&one_cube, 0), WGPT_REFIT_MAGIC);
        assert_eq!(read_u32(&one_cube, 76), WGRF_FLAG_SPARSE);
        let one_dirty_tris = read_u32(&one_cube, 60);
        assert!(one_dirty_tris > 0 && one_dirty_tris < s.nodes.len() as u32 * 12);

        // Move 2 of 3 cubes -> larger sparse WGRF.
        s.nodes[0].transform = Mat4::translation(Vec3::new(-2.0, 0.5, 0.0));
        s.nodes[1].transform = Mat4::translation(Vec3::new(3.0, 0.5, 0.0));
        let two_cubes = live.sync_scene(&s);
        assert_eq!(read_u32(&two_cubes, 0), WGPT_REFIT_MAGIC);
        assert_eq!(read_u32(&two_cubes, 76), WGRF_FLAG_SPARSE);
        assert!(read_u32(&two_cubes, 60) > one_dirty_tris);
        assert!(static_pkt.len() < one_cube.len());
        assert!(one_cube.len() < two_cubes.len());
    }
}
