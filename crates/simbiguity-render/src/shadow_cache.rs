//! Cross-frame shadow-map caching and per-view frustum culling for
//! [`crate::shadow_pass`].
//!
//! Each shadow view (cube face, flat spot/rect layer, or cascaded sun atlas
//! layer) is fingerprinted from its light parameters, view-projection matrix,
//! and frustum-visible shadow casters. Unchanged views skip target creation,
//! clearing, and depth draws while remaining bound for PBR sampling.

use simbiguity_math::Mat4;

use crate::commands::{Blend, CommandBuffer, Program, TargetFormat, Uniform};
use crate::frame::{hash_f32_slice, CachedMeshBounds};
use crate::pick::Aabb;
use crate::scene::{LightSource, Node, NodeId, Scene};
use crate::shadow::{self, MapKind, ShadowMap, MAX_SHADOWS};
#[cfg(feature = "instanced-shadows")]
use crate::shadow_instances::{draw_instanced_casters, fingerprint_instanced_casters};
use crate::shadow_pass::{
    bind_alpha_cutout_shadow, casts_shadow_for, clear_shadow_view, exclude_transmissive_for_sun,
    f32x4, Shadows,
};
#[cfg(feature = "gpu-driven")]
use crate::static_segments::{
    is_dynamic_for_segments, normalize_planes_f32, StaticSegments, FLAT_SHADOW_SEGMENT_BASE,
    POINT_SHADOW_SEGMENT_BASE,
};

/// Conservative world-space plane margin (metres) used when frustum-culling
/// shadow casters so `f64 → f32` matrix narrowing never drops a border triangle.
const SHADOW_CULL_EPSILON: f64 = 1e-4;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x1000_0000_01b3;

/// Per-slot and per-view shadow-map cache stored inside [`crate::FrameBuf`].
///
/// Tracks which GPU shadow render targets have been allocated and stores a
/// 64-bit fingerprint of the light state, projection matrices, and visible
/// shadow casters last rasterized into each flat array layer and each
/// point-light cube face. Unchanged views skip target creation, clearing, and
/// depth draws while remaining bound for sampling in the PBR pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShadowCache {
    enabled: bool,
    viewport: (u32, u32),
    array_size: u32,
    cube_size: [u32; MAX_SHADOWS],
    flat_layer_fp: [u64; MAX_SHADOWS],
    flat_valid: u8,
    cube_face_fp: [[u64; 6]; MAX_SHADOWS],
    cube_valid: [u8; MAX_SHADOWS],
}

impl Default for ShadowCache {
    fn default() -> ShadowCache {
        ShadowCache::new()
    }
}

impl ShadowCache {
    /// Creates an empty shadow-map cache with caching disabled by default so
    /// [`crate::FrameBuf::new`] preserves identical uncached command streams
    /// under Cargo feature unification. Call [`Self::enable`] or
    /// [`crate::FrameBuf::with_shadow_cache`] to opt in.
    pub fn new() -> ShadowCache {
        ShadowCache {
            enabled: false,
            viewport: (0, 0),
            array_size: 0,
            cube_size: [0; MAX_SHADOWS],
            flat_layer_fp: [0; MAX_SHADOWS],
            flat_valid: 0,
            cube_face_fp: [[0; 6]; MAX_SHADOWS],
            cube_valid: [0; MAX_SHADOWS],
        }
    }

    /// Enables per-view shadow-caster frustum culling and cross-frame
    /// shadow-map caching for [`crate::encode_frame`] calls using this cache.
    pub fn enable(&mut self) {
        self.enabled = true;
    }

    /// Returns `true` when cross-frame shadow-map caching is enabled on this
    /// [`crate::FrameBuf`].
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Invalidates every cached flat shadow layer and point-light cube face so
    /// the next frame re-creates targets and redraws every active shadow view.
    /// Call after lighting preset switches or when switching GPU executors.
    pub fn invalidate(&mut self) {
        self.array_size = 0;
        self.cube_size = [0; MAX_SHADOWS];
        self.flat_valid = 0;
        self.cube_valid = [0; MAX_SHADOWS];
    }

    fn flat_matches(&self, slot: usize, fp: u64) -> bool {
        (self.flat_valid & (1u8 << slot)) != 0 && self.flat_layer_fp[slot] == fp
    }

    fn set_flat(&mut self, slot: usize, fp: u64) {
        self.flat_layer_fp[slot] = fp;
        self.flat_valid |= 1u8 << slot;
    }

    fn face_matches(&self, slot: usize, face: usize, fp: u64) -> bool {
        (self.cube_valid[slot] & (1u8 << face)) != 0 && self.cube_face_fp[slot][face] == fp
    }

    fn set_face(&mut self, slot: usize, face: usize, fp: u64) {
        self.cube_face_fp[slot][face] = fp;
        self.cube_valid[slot] |= 1u8 << face;
    }
}

/// Shared read-only inputs for fingerprinting and drawing one frame's shadow views.
struct ShadowViewCtx<'a> {
    scene: &'a Scene,
    opaque: &'a [usize],
    mesh_bounds: &'a [CachedMeshBounds],
}

/// Mixes one `u64` word into an FNV-1a running hash.
#[inline(never)]
pub(crate) fn fnv_u64(hash: &mut u64, word: u64) {
    *hash = (*hash ^ word).wrapping_mul(FNV_PRIME);
}

/// Mixes a slice of `f64` values (normalizing `-0.0` to `0.0`) into an FNV-1a hash.
#[inline(never)]
pub(crate) fn fnv_f64s(hash: &mut u64, vals: &[f64]) {
    for &v in vals {
        let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
        *hash = (*hash ^ bits).wrapping_mul(FNV_PRIME);
    }
}

#[inline(never)]
fn fnv_f32s(hash: &mut u64, vals: &[f32]) {
    for &v in vals {
        let bits = if v == 0.0 { 0u32 } else { v.to_bits() };
        *hash = (*hash ^ u64::from(bits)).wrapping_mul(FNV_PRIME);
    }
}

#[inline(never)]
fn ensure_depth_started(started: &mut bool, out: &mut CommandBuffer) {
    if !*started {
        out.set_pass_state(1, 1, Blend::Off);
        out.push_op1(3, Program::Depth as u32);
        *started = true;
    }
}

/// Extracts six unnormalized inward-facing Gribb–Hartmann clip planes
/// `[a, b, c, w]` from `m` (`a·x + b·y + c·z + w >= 0` is inside).
pub(crate) fn extract_shadow_planes(m: &Mat4) -> [[f64; 4]; 6] {
    crate::frame::gribb_hartmann_planes(m)
}

/// Conservative AABB-vs-frustum test using unnormalized clip planes and an L1
/// margin so `f64 → f32` narrowing never clips a border triangle.
#[inline(never)]
pub(crate) fn planes_intersect_aabb(planes: &[[f64; 4]; 6], b: &Aabb) -> bool {
    if b.is_empty() {
        return false;
    }
    for &[a, bb, c, w] in planes {
        let px = if a >= 0.0 { b.max.x } else { b.min.x };
        let py = if bb >= 0.0 { b.max.y } else { b.min.y };
        let pz = if c >= 0.0 { b.max.z } else { b.min.z };
        let margin = SHADOW_CULL_EPSILON
            * (simbiguity_math::float::abs(a)
                + simbiguity_math::float::abs(bb)
                + simbiguity_math::float::abs(c));
        if a * px + bb * py + c * pz + w < -margin {
            return false;
        }
    }
    true
}

fn light_intensity(scene: &Scene, light_idx: usize) -> f64 {
    match scene
        .lights
        .get(light_idx)
        .map(LightSource::without_spectrum)
    {
        Some(LightSource::Sun { lux, .. } | LightSource::Projector { lux, .. }) => lux,
        Some(
            LightSource::Point { lumens, .. }
            | LightSource::Spot { lumens, .. }
            | LightSource::Area { lumens, .. },
        ) => lumens,
        #[cfg(feature = "spectral-shading")]
        Some(LightSource::Spectral { .. }) => 0.0,
        None => 0.0,
    }
}

fn caster_world_aabb(scene: &Scene, mesh_bounds: &[CachedMeshBounds], n: &Node) -> (Aabb, u64) {
    let idx = n.mesh.0 as usize;
    let Some(mesh) = scene.meshes.get(idx) else {
        return (Aabb::EMPTY, 0);
    };
    let (local, ver) = match mesh_bounds.get(idx) {
        Some(mb) => (mb.bounds, u64::from(mb.version)),
        None => {
            let mut v = scene.mesh_version(n.mesh);
            if scene.is_dynamic_mesh(n.mesh) {
                v ^= hash_f32_slice(&mesh.vertices);
            }
            (mesh.bounds(), v)
        }
    };
    (local.transformed(&n.transform), ver)
}

/// Computes the 64-bit fingerprint for one shadow view (cube face, spot/rect
/// map, or directional cascade) from the light parameters, view-projection
/// matrix, static caster topology/mesh versions, and every dynamic shadow
/// caster ([`Scene::is_dynamic_node`]) whose world AABB intersects `planes`.
#[inline(never)]
fn view_fingerprint(
    ctx: &ShadowViewCtx<'_>,
    light_idx: usize,
    map: &ShadowMap,
    vp: &Mat4,
    cascade_idx: usize,
    planes: &[[f64; 4]; 6],
) -> u64 {
    let mut h = FNV_OFFSET;
    fnv_u64(
        &mut h,
        ((map.kind as u32 as u64) << 40)
            | (u64::from(map.cascade_count) << 32)
            | u64::from(map.size),
    );
    fnv_f64s(&mut h, &map.light);
    fnv_f64s(&mut h, &[light_intensity(ctx.scene, light_idx)]);
    fnv_f64s(&mut h, &vp.m);
    let mut static_count = 0u64;
    let mut dynamic_count = 0u64;
    let exclude_transmissive = exclude_transmissive_for_sun(ctx.scene, map.light[3]);
    for &i in ctx.opaque {
        let n = &ctx.scene.nodes[i];
        if !casts_shadow_for(n, exclude_transmissive) {
            continue;
        }
        // Static casters only feed topology and mesh-version identity so
        // per-frame fingerprinting skips world-AABB transforms and transform
        // hashing for immovable geometry; dynamic casters are frustum-culled
        // and hashed in full.
        if !ctx.scene.is_dynamic_node(NodeId(i)) {
            let ver = ctx.mesh_bounds.get(n.mesh.0 as usize).map_or_else(
                || ctx.scene.mesh_version(n.mesh),
                |mb| u64::from(mb.version),
            );
            fnv_u64(&mut h, ((i as u64) << 32) | u64::from(n.mesh.0));
            fnv_u64(&mut h, ver);
            static_count += 1;
            continue;
        }
        let (aabb, ver) = caster_world_aabb(ctx.scene, ctx.mesh_bounds, n);
        if !planes_intersect_aabb(planes, &aabb) {
            continue;
        }
        let Some(mesh) = ctx.scene.meshes.get(n.mesh.0 as usize) else {
            continue;
        };
        fnv_u64(&mut h, ((i as u64) << 32) | u64::from(n.mesh.0));
        fnv_u64(&mut h, (mesh.indices.len() as u64) ^ ver);
        fnv_f64s(&mut h, &n.transform.m);
        #[cfg(feature = "skinning")]
        if let Some(pal) = n.bone_palette.and_then(|pid| ctx.scene.bone_palette(pid)) {
            fnv_u64(&mut h, pal.matrices.len() as u64);
            for m in &pal.matrices {
                fnv_f32s(&mut h, m);
            }
        }
        let cutoff = n.material.alpha_cutoff;
        if cutoff > 0.0 {
            let t = &n.material.maps;
            let tw = t.words();
            fnv_u64(&mut h, (u64::from(tw[0]) << 32) | u64::from(tw[1]));
            fnv_u64(&mut h, u64::from(tw[2]));
            fnv_f32s(
                &mut h,
                &[
                    cutoff,
                    t.uv_scale[0],
                    t.uv_scale[1],
                    t.uv_offset[0],
                    t.uv_offset[1],
                    t.normal_strength,
                ],
            );
        }
        dynamic_count += 1;
    }
    fnv_u64(&mut h, (static_count << 32) | dynamic_count);
    #[cfg(feature = "instanced-shadows")]
    if !ctx.scene.instance_sets.is_empty() {
        fingerprint_instanced_casters(ctx.scene, ctx.mesh_bounds, planes, cascade_idx, &mut h);
    }
    #[cfg(not(feature = "instanced-shadows"))]
    {
        let _ = cascade_idx;
    }
    h
}

#[inline(never)]
fn emit_shadow_caster(
    ctx: &ShadowViewCtx<'_>,
    node_idx: usize,
    planes: Option<&[[f64; 4]; 6]>,
    emit_bounds: bool,
    alpha_active: &mut bool,
    out: &mut CommandBuffer,
) {
    let n = &ctx.scene.nodes[node_idx];
    if planes.is_some() || emit_bounds {
        let (aabb, _) = caster_world_aabb(ctx.scene, ctx.mesh_bounds, n);
        if let Some(p) = planes {
            if !planes_intersect_aabb(p, &aabb) {
                return;
            }
        }
        #[cfg(feature = "gpu-driven")]
        if emit_bounds {
            out.push_draw_bounds(
                [aabb.min.x as f32, aabb.min.y as f32, aabb.min.z as f32],
                [aabb.max.x as f32, aabb.max.y as f32, aabb.max.z as f32],
            );
        }
        #[cfg(not(feature = "gpu-driven"))]
        let _ = emit_bounds;
    }
    bind_alpha_cutout_shadow(&n.material, alpha_active, out);
    let count = ctx.scene.meshes[n.mesh.0 as usize].indices.len() as u32;
    out.push_depth_draw(&n.transform.m, n.mesh.0, count);
}

#[cfg(feature = "gpu-driven")]
#[inline(never)]
fn emit_cull_planes(seg_id: u32, planes: &[[f64; 4]; 6], out: &mut CommandBuffer) {
    out.push_cull_segment(seg_id, &normalize_planes_f32(planes));
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn emit_shadow_casters(
    ctx: &ShadowViewCtx<'_>,
    planes: Option<&[[f64; 4]; 6]>,
    vp: &Mat4,
    shadow_light: [f64; 4],
    mode: u8,
    out: &mut CommandBuffer,
) {
    // mode: 0 = all casters, 1 = static casters with DrawBounds (no CPU cull), 2 = dynamic casters only.
    let mut alpha_active = false;
    #[cfg(feature = "skinning")]
    let mut has_skinned = false;
    let exclude_transmissive = exclude_transmissive_for_sun(ctx.scene, shadow_light[3]);
    for &i in ctx.opaque {
        let n = &ctx.scene.nodes[i];
        if !casts_shadow_for(n, exclude_transmissive) {
            continue;
        }
        #[cfg(feature = "skinning")]
        if n.bone_palette.is_some() {
            if mode != 1 {
                has_skinned = true;
            }
            continue;
        }
        #[cfg(feature = "gpu-driven")]
        if mode != 0 {
            let is_dyn = is_dynamic_for_segments(ctx.scene, NodeId(i));
            if (mode == 1) == is_dyn {
                continue;
            }
        }
        emit_shadow_caster(
            ctx,
            i,
            if mode == 1 { None } else { planes },
            mode == 1,
            &mut alpha_active,
            out,
        );
    }
    if alpha_active {
        out.push_vec4_zero(Uniform::Foliage);
    }
    #[cfg(not(feature = "skinning"))]
    let _ = (vp, shadow_light);
    #[cfg(feature = "skinning")]
    if has_skinned {
        out.push_op1(3, Program::DepthSkinned as u32);
        out.push_mat4_f64(Uniform::ViewProj, &vp.m);
        out.push_vec4(Uniform::ShadowLight, f32x4(shadow_light));
        out.push_vec4_zero(Uniform::Foliage);
        for &i in ctx.opaque {
            let n = &ctx.scene.nodes[i];
            if !casts_shadow_for(n, exclude_transmissive) {
                continue;
            }
            let Some(pal) = n
                .bone_palette
                .and_then(|pid| ctx.scene.bone_palette(pid))
                .filter(|p| !p.is_empty())
            else {
                continue;
            };
            if let Some(p) = planes {
                let (aabb, _) = caster_world_aabb(ctx.scene, ctx.mesh_bounds, n);
                if !planes_intersect_aabb(p, &aabb) {
                    continue;
                }
            }
            pal.encode(out);
            let count = ctx.scene.meshes[n.mesh.0 as usize].indices.len() as u32;
            out.push_depth_draw(&n.transform.m, n.mesh.0, count);
        }
        out.push_op1(3, Program::Depth as u32);
        out.push_vec4(Uniform::ShadowLight, f32x4(shadow_light));
    }
}

/// Binds a shadow camera matrix and draws every opaque shadow caster (culling
/// against `planes` when `Some`), enabling alpha-cutout discard in
/// `depth.frag` for foliage casters. When `seg` is `Some((segs, seg_id))`,
/// static casters are encoded into a reusable segment with per-draw bounds
/// (GPU-culled via an earlier `CullSegment`) and dynamic casters follow
/// CPU-culled against `planes`.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn draw_shadow_view_culled(
    ctx: &ShadowViewCtx<'_>,
    planes: Option<&[[f64; 4]; 6]>,
    vp: &Mat4,
    shadow_light: [f64; 4],
    #[cfg(feature = "gpu-driven")] seg: Option<(&mut StaticSegments, u32)>,
    out: &mut CommandBuffer,
) {
    out.push_mat4_f64(Uniform::ViewProj, &vp.m);
    #[cfg(feature = "gpu-driven")]
    if let Some((segs, seg_id)) = seg {
        let scratch = segs.begin_scratch();
        scratch.push_op1(3, Program::Depth as u32);
        let before = scratch.words().len();
        emit_shadow_casters(ctx, None, vp, shadow_light, 1, scratch);
        if scratch.words().len() > before {
            segs.finish_scratch(seg_id, out);
        }
        emit_shadow_casters(ctx, planes, vp, shadow_light, 2, out);
        return;
    }
    emit_shadow_casters(ctx, planes, vp, shadow_light, 0, out);
}

/// Encodes one point-light cube shadow slot, creating its cube target on first
/// use or resize and redrawing only cube faces whose fingerprint changed when
/// `cache` is `Some` (or every face unculled when `cache` is `None`).
#[allow(clippy::too_many_arguments)]
fn encode_cached_point_slot(
    ctx: &ShadowViewCtx<'_>,
    slot: usize,
    light_idx: usize,
    map: &ShadowMap,
    mut cache: Option<&mut ShadowCache>,
    #[cfg(feature = "gpu-driven")] mut static_segments: Option<&mut StaticSegments>,
    depth_started: &mut bool,
    out: &mut CommandBuffer,
) {
    let target = shadow::FIRST_TARGET + slot as u32;
    let needs_create = match cache.as_deref_mut() {
        Some(c) if c.cube_size[slot] == map.size => false,
        Some(c) => {
            c.cube_size[slot] = map.size;
            c.cube_valid[slot] = 0;
            true
        }
        None => true,
    };
    if needs_create {
        ensure_depth_started(depth_started, out);
        out.push_op4(
            15,
            target,
            map.size,
            map.size,
            TargetFormat::ShadowCube as u32,
        );
    }
    let gpu_driven = cfg!(feature = "gpu-driven") && {
        #[cfg(feature = "gpu-driven")]
        {
            static_segments.is_some()
        }
        #[cfg(not(feature = "gpu-driven"))]
        {
            false
        }
    };
    let mut shadow_light_sent = false;
    for face in 0..map.faces() {
        let mut fp = 0u64;
        let has_planes = cache.is_some() || gpu_driven;
        let face_planes = if has_planes {
            let planes = extract_shadow_planes(&map.view_proj[face]);
            if let Some(c) = cache.as_deref() {
                fp = view_fingerprint(ctx, light_idx, map, &map.view_proj[face], 0, &planes);
                if c.face_matches(slot, face, fp) {
                    continue;
                }
            }
            Some(planes)
        } else {
            None
        };
        ensure_depth_started(depth_started, out);
        if !shadow_light_sent {
            out.push_vec4(Uniform::ShadowLight, f32x4(map.light));
            shadow_light_sent = true;
        }
        #[cfg(feature = "gpu-driven")]
        let seg_id = POINT_SHADOW_SEGMENT_BASE + (slot as u32) * 6 + face as u32;
        #[cfg(feature = "gpu-driven")]
        if let (true, Some(planes)) = (gpu_driven, face_planes.as_ref()) {
            emit_cull_planes(seg_id, planes, out);
        }
        out.push_op2(19, target, face as u32);
        clear_shadow_view(map.size, out);
        draw_shadow_view_culled(
            ctx,
            face_planes.as_ref(),
            &map.view_proj[face],
            map.light,
            #[cfg(feature = "gpu-driven")]
            static_segments.as_deref_mut().map(|s| (s, seg_id)),
            out,
        );
        #[cfg(feature = "instanced-shadows")]
        draw_instanced_casters(ctx.scene, &map.view_proj[face], map.light, 0, out);
        if let Some(c) = cache.as_deref_mut() {
            c.set_face(slot, face, fp);
        }
    }
}

/// Encodes one flat (sun, spot, projector, or rect-area) shadow array layer,
/// skipping clearing and drawing when the combined cascade/layer fingerprint
/// matches `cache` (or drawing every caster unculled when `cache` is `None`).
#[allow(clippy::too_many_arguments)]
fn encode_cached_flat_slot(
    ctx: &ShadowViewCtx<'_>,
    slot: usize,
    light_idx: usize,
    map: &ShadowMap,
    cache: Option<&mut ShadowCache>,
    #[cfg(feature = "gpu-driven")] mut static_segments: Option<&mut StaticSegments>,
    depth_started: &mut bool,
    out: &mut CommandBuffer,
) {
    let is_cascaded = map.is_cascaded();
    let count = if is_cascaded {
        usize::from(map.cascade_count).min(3)
    } else {
        1
    };
    #[cfg(feature = "gpu-driven")]
    let gpu_driven = static_segments.is_some();
    #[cfg(not(feature = "gpu-driven"))]
    let gpu_driven = false;
    let mut planes_arr = [[[0.0; 4]; 6]; 3];
    let mut layer_fp = FNV_OFFSET;
    let culling = cache.is_some() || gpu_driven;
    if culling {
        for (ci, slot_p) in planes_arr.iter_mut().enumerate().take(count) {
            *slot_p = extract_shadow_planes(&map.view_proj[ci]);
            if cache.is_some() {
                let c_fp = view_fingerprint(ctx, light_idx, map, &map.view_proj[ci], ci, slot_p);
                fnv_u64(&mut layer_fp, c_fp);
            }
        }
        if let Some(c) = cache.as_deref() {
            if c.flat_matches(slot, layer_fp) {
                return;
            }
        }
    }
    ensure_depth_started(depth_started, out);
    out.push_vec4(Uniform::ShadowLight, f32x4(map.light));
    #[cfg(feature = "gpu-driven")]
    if gpu_driven {
        for (ci, slot_p) in planes_arr.iter().enumerate().take(count) {
            let seg_id = FLAT_SHADOW_SEGMENT_BASE + (slot as u32) * 4 + ci as u32;
            emit_cull_planes(seg_id, slot_p, out);
        }
    }
    out.push_op2(37, shadow::ARRAY_TARGET, slot as u32);
    clear_shadow_view(map.size, out);
    let q = map.quadrant_size();
    let quadrants = [(0, 0), (q, 0), (0, q)];
    for (ci, &(qx, qy)) in quadrants.iter().enumerate().take(count) {
        if is_cascaded {
            out.push_op4(36, qx, qy, q, q);
        }
        let planes = culling.then_some(&planes_arr[ci]);
        #[cfg(feature = "gpu-driven")]
        let seg_id = FLAT_SHADOW_SEGMENT_BASE + (slot as u32) * 4 + ci as u32;
        draw_shadow_view_culled(
            ctx,
            planes,
            &map.view_proj[ci],
            map.light,
            #[cfg(feature = "gpu-driven")]
            static_segments.as_deref_mut().map(|s| (s, seg_id)),
            out,
        );
        #[cfg(feature = "instanced-shadows")]
        draw_instanced_casters(ctx.scene, &map.view_proj[ci], map.light, ci, out);
    }
    if let Some(c) = cache {
        c.set_flat(slot, layer_fp);
    }
}

/// Encodes shadow passes using precomputed per-mesh local AABBs, an
/// optional persistent [`ShadowCache`], and optional GPU-driven
/// static segments. When `cache` is `Some`, unchanged flat layers and cube
/// faces are skipped and casters are frustum-culled per view; when `cache` is
/// `None` and `static_segments` is `None`, every view and caster is emitted
/// uncached to match builds with the `shadow-cache` feature disabled bit-for-bit.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn encode_shadows_cached(
    shadows: &Shadows,
    scene: &Scene,
    opaque: &[usize],
    mesh_bounds: &[CachedMeshBounds],
    viewport: (u32, u32),
    mut cache: Option<&mut ShadowCache>,
    #[cfg(feature = "gpu-driven")] static_segments: Option<&mut StaticSegments>,
    out: &mut CommandBuffer,
) {
    if shadows.count == 0 {
        return;
    }
    #[cfg(feature = "gpu-driven")]
    let mut static_segments = static_segments.filter(|s| s.is_enabled());
    if let Some(c) = cache.as_deref_mut() {
        if viewport != (0, 0) && c.viewport != viewport {
            c.invalidate();
            c.viewport = viewport;
        }
    }

    let flat_size = shadows.maps[..shadows.count]
        .iter()
        .filter(|m| m.kind != MapKind::Point)
        .map(|m| m.size)
        .max()
        .unwrap_or(0);
    let has_flat = flat_size > 0;
    let array_size = if has_flat {
        flat_size.max(shadow::MAP_SIZE)
    } else {
        0
    };
    let mut depth_started = false;
    if cache.is_none() {
        ensure_depth_started(&mut depth_started, out);
    }
    let needs_flat_create = has_flat
        && match cache.as_deref_mut() {
            Some(c) if c.array_size == array_size => false,
            Some(c) => {
                c.array_size = array_size;
                c.flat_valid = 0;
                true
            }
            None => true,
        };
    if needs_flat_create {
        ensure_depth_started(&mut depth_started, out);
        out.push_op4(
            15,
            shadow::ARRAY_TARGET,
            array_size,
            array_size,
            TargetFormat::ShadowMap as u32,
        );
    }

    let ctx = ShadowViewCtx {
        scene,
        opaque,
        mesh_bounds,
    };
    for (slot, map) in shadows.maps[..shadows.count].iter().enumerate() {
        let light_idx = shadows.light[slot];
        if map.kind == MapKind::Point {
            encode_cached_point_slot(
                &ctx,
                slot,
                light_idx,
                map,
                cache.as_deref_mut(),
                #[cfg(feature = "gpu-driven")]
                static_segments.as_deref_mut(),
                &mut depth_started,
                out,
            );
        } else {
            encode_cached_flat_slot(
                &ctx,
                slot,
                light_idx,
                map,
                cache.as_deref_mut(),
                #[cfg(feature = "gpu-driven")]
                static_segments.as_deref_mut(),
                &mut depth_started,
                out,
            );
        }
    }
    if depth_started {
        out.push_op1(16, crate::commands::SCREEN);
    }
    if has_flat {
        out.push_op2(20, 0, shadow::ARRAY_TARGET);
    }
    for (slot, map) in shadows.maps[..shadows.count].iter().enumerate() {
        if map.kind == MapKind::Point {
            out.push_op2(20, slot as u32, shadow::FIRST_TARGET + slot as u32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::FirstPersonCamera;
    use crate::commands::Command;
    use crate::frame::{encode_frame, FrameBuf};
    use crate::mesh::Mesh;
    use crate::scene::{LightSource, Material, MeshId, NodeId};
    use crate::shadow::{cube_face_view_projection, Shadow};
    use alloc::vec::Vec;
    use simbiguity_math::{Mat4, Vec3};

    fn shadow_draw_count(cmds: &[Command]) -> usize {
        let mut in_shadow = false;
        let mut prog = None;
        let mut count = 0usize;
        for c in cmds {
            match *c {
                Command::SetProgram(p) => prog = Some(p),
                Command::BindShadowLayer { .. } | Command::BindCubeFace { .. } => in_shadow = true,
                Command::BindTarget(_) => in_shadow = false,
                Command::DrawIndexed { .. } | Command::DrawInstancedTransforms { .. }
                    if in_shadow
                        && matches!(prog, Some(Program::Depth | Program::InstancedDepth)) =>
                {
                    count += 1;
                }
                _ => {}
            }
        }
        count
    }

    fn simple_scene() -> (Scene, Vec<usize>) {
        let mut s = Scene::new();
        let box_mesh = s.add_mesh(Mesh::cuboid(Vec3::new(0.8, 0.8, 0.8)));
        s.add_node(
            box_mesh,
            Mat4::translation(Vec3::new(2.0, 0.0, 0.0)),
            Material::lit([0.7; 3]),
        );
        s.add_node(
            box_mesh,
            Mat4::translation(Vec3::new(-2.0, 0.0, 0.0)),
            Material::lit([0.7; 3]),
        );
        s.lights.push(LightSource::Sun {
            direction: Vec3::new(0.4, 0.8, 0.3).normalize().unwrap(),
            lux: 10_000.0,
            color: [1.0; 3],
        });
        s.lights.push(LightSource::Point {
            position: Vec3::new(0.0, 0.0, 0.0),
            lumens: 1_000.0,
            range: 10.0,
            color: [1.0; 3],
        });
        s.shadows.push(Shadow {
            light: 0,
            size: 0.01,
        });
        s.shadows.push(Shadow {
            light: 1,
            size: 0.03,
        });
        (s, alloc::vec![0, 1])
    }

    /// `ShadowCache::new` and `Default` start empty, `Shadows::encode_cached`
    /// skips target creation and depth draws on an unchanged second frame while
    /// preserving `BindShadow`, and `ShadowCache::invalidate` forces a full
    /// rebuild.
    #[test]
    fn shadow_cache_new_default_and_invalidate() {
        let mut cache = ShadowCache::default();
        assert_eq!(cache, ShadowCache::new());

        let (s, opaque) = simple_scene();
        let shadows = Shadows::plan(&s, &opaque);

        let mut cold_buf = CommandBuffer::new();
        shadows.encode_cached(&s, &opaque, &mut cache, &mut cold_buf);
        let cold_cmds = CommandBuffer::decode(cold_buf.words()).unwrap();
        assert!(shadow_draw_count(&cold_cmds) > 0);
        assert!(cold_cmds
            .iter()
            .any(|c| matches!(c, Command::CreateTarget { .. })));
        assert_eq!(
            cold_cmds
                .iter()
                .filter(|c| matches!(c, Command::BindShadow { .. }))
                .count(),
            2
        );

        // Identical frame hits cache: zero target creates, zero depth draws, both BindShadows kept.
        let mut warm_buf = CommandBuffer::new();
        shadows.encode_cached(&s, &opaque, &mut cache, &mut warm_buf);
        let warm_cmds = CommandBuffer::decode(warm_buf.words()).unwrap();
        assert_eq!(shadow_draw_count(&warm_cmds), 0);
        assert!(!warm_cmds
            .iter()
            .any(|c| matches!(c, Command::CreateTarget { .. })));
        assert_eq!(
            warm_cmds
                .iter()
                .filter(|c| matches!(c, Command::BindShadow { .. }))
                .count(),
            2
        );

        // Invalidation forces target re-creation and redraw on next frame.
        cache.invalidate();
        let mut rebuilt_buf = CommandBuffer::new();
        shadows.encode_cached(&s, &opaque, &mut cache, &mut rebuilt_buf);
        let rebuilt_cmds = CommandBuffer::decode(rebuilt_buf.words()).unwrap();
        assert_eq!(
            shadow_draw_count(&rebuilt_cmds),
            shadow_draw_count(&cold_cmds)
        );
        assert!(rebuilt_cmds
            .iter()
            .any(|c| matches!(c, Command::CreateTarget { .. })));

        // Empty Shadows emits zero commands.
        let mut empty_buf = CommandBuffer::new();
        Shadows::NONE.encode_cached(&s, &opaque, &mut cache, &mut empty_buf);
        assert!(CommandBuffer::decode(empty_buf.words()).unwrap().is_empty());
    }

    /// Frustum planes extracted from perspective and orthographic shadow views
    /// keep interior and epsilon-grazing boxes while culling empty boxes and
    /// boxes behind any of the six clip planes.
    #[test]
    fn frustum_planes_cull_behind_and_keep_boundary_aabbs() {
        let vp = cube_face_view_projection(Vec3::ZERO, 0, 10.0); // +X face
        let planes = extract_shadow_planes(&vp);

        assert!(!planes_intersect_aabb(&planes, &Aabb::EMPTY));
        // Strictly inside +X frustum.
        let in_front = Aabb {
            min: Vec3::new(2.0, -0.5, -0.5),
            max: Vec3::new(3.0, 0.5, 0.5),
        };
        assert!(planes_intersect_aabb(&planes, &in_front));
        // Behind the +X camera (-X side).
        let behind = Aabb {
            min: Vec3::new(-3.0, -0.5, -0.5),
            max: Vec3::new(-2.0, 0.5, 0.5),
        };
        assert!(!planes_intersect_aabb(&planes, &behind));
        // Beyond far plane (x > 10.0).
        let too_far = Aabb {
            min: Vec3::new(11.0, -0.5, -0.5),
            max: Vec3::new(12.0, 0.5, 0.5),
        };
        assert!(!planes_intersect_aabb(&planes, &too_far));
        // Outside +Y side of 90° cone (y > x).
        let above = Aabb {
            min: Vec3::new(1.0, 2.5, -0.2),
            max: Vec3::new(1.5, 3.0, 0.2),
        };
        assert!(!planes_intersect_aabb(&planes, &above));
        // Touching the +Y frustum edge (y = x) within conservative epsilon stays visible.
        let grazing = Aabb {
            min: Vec3::new(2.0, 2.0, -0.1),
            max: Vec3::new(2.2, 2.2, 0.1),
        };
        assert!(planes_intersect_aabb(&planes, &grazing));
    }

    /// FNV helpers normalize `-0.0` to `0.0` and distinguish distinct inputs.
    #[test]
    fn fnv_hash_normalizes_negative_zero_and_distinguishes_inputs() {
        let mut h_pos = FNV_OFFSET;
        let mut h_neg = FNV_OFFSET;
        fnv_f64s(&mut h_pos, &[0.0, 1.5]);
        fnv_f64s(&mut h_neg, &[-0.0, 1.5]);
        assert_eq!(h_pos, h_neg);

        let mut h_diff = FNV_OFFSET;
        fnv_f64s(&mut h_diff, &[0.0, 1.6]);
        assert_ne!(h_pos, h_diff);

        let mut f_pos = FNV_OFFSET;
        let mut f_neg = FNV_OFFSET;
        fnv_f32s(&mut f_pos, &[0.0, 2.0]);
        fnv_f32s(&mut f_neg, &[-0.0, 2.0]);
        assert_eq!(f_pos, f_neg);
        assert_eq!(hash_f32_slice(&[0.0, 1.0]), hash_f32_slice(&[-0.0, 1.0]));
        assert_ne!(hash_f32_slice(&[0.0, 1.0]), hash_f32_slice(&[0.0, 1.1]));

        let mut w1 = FNV_OFFSET;
        let mut w2 = FNV_OFFSET;
        fnv_u64(&mut w1, 7);
        fnv_u64(&mut w2, 8);
        assert_ne!(w1, w2);
    }

    /// `view_fingerprint` reacts to moving visible casters, light intensity,
    /// mesh version bumps, in-place dynamic vertex deformations, alpha-cutout
    /// parameters, and instanced casters while ignoring casters outside the
    /// view frustum.
    #[test]
    fn view_fingerprint_reacts_to_visible_changes_and_ignores_culled_casters() {
        let (mut s, opaque) = simple_scene();
        let shadows = Shadows::plan(&s, &opaque);
        let point_map = shadows.maps[1];
        let vp_pos_x = point_map.view_proj[0];
        let planes = extract_shadow_planes(&vp_pos_x);

        let fp = |scene: &Scene, mb: &[CachedMeshBounds]| {
            let ctx = ShadowViewCtx {
                scene,
                opaque: &opaque,
                mesh_bounds: mb,
            };
            view_fingerprint(&ctx, 1, &point_map, &vp_pos_x, 0, &planes)
        };

        let static_base = fp(&s, &[]);

        // An unmarked static node does not re-hash its transform on every frame.
        s.nodes[0].transform = Mat4::translation(Vec3::new(2.05, 0.0, 0.0));
        assert_eq!(fp(&s, &[]), static_base);

        // Mark both casters dynamic (via `prev_transform`) so per-view frustum
        // filtering and transform hashing track them.
        s.nodes[0].prev_transform = Some(s.nodes[0].transform);
        s.nodes[1].prev_transform = Some(s.nodes[1].transform);
        let base = fp(&s, &[]);
        assert_ne!(base, static_base);

        // Moving dynamic node 1 (on -X side, culled from +X face) must NOT change +X fingerprint.
        s.nodes[1].transform = Mat4::translation(Vec3::new(-2.5, 0.2, 0.0));
        assert_eq!(fp(&s, &[]), base);

        // Moving dynamic node 0 (on +X side, inside +X face) MUST change +X fingerprint.
        s.nodes[0].transform = Mat4::translation(Vec3::new(2.2, 0.0, 0.0));
        let moved = fp(&s, &[]);
        assert_ne!(moved, base);

        // Bumping mesh version changes fingerprint.
        s.bump_mesh_version(MeshId(0));
        let bumped = fp(&s, &[]);
        assert_ne!(bumped, moved);

        // In-place dynamic vertex change without version bump also changes fingerprint.
        s.dynamic_meshes.push(MeshId(0));
        let dyn_before = fp(&s, &[]);
        s.meshes[0].vertices[0] += 0.05;
        let dyn_after = fp(&s, &[]);
        assert_ne!(dyn_after, dyn_before);

        // Dimming the point light changes fingerprint.
        if let LightSource::Point { lumens, .. } = &mut s.lights[1] {
            *lumens = 500.0;
        }
        let dimmed = fp(&s, &[]);
        assert_ne!(dimmed, dyn_after);

        // Alpha-cutout material changes fingerprint.
        s.nodes[0].material.alpha_cutoff = 0.5;
        let alpha_fp = fp(&s, &[]);
        assert_ne!(alpha_fp, dimmed);

        // Missing light index returns 0 intensity safely.
        assert_eq!(light_intensity(&s, 99), 0.0);

        // Instanced shadow caster inside +X frustum (within far plane) contributes to fingerprint.
        #[cfg(feature = "instanced-shadows")]
        {
            s.add_instance_set(crate::scene::InstanceSet {
                mesh: MeshId(0),
                material: Material::lit([0.4, 0.7, 0.3]).with_alpha_cutoff(0.4),
                transforms: alloc::vec![crate::scene::InstanceTransform {
                    translation: Vec3::new(1.5, 0.0, 0.0),
                    rotation: simbiguity_math::Quat::IDENTITY,
                    scale: 0.5,
                    tint: [1.0; 4],
                }],
                lods: Vec::new(),
                impostor: None,
                casts_shadow: true,
            });
            let with_inst = fp(&s, &[]);
            assert_ne!(with_inst, alpha_fp);
            s.instance_sets[0].transforms[0].translation.y = 0.25;
            assert_ne!(fp(&s, &[]), with_inst);
        }
    }

    /// Viewport resize and `FrameBuf::invalidate_shadows` both invalidate the
    /// cache and force shadow target re-creation and redraw on the next frame.
    #[test]
    fn viewport_resize_and_frame_buf_invalidate_rebuild_shadows() {
        let (s, _) = simple_scene();
        let cam = FirstPersonCamera {
            position: Vec3::new(0.0, 1.5, 4.0),
            ..FirstPersonCamera::default()
        };
        let mut buf = FrameBuf::with_shadow_cache();
        let mut out = CommandBuffer::new();

        encode_frame(&s, &cam, 320, 200, &mut buf, &mut out);
        let cold_draws = shadow_draw_count(&CommandBuffer::decode(out.words()).unwrap());
        assert!(cold_draws > 0);

        encode_frame(&s, &cam, 320, 200, &mut buf, &mut out);
        assert_eq!(
            shadow_draw_count(&CommandBuffer::decode(out.words()).unwrap()),
            0
        );

        // Resizing the viewport invalidates the cache.
        encode_frame(&s, &cam, 640, 400, &mut buf, &mut out);
        let resized_cmds = CommandBuffer::decode(out.words()).unwrap();
        assert!(shadow_draw_count(&resized_cmds) > 0);
        assert!(resized_cmds.iter().any(|c| matches!(
            c,
            Command::CreateTarget {
                format: TargetFormat::ShadowMap,
                ..
            }
        )));

        // Settle again at 640×400 -> 0 draws.
        encode_frame(&s, &cam, 640, 400, &mut buf, &mut out);
        assert_eq!(
            shadow_draw_count(&CommandBuffer::decode(out.words()).unwrap()),
            0
        );

        // Explicit `FrameBuf::invalidate_shadows()` forces full rebuild.
        buf.invalidate_shadows();
        encode_frame(&s, &cam, 640, 400, &mut buf, &mut out);
        assert!(shadow_draw_count(&CommandBuffer::decode(out.words()).unwrap()) > 0);
    }

    /// `Node::is_dynamic`, `Scene::is_dynamic_node`, `Scene::bump_mesh_version`,
    /// and `Scene::mesh_version` classify static, movable, non-baked, dynamic-mesh,
    /// and out-of-range ids accurately.
    #[test]
    fn dynamic_node_and_mesh_version_helpers() {
        let mut s = Scene::new();
        let m_static = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let m_dyn = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        s.dynamic_meshes.push(m_dyn);

        let n_static = s.add_node(m_static, Mat4::IDENTITY, Material::lit([1.0; 3]));
        let n_prev = s.add_node(m_static, Mat4::IDENTITY, Material::lit([1.0; 3]));
        s.node_mut(n_prev).prev_transform = Some(Mat4::IDENTITY);
        let n_unbaked = s.add_node(m_static, Mat4::IDENTITY, Material::lit([1.0; 3]));
        s.node_mut(n_unbaked).baked_lightmap = false;
        let n_cloth = s.add_node(m_dyn, Mat4::IDENTITY, Material::lit([1.0; 3]));

        assert!(!s.nodes[n_static.0].is_dynamic());
        assert!(!s.is_dynamic_node(n_static));
        assert!(s.nodes[n_prev.0].is_dynamic());
        assert!(s.is_dynamic_node(n_prev));
        assert!(s.nodes[n_unbaked.0].is_dynamic());
        assert!(s.is_dynamic_node(n_unbaked));
        assert!(!s.nodes[n_cloth.0].is_dynamic());
        assert!(s.is_dynamic_node(n_cloth));
        assert!(!s.is_dynamic_node(NodeId(999)));

        assert_eq!(s.mesh_version(m_static), 0);
        assert_eq!(s.mesh_version(MeshId(99)), 0);
        s.bump_mesh_version(m_static);
        s.bump_mesh_version(m_static);
        assert_eq!(s.mesh_version(m_static), 2);
        assert_eq!(s.mesh_version(m_dyn), 0);
    }

    /// `FrameBuf::new()` leaves shadow caching disabled so Cargo feature
    /// unification never alters command buffers for crates that did not opt in,
    /// while `FrameBuf::with_shadow_cache()` enables per-view culling and reuse.
    #[test]
    fn default_frame_buf_keeps_uncached_shadows_for_additive_features() {
        let (s, opaque) = simple_scene();
        let cam = FirstPersonCamera {
            position: Vec3::new(0.0, 1.5, 4.0),
            ..FirstPersonCamera::default()
        };
        let mut plain_buf = FrameBuf::new();
        assert!(!plain_buf.shadow_cache.is_enabled());
        let mut out1 = CommandBuffer::new();
        let mut out2 = CommandBuffer::new();
        encode_frame(&s, &cam, 320, 200, &mut plain_buf, &mut out1);
        encode_frame(&s, &cam, 320, 200, &mut plain_buf, &mut out2);
        let d1 = shadow_draw_count(&CommandBuffer::decode(out1.words()).unwrap());
        let d2 = shadow_draw_count(&CommandBuffer::decode(out2.words()).unwrap());
        assert_eq!(d1, d2);
        // 2 casters across 3 sun cascades + 6 point faces = 18 unculled draws.
        assert_eq!(d1, 18);

        let shadows = Shadows::plan(&s, &opaque);
        let mut raw_out = CommandBuffer::new();
        shadows.encode(&s, &opaque, &mut raw_out);
        // Without a camera, sun uses 1 flat map + 6 point faces = 14 unculled draws.
        assert_eq!(
            shadow_draw_count(&CommandBuffer::decode(raw_out.words()).unwrap()),
            14
        );

        let mut cached_buf = FrameBuf::with_shadow_cache();
        assert!(cached_buf.shadow_cache.is_enabled());
        let mut c_out1 = CommandBuffer::new();
        let mut c_out2 = CommandBuffer::new();
        encode_frame(&s, &cam, 320, 200, &mut cached_buf, &mut c_out1);
        encode_frame(&s, &cam, 320, 200, &mut cached_buf, &mut c_out2);
        let cd1 = shadow_draw_count(&CommandBuffer::decode(c_out1.words()).unwrap());
        let cd2 = shadow_draw_count(&CommandBuffer::decode(c_out2.words()).unwrap());
        assert!(cd1 < d1);
        assert_eq!(cd2, 0);
    }
}
