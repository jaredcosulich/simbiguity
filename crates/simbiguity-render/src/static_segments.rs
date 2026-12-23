//! Reusable static geometry segments and GPU frustum-culling helpers.
//!
//! When [`StaticSegments::gpu_driven`] is enabled on a [`crate::FrameBuf`],
//! static opaque draws (main view, shadow cascades/cube faces, and House portal
//! cells) are encoded into a reusable scratch [`CommandBuffer`], hashed with
//! FNV-1a, and emitted as either `BeginSegment .. EndSegment` (first time or on
//! any draw-level change) or a compact `ReplaySegment` (cache hit).
//!
//! When [`StaticSegments::gpu_driven`] is `false` (the default), encoders emit
//! the exact legacy command stream bit-for-bit.

use alloc::vec::Vec;

use simbiguity_math::{Mat4, Vec3};

use crate::commands::CommandBuffer;
use crate::frame::CachedMeshBounds;
use crate::pick::Aabb;
use crate::scene::{NodeId, Scene};

/// Segment ID for the main opaque pass when not partitioned by portal cells.
pub const MAIN_OPAQUE_SEGMENT_ID: u32 = 0;

/// Base segment ID for flat shadow-map array layers/cascades (`16 + slot * 4 + cascade`).
pub const FLAT_SHADOW_SEGMENT_BASE: u32 = 16;

/// Base segment ID for point-light shadow cube faces (`32 + slot * 6 + face`).
pub const POINT_SHADOW_SEGMENT_BASE: u32 = 32;

/// Base segment ID for portal-cell segments in a [`crate::Level`] (`1000 + cell_idx`).
pub const CELL_SEGMENT_BASE: u32 = 1000;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x1000_0000_01b3;
const DYNAMIC_MESH_KEY_BIT: u32 = 1 << 31;

/// Computes the 64-bit FNV-1a content hash of a slice of encoded command words.
#[inline(never)]
pub fn hash_segment_words(words: &[u32]) -> u64 {
    let mut h = FNV_OFFSET;
    for &w in words {
        h = (h ^ u64::from(w)).wrapping_mul(FNV_PRIME);
    }
    h = (h ^ (words.len() as u64)).wrapping_mul(FNV_PRIME);
    h
}

/// Extracts six normalized inward-facing frustum planes `[nx, ny, nz, d]` in
/// `f32` from a world-to-clip matrix `vp` via Gribb–Hartmann extraction.
/// Degenerate planes are filled with `[0.0; 4]`, which conservatively passes
/// every AABB.
#[inline(never)]
pub fn frustum_planes_f32(vp: &Mat4) -> [[f32; 4]; 6] {
    normalize_planes_f32(&crate::frame::gribb_hartmann_planes(vp))
}

/// Normalizes six Gribb–Hartmann planes `[a, b, c, w]` (as returned by
/// `extract_shadow_planes`) into unit-normal `f32` planes `[nx, ny, nz, d]`
/// for [`crate::Command::CullSegment`].
#[inline(never)]
pub fn normalize_planes_f32(planes: &[[f64; 4]; 6]) -> [[f32; 4]; 6] {
    let mut out = [[0.0f32; 4]; 6];
    for (dst, &[a, b, c, w]) in out.iter_mut().zip(planes.iter()) {
        let len = simbiguity_math::float::sqrt(a * a + b * b + c * c);
        if len.is_finite() && len > 0.0 {
            let inv = 1.0 / len;
            *dst = [
                (a * inv) as f32,
                (b * inv) as f32,
                (c * inv) as f32,
                (w * inv) as f32,
            ];
        }
    }
    out
}

/// Returns `true` when node `id` is animated, interpolated, or uses a
/// dynamically updated mesh and should stay outside cached static segments.
/// Static props that merely opt out of lightmap UVs (`baked_lightmap == false`)
/// remain eligible; any transform edit still invalidates the segment hash.
pub(crate) fn is_dynamic_for_segments(scene: &Scene, id: NodeId) -> bool {
    let Some(n) = scene.nodes.get(id.0) else {
        return false;
    };
    #[cfg(feature = "skinning")]
    if n.bone_palette.is_some() {
        return true;
    }
    n.prev_transform.is_some()
        || n.step_transforms.is_some()
        || scene.dynamic_meshes.contains(&n.mesh)
}

/// Computes the camera-relative world-space AABB for `node_id` using
/// precomputed local `mesh_bounds` and floating `origin`.
#[inline(never)]
pub(crate) fn node_world_aabb(
    scene: &Scene,
    mesh_bounds: &[CachedMeshBounds],
    node_id: NodeId,
    mesh_idx: usize,
    origin: Vec3,
) -> Aabb {
    let Some(n) = scene.nodes.get(node_id.0) else {
        return Aabb::EMPTY;
    };
    let local = if let Some(mb) = mesh_bounds.get(mesh_idx) {
        mb.bounds
    } else if let Some(m) = scene.meshes.get(mesh_idx) {
        m.bounds()
    } else {
        return Aabb::EMPTY;
    };
    let model = if origin == Vec3::ZERO {
        n.transform
    } else {
        Mat4::translation(-origin) * n.transform
    };
    local.transformed(&model)
}

/// Persistent static-segment hash table and scratch encoder stored in
/// [`crate::FrameBuf`].
#[derive(Default, Debug, Clone)]
pub struct StaticSegments {
    /// Opt-in flag enabling GPU-driven static segments and frustum culling.
    pub gpu_driven: bool,
    /// Last encoded viewport `(width, height)` so resizes invalidate segments.
    viewport: (u32, u32),
    /// Cached `(key, val_lo, val_hi)` triples packed in a flat `Vec<u32>`:
    /// bit 31 clear = segment `(id, hash)`, bit 31 set = dynamic mesh `(id, version)`.
    entries: Vec<u32>,
    /// Reusable scratch command buffer for hashing segment words before emit.
    scratch: CommandBuffer,
}

#[inline(never)]
fn upsert_u32_u64(table: &mut Vec<u32>, id: u32, val: u64) -> bool {
    let lo = val as u32;
    let hi = (val >> 32) as u32;
    for chunk in table.chunks_exact_mut(3) {
        if chunk[0] == id {
            if chunk[1] == lo && chunk[2] == hi {
                return true;
            }
            chunk[1] = lo;
            chunk[2] = hi;
            return false;
        }
    }
    table.extend_from_slice(&[id, lo, hi]);
    false
}

impl StaticSegments {
    /// Creates a new `StaticSegments` tracker with `gpu_driven` disabled.
    pub fn new() -> StaticSegments {
        StaticSegments::default()
    }

    /// Returns `true` when GPU-driven static segments are enabled.
    pub fn is_enabled(&self) -> bool {
        self.gpu_driven
    }

    /// Enables or disables GPU-driven static segments, invalidating cached
    /// hashes whenever the mode changes.
    pub fn set_enabled(&mut self, enabled: bool) {
        if self.gpu_driven != enabled {
            self.gpu_driven = enabled;
            self.invalidate();
        }
    }

    /// Clears all cached segment hashes so every active segment re-emits
    /// `BeginSegment .. EndSegment` on the next frame.
    pub fn invalidate(&mut self) {
        self.entries.clear();
    }

    /// Returns `true` if dynamic mesh `mesh_id` at `version` has not yet been
    /// uploaded to the backend (recording `(mesh_id, version)` when returning `true`).
    #[cfg(feature = "shadow-cache")]
    pub(crate) fn should_upload_dynamic_mesh(&mut self, mesh_id: u32, version: u64) -> bool {
        !upsert_u32_u64(&mut self.entries, mesh_id | DYNAMIC_MESH_KEY_BIT, version)
    }

    /// Invalidates cached segments if the output viewport changed.
    pub(crate) fn sync_viewport(&mut self, width: u32, height: u32) {
        let vp = (width, height);
        if self.viewport != (0, 0) && self.viewport != vp {
            self.invalidate();
        }
        self.viewport = vp;
    }

    /// Returns the last emitted content hash for segment `id`, if cached.
    pub fn last_hash(&self, id: u32) -> Option<u64> {
        for chunk in self.entries.chunks_exact(3) {
            if chunk[0] == id {
                return Some(u64::from(chunk[1]) | (u64::from(chunk[2]) << 32));
            }
        }
        None
    }

    /// Number of currently cached segments.
    pub fn cached_count(&self) -> usize {
        self.entries
            .chunks_exact(3)
            .filter(|c| (c[0] & DYNAMIC_MESH_KEY_BIT) == 0)
            .count()
    }

    /// Clears and returns the internal scratch buffer for encoding one segment
    /// without generic closure monomorphization. Follow with [`Self::finish_scratch`].
    #[inline(never)]
    pub(crate) fn begin_scratch(&mut self) -> &mut CommandBuffer {
        self.scratch.clear();
        &mut self.scratch
    }

    /// Hashes the words written into the scratch buffer since [`Self::begin_scratch`]
    /// and emits either `ReplaySegment` (on hash match) or `BeginSegment .. body .. EndSegment`
    /// into `out`. Returns `true` if a `ReplaySegment` was emitted.
    #[inline(never)]
    pub(crate) fn finish_scratch(&mut self, id: u32, out: &mut CommandBuffer) -> bool {
        let body = &self.scratch.words()[2..];
        if body.is_empty() {
            return false;
        }
        let hash = hash_segment_words(body);
        if upsert_u32_u64(&mut self.entries, id, hash) {
            out.push_replay_segment(id, hash);
            return true;
        }
        out.push_begin_segment(id, hash);
        out.extend_from_words(body);
        out.push_end_segment();
        false
    }

    /// Records a segment into the internal scratch buffer via `encode_body`,
    /// hashes its command words, and appends either `ReplaySegment` (on hash
    /// match) or `BeginSegment .. body .. EndSegment` (on first emit or change)
    /// into `out`. Returns `true` if a `ReplaySegment` was emitted.
    pub fn record_or_replay(
        &mut self,
        id: u32,
        out: &mut CommandBuffer,
        encode_body: impl FnOnce(&mut CommandBuffer),
    ) -> bool {
        let scratch = self.begin_scratch();
        encode_body(scratch);
        self.finish_scratch(id, out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::OrbitCamera;
    use crate::commands::Command;
    use crate::frame::{encode_frame, FrameBuf};
    use crate::mesh::Mesh;
    use crate::pipeline::Tone;
    use crate::scene::{LodLevel, Material, TextureId};
    use simbiguity_math::Vec3;

    fn test_camera() -> OrbitCamera {
        OrbitCamera {
            target: Vec3::ZERO,
            distance: 6.0,
            yaw: 0.3,
            pitch: 0.2,
            ..OrbitCamera::default()
        }
    }

    fn test_scene() -> Scene {
        let mut s = Scene::new();
        s.post.tone = Tone::Filmic;
        s.ev100 = 8.0;
        let m0 = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let m1 = s.add_mesh(Mesh::cuboid(Vec3::new(0.5, 0.5, 0.5)));
        let mut mat = Material::pbr([0.8, 0.5, 0.3], 0.4, 0.0);
        mat.emissive = 12.0;
        let n0 = s.add_node(m0, Mat4::translation(Vec3::new(-1.0, 0.0, 0.0)), mat);
        s.node_mut(n0).lod.push(LodLevel {
            mesh: m1,
            below_pixels: 30.0,
        });
        let dyn_node = s.add_node(
            m0,
            Mat4::translation(Vec3::new(1.5, 0.0, 0.0)),
            Material::pbr([0.3, 0.6, 0.9], 0.5, 0.0),
        );
        s.node_mut(dyn_node).prev_transform = Some(Mat4::IDENTITY);
        s
    }

    /// Hashing, frustum plane extraction/normalization, and `StaticSegments`
    /// cache lifecycle (`set_enabled`, `invalidate`, `sync_viewport`,
    /// `record_or_replay`) behave deterministically.
    #[test]
    fn static_segments_hash_planes_and_cache_lifecycle() {
        assert_ne!(
            hash_segment_words(&[1, 2, 3]),
            hash_segment_words(&[1, 2, 4])
        );
        assert_ne!(hash_segment_words(&[1, 2]), hash_segment_words(&[1, 2, 0]));

        let cam = test_camera();
        let vp = cam.view_projection(16.0 / 9.0);
        let planes = frustum_planes_f32(&vp);
        for p in &planes {
            let len = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
            assert!(
                (len - 1.0).abs() < 1e-4,
                "expected unit plane normal, got {len}"
            );
        }

        let norm = normalize_planes_f32(&[
            [3.0, 4.0, 0.0, 10.0],
            [0.0, 0.0, 0.0, 5.0],
            [0.0, 2.0, 0.0, 4.0],
            [0.0, -2.0, 0.0, 4.0],
            [0.0, 0.0, 5.0, 10.0],
            [0.0, 0.0, -5.0, 10.0],
        ]);
        assert!((norm[0][0] - 0.6).abs() < 1e-5);
        assert!((norm[0][1] - 0.8).abs() < 1e-5);
        assert!((norm[0][3] - 2.0).abs() < 1e-5);
        assert_eq!(norm[1], [0.0; 4]);

        let mut segs = StaticSegments::new();
        assert!(!segs.is_enabled());
        assert_eq!(segs.cached_count(), 0);
        segs.set_enabled(true);
        assert!(segs.is_enabled());

        let mut out = CommandBuffer::new();
        assert!(!segs.record_or_replay(0, &mut out, |b| b.push_op2(8, 36, 0)));
        assert_eq!(segs.cached_count(), 1);
        let first_hash = segs.last_hash(0).expect("segment 0 must be cached");

        out.clear();
        assert!(segs.record_or_replay(0, &mut out, |b| b.push_op2(8, 36, 0)));
        let decoded = CommandBuffer::decode(out.words()).unwrap();
        assert_eq!(
            decoded,
            alloc::vec![Command::ReplaySegment {
                id: 0,
                hash: first_hash
            }]
        );

        segs.sync_viewport(640, 400);
        assert_eq!(segs.cached_count(), 1);
        segs.sync_viewport(800, 600);
        assert_eq!(segs.cached_count(), 0);
    }

    /// Required acceptance test (`gpu_driven_off_stream_is_bit_identical`,
    /// tolerance 0): when `gpu_driven` is off, `encode_frame` emits zero segment
    /// or cull opcodes and is bit-identical across runs.
    #[test]
    fn gpu_driven_off_stream_is_bit_identical() {
        let scene = test_scene();
        let cam = test_camera();
        let mut buf_a = FrameBuf::new();
        let mut buf_b = FrameBuf::new();
        buf_b.set_gpu_driven(true);
        buf_b.set_gpu_driven(false);
        assert!(!buf_a.is_gpu_driven());
        assert!(!buf_b.is_gpu_driven());

        let mut out_a = CommandBuffer::new();
        let mut out_b = CommandBuffer::new();
        encode_frame(&scene, &cam, 320, 200, &mut buf_a, &mut out_a);
        encode_frame(&scene, &cam, 320, 200, &mut buf_b, &mut out_b);
        assert_eq!(out_a.words(), out_b.words());
        let cmds = CommandBuffer::decode(out_a.words()).unwrap();
        assert!(
            !cmds.iter().any(|c| matches!(
                c,
                Command::BeginSegment { .. }
                    | Command::EndSegment
                    | Command::ReplaySegment { .. }
                    | Command::CullSegment { .. }
                    | Command::DrawBounds { .. }
            )),
            "gpu_driven=false must never emit segment or cull opcodes"
        );
    }

    /// Required acceptance test (`segment_rerecords_when_draw_words_change`,
    /// tolerance 0): changing model matrix, texture, LOD, or emissive each
    /// forces exactly one re-record, whereas auto-exposure (`ev100`) and
    /// TAA-jittered camera `view_proj` updates stay in the prelude and replay
    /// without re-recording.
    #[test]
    fn segment_rerecords_when_draw_words_change() {
        let mut scene = test_scene();
        scene.post.taa = true;
        let mut cam = test_camera();
        let mut buf = FrameBuf::new();
        buf.set_gpu_driven(true);
        let mut out = CommandBuffer::new();

        let count_main_begins = |words: &[u32]| {
            CommandBuffer::decode(words)
                .unwrap()
                .iter()
                .filter(|c| matches!(c, Command::BeginSegment { id: 0, .. }))
                .count()
        };
        let count_main_replays = |words: &[u32]| {
            CommandBuffer::decode(words)
                .unwrap()
                .iter()
                .filter(|c| matches!(c, Command::ReplaySegment { id: 0, .. }))
                .count()
        };

        // Frame 1: initial record.
        encode_frame(&scene, &cam, 320, 200, &mut buf, &mut out);
        assert_eq!(count_main_begins(out.words()), 1);
        assert_eq!(count_main_replays(out.words()), 0);
        // Verify prelude carries ViewProj and segment body carries DrawBounds + negative unexposed emissive.
        let f1_cmds = CommandBuffer::decode(out.words()).unwrap();
        let begin_pos = f1_cmds
            .iter()
            .position(|c| matches!(c, Command::BeginSegment { id: 0, .. }))
            .unwrap();
        assert!(f1_cmds[..begin_pos]
            .iter()
            .any(|c| matches!(c, Command::SetUniformMat4(crate::Uniform::ViewProj, _))));
        assert!(f1_cmds[begin_pos..]
            .iter()
            .any(|c| matches!(c, Command::DrawBounds { .. })));

        // Frame 2: TAA jitter + camera turn + auto-exposure ev100 change MUST replay (0 re-records).
        scene.ev100 = 10.5;
        cam.yaw += 0.15;
        encode_frame(&scene, &cam, 320, 200, &mut buf, &mut out);
        assert_eq!(count_main_begins(out.words()), 0);
        assert_eq!(count_main_replays(out.words()), 1);
        // Prelude carries updated TAA-jittered ViewProj on the replay frame.
        let f2_cmds = CommandBuffer::decode(out.words()).unwrap();
        let replay_pos = f2_cmds
            .iter()
            .position(|c| matches!(c, Command::ReplaySegment { id: 0, .. }))
            .unwrap();
        assert!(f2_cmds[..replay_pos]
            .iter()
            .any(|c| matches!(c, Command::SetUniformMat4(crate::Uniform::ViewProj, _))));

        // 1. Model matrix change -> exactly 1 re-record, then replays.
        scene.node_mut(NodeId(0)).transform = Mat4::translation(Vec3::new(-1.25, 0.0, 0.0));
        encode_frame(&scene, &cam, 320, 200, &mut buf, &mut out);
        assert_eq!(count_main_begins(out.words()), 1);
        encode_frame(&scene, &cam, 320, 200, &mut buf, &mut out);
        assert_eq!(count_main_replays(out.words()), 1);

        // 2. Texture change -> exactly 1 re-record, then replays.
        scene.node_mut(NodeId(0)).material.maps.albedo = Some(TextureId(3));
        encode_frame(&scene, &cam, 320, 200, &mut buf, &mut out);
        assert_eq!(count_main_begins(out.words()), 1);
        encode_frame(&scene, &cam, 320, 200, &mut buf, &mut out);
        assert_eq!(count_main_replays(out.words()), 1);

        // 3. Emissive change -> exactly 1 re-record, then replays.
        scene.node_mut(NodeId(0)).material.emissive = 24.0;
        encode_frame(&scene, &cam, 320, 200, &mut buf, &mut out);
        assert_eq!(count_main_begins(out.words()), 1);
        encode_frame(&scene, &cam, 320, 200, &mut buf, &mut out);
        assert_eq!(count_main_replays(out.words()), 1);

        // 4. Discrete LOD transition (move camera far away so primary switches from 0 -> 1) -> 1 re-record.
        cam.distance = 400.0;
        encode_frame(&scene, &cam, 320, 200, &mut buf, &mut out);
        assert_eq!(count_main_begins(out.words()), 1);
        encode_frame(&scene, &cam, 320, 200, &mut buf, &mut out);
        assert_eq!(count_main_replays(out.words()), 1);
    }

    /// `encode_frame_with_cells` matches `encode_frame_culled` bit-for-bit when
    /// `gpu_driven` is off, and records then replays per-cell static segments
    /// keyed by `CELL_SEGMENT_BASE + cell_idx` when `gpu_driven` is enabled.
    #[test]
    fn encode_frame_with_cells_partitions_and_replays_per_room() {
        use crate::frame::{encode_frame_culled, encode_frame_with_cells};
        use crate::portals::{Level, Visibility};

        let mut scene = Scene::new();
        scene.post.tone = Tone::Filmic;
        scene.ev100 = 8.0;
        let mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let n0 = scene.add_node(
            mesh,
            Mat4::translation(Vec3::new(-1.0, 0.0, 0.0)),
            Material::pbr([0.7, 0.5, 0.4], 0.5, 0.0),
        );
        let n1 = scene.add_node(
            mesh,
            Mat4::translation(Vec3::new(1.0, 0.0, 0.0)),
            Material::pbr([0.4, 0.6, 0.7], 0.5, 0.0),
        );
        let mut level = Level::new();
        let c0 = level.add_cell(Aabb {
            min: Vec3::new(-2.0, -1.0, -2.0),
            max: Vec3::new(0.0, 2.0, 2.0),
        });
        let c1 = level.add_cell(Aabb {
            min: Vec3::new(0.0, -1.0, -2.0),
            max: Vec3::new(2.0, 2.0, 2.0),
        });
        level.place(c0, n0);
        level.place(c1, n1);
        let vis = Visibility {
            cells: alloc::vec![true, true],
            visits: alloc::vec![],
            nodes: alloc::vec![true, true],
            lights: alloc::vec![],
            outside: false,
            outside_frustums: alloc::vec![],
        };
        let cam = test_camera();

        // gpu_driven=false must match encode_frame_culled word-for-word.
        let mut buf_culled = FrameBuf::new();
        let mut buf_cells = FrameBuf::new();
        let mut out_culled = CommandBuffer::new();
        let mut out_cells = CommandBuffer::new();
        encode_frame_culled(
            &scene,
            &cam,
            320,
            200,
            &vis,
            &mut buf_culled,
            &mut out_culled,
        );
        encode_frame_with_cells(
            &scene,
            &cam,
            320,
            200,
            &level,
            &vis,
            &mut buf_cells,
            &mut out_cells,
        );
        assert_eq!(out_culled.words(), out_cells.words());

        // gpu_driven=true records one segment per visible cell, then replays both.
        buf_cells.set_gpu_driven(true);
        encode_frame_with_cells(
            &scene,
            &cam,
            320,
            200,
            &level,
            &vis,
            &mut buf_cells,
            &mut out_cells,
        );
        let f1 = CommandBuffer::decode(out_cells.words()).unwrap();
        let begins: Vec<u32> = f1
            .iter()
            .filter_map(|c| match *c {
                Command::BeginSegment { id, .. } => Some(id),
                _ => None,
            })
            .collect();
        assert_eq!(
            begins,
            alloc::vec![CELL_SEGMENT_BASE, CELL_SEGMENT_BASE + 1]
        );

        encode_frame_with_cells(
            &scene,
            &cam,
            320,
            200,
            &level,
            &vis,
            &mut buf_cells,
            &mut out_cells,
        );
        let f2 = CommandBuffer::decode(out_cells.words()).unwrap();
        let replays: Vec<u32> = f2
            .iter()
            .filter_map(|c| match *c {
                Command::ReplaySegment { id, .. } => Some(id),
                _ => None,
            })
            .collect();
        assert_eq!(
            replays,
            alloc::vec![CELL_SEGMENT_BASE, CELL_SEGMENT_BASE + 1]
        );
    }
}
