//! Compiling a scene and a camera into one frame of draw commands.
//!
//! Draw order is decided here, not by the backend:
//! 0. a shadow map for each light that casts shadows ([`crate::shadow`]):
//!    every opaque, non-glowing node drawn from the light with
//!    [`Program::Depth`], once (sun, spot) or once per cube face (point);
//! 1. opaque nodes, grouped by program (depth test + write, no blending);
//! 2. translucent nodes, back to front (alpha blending, no depth write);
//! 3. glow halos (additive, no depth write);
//! 4. instanced particles (additive, no depth write);
//! 5. when the frame needs it, the HDR pipeline's bloom and tone-map passes
//!    ([`crate::pipeline`]): always under the physical camera
//!    ([`crate::pipeline::Tone::Filmic`]), otherwise only when something
//!    glows.

use alloc::vec::Vec;

use simbiguity_math::{Mat4, Vec3};

use crate::brdf::exposure;
use crate::camera::Camera;
use crate::commands::{Blend, CommandBuffer, Cull, Program, Uniform, INSTANCE_TRANSFORM_STRIDE};
#[cfg(feature = "outdoor")]
use crate::cull::Frustum;
use crate::media::{Froxels, ATMOS_UNIFORM_COUNT};
use crate::media_temporal::FroxelHistory;
#[cfg(feature = "outdoor")]
use crate::pick::Aabb;
use crate::pipeline::{HdrPipeline, Tone, SCENE_TARGET};
#[cfg(feature = "gpu-driven")]
use crate::portals::Level;
use crate::portals::Visibility;
#[cfg(feature = "outdoor")]
use crate::scene::Material;
use crate::scene::{MeshId, Node, NodeId, Scene, Shading, MAX_LIGHTS};
use crate::shadow::CascadeView;
#[cfg(feature = "shadow-cache")]
use crate::shadow_pass::ShadowCache;
use crate::shadow_pass::Shadows;
#[cfg(feature = "gpu-driven")]
use crate::static_segments::{
    frustum_planes_f32, is_dynamic_for_segments, node_world_aabb, StaticSegments,
    CELL_SEGMENT_BASE, MAIN_OPAQUE_SEGMENT_ID,
};
use crate::taa::TaaHistory;
use crate::tonemap::{
    generate_grading_lut, grain_strength, optical_vignette_k, GradingPreset, GRADING_LUT_SIZE,
};

pub(crate) mod gi;
mod mesh_bounds;
#[cfg(feature = "spectral-shading")]
mod spectral;
#[cfg(feature = "texture-uploads")]
mod textures;
mod velocity;
mod weather;

pub(crate) use mesh_bounds::hash_f32_slice;
pub(crate) use mesh_bounds::{refresh_mesh_bounds, CachedMeshBounds};

/// Per-frame culling and LOD counts recorded by [`encode_frame`] across all
/// [`crate::InstanceSet`]s in the scene.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstanceStats {
    /// Instances drawn with their full-detail mesh (LOD 0).
    pub lod0: u32,
    /// Instances drawn with a coarser [`crate::LodLevel`] mesh.
    pub lod_coarse: u32,
    /// Instances drawn as octahedral billboard [`crate::Impostor`]s.
    pub impostors: u32,
    /// Instances skipped by frustum culling.
    pub culled: u32,
}

/// Writes one frame of `scene` seen through `camera` at `width × height`
/// pixels into `out` (which is cleared first).
/// A reusable buffer for frame encoding allocations.
#[derive(Default, Debug, Clone)]
pub struct FrameBuf {
    /// Opaque nodes.
    pub opaque: Vec<usize>,
    /// Physically transmissive nodes (refraction + Beer–Lambert pass).
    pub transmissive: Vec<usize>,
    /// Translucent nodes.
    pub glass: Vec<usize>,
    /// Glow nodes.
    pub glows: Vec<usize>,
    /// Particle offsets.
    pub offsets: Vec<[f32; 3]>,
    /// Reusable per-LOD transform buckets for [`crate::InstanceSet`] encoding.
    pub inst_buckets: Vec<Vec<[f32; INSTANCE_TRANSFORM_STRIDE]>>,
    /// Reusable impostor transform bucket for [`crate::InstanceSet`] encoding.
    pub impostor_instances: Vec<[f32; INSTANCE_TRANSFORM_STRIDE]>,
    /// Culling and LOD counts from the last encoded frame.
    pub last_instance_stats: InstanceStats,
    /// Temporal anti-aliasing history: the jitter frame and last frame's
    /// camera. Kept across frames (not touched by [`FrameBuf::clear`]),
    /// which is why a view that wants TAA must reuse one `FrameBuf`.
    pub taa: TaaHistory,
    /// Temporal reprojection history for half-resolution checkerboard
    /// volumetric cloud passes. Kept across frames.
    #[cfg(feature = "clouds")]
    pub cloud_history: crate::clouds::CloudHistory,
    /// Temporal reprojection history for the 3D froxel volumetric lighting
    /// atlas (`Program::AirInject`). Kept across frames.
    pub froxel_history: FroxelHistory,
    /// Whether the shared `32³` high-frequency cloud detail + curl volume has
    /// been uploaded to the GPU for this frame buffer. Kept across frames.
    #[cfg(feature = "clouds")]
    pub cloud_detail_sent: bool,
    /// The [`crate::Probes::version`] last sent to the GPU, so the atlas
    /// crosses only when the probes change. Kept across frames.
    pub probes_sent: Option<u64>,
    /// The [`crate::BakedLight::version`] last sent to the GPU, so the baked
    /// 2D-array atlases cross only when the bake changes (never on dimmer edits).
    pub baked_sent: Option<u64>,
    /// The [`crate::Clipmap::version`] last sent to the GPU, so the toroidal
    /// height atlas crosses only when a clipmap ring shifts. Kept across frames.
    pub terrain_sent: Option<u64>,
    /// The [`crate::SkyIbl::version`] last sent to the GPU. Kept across frames.
    pub sky_ibl_sent: Option<u64>,
    /// The [`crate::ReflectionProbes::version`] last sent to the GPU. Kept across frames.
    #[cfg(feature = "reflection-probes")]
    pub refl_probes_sent: Option<u64>,
    /// Whether the previous frame emitted live reflection-probe uniforms on this
    /// buffer, so removing `scene.reflection_probes` clears the GPU uniform once
    /// while scenes that never attach reflection probes emit zero extra words.
    #[cfg(feature = "reflection-probes")]
    pub(crate) refl_probes_active: bool,
    /// `(ies_version, ies_len)` of the lighting LUT (LTC + IES) last sent to the GPU.
    pub light_lut_sent: Option<(u64, usize)>,
    /// Lazily generated LTC lookup tables reused across frames.
    pub ltc_tables: Option<crate::ltc::LtcTables>,
    /// Previous frame's unjittered camera-relative world → clip matrix, used
    /// for motion-blur velocity reprojection even when TAA is disabled. Kept
    /// across frames.
    pub prev_view_proj: Option<Mat4>,
    /// The [`GradingPreset`] 32³ 3D LUT last uploaded to the GPU, so the LUT
    /// crosses only when the grading preset changes. Kept across frames.
    pub grading_sent: Option<GradingPreset>,
    /// Number of [`Scene::textures`] already uploaded via
    /// [`crate::commands::Command::UploadTexture`] when [`Scene::upload_textures_in_frame`] is
    /// enabled. Kept across frames so each texture uploads once.
    #[cfg(feature = "texture-uploads")]
    pub textures_sent: usize,
    /// Cached local bounding boxes per scene mesh so static meshes are not
    /// rescanned every frame.
    pub(crate) mesh_bounds: Vec<CachedMeshBounds>,
    /// Cross-frame shadow-map fingerprint cache so unchanged shadow views skip
    /// target creation, clearing, and depth draws. Kept across frames.
    #[cfg(feature = "shadow-cache")]
    pub shadow_cache: ShadowCache,
    /// Persistent GPU-driven static segment cache and opt-in flag (`gpu_driven`).
    #[cfg(feature = "gpu-driven")]
    pub static_segments: StaticSegments,
    /// Last [`crate::trace::CausticFrame::revision`] for which a caustic map
    /// build op was emitted on this buffer (`None` until first build or after
    /// caustics are disabled). Kept across frames so walking emits 0 rebuilds.
    #[cfg(feature = "caustics")]
    pub caustic_revision_sent: Option<u64>,
    /// Whether the previous frame emitted caustic uniforms on this buffer, so
    /// disabling [`Scene::caustics`] clears `Uniform::CausticMap` once while
    /// scenes without caustics emit zero extra words.
    #[cfg(feature = "caustics")]
    pub(crate) caustics_active: bool,
    /// Whether the previous frame emitted 8-band spectral shading uniforms on
    /// this buffer, so clearing spectral lights/surfaces resets them once while
    /// plain-RGB scenes emit zero extra words.
    #[cfg(feature = "spectral-shading")]
    pub(crate) spectral_active: bool,
}

impl FrameBuf {
    /// Creates a new empty frame buffer.
    #[inline(never)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a new empty frame buffer with cross-frame shadow-map caching
    /// and per-view caster frustum culling enabled.
    #[cfg(feature = "shadow-cache")]
    #[inline(never)]
    pub fn with_shadow_cache() -> Self {
        let mut buf = Self::new();
        buf.shadow_cache.enable();
        buf
    }
    /// Clears the buffer.
    pub fn clear(&mut self) {
        self.opaque.clear();
        self.transmissive.clear();
        self.glass.clear();
        self.glows.clear();
        self.offsets.clear();
    }

    /// Invalidates all cached shadow-map fingerprints and static segments so
    /// the next encoded frame re-creates shadow targets and re-records segments.
    #[cfg(feature = "shadow-cache")]
    pub fn invalidate_shadows(&mut self) {
        self.shadow_cache.invalidate();
        #[cfg(feature = "gpu-driven")]
        self.static_segments.invalidate();
    }

    /// Enables or disables GPU-driven static segments and frustum culling on
    /// this frame buffer. Defaults to `false`.
    #[cfg(feature = "gpu-driven")]
    pub fn set_gpu_driven(&mut self, enabled: bool) {
        self.static_segments.set_enabled(enabled);
    }

    /// Returns `true` when GPU-driven static segments are enabled.
    #[cfg(feature = "gpu-driven")]
    pub fn is_gpu_driven(&self) -> bool {
        self.static_segments.is_enabled()
    }

    /// Invalidates all cached static segment hashes so every active segment
    /// re-emits `BeginSegment .. EndSegment` on the next frame.
    #[cfg(feature = "gpu-driven")]
    pub fn invalidate_segments(&mut self) {
        self.static_segments.invalidate();
    }
    /// Total capacity.
    pub fn capacity(&self) -> usize {
        self.opaque.capacity()
            + self.transmissive.capacity()
            + self.glass.capacity()
            + self.glows.capacity()
            + self.offsets.capacity()
    }

    /// Updates the cached per-mesh local AABBs for `scene`, recomputing only
    /// meshes that were added, reallocated, resized, version-bumped, or whose
    /// dynamic vertices actually changed.
    pub(crate) fn refresh_mesh_bounds(&mut self, scene: &Scene) {
        mesh_bounds::refresh_mesh_bounds(&mut self.mesh_bounds, scene);
    }
}

/// Writes one frame of `scene` seen through `camera` at `width × height`
/// pixels into `out` (which is cleared first).
pub fn encode_frame(
    scene: &Scene,
    camera: &impl Camera,
    width: u32,
    height: u32,
    buf: &mut FrameBuf,
    out: &mut CommandBuffer,
) {
    encode(
        scene,
        camera,
        width,
        height,
        None,
        #[cfg(feature = "gpu-driven")]
        None,
        buf,
        out,
    );
}

/// Like [`encode_frame`], but draws only the nodes `visible` keeps and
/// sends only its lights: the frame after frustum and portal culling
/// ([`crate::portals::Level::visibility`]).
pub fn encode_frame_culled(
    scene: &Scene,
    camera: &impl Camera,
    width: u32,
    height: u32,
    visible: &Visibility,
    buf: &mut FrameBuf,
    out: &mut CommandBuffer,
) {
    encode(
        scene,
        camera,
        width,
        height,
        Some(visible),
        #[cfg(feature = "gpu-driven")]
        None,
        buf,
        out,
    );
}

#[cfg(feature = "gpu-driven")]
struct OpaqueSegments {
    /// Flat `[seg_id, start, len]` triples packed into `Vec<u32>` to avoid extra
    /// tuple-`Vec` monomorphizations in WASM builds.
    ranges: Vec<u32>,
    nodes: Vec<usize>,
}

#[cfg(feature = "gpu-driven")]
impl OpaqueSegments {
    fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }
    fn contains_node(&self, node_idx: usize) -> bool {
        self.nodes.contains(&node_idx)
    }
}

/// Like [`encode_frame_culled`], and when `buf.is_gpu_driven()` is enabled,
/// partitions static opaque nodes into one reusable GPU-culled segment per
/// visible portal cell in `level` (`visible.cells`). With `gpu_driven` off,
/// emits the exact same word stream as [`encode_frame_culled`].
#[cfg(feature = "gpu-driven")]
#[allow(clippy::too_many_arguments)]
pub fn encode_frame_with_cells(
    scene: &Scene,
    camera: &impl Camera,
    width: u32,
    height: u32,
    level: &Level,
    visible: &Visibility,
    buf: &mut FrameBuf,
    out: &mut CommandBuffer,
) {
    let (w, h) = (width.max(1), height.max(1));
    let camera_frame = CameraFrame::from_camera(camera, w, h);
    encode_with_cells_inner(scene, &camera_frame, w, h, level, visible, buf, out);
}

#[cfg(feature = "gpu-driven")]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn encode_with_cells_inner(
    scene: &Scene,
    camera: &CameraFrame,
    w: u32,
    h: u32,
    level: &Level,
    visible: &Visibility,
    buf: &mut FrameBuf,
    out: &mut CommandBuffer,
) {
    if !buf.static_segments.is_enabled() {
        encode_inner(scene, camera, w, h, Some(visible), None, None, buf, out);
        return;
    }
    let (keep, segs) = build_cell_opaque_segments(scene, level, visible);
    encode_inner(
        scene,
        camera,
        w,
        h,
        Some(visible),
        Some(keep.as_slice()),
        Some(&segs),
        buf,
        out,
    );
}

struct CameraFrame {
    view_proj: Mat4,
    eye: Vec3,
    fov_y: f64,
}

impl CameraFrame {
    /// Unpacks the three per-frame camera quantities needed by [`encode_inner`]
    /// so the main frame encoder is compiled once rather than per `Camera` type.
    fn from_camera(camera: &impl Camera, w: u32, h: u32) -> Self {
        Self {
            view_proj: camera.view_projection(f64::from(w) / f64::from(h)),
            eye: camera.eye(),
            fov_y: camera.fov_y(),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn encode(
    scene: &Scene,
    camera: &impl Camera,
    width: u32,
    height: u32,
    visible: Option<&Visibility>,
    #[cfg(feature = "gpu-driven")] prebuilt_segments: Option<&OpaqueSegments>,
    buf: &mut FrameBuf,
    out: &mut CommandBuffer,
) {
    let (w, h) = (width.max(1), height.max(1));
    let camera_frame = CameraFrame::from_camera(camera, w, h);
    encode_inner(
        scene,
        &camera_frame,
        w,
        h,
        visible,
        #[cfg(feature = "gpu-driven")]
        None,
        #[cfg(feature = "gpu-driven")]
        prebuilt_segments,
        buf,
        out,
    );
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn encode_inner(
    scene: &Scene,
    camera: &CameraFrame,
    w: u32,
    h: u32,
    visible: Option<&Visibility>,
    #[cfg(feature = "gpu-driven")] keep_override: Option<&[bool]>,
    #[cfg(feature = "gpu-driven")] prebuilt_segments: Option<&OpaqueSegments>,
    buf: &mut FrameBuf,
    out: &mut CommandBuffer,
) {
    out.clear();
    #[cfg(feature = "gpu-driven")]
    if buf.static_segments.is_enabled() {
        buf.static_segments.sync_viewport(w, h);
    }
    let pipeline = HdrPipeline::with_render_scale(w, h, scene.render_scale);
    let (rw, rh) = (pipeline.width, pipeline.height);
    let origin = scene.floating_origin;
    let camera_vp = camera.view_proj;
    let rel_camera_vp = if origin == Vec3::ZERO {
        camera_vp
    } else {
        camera_vp * Mat4::translation(origin)
    };
    let prev_rel_vp = buf.prev_view_proj;
    buf.prev_view_proj = Some(rel_camera_vp);
    let taa_frame = buf.taa.frame();
    let taa = if scene.post.taa {
        Some(buf.taa.begin_scaled(&rel_camera_vp, rw, rh, w, h))
    } else {
        buf.taa.reset();
        None
    };
    let shadow_frame = if taa.is_some() { taa_frame } else { 0 };
    let view_proj = mat(taa.as_ref().map_or(&rel_camera_vp, |t| &t.view_proj));
    let eye = camera.eye;
    let rel_eye = eye - origin;
    // Deforming and variable-topology meshes go first, so every pass below
    // (shadows included) draws this frame's shape.
    mesh_bounds::upload_dynamic_meshes(scene, buf, out);
    #[cfg(feature = "texture-uploads")]
    textures::upload_scene_textures(scene, &mut buf.textures_sent, out);
    gi::upload_probes(scene, &mut buf.probes_sent, out);
    gi::upload_baked_light(scene, &mut buf.baked_sent, out);
    gi::upload_sky_ibl(scene, &mut buf.sky_ibl_sent, out);
    #[cfg(feature = "reflection-probes")]
    let emit_refl_probes = {
        let active = scene.reflection_probes.is_some();
        let emit = active || buf.refl_probes_active;
        buf.refl_probes_active = active;
        emit
    };
    #[cfg(feature = "caustics")]
    let emit_caustics = {
        let active = scene.caustics.is_some();
        let emit = active || buf.caustics_active;
        buf.caustics_active = active;
        if !active {
            buf.caustic_revision_sent = None;
        }
        emit
    };
    #[cfg(feature = "spectral-shading")]
    let emit_spectral = spectral::update_spectral_active(scene, &mut buf.spectral_active);
    #[cfg(feature = "reflection-probes")]
    gi::upload_reflection_probes(scene, &mut buf.refl_probes_sent, out);
    let has_light_lut = gi::upload_light_lut(scene, buf, out);
    // Shadow maps are drawn from every opaque node, before culling: a box
    // out of view can still throw its shadow into view.
    draw_order(scene, eye, buf);
    buf.refresh_mesh_bounds(scene);
    let cascade_view = CascadeView {
        eye,
        view_proj: camera_vp,
    };
    let shadows =
        mesh_bounds::encode_frame_shadows(scene, eye, &cascade_view, (w, h), visible, buf, out);
    if let Some(v) = visible {
        #[cfg(feature = "gpu-driven")]
        let keep = keep_override.unwrap_or(v.nodes.as_slice());
        #[cfg(not(feature = "gpu-driven"))]
        let keep = v.nodes.as_slice();
        draw_order_kept(scene, eye, Some(keep), buf);
    }
    let mut enc = Encoder {
        out,
        program: None,
        #[cfg(feature = "gpu-driven")]
        segment_mode: false,
        view_proj,
        scene,
        eye: rel_eye,
        origin,
        lights: visible.map(|v| v.lights.as_slice()),
        lod_scale: f64::from(h) / simbiguity_math::float::tan(camera.fov_y * 0.5),
        shadows: &shadows,
        shadow_frame,
        gi: false,
        #[cfg(feature = "sss")]
        sss: false,
        has_snow: false,
        has_light_lut,
        has_triplanar: false,
        has_surface_detail: false,
        has_surface_weather: false,
        has_foliage: false,
        #[cfg(feature = "wear")]
        has_wear: false,
        #[cfg(feature = "reflection-probes")]
        emit_refl_probes,
        #[cfg(feature = "caustics")]
        emit_caustics,
        #[cfg(feature = "spectral-shading")]
        emit_spectral,
    };
    let is_opaque_inst = |i: &crate::scene::Instances| {
        !i.offsets.is_empty()
            && i.material.emissive <= 0.0
            && matches!(i.material.shading, Shading::Lit | Shading::Pbr)
    };
    let has_particles = scene
        .instances
        .iter()
        .any(|i| !i.offsets.is_empty() && !is_opaque_inst(i));
    let glows = !buf.glows.is_empty() || has_particles;
    let has_transmission = cfg!(feature = "transmission") && !buf.transmissive.is_empty();
    let has_sss = scene_has_sss(scene, &buf.opaque);
    let mut has_snow = false;
    let mut has_moving_nodes = false;
    let mut has_triplanar = has_outdoor_triplanar(scene);
    let mut has_surface_detail = has_outdoor_surface_detail(scene);
    let mut has_foliage = has_outdoor_foliage(scene);
    #[cfg(feature = "surface-weather")]
    let mut has_weather_node = false;
    for (list_idx, list) in [&buf.opaque, &buf.glass, &buf.transmissive]
        .iter()
        .enumerate()
    {
        for &i in *list {
            let n = &scene.nodes[i];
            let m = &n.material;
            if list_idx == 0 {
                has_snow |= m.has_snow();
                has_moving_nodes |= n.prev_transform.is_some();
            }
            has_triplanar |= m.has_triplanar();
            has_surface_detail |= m.has_surface_detail();
            has_foliage |= m.alpha_cutoff > 0.0 || m.double_sided;
            #[cfg(feature = "surface-weather")]
            {
                has_weather_node |= m.has_weather();
            }
        }
    }
    #[cfg(feature = "surface-weather")]
    let has_surface_weather = scene.surface_weather.is_active()
        && (has_weather_node || weather::has_outdoor_weather(scene));
    #[cfg(not(feature = "surface-weather"))]
    let has_surface_weather = false;
    // Light in the air and aerial perspective need real units, so only the
    // physical camera draws them; clear air with no atmosphere (or LookFlags
    // with `air` disabled) draws nothing.
    let outdoor_visible = visible.map_or(true, |v| v.outside);
    let active_atmos = (outdoor_visible && scene.post.tone == Tone::Filmic && scene.post.air)
        .then(|| scene.atmosphere.as_ref().filter(|a| a.is_active()))
        .flatten();
    let air = scene.post.tone == Tone::Filmic
        && scene.post.air
        && (scene.medium.is_active() || active_atmos.is_some());
    // A physical camera always needs the HDR pipeline; the display look
    // only when something glows, uses transmission, subsurface scattering,
    // TAA, or dynamic resolution scaling, so a plain frame draws straight to
    // the screen and pays nothing.
    let hdr = (scene.post.tone == Tone::Filmic
        || glows
        || taa.is_some()
        || has_transmission
        || has_sss
        || rw != w
        || rh != h)
        .then_some(pipeline);
    let drawn_vp = taa.as_ref().map_or(&rel_camera_vp, |t| &t.view_proj);
    let inv_view_proj_f64 = drawn_vp.inverse();
    let inv_view_proj = inv_view_proj_f64.map(|m| mat(&m));
    // Screen-space indirect light, like the air, needs real units.
    let gi = scene.post.tone == Tone::Filmic
        && scene.screen_gi.active()
        && hdr.is_some()
        && inv_view_proj.is_some()
        && !has_sss;
    // Set before anything is drawn: it tells the PBR shader where to put
    // its indirect light or subsurface diffuse buffer.
    enc.gi = gi;
    #[cfg(feature = "sss")]
    {
        enc.sss = has_sss;
    }
    enc.has_snow = has_snow;
    enc.has_triplanar = has_triplanar;
    enc.has_surface_detail = has_surface_detail;
    enc.has_surface_weather = has_surface_weather;
    enc.has_foliage = has_foliage;
    #[cfg(feature = "wear")]
    {
        enc.has_wear = scene.has_wear();
    }
    if let Some(p) = &hdr {
        enc.encode_cloud_shadow_pass(p, eye);
    }
    #[cfg(feature = "caustics")]
    enc.encode_caustic_map_pass(&mut buf.caustic_revision_sent);
    match &hdr {
        Some(p) => p.begin_with(gi || has_sss, enc.out),
        None => enc.out.push_op2(2, w, h),
    }
    if let (true, Some(p)) = (has_sss, &hdr) {
        enc.encode_sss_thickness_pass(p, &buf.opaque);
    }

    #[cfg(feature = "gpu-driven")]
    let gpu_driven = buf.static_segments.is_enabled();
    #[cfg(feature = "gpu-driven")]
    let local_segments: OpaqueSegments = if gpu_driven && prebuilt_segments.is_none() {
        build_main_opaque_segments(scene, &buf.opaque, &enc)
    } else {
        OpaqueSegments {
            ranges: Vec::new(),
            nodes: Vec::new(),
        }
    };
    #[cfg(feature = "gpu-driven")]
    let active_segments: &OpaqueSegments = prebuilt_segments.unwrap_or(&local_segments);
    #[cfg(feature = "gpu-driven")]
    if gpu_driven && !active_segments.is_empty() {
        let planes = frustum_planes_f32(drawn_vp);
        for chunk in active_segments.ranges.chunks_exact(3) {
            enc.out.push_cull_segment(chunk[0], &planes);
        }
    }

    let clear = scene_clear_color(scene);
    enc.out.push_op4(
        1,
        clear[0].to_bits(),
        clear[1].to_bits(),
        clear[2].to_bits(),
        clear[3].to_bits(),
    );
    enc.out.set_pass_state(1, 1, Blend::Off);

    #[cfg(feature = "gpu-driven")]
    if gpu_driven && !active_segments.is_empty() {
        enc.encode_static_opaque_segments(
            active_segments,
            &buf.opaque,
            &buf.mesh_bounds,
            &mut buf.static_segments,
        );
    } else {
        for &i in &buf.opaque {
            enc.draw(NodeId(i));
        }
    }
    #[cfg(not(feature = "gpu-driven"))]
    for &i in &buf.opaque {
        enc.draw(NodeId(i));
    }
    for inst in scene.instances.iter().filter(|i| is_opaque_inst(i)) {
        let m = &inst.material;
        enc.draw_offset_instances(
            Program::Instanced,
            [m.color[0], m.color[1], m.color[2], m.alpha],
            -1.0,
            inst.scale as f32,
            inst.mesh,
            &inst.offsets,
            &mut buf.offsets,
        );
    }

    buf.last_instance_stats = InstanceStats::default();
    enc.encode_outdoor_passes(&camera_vp, eye, visible, buf);

    let pre_sss_source = enc.finish_opaque_sss(hdr.as_ref(), has_sss, has_transmission);

    if let (true, Some(p)) = (has_transmission, &hdr) {
        enc.encode_transmission_pass(p, eye, &buf.transmissive, pre_sss_source);
    }

    if !buf.glass.is_empty() {
        enc.out.set_pass_state(1, 0, Blend::Alpha);
        for &i in &buf.glass {
            enc.draw(NodeId(i));
        }
    }

    if glows {
        enc.out.set_pass_state(1, 0, Blend::Additive);
    }
    for &i in &buf.glows {
        enc.draw(NodeId(i));
    }
    for inst in scene
        .instances
        .iter()
        .filter(|i| !i.offsets.is_empty() && !is_opaque_inst(i))
    {
        let m = &inst.material;
        enc.draw_offset_instances(
            Program::Instanced,
            [m.color[0], m.color[1], m.color[2], m.alpha],
            m.emissive,
            inst.scale as f32,
            inst.mesh,
            &inst.offsets,
            &mut buf.offsets,
        );
    }
    if let Some(m) = scene.motes.as_ref().filter(|m| !m.positions().is_empty()) {
        // Motes add the light they scatter; they hide behind walls but do
        // not hide each other.
        enc.out.set_pass_state(1, 0, Blend::Additive);
        enc.draw_offset_instances(
            Program::Motes,
            [m.albedo[0], m.albedo[1], m.albedo[2], m.g as f32],
            f32::NAN,
            m.radius as f32,
            m.mesh,
            m.positions(),
            &mut buf.offsets,
        );
    }
    enc.out.push_op1(10, Blend::Off as u32);
    match &hdr {
        Some(p) => {
            let bloom = scene.post.tone == Tone::Filmic || glows;
            let mut source = enc.encode_sss_blur_pass(p, has_sss);
            let cam = scene.post.camera;
            let cam_active = cam.enabled && scene.post.tone == Tone::Filmic;
            let depth_proj = if let Some(inv_f64) = inv_view_proj_f64 {
                let near = (inv_f64.transform_point(Vec3::new(0.0, 0.0, -1.0)) - rel_eye)
                    .length()
                    .max(1e-4);
                let far = (inv_f64.transform_point(Vec3::new(0.0, 0.0, 1.0)) - rel_eye)
                    .length()
                    .max(near + 1e-3);
                let nf = 1.0 / (near - far);
                [((far + near) * nf) as f32, (2.0 * far * near * nf) as f32]
            } else {
                [-1.001, -0.2001]
            };
            let camera_moved = prev_rel_vp.is_some_and(|prev| prev != rel_camera_vp);
            let shutter_scale = cam.lens.motion_blur_scale(cam.frame_dt_s) as f32;
            let run_motion = cam_active
                && cam.motion_blur
                && shutter_scale > 1e-4
                && (has_moving_nodes || camera_moved);
            let build_velocity = run_motion || (taa.is_some() && has_moving_nodes);
            if build_velocity {
                enc.encode_velocity_pass(
                    p,
                    &buf.opaque,
                    has_moving_nodes,
                    &velocity::VelocityCamera {
                        rel_camera_vp,
                        prev_rel_vp,
                        inv_view_proj: inv_view_proj_f64,
                        depth_proj,
                    },
                    taa.as_ref(),
                );
            }
            if let (true, Some(inv)) = (gi, inv_view_proj) {
                source = enc.gi_passes(p, inv);
            }
            if let Some(inv) = inv_view_proj {
                source = enc.encode_cloud_passes(p, drawn_vp, inv, buf, source);
            }
            if let (true, Some(inv)) = (air, inv_view_proj) {
                source = enc.encode_air_passes(
                    p,
                    drawn_vp,
                    inv_view_proj_f64.as_ref(),
                    &inv,
                    active_atmos,
                    w,
                    h,
                    buf,
                    source,
                );
            } else {
                buf.froxel_history.reset();
            }
            if run_motion {
                source =
                    p.motion_blur_passes(source, shutter_scale, 48.0, cam.frame_index, enc.out);
                enc.program = None;
            }
            if cam_active && cam.dof {
                let coc_scale_px = cam.lens.coc_scale_px(f64::from(rw)) as f32;
                if coc_scale_px.abs() > 0.05 {
                    let dof_u = [
                        coc_scale_px,
                        cam.lens.focus_m as f32,
                        depth_proj[0],
                        depth_proj[1],
                    ];
                    source = p.dof_passes(source, dof_u, enc.out);
                    enc.program = None;
                }
            }
            if cam_active
                && cam.grading != GradingPreset::Neutral
                && buf.grading_sent != Some(cam.grading)
            {
                let lut = generate_grading_lut(cam.grading);
                enc.out.push_upload_grading_lut(GRADING_LUT_SIZE, &lut);
                buf.grading_sent = Some(cam.grading);
            }
            let aspect = f64::from(w) / f64::from(h);
            let camera_lens = if cam_active && cam.vignette {
                let f = cam.lens.focal_length_mm.max(1e-6);
                [
                    (cam.lens.sensor_mm / f) as f32,
                    ((cam.lens.sensor_mm / aspect) / f) as f32,
                    optical_vignette_k(cam.lens.f_number) as f32,
                    cam.chromatic_aberration,
                ]
            } else if cam_active {
                [0.0, 0.0, 0.0, cam.chromatic_aberration]
            } else {
                [0.0; 4]
            };
            let camera_grade = if cam_active {
                [
                    if cam.grading != GradingPreset::Neutral {
                        1.0
                    } else {
                        0.0
                    },
                    if cam.grain {
                        grain_strength(cam.lens.iso) as f32
                    } else {
                        0.0
                    },
                    cam.frame_index as f32,
                    0.0,
                ]
            } else {
                [0.0; 4]
            };
            // Night vision sits between exposure and the tone curve: it
            // needs the exposure (to get back to cd/m²) and how many
            // pixels make a degree (to size the acuity blur).
            let seen = crate::vision::uniform(
                scene.ev100,
                crate::vision::pixels_per_degree(f64::from(h), camera.fov_y),
            );
            let taa_with_depth = taa.map(|t| t.with_depth_proj(depth_proj));
            #[cfg(feature = "surface-weather")]
            {
                let lens_rain = scene.surface_weather.lens_rain_uniform();
                p.finish_camera_with_weather(
                    &scene.post,
                    taa_with_depth.as_ref(),
                    bloom,
                    source,
                    seen,
                    camera_lens,
                    camera_grade,
                    lens_rain,
                    build_velocity,
                    enc.out,
                )
            }
            #[cfg(not(feature = "surface-weather"))]
            {
                p.finish_camera(
                    &scene.post,
                    taa_with_depth.as_ref(),
                    bloom,
                    source,
                    seen,
                    camera_lens,
                    camera_grade,
                    build_velocity,
                    enc.out,
                )
            }
        }
        None => enc.out.push_op2(11, 1, 1),
    }
}

/// Sorts the visible nodes of `scene` into the three node passes of a frame
/// seen from `eye`. Hidden nodes and unlit glows are left out.
pub fn draw_order(scene: &Scene, eye: Vec3, buf: &mut FrameBuf) {
    draw_order_kept(scene, eye, None, buf);
}

/// [`draw_order`] for only the nodes `keep` marks `true` (all, if `None`):
/// what is left after culling.
pub fn draw_order_kept(scene: &Scene, eye: Vec3, keep: Option<&[bool]>, buf: &mut FrameBuf) {
    buf.clear();
    let visible =
        scene.nodes.iter().enumerate().filter(|(i, n)| {
            n.visible && keep.map_or(true, |k| k.get(*i).copied().unwrap_or(false))
        });
    for (i, n) in visible {
        #[cfg(feature = "transmission")]
        if n.material.is_transmissive() {
            buf.transmissive.push(i);
            continue;
        }
        if !n.material.is_blended() {
            buf.opaque.push(i);
        } else if n.material.shading != Shading::Glow {
            buf.glass.push(i);
        } else if n.material.emissive > 0.0 {
            buf.glows.push(i);
        }
    }
    simbiguity_core::sort::heapsort_by(&mut buf.opaque, |&a, &b| {
        let na = &scene.nodes[a];
        let nb = &scene.nodes[b];
        (program_of(na.material.shading) as u32, na.mesh.0, a).cmp(&(
            program_of(nb.material.shading) as u32,
            nb.mesh.0,
            b,
        ))
    });
    #[cfg(feature = "transmission")]
    sort_by_depth_desc(&mut buf.transmissive, scene, eye);
    sort_by_depth_desc(&mut buf.glass, scene, eye);
}

fn sort_by_depth_desc(list: &mut [usize], scene: &Scene, eye: Vec3) {
    simbiguity_core::sort::heapsort_by(list, |&a, &b| {
        depth(&scene.nodes[b], eye)
            .total_cmp(&depth(&scene.nodes[a], eye))
            .then(a.cmp(&b))
    });
}

/// Extracts six unnormalized inward-facing Gribb–Hartmann clip planes
/// `[a, b, c, w]` from `m` (`a·x + b·y + c·z + w >= 0` is inside).
#[cfg(any(feature = "shadow-cache", feature = "gpu-driven"))]
#[inline(never)]
#[allow(clippy::needless_range_loop)]
pub(crate) fn gribb_hartmann_planes(m: &Mat4) -> [[f64; 4]; 6] {
    let mut out = [[0.0; 4]; 6];
    for axis in 0..3 {
        for i in 0..4 {
            let r3 = m.m[i * 4 + 3];
            let ra = m.m[i * 4 + axis];
            out[axis * 2][i] = r3 + ra;
            out[axis * 2 + 1][i] = r3 - ra;
        }
    }
    out
}

#[cfg(feature = "gpu-driven")]
#[inline(never)]
fn is_static_opaque_node(scene: &Scene, id: usize) -> bool {
    let Some(n) = scene.nodes.get(id) else {
        return false;
    };
    if !n.visible || n.material.is_blended() || is_dynamic_for_segments(scene, NodeId(id)) {
        return false;
    }
    #[cfg(feature = "transmission")]
    if n.material.is_transmissive() {
        return false;
    }
    true
}

#[cfg(feature = "gpu-driven")]
#[inline(never)]
fn build_cell_opaque_segments(
    scene: &Scene,
    level: &Level,
    vis: &Visibility,
) -> (Vec<bool>, OpaqueSegments) {
    let mut keep = vis.nodes.clone();
    let mut ranges = Vec::new();
    let mut nodes = Vec::new();
    let sort_key = |idx: usize| -> u32 {
        let n = &scene.nodes[idx];
        ((program_of(n.material.shading) as u32) << 24) | (n.mesh.0 & 0x00ff_ffff)
    };
    for (cell_idx, &is_vis) in vis.cells.iter().enumerate() {
        if !is_vis {
            continue;
        }
        let Some(cell) = level.cells.get(cell_idx) else {
            continue;
        };
        let start = nodes.len();
        for &n_id in &cell.nodes {
            let i = n_id.0;
            if !is_static_opaque_node(scene, i) {
                continue;
            }
            if let Some(slot) = keep.get_mut(i) {
                *slot = true;
            }
            // Keep distance-dependent LOD props out of per-room cell bundles so
            // walking inside one room never invalidates the room's static bundle.
            if scene.nodes[i].lod.is_empty() && !nodes[start..].contains(&i) {
                nodes.push(i);
            }
        }
        let slice = &mut nodes[start..];
        for j in 1..slice.len() {
            let id = slice[j];
            let kk = sort_key(id);
            let mut k = j;
            while k > 0 {
                let prev = slice[k - 1];
                let pk = sort_key(prev);
                if pk < kk || (pk == kk && prev <= id) {
                    break;
                }
                slice[k] = prev;
                k -= 1;
            }
            slice[k] = id;
        }
        let len = slice.len();
        if len > 0 {
            ranges.extend_from_slice(&[
                CELL_SEGMENT_BASE + cell_idx as u32,
                start as u32,
                len as u32,
            ]);
        }
    }
    (keep, OpaqueSegments { ranges, nodes })
}

#[cfg(feature = "gpu-driven")]
#[inline(never)]
fn build_main_opaque_segments(
    scene: &Scene,
    opaque: &[usize],
    enc: &Encoder<'_>,
) -> OpaqueSegments {
    let mut nodes = Vec::new();
    for &i in opaque {
        if is_static_opaque_node(scene, i) && enc.lod_choice(NodeId(i)).secondary.is_none() {
            nodes.push(i);
        }
    }
    let mut ranges = Vec::new();
    if !nodes.is_empty() {
        ranges.extend_from_slice(&[MAIN_OPAQUE_SEGMENT_ID, 0, nodes.len() as u32]);
    }
    OpaqueSegments { ranges, nodes }
}

struct Encoder<'a> {
    out: &'a mut CommandBuffer,
    program: Option<Program>,
    /// When `true`, encoding inside a static segment: `use_program` emits only
    /// `SetProgram` (no pass uniforms), `draw` prefixes `DrawBounds`, and
    /// Filmic PBR emissive uses the negative raw-luminance convention.
    #[cfg(feature = "gpu-driven")]
    segment_mode: bool,
    view_proj: [f32; 16],
    scene: &'a Scene,
    eye: Vec3,
    /// Camera-relative floating origin subtracted from world positions in f64.
    origin: Vec3,
    /// Which of the scene's lights to send; `None` = the first eight.
    lights: Option<&'a [usize]>,
    /// Viewport height ÷ tan(half the field of view): multiply a size ÷
    /// distance by this to get pixels on screen.
    lod_scale: f64,
    shadows: &'a Shadows,
    /// Deterministic TAA frame index for shadow PCF rotation.
    shadow_frame: u64,
    /// The frame runs the screen-space indirect light passes.
    gi: bool,
    /// The frame has at least one visible subsurface-scattering node.
    #[cfg(feature = "sss")]
    sss: bool,
    /// The frame has at least one visible snow-covered PBR node.
    has_snow: bool,
    /// The combined LTC + IES lighting LUT is uploaded and active on unit 13.
    has_light_lut: bool,
    /// The frame has at least one visible PBR node using triplanar projection
    /// or a non-zero UV offset.
    has_triplanar: bool,
    /// The frame has at least one visible PBR node using packed surface maps,
    /// detail maps, stochastic anti-tiling, or macro variation.
    has_surface_detail: bool,
    /// The frame has active scene surface weather and at least one weathered node.
    has_surface_weather: bool,
    /// The frame has at least one visible alpha-cutout or double-sided foliage material.
    has_foliage: bool,
    /// The scene carries at least one per-vertex wear stream (`Scene::has_wear`).
    #[cfg(feature = "wear")]
    has_wear: bool,
    /// Whether live reflection-probe uniforms must be emitted this frame (active
    /// now, or clearing the uniform once after reflection probes were removed).
    #[cfg(feature = "reflection-probes")]
    emit_refl_probes: bool,
    /// Whether caustic map uniforms must be emitted this frame (active now, or
    /// clearing the uniform once after `scene.caustics` was removed).
    #[cfg(feature = "caustics")]
    emit_caustics: bool,
    /// Whether 8-band spectral shading uniforms must be emitted this frame
    /// (active now, or clearing them once after spectral lights/surfaces were removed).
    #[cfg(feature = "spectral-shading")]
    emit_spectral: bool,
}

impl Encoder<'_> {
    /// Emits per-program pass preludes, records or replays each static opaque
    /// segment via `static_segments`, and draws remaining dynamic opaque nodes.
    #[cfg(feature = "gpu-driven")]
    #[inline(never)]
    fn encode_static_opaque_segments(
        &mut self,
        segments: &OpaqueSegments,
        opaque: &[usize],
        mesh_bounds: &[CachedMeshBounds],
        static_segments: &mut StaticSegments,
    ) {
        let mut seen_progs = 0u8;
        for &i in &segments.nodes {
            let p = program_of(self.scene.nodes[i].material.shading);
            let bit = 1u8 << (p as u8);
            if (seen_progs & bit) == 0 {
                seen_progs |= bit;
                self.use_program(p);
            }
        }

        for chunk in segments.ranges.chunks_exact(3) {
            let (seg_id, start, len) = (chunk[0], chunk[1] as usize, chunk[2] as usize);
            let nodes = &segments.nodes[start..start + len];
            self.program = None;
            self.segment_mode = true;
            {
                let scratch = static_segments.begin_scratch();
                core::mem::swap(self.out, scratch);
                for &i in nodes {
                    let choice = self.lod_choice(NodeId(i));
                    let mesh_idx = self.scene.nodes[i].lod_mesh_at(choice.primary).0 as usize;
                    let aabb =
                        node_world_aabb(self.scene, mesh_bounds, NodeId(i), mesh_idx, self.origin);
                    self.out.push_draw_bounds(
                        [aabb.min.x as f32, aabb.min.y as f32, aabb.min.z as f32],
                        [aabb.max.x as f32, aabb.max.y as f32, aabb.max.z as f32],
                    );
                    self.draw(NodeId(i));
                }
                core::mem::swap(self.out, scratch);
            }
            static_segments.finish_scratch(seg_id, self.out);
        }
        self.segment_mode = false;
        self.program = None;

        for &i in opaque {
            if !segments.contains_node(i) {
                self.draw(NodeId(i));
            }
        }
    }

    /// Binds `p` and its per-frame uniforms, if it is not already bound.
    /// Inside a static segment (`self.segment_mode == true`), emits only
    /// `SetProgram` because pass-level uniforms live in the segment prelude.
    fn use_program(&mut self, p: Program) {
        if self.program == Some(p) {
            return;
        }
        self.program = Some(p);
        #[cfg(feature = "gpu-driven")]
        if self.segment_mode {
            self.out.push_op1(3, p as u32);
            return;
        }
        let l = &self.scene.light;
        let o = &mut *self.out;
        o.push_op1(3, p as u32);
        o.push_mat4(Uniform::ViewProj, &self.view_proj);
        o.push_vec4s(
            &[Uniform::LightDir, Uniform::LightColor, Uniform::Eye],
            &[
                [
                    l.direction.x as f32,
                    l.direction.y as f32,
                    l.direction.z as f32,
                    0.0,
                ],
                [l.color[0], l.color[1], l.color[2], l.ambient],
                [self.eye.x as f32, self.eye.y as f32, self.eye.z as f32, 1.0],
            ],
        );
        let is_surface = matches!(
            p,
            Program::Pbr
                | Program::PbrSkinned
                | Program::Terrain
                | Program::InstancedXform
                | Program::Grass
                | Program::Ocean
                | Program::Impostor
        );
        let is_lit_pass = is_surface || matches!(p, Program::Ssr | Program::Transmission);
        if is_lit_pass {
            self.push_probe_uniforms();
        }
        let o = &mut *self.out;
        if matches!(
            p,
            Program::Clouds | Program::CloudApply | Program::Air | Program::AirApply
        ) {
            o.push_f32(Uniform::Exposure, exposure(self.scene.ev100) as f32);
        }
        // The air froxel injector and the motes are lit by the same lights,
        // through the same shadow maps, as the surfaces.
        if is_lit_pass || matches!(p, Program::AirInject | Program::Motes) {
            let s = self.scene;
            o.push_f32(Uniform::Exposure, exposure(s.ev100) as f32);
            // Set every frame: a program keeps its uniforms between frames,
            // and the next scene drawn with it may want the other output.
            let linear = if s.post.tone == Tone::Filmic {
                1.0
            } else {
                0.0
            };
            o.push_f32(Uniform::LinearOut, linear);
            o.push_f32(Uniform::Ambient, s.ambient_lux as f32);
            self.push_lights_and_projector();
            let o = &mut *self.out;
            if is_surface {
                if !self.has_light_lut {
                    if let Some(lut) = self.scene.energy_lut {
                        o.push_op1(26, lut.0);
                    }
                }
                let light_lut_params = if self.has_light_lut {
                    let s_sz = crate::ltc::LTC_TABLE_SIZE as f32;
                    let ies_rows = self.scene.ies_profiles.len() as f32;
                    [s_sz, s_sz + ies_rows, ies_rows, 1.0]
                } else {
                    [0.0; 4]
                };
                o.push_vec4(Uniform::LightLutParams, light_lut_params);
                self.push_cloud_shadow_uniform();
                #[cfg(feature = "caustics")]
                self.push_caustic_map_uniform();
            }
            self.shadows
                .push_uniforms_with_frame(self.shadow_frame, self.out);
            if is_lit_pass {
                self.push_sky_ibl_uniforms();
                #[cfg(feature = "reflection-probes")]
                self.push_reflection_probe_uniforms();
            }
        }
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn draw_offset_instances(
        &mut self,
        program: Program,
        color: [f32; 4],
        emissive: f32,
        scale: f32,
        mesh: MeshId,
        positions: &[Vec3],
        scratch: &mut Vec<[f32; 3]>,
    ) {
        self.use_program(program);
        self.out.push_vec4(Uniform::Color, color);
        if !emissive.is_nan() {
            self.out.push_f32(Uniform::Emissive, emissive);
        }
        self.out.push_f32(Uniform::Scale, scale);
        self.out.push_op1(7, mesh.0);
        let count = self
            .scene
            .meshes
            .get(mesh.0 as usize)
            .map_or(0, |m| m.indices.len() as u32);
        scratch.clear();
        scratch.reserve(positions.len());
        for p in positions {
            scratch.push([p.x as f32, p.y as f32, p.z as f32]);
        }
        self.out.push_draw_instanced(count, scratch);
    }

    #[inline(never)]
    fn push_lights_and_projector(&mut self) {
        let s = self.scene;
        let origin = self.origin;
        let pick = self.lights;
        let sh = self.shadows;
        let mut packed = [[0.0f32; crate::commands::LIGHT_STRIDE]; MAX_LIGHTS];
        let mut count = 0usize;
        let mut projector = None;
        for (i, l) in s.lights.iter().enumerate() {
            if let Some(p) = pick {
                if !p.contains(&i) {
                    continue;
                }
            }
            let mut p = l.pack();
            if p[3] > 0.5 && origin != Vec3::ZERO {
                p[0] -= origin.x as f32;
                p[1] -= origin.y as f32;
                p[2] -= origin.z as f32;
            }
            p[14] = sh.slot_word(i);
            packed[count] = p;
            if projector.is_none() {
                projector = l.projected_image();
            }
            count += 1;
            if count == MAX_LIGHTS {
                break;
            }
        }
        self.out.push_lights_slice(&packed[..count]);
        #[cfg(feature = "spectral-shading")]
        if self.emit_spectral {
            spectral::emit_light_spectra(s, pick, self.out);
        }
        if let Some(image) = projector {
            self.out.push_op1(23, image.0);
        }
    }

    #[cfg(any(feature = "sss", feature = "transmission"))]
    #[inline(never)]
    fn encode_depth_prepass(&mut self, eye: Vec3, nodes: &[usize], sss_only: bool) {
        self.program = None;
        self.use_program(Program::Depth);
        if self.has_foliage {
            self.out.push_vec4_zero(Uniform::Foliage);
        }
        self.out.push_vec4(
            Uniform::ShadowLight,
            [eye.x as f32, eye.y as f32, eye.z as f32, 1.0],
        );
        for &i in nodes {
            let n = &self.scene.nodes[i];
            if sss_only && !n.material.has_subsurface() {
                continue;
            }
            let mesh = self.lod_mesh(NodeId(i));
            let count = self.scene.meshes[mesh.0 as usize].indices.len() as u32;
            self.out.push_mat4_f64(Uniform::Model, &n.transform.m);
            self.out.bind_and_draw(mesh.0, count);
        }
    }

    /// Encodes the back-face depth pre-pass for visible subsurface-scattering
    /// nodes so the PBR shader can compute optical thickness for thin-object
    /// back-lit transmission, then switches back to the main scene target.
    #[cfg(feature = "sss")]
    fn encode_sss_thickness_pass(&mut self, p: &HdrPipeline, opaque: &[usize]) {
        p.prepare_sss_thickness(self.out);
        self.encode_depth_prepass(self.eye, opaque, true);
        p.begin_sss_scene(self.out);
        self.program = None;
    }

    #[cfg(not(feature = "sss"))]
    fn encode_sss_thickness_pass(&mut self, _p: &HdrPipeline, _opaque: &[usize]) {}

    /// Resets the PBR subsurface uniform after opaque draws and, when
    /// transmission will read the lit background, runs an early SSS blur so
    /// transmissive materials refract the subsurface-blurred scene.
    #[cfg(feature = "sss")]
    fn finish_opaque_sss(
        &mut self,
        hdr: Option<&HdrPipeline>,
        has_sss: bool,
        has_transmission: bool,
    ) -> Option<u32> {
        let p = hdr?;
        if !has_sss {
            return None;
        }
        if self.program == Some(Program::Pbr) {
            self.out.push_vec4_zero(Uniform::Subsurface);
        }
        if has_transmission {
            let src = self.encode_sss_blur_pass(p, true);
            self.program = None;
            Some(src)
        } else {
            None
        }
    }

    #[cfg(not(feature = "sss"))]
    fn finish_opaque_sss(
        &mut self,
        _hdr: Option<&HdrPipeline>,
        _has_sss: bool,
        _has_transmission: bool,
    ) -> Option<u32> {
        None
    }

    /// Runs the two-pass separable Burley subsurface blur when `has_sss` is
    /// true and returns the active colour target (`SCENE_TARGET` otherwise).
    #[cfg(feature = "sss")]
    fn encode_sss_blur_pass(&mut self, p: &HdrPipeline, has_sss: bool) -> u32 {
        if has_sss {
            p.sss_passes(
                (self.lod_scale * 0.5) as f32,
                self.scene.post.tone == Tone::Filmic,
                self.out,
            )
        } else {
            SCENE_TARGET
        }
    }

    #[cfg(not(feature = "sss"))]
    fn encode_sss_blur_pass(&mut self, _p: &HdrPipeline, _has_sss: bool) -> u32 {
        SCENE_TARGET
    }

    /// Binds `Uniform::CloudShadow` (and the cloud shadow target when clouds
    /// are active in a filmic frame) for surface shaders.
    #[cfg(feature = "clouds")]
    fn push_cloud_shadow_uniform(&mut self) {
        if let Some(cloud) = active_clouds(self.scene) {
            self.out
                .push_vec4(Uniform::CloudShadow, cloud.shadow_uniform(self.eye));
            self.out.push_op1(29, crate::pipeline::CLOUD_SHADOW_TARGET);
        } else {
            self.out.push_vec4_zero(Uniform::CloudShadow);
        }
    }

    #[cfg(not(feature = "clouds"))]
    fn push_cloud_shadow_uniform(&mut self) {
        self.out.push_vec4_zero(Uniform::CloudShadow);
    }

    /// Emits a `Program`-less [`crate::Command::BuildCausticMap`] op before
    /// the main scene pass only when `scene.caustics` carries a new revision.
    #[cfg(feature = "caustics")]
    #[inline(never)]
    fn encode_caustic_map_pass(&mut self, revision_sent: &mut Option<u64>) {
        let Some(cfg) = self.scene.caustics else {
            return;
        };
        if *revision_sent == Some(cfg.frame.revision) {
            return;
        }
        *revision_sent = Some(cfg.frame.revision);
        // Build uses world-space coordinates matching the uploaded WGPT BVH.
        let frame_mat = cfg.frame.uniform_mat4(Vec3::ZERO, 1.0);
        self.out.push_build_caustic_map(
            crate::pipeline::CAUSTIC_MAP_TARGET,
            cfg.resolution,
            cfg.photons_per_texel,
            cfg.seed,
            cfg.frame.revision,
            &frame_mat,
        );
    }

    /// Binds `Uniform::CausticMap` and [`crate::Command::BindCausticMap`] using
    /// the Rust slot policy (`t_projMap` when neither clouds nor a projector is
    /// active, dedicated slot otherwise).
    #[cfg(feature = "caustics")]
    #[inline(never)]
    fn push_caustic_map_uniform(&mut self) {
        if !self.emit_caustics {
            return;
        }
        if let Some(cfg) = self.scene.caustics {
            #[cfg(feature = "clouds")]
            let has_clouds = active_clouds(self.scene).is_some();
            #[cfg(not(feature = "clouds"))]
            let has_clouds = false;
            let has_projector = self
                .scene
                .lights
                .iter()
                .any(|l| l.projected_image().is_some());
            let slot = crate::trace::caustic_map::caustic_texture_slot(has_clouds, has_projector);
            let mode = match slot {
                crate::trace::caustic_map::CausticTextureSlot::SharedProjMap => 1.0,
                crate::trace::caustic_map::CausticTextureSlot::Dedicated => 2.0,
            };
            let mat = cfg.frame.uniform_mat4(self.origin, mode);
            self.out.push_mat4(Uniform::CausticMap, &mat);
            self.out
                .push_bind_caustic_map(crate::pipeline::CAUSTIC_MAP_TARGET, slot as u32);
        } else {
            self.out.push_mat4(Uniform::CausticMap, &[0.0; 16]);
        }
    }

    /// Bakes the 2D cloud shadow map before the main scene pass when clouds
    /// are active under the physical camera.
    #[cfg(feature = "clouds")]
    fn encode_cloud_shadow_pass(&mut self, p: &HdrPipeline, eye: Vec3) {
        let Some(cloud) = active_clouds(self.scene) else {
            return;
        };
        p.cloud_shadow_begin(self.out);
        let uniforms = cloud.uniforms();
        self.begin_cloud_program(Program::CloudShadow, None, cloud, &uniforms, true);
        self.out
            .push_vec4(Uniform::CloudShadow, cloud.shadow_uniform(eye));
        p.cloud_shadow_pass(self.out);
        self.program = None;
    }

    #[cfg(not(feature = "clouds"))]
    fn encode_cloud_shadow_pass(&mut self, _p: &HdrPipeline, _eye: Vec3) {}

    /// Runs the half-res temporally reprojected volumetric cloud ray-march and
    /// full-res depth-aware composite over `source` when clouds are active,
    /// returning the updated target id.
    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    fn encode_air_passes(
        &mut self,
        p: &HdrPipeline,
        drawn_vp: &Mat4,
        inv_f64: Option<&Mat4>,
        inv: &[f32; 16],
        active_atmos: Option<&crate::media::Atmosphere>,
        w: u32,
        h: u32,
        buf: &mut FrameBuf,
        source: u32,
    ) -> u32 {
        p.air_begin(self.out);
        let air_far = if active_atmos.is_some() {
            self.scene.medium.far.max(8_000.0)
        } else {
            self.scene.medium.far
        };
        let froxels = Froxels::volume(air_far);
        let froxel_frame = buf.froxel_history.begin_with_inv(
            drawn_vp,
            inv_f64,
            self.eye,
            self.origin,
            w,
            h,
            froxels.near,
            froxels.far,
        );
        let air_u = self.scene.medium.uniforms(&froxels);
        let atmos_u = active_atmos.map_or([[0.0; 4]; ATMOS_UNIFORM_COUNT], |a| {
            a.uniforms(self.origin.y)
        });

        self.begin_air_program(Program::AirInject, inv, &air_u, &atmos_u);
        let reproj = mat(&froxel_frame.reproject);
        p.air_inject_pass(&froxels, &froxel_frame, &reproj, self.out);

        self.begin_air_program(Program::AirIntegrate, inv, &air_u, &atmos_u);
        p.air_integrate_pass(&froxels, froxel_frame.write, self.out);

        self.begin_air_program(Program::Air, inv, &air_u, &atmos_u);
        self.out
            .push_vec4(Uniform::AirFroxel, froxels.atlas_uniform());
        p.air_march_pass(self.out);

        self.use_program(Program::AirApply);
        self.out.push_mat4(Uniform::InvViewProj, inv);
        self.out.push_vec4s(&Uniform::ATMOS, &atmos_u);
        p.air_apply_pass(source, self.out)
    }

    #[inline(never)]
    fn begin_air_program(
        &mut self,
        program: Program,
        inv: &[f32; 16],
        air_u: &[[f32; 4]; 6],
        atmos_u: &[[f32; 4]; ATMOS_UNIFORM_COUNT],
    ) {
        self.use_program(program);
        self.out.push_mat4(Uniform::InvViewProj, inv);
        self.out.push_vec4s(&Uniform::AIR, air_u);
        self.out.push_vec4s(&Uniform::ATMOS, atmos_u);
    }

    #[cfg(feature = "clouds")]
    fn encode_cloud_passes(
        &mut self,
        p: &HdrPipeline,
        drawn_vp: &Mat4,
        inv: [f32; 16],
        buf: &mut FrameBuf,
        source: u32,
    ) -> u32 {
        let Some(cloud) = active_clouds(self.scene) else {
            buf.cloud_history.reset();
            return source;
        };
        if !buf.cloud_detail_sent {
            let detail = crate::clouds::CloudDetailVolume::generate(
                crate::clouds::CLOUD_DETAIL_SEED,
                crate::clouds::CLOUD_DETAIL_VOLUME_SIZE,
            );
            self.out
                .push_upload_cloud_detail(detail.size, &detail.texels);
            buf.cloud_detail_sent = true;
        }
        p.clouds_begin(self.out);
        let uniforms = cloud.uniforms();
        self.begin_cloud_program(Program::Clouds, Some(&inv), cloud, &uniforms, true);
        self.push_sky_ibl_uniforms();
        let (hw, hh) = p.level_size(1);
        let cloud_frame = buf.cloud_history.begin(drawn_vp, hw, hh);
        p.clouds_march_pass_temporal(&cloud_frame, mat(&cloud_frame.reproject), self.out);

        self.begin_cloud_program(Program::CloudApply, Some(&inv), cloud, &uniforms, false);
        p.clouds_apply_pass_from(source, cloud_frame.write, self.out)
    }

    #[cfg(feature = "clouds")]
    #[inline(never)]
    fn begin_cloud_program(
        &mut self,
        program: Program,
        inv: Option<&[f32; 16]>,
        cloud: &crate::clouds::CloudLayer,
        uniforms: &[[f32; 4]; crate::clouds::CLOUD_UNIFORM_COUNT],
        bind_maps: bool,
    ) {
        self.use_program(program);
        if bind_maps {
            self.out.push_op1(22, cloud.volume_id);
        }
        if let Some(m) = inv {
            self.out.push_mat4(Uniform::InvViewProj, m);
        }
        self.out.push_vec4s(&Uniform::CLOUDS, uniforms);
        self.out
            .push_vec4(Uniform::CloudCoverage, cloud.coverage_uniform());
        if bind_maps {
            if let Some((tex_id, _)) = cloud.coverage_map {
                self.out.push_op1(23, tex_id.0);
            }
        }
    }

    #[cfg(not(feature = "clouds"))]
    fn encode_cloud_passes(
        &mut self,
        _p: &HdrPipeline,
        _drawn_vp: &Mat4,
        _inv: [f32; 16],
        _buf: &mut FrameBuf,
        source: u32,
    ) -> u32 {
        source
    }

    /// Encodes the four outdoor world passes (clipmap terrain, transform
    /// instance sets with LOD/impostors, GPU grass, and spectral ocean).
    #[cfg(feature = "outdoor")]
    fn encode_outdoor_passes(
        &mut self,
        camera_vp: &Mat4,
        eye: Vec3,
        visible: Option<&Visibility>,
        buf: &mut FrameBuf,
    ) {
        if visible.is_some_and(|v| !v.outside) {
            return;
        }
        if let Some(terrain) = self.scene.terrain.as_ref().filter(|t| t.visible) {
            if buf.terrain_sent != Some(terrain.clipmap.version) {
                let (aw, ah) = terrain.clipmap.atlas_size();
                self.out
                    .push_upload_terrain(aw, ah, terrain.clipmap.atlas_words());
                buf.terrain_sent = Some(terrain.clipmap.version);
            }
            self.draw_terrain(terrain);
        }

        let fallback_frustum;
        let frustums: &[Frustum] = match visible {
            Some(v) if !v.outside_frustums.is_empty() => v.outside_frustums.as_slice(),
            _ => {
                fallback_frustum = [Frustum::from_view_projection(camera_vp)];
                &fallback_frustum
            }
        };

        if !self.scene.instance_sets.is_empty() {
            for set in &self.scene.instance_sets {
                if set.transforms.is_empty() {
                    continue;
                }
                self.draw_instance_set(set, frustums, eye, buf);
            }
        }

        if let Some(grass) = self.scene.grass.as_ref() {
            if !grass.transforms.is_empty()
                && grass.grid_width > 0
                && grass.grid_height > 0
                && grass.bend_texels.len()
                    == (grass.grid_width as usize) * (grass.grid_height as usize)
            {
                self.out
                    .push_upload_grass(grass.grid_width, grass.grid_height, &grass.bend_texels);
                self.draw_grass(grass, frustums, eye, buf);
            }
        }

        if let Some(ocean) = self.scene.ocean.as_ref().filter(|o| o.visible) {
            self.draw_ocean(ocean);
        }
    }

    #[cfg(not(feature = "outdoor"))]
    fn encode_outdoor_passes(
        &mut self,
        _camera_vp: &Mat4,
        _eye: Vec3,
        _visible: Option<&Visibility>,
        _buf: &mut FrameBuf,
    ) {
    }

    /// Encodes the optical transmission background copy, back-face thickness
    /// depth pass, and Beer–Lambert refractive draw pass.
    #[cfg(feature = "transmission")]
    fn encode_transmission_pass(
        &mut self,
        p: &HdrPipeline,
        eye: Vec3,
        transmissive: &[usize],
        pre_sss_source: Option<u32>,
    ) {
        match pre_sss_source {
            Some(sss_src) => p.prepare_transmission_from(sss_src, self.out),
            None => p.prepare_transmission(self.out),
        }
        self.encode_depth_prepass(eye, transmissive, false);
        self.use_program(Program::Transmission);
        p.begin_transmission_draw(self.out);
        let mut current_cull = Cull::Back;
        for &i in transmissive {
            let b = self.scene.world_bounds(NodeId(i));
            let inside = eye.x > b.min.x
                && eye.x < b.max.x
                && eye.y > b.min.y
                && eye.y < b.max.y
                && eye.z > b.min.z
                && eye.z < b.max.z;
            let want_cull = if inside { Cull::Front } else { Cull::Back };
            if want_cull != current_cull {
                self.out.push_op1(25, want_cull as u32);
                current_cull = want_cull;
            }
            self.draw_transmissive(NodeId(i));
        }
        if current_cull != Cull::Back {
            self.out.push_op1(25, Cull::Back as u32);
        }
    }

    #[cfg(not(feature = "transmission"))]
    fn encode_transmission_pass(
        &mut self,
        _p: &HdrPipeline,
        _eye: Vec3,
        _transmissive: &[usize],
        _pre_sss_source: Option<u32>,
    ) {
    }

    /// The mesh to draw for node `id` this frame, by its size on screen.
    fn lod_mesh(&self, id: NodeId) -> MeshId {
        let n = &self.scene.nodes[id.0];
        if n.lod.is_empty() {
            return n.mesh;
        }
        n.mesh_for(screen_pixels(
            &self.scene.world_bounds(id),
            self.eye,
            self.lod_scale,
        ))
    }

    /// Screen-size LOD selection (with dithered cross-fade pair) for node `id`.
    fn lod_choice(&self, id: NodeId) -> crate::cull::LodChoice {
        let n = &self.scene.nodes[id.0];
        if n.lod.is_empty() {
            return crate::cull::LodChoice::single(0);
        }
        n.lod_choice(
            screen_pixels(&self.scene.world_bounds(id), self.eye, self.lod_scale),
            crate::cull::DEFAULT_LOD_FADE_BAND,
        )
    }

    #[inline(never)]
    fn push_node_header(
        &mut self,
        transform: &Mat4,
        m: &crate::scene::Material,
        scale_emissive: bool,
    ) {
        let model = if self.origin == Vec3::ZERO {
            *transform
        } else {
            Mat4::translation(-self.origin) * *transform
        };
        let o = &mut *self.out;
        o.push_mat4_f64(Uniform::Model, &model.m);
        o.push_vec4(
            Uniform::Color,
            [m.color[0], m.color[1], m.color[2], m.alpha],
        );
        // Under the physical camera a PBR surface's glow is a luminance in
        // cd/m², exposed by the same camera as the light it reflects. Inside
        // a GPU-driven static segment, send `-m.emissive` so auto-exposure
        // updates in pass-level `u_exposure` never invalidate the segment hash.
        let emissive = if scale_emissive && self.scene.post.tone == Tone::Filmic {
            #[cfg(feature = "gpu-driven")]
            let seg = self.segment_mode;
            #[cfg(not(feature = "gpu-driven"))]
            let seg = false;
            if seg && m.emissive > 0.0 {
                -m.emissive
            } else {
                m.emissive * exposure(self.scene.ev100) as f32
            }
        } else {
            m.emissive
        };
        o.push_f32(Uniform::Emissive, emissive);
    }

    #[inline(never)]
    fn draw(&mut self, id: NodeId) {
        let choice = self.lod_choice(id);
        let n = &self.scene.nodes[id.0];
        let mesh = n.lod_mesh_at(choice.primary);
        #[cfg(feature = "skinning")]
        let skinned_palette = n
            .bone_palette
            .and_then(|pid| self.scene.bone_palette(pid))
            .filter(|pal| !pal.is_empty());
        #[cfg(feature = "skinning")]
        let prog = if skinned_palette.is_some() && n.material.shading == Shading::Pbr {
            Program::PbrSkinned
        } else {
            program_of(n.material.shading)
        };
        #[cfg(not(feature = "skinning"))]
        let prog = program_of(n.material.shading);
        self.use_program(prog);
        let m = &n.material;
        let count = self.scene.meshes[mesh.0 as usize].indices.len() as u32;
        self.push_node_header(&n.transform, m, m.shading == Shading::Pbr);
        let o = &mut *self.out;
        #[cfg(feature = "skinning")]
        if let Some(pal) = skinned_palette {
            if m.shading == Shading::Pbr {
                pal.encode(o);
            }
        }
        if m.shading == Shading::Pbr {
            Self::push_pbr_core_uniforms(
                o,
                m,
                self.has_foliage,
                #[cfg(feature = "wear")]
                self.has_wear,
            );
            #[cfg(feature = "spectral-shading")]
            if self.emit_spectral {
                spectral::emit_surface_spectrum(self.scene.surface_spectrum(id), o);
            }
            #[cfg(feature = "sss")]
            if self.sss {
                if m.has_subsurface() {
                    let d = m.burley_d_rgb();
                    let thick = if m.thickness > 0.0 { m.thickness } else { -1.0 };
                    o.push_vec4(Uniform::Subsurface, [d[0], d[1], d[2], thick]);
                    o.push_op3(17, 4, crate::pipeline::THICKNESS_TARGET, 0);
                } else {
                    o.push_vec4_zero(Uniform::Subsurface);
                }
            }
            if self.has_snow {
                o.push_vec4(Uniform::Snow, m.snow);
            }
            #[cfg(feature = "baked-light")]
            if let Some(b) = &self.scene.baked_light {
                let use_lm = n.baked_lightmap && !self.scene.mesh_lightmap_uvs(mesh).is_empty();
                let params = b.scene_uniforms(use_lm)[0];
                o.push_vec4(Uniform::BakedParams, params);
            }
            self.push_pbr_map_uniforms(m, false);
        }
        let o = &mut *self.out;
        if m.double_sided {
            o.push_op1(25, Cull::Off as u32);
        }
        if m.shading == Shading::Pbr {
            if let Some(sec_idx) = choice.secondary {
                let sec_mesh = n.lod_mesh_at(sec_idx);
                let sec_count = self.scene.meshes[sec_mesh.0 as usize].indices.len() as u32;
                o.push_vec4(Uniform::LodFade, [choice.fade, 0.0, 0.0, 0.0]);
                o.bind_and_draw(mesh.0, count);
                o.push_vec4(Uniform::LodFade, [-choice.fade, 0.0, 0.0, 0.0]);
                o.bind_and_draw(sec_mesh.0, sec_count);
                o.push_vec4_zero(Uniform::LodFade);
                if m.double_sided {
                    o.push_op1(25, Cull::Back as u32);
                }
                return;
            }
        }
        o.bind_and_draw(mesh.0, count);
        if m.double_sided {
            o.push_op1(25, Cull::Back as u32);
        }
    }

    #[inline(never)]
    fn push_pbr_core_uniforms(
        o: &mut CommandBuffer,
        m: &crate::scene::Material,
        has_foliage: bool,
        #[cfg(feature = "wear")] has_wear: bool,
    ) {
        let t = &m.maps;
        o.push_vec4s(
            &[
                Uniform::Surface,
                Uniform::Coat,
                Uniform::Sheen,
                Uniform::UvScale,
                Uniform::Film,
            ],
            &[
                [m.roughness, m.metallic, m.transmission, m.ior],
                [
                    m.clearcoat,
                    m.clearcoat_roughness,
                    m.anisotropy,
                    m.anisotropy_rotation,
                ],
                [
                    m.sheen_color[0],
                    m.sheen_color[1],
                    m.sheen_color[2],
                    m.sheen_roughness,
                ],
                [
                    t.uv_scale[0],
                    t.uv_scale[1],
                    t.normal_strength,
                    if m.multiscatter { 1.0 } else { 0.0 },
                ],
                [
                    if m.fresnel_lut.is_some() { 1.0 } else { 0.0 },
                    m.film_thickness_nm,
                    m.film_max_thickness_nm,
                    if m.film_thickness_map.is_some() {
                        -1.0
                    } else {
                        m.film_variation_nm
                    },
                ],
            ],
        );
        if has_foliage {
            let foliage_glow =
                if m.transmission_diffuse > 0.0 && (m.alpha_cutoff > 0.0 || m.double_sided) {
                    0.85
                } else {
                    0.0
                };
            o.push_vec4(
                Uniform::Foliage,
                [
                    m.alpha_cutoff,
                    foliage_glow,
                    if m.double_sided { 1.0 } else { 0.0 },
                    0.0,
                ],
            );
        }
        #[cfg(feature = "wear")]
        if has_wear {
            let is_metal = matches!(m.wear_family, Some(simbiguity_texture::WearFamily::Metal))
                || (m.wear_family.is_none() && m.metallic > 0.5);
            o.push_vec4s(
                &[Uniform::WearBare, Uniform::WearTint],
                &[
                    [m.wear_bare[0], m.wear_bare[1], m.wear_bare[2], 1.0],
                    [
                        m.wear_tint[0],
                        m.wear_tint[1],
                        m.wear_tint[2],
                        if is_metal { 1.0 } else { 0.0 },
                    ],
                ],
            );
        }
        if let Some(lut) = m.fresnel_lut {
            o.push_op1(27, lut.0);
        }
    }

    #[inline(never)]
    fn push_pbr_map_uniforms(&mut self, m: &crate::scene::Material, outdoor: bool) {
        let o = &mut *self.out;
        let t = &m.maps;
        if self.has_triplanar {
            o.push_vec4(
                Uniform::Triplanar,
                [
                    t.uv_offset[0],
                    t.uv_offset[1],
                    t.triplanar_scale,
                    if t.triplanar { 1.0 } else { 0.0 },
                ],
            );
        }
        if self.has_surface_detail {
            let flags = u32::from(t.packed_surface)
                | match t.stochastic {
                    1 => 2,
                    2 => 4,
                    _ => 0,
                }
                | if t.terrain_splat { 8 } else { 0 };
            o.push_vec4(
                Uniform::SurfaceDetail,
                [
                    t.detail_scale,
                    t.detail_strength,
                    t.macro_variation,
                    flags as f32,
                ],
            );
        }
        weather::push_pbr_surface_weather(self.scene, self.has_surface_weather, m, o);
        let tw = t.words();
        o.push_op3(14, tw[0], tw[1], tw[2]);
        let aux_map = if outdoor {
            m.film_thickness_map
        } else {
            m.film_thickness_map.or(t.height)
        };
        if let Some(h) = aux_map {
            o.push_op1(28, h.0);
        }
        let has_parallax = t.height.is_some() || (outdoor && t.terrain_splat);
        let parallax = if m.film_thickness_map.is_none() && has_parallax {
            t.parallax_scale
        } else {
            0.0
        };
        o.push_f32(Uniform::Parallax, parallax);
        o.push_f32(Uniform::TransmissionDiffuse, m.transmission_diffuse);
    }

    #[cfg(feature = "outdoor")]
    #[inline(never)]
    fn push_pbr_material(&mut self, m: &Material) {
        let emissive = if m.shading == Shading::Pbr && self.scene.post.tone == Tone::Filmic {
            m.emissive * exposure(self.scene.ev100) as f32
        } else {
            m.emissive
        };
        let o = &mut *self.out;
        o.push_vec4(
            Uniform::Color,
            [m.color[0], m.color[1], m.color[2], m.alpha],
        );
        o.push_f32(Uniform::Emissive, emissive);
        Self::push_pbr_core_uniforms(
            o,
            m,
            self.has_foliage,
            #[cfg(feature = "wear")]
            self.has_wear,
        );
        #[cfg(feature = "spectral-shading")]
        if self.emit_spectral {
            spectral::emit_surface_spectrum(m.spectrum, o);
        }
        #[cfg(feature = "sss")]
        if self.sss {
            o.push_vec4_zero(Uniform::Subsurface);
        }
        self.push_pbr_map_uniforms(m, true);
    }

    #[cfg(feature = "outdoor")]
    fn draw_terrain(&mut self, terrain: &crate::clipmap::Terrain) {
        self.use_program(Program::Terrain);
        self.push_pbr_material(&terrain.material);
        if terrain.material.maps.terrain_splat && self.has_triplanar {
            // Pass floating-origin-wrapped world XZ so layered terrain textures
            // stay world-locked across 1 m floating-origin snaps.
            let wrap = |v: f64| (v - simbiguity_math::float::floor(v / 1024.0) * 1024.0) as f32;
            let ox = wrap(self.origin.x);
            let oz = wrap(self.origin.z);
            let scale = terrain.material.maps.triplanar_scale.max(0.02);
            self.out.push_vec4(Uniform::Triplanar, [ox, oz, scale, 1.0]);
        }
        let cfg = &terrain.clipmap.config;
        let half_n = (cfg.validated_grid_size() / 2) as f32;
        let span = (cfg.max_height - cfg.min_height).max(1e-3) as f32;
        let levels = terrain.clipmap.levels.len() as f32;
        let debug = if terrain.debug_rings { 1.0 } else { 0.0 };
        self.out.push_vec4(
            Uniform::TerrainHeight,
            [cfg.min_height as f32, span, levels, debug],
        );
        let center_count = self
            .scene
            .meshes
            .get(terrain.center_mesh.0 as usize)
            .map_or(0, |m| m.indices.len() as u32);
        let slices = terrain.clipmap.ring_slices;
        let active = terrain
            .clipmap
            .active_levels
            .min(terrain.clipmap.levels.len());
        for lv in &terrain.clipmap.levels[..active] {
            let (wx, wz) = lv.world_origin();
            let rx = (wx - self.origin.x) as f32;
            let rz = (wz - self.origin.z) as f32;
            let t = lv.tile_size as i64;
            let mod_gx = lv.origin_gx.rem_euclid(t) as f32;
            let mod_gz = lv.origin_gz.rem_euclid(t) as f32;
            self.out.push_vec4s(
                &[Uniform::TerrainRing, Uniform::TerrainAtlas],
                &[
                    [rx, rz, lv.spacing as f32, half_n],
                    [mod_gx, mod_gz, lv.tile_size as f32, lv.level as f32],
                ],
            );
            if lv.level == 0 {
                self.out.bind_and_draw(terrain.center_mesh.0, center_count);
            } else {
                self.out
                    .bind_and_draw(terrain.ring_mesh.0, slices.outer_count);
                let (trim_first, trim_count) = slices.trims[lv.trim_index()];
                if trim_count > 0 {
                    self.out.push_op2(8, trim_count, trim_first);
                }
            }
        }
    }

    #[cfg(feature = "outdoor")]
    fn draw_instance_set(
        &mut self,
        set: &crate::scene::InstanceSet,
        frustums: &[Frustum],
        world_eye: Vec3,
        buf: &mut FrameBuf,
    ) {
        let Some(base_mesh) = self.scene.meshes.get(set.mesh.0 as usize) else {
            return;
        };
        let bounds = base_mesh.bounds();
        let r_base = ((bounds.max - bounds.min).length() * 0.5).max(0.25);
        let num_buckets = 1 + set.lods.len();
        if buf.inst_buckets.len() < num_buckets {
            buf.inst_buckets.resize_with(num_buckets, Vec::new);
        }
        for b in buf.inst_buckets.iter_mut().take(num_buckets) {
            b.clear();
        }
        buf.impostor_instances.clear();

        let origin = self.origin;
        let lod_scale = self.lod_scale;
        let impostor_level = num_buckets;

        for t in &set.transforms {
            let r = r_base * t.scale.max(0.0);
            let ext = Vec3::new(r, r, r);
            let aabb = Aabb {
                min: t.translation - ext,
                max: t.translation + ext,
            };
            if !frustums.iter().any(|f| f.intersects_aabb(&aabb)) {
                buf.last_instance_stats.culled += 1;
                continue;
            }
            let d = (t.translation - world_eye).length();
            let px = if d <= r {
                f64::INFINITY
            } else {
                r / d * lod_scale
            };
            let choice = set.lod_choice(px, crate::cull::DEFAULT_LOD_FADE_BAND);
            let mut packed = t.pack(origin);
            if choice.primary >= impostor_level {
                packed[11] = 1.0;
                buf.impostor_instances.push(packed);
                buf.last_instance_stats.impostors += 1;
            } else {
                if let Some(sec) = choice.secondary {
                    packed[11] = choice.fade;
                    buf.inst_buckets[choice.primary].push(packed);
                    let mut sec_packed = packed;
                    sec_packed[11] = -choice.fade;
                    if sec >= impostor_level {
                        buf.impostor_instances.push(sec_packed);
                    } else {
                        buf.inst_buckets[sec].push(sec_packed);
                    }
                } else {
                    packed[11] = 1.0;
                    buf.inst_buckets[choice.primary].push(packed);
                }
                if choice.primary == 0 {
                    buf.last_instance_stats.lod0 += 1;
                } else {
                    buf.last_instance_stats.lod_coarse += 1;
                }
            }
        }

        let any_mesh = buf
            .inst_buckets
            .iter()
            .take(num_buckets)
            .any(|b| !b.is_empty());
        if any_mesh {
            self.use_program(Program::InstancedXform);
            self.push_pbr_material(&set.material);
            if set.material.double_sided {
                self.out.push_op1(25, Cull::Off as u32);
            }
            for lod in 0..num_buckets {
                if buf.inst_buckets[lod].is_empty() {
                    continue;
                }
                let mesh_id = if lod == 0 {
                    set.mesh
                } else {
                    set.lods[lod - 1].mesh
                };
                let count = self
                    .scene
                    .meshes
                    .get(mesh_id.0 as usize)
                    .map_or(0, |m| m.indices.len() as u32);
                if count == 0 {
                    continue;
                }
                self.out.push_op1(7, mesh_id.0);
                self.out
                    .push_draw_instanced_transforms(count, &buf.inst_buckets[lod]);
            }
            if set.material.double_sided {
                self.out.push_op1(25, Cull::Back as u32);
            }
        }

        if let (false, Some(imp)) = (buf.impostor_instances.is_empty(), set.impostor) {
            let quad_count = self
                .scene
                .meshes
                .get(imp.quad_mesh.0 as usize)
                .map_or(0, |m| m.indices.len() as u32);
            if quad_count > 0 {
                self.use_program(Program::Impostor);
                crate::frame_outdoor::encode_impostor_draw(
                    self.out,
                    &set.material,
                    &imp,
                    quad_count,
                    &buf.impostor_instances,
                );
            }
        }
    }

    #[cfg(feature = "outdoor")]
    fn draw_grass(
        &mut self,
        grass: &crate::scene::GrassLayer,
        frustums: &[Frustum],
        world_eye: Vec3,
        buf: &mut FrameBuf,
    ) {
        let Some(mesh) = self.scene.meshes.get(grass.mesh.0 as usize) else {
            return;
        };
        let count = mesh.indices.len() as u32;
        if count == 0 {
            return;
        }
        if buf.inst_buckets.is_empty() {
            buf.inst_buckets.push(Vec::new());
        }
        let packed = &mut buf.inst_buckets[0];
        let (thin_active, thin_end) = crate::frame_outdoor::pack_grass_instances_multi(
            grass,
            frustums,
            world_eye,
            self.origin,
            packed,
        );
        if packed.is_empty() {
            return;
        }

        self.use_program(Program::Grass);
        self.push_pbr_material(&grass.material);
        crate::frame_outdoor::encode_grass_draw(
            self.out,
            grass,
            self.origin,
            thin_active,
            thin_end,
            count,
            packed,
        );
    }

    #[cfg(feature = "outdoor")]
    fn draw_ocean(&mut self, ocean: &crate::ocean::OceanLayer) {
        self.use_program(Program::Ocean);
        self.push_pbr_material(&ocean.material);
        crate::ocean::encode_ocean_draws(self.out, self.scene, self.origin, ocean);
    }

    #[cfg(feature = "transmission")]
    fn draw_transmissive(&mut self, id: NodeId) {
        let mesh = self.lod_mesh(id);
        let n = &self.scene.nodes[id.0];
        let m = &n.material;
        let count = self.scene.meshes[mesh.0 as usize].indices.len() as u32;
        let sigma = m.sigma_a();
        self.push_node_header(&n.transform, m, true);
        let o = &mut *self.out;
        o.push_vec4s(
            &[Uniform::Surface, Uniform::Volume],
            &[
                [m.roughness, m.metallic, m.transmission, m.ior],
                [
                    sigma[0] as f32,
                    sigma[1] as f32,
                    sigma[2] as f32,
                    m.dispersion,
                ],
            ],
        );
        weather::push_glass_rain(self.scene, self.has_surface_weather, m, o);
        o.bind_and_draw(mesh.0, count);
    }
}

/// Returns the active volumetric cloud layer when the physical camera is on
/// and cloud cover is non-zero.
#[cfg(feature = "clouds")]
fn active_clouds(scene: &Scene) -> Option<&crate::clouds::CloudLayer> {
    (scene.post.tone == Tone::Filmic)
        .then(|| scene.clouds.as_ref().filter(|c| c.is_active()))
        .flatten()
}

/// Clear colour for the main scene pass: transparent black when active
/// volumetric clouds will fill the sky background, `scene.clear` otherwise.
fn scene_clear_color(scene: &Scene) -> [f32; 4] {
    #[cfg(feature = "clouds")]
    if active_clouds(scene).is_some() {
        return [0.0, 0.0, 0.0, 0.0];
    }
    scene.clear
}

/// Returns `true` when any visible opaque node uses subsurface scattering
/// (always `false` when the `sss` feature is disabled).
#[cfg(feature = "sss")]
fn scene_has_sss(scene: &Scene, opaque: &[usize]) -> bool {
    opaque
        .iter()
        .any(|&i| scene.nodes[i].material.has_subsurface())
}

#[cfg(not(feature = "sss"))]
fn scene_has_sss(_scene: &Scene, _opaque: &[usize]) -> bool {
    false
}

/// Returns `true` when outdoor terrain or transform-instanced sets use
/// triplanar projection or a UV offset (always `false` when the `outdoor`
/// feature is disabled).
#[cfg(feature = "outdoor")]
fn has_outdoor_triplanar(scene: &Scene) -> bool {
    scene
        .terrain
        .as_ref()
        .is_some_and(|t| t.material.has_triplanar())
        || scene
            .instance_sets
            .iter()
            .any(|s| s.material.has_triplanar())
}

#[cfg(not(feature = "outdoor"))]
fn has_outdoor_triplanar(_scene: &Scene) -> bool {
    false
}

/// Returns `true` when outdoor terrain, instanced sets, grass, or ocean use
/// surface-detail, packed surface maps, stochastic anti-tiling, or layered
/// terrain splatting (`Uniform::SurfaceDetail`; always `false` when `outdoor`
/// is disabled).
#[cfg(feature = "outdoor")]
fn has_outdoor_surface_detail(scene: &Scene) -> bool {
    scene
        .terrain
        .as_ref()
        .is_some_and(|t| t.material.has_surface_detail())
        || scene
            .instance_sets
            .iter()
            .any(|s| s.material.has_surface_detail())
        || scene
            .grass
            .as_ref()
            .is_some_and(|g| g.material.has_surface_detail())
        || scene
            .ocean
            .as_ref()
            .is_some_and(|o| o.material.has_surface_detail())
}

#[cfg(not(feature = "outdoor"))]
fn has_outdoor_surface_detail(_scene: &Scene) -> bool {
    false
}

#[cfg(feature = "outdoor")]
fn has_outdoor_foliage(scene: &Scene) -> bool {
    scene
        .instance_sets
        .iter()
        .any(|s| s.material.alpha_cutoff > 0.0 || s.material.double_sided)
        || scene
            .grass
            .as_ref()
            .is_some_and(|g| g.material.alpha_cutoff > 0.0 || g.material.double_sided)
}

#[cfg(not(feature = "outdoor"))]
fn has_outdoor_foliage(_scene: &Scene) -> bool {
    false
}

/// About how many pixels tall a box looks from `eye`: the sphere around
/// it, of radius `r` at distance `d`, spans `r / (d · tan(fov/2))` of the
/// viewport height. `scale` is height ÷ tan(fov/2). Inside the sphere it
/// fills the screen (infinite).
pub fn screen_pixels(bounds: &crate::pick::Aabb, eye: Vec3, scale: f64) -> f64 {
    let centre = (bounds.min + bounds.max) * 0.5;
    let r = (bounds.max - bounds.min).length() * 0.5;
    let d = (centre - eye).length();
    if d <= r {
        return f64::INFINITY;
    }
    r / d * scale
}

fn program_of(s: Shading) -> Program {
    match s {
        Shading::Unlit => Program::Unlit,
        Shading::Lit => Program::Lit,
        Shading::Glow => Program::Glow,
        Shading::Pbr => Program::Pbr,
    }
}

/// Squared distance from the eye to a node's origin, for back-to-front sorting.
fn depth(n: &Node, eye: Vec3) -> f64 {
    let p = n.transform.transform_point(Vec3::ZERO);
    (p - eye).length_squared()
}

/// `m` narrowed to the `f32`s the GPU takes, column-major like [`Mat4`].
pub(crate) fn mat(m: &Mat4) -> [f32; 16] {
    let mut out = [0.0; 16];
    for (o, v) in out.iter_mut().zip(m.m.iter()) {
        *o = *v as f32;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::OrbitCamera;
    use crate::commands::Command;
    use crate::mesh::Mesh;
    use crate::scene::{Instances, LightSource, Material};
    use alloc::vec;

    /// Opaque lit and unlit boxes, two glass boxes at different depths, a lit and an unlit halo, one hidden box.
    fn scene() -> Scene {
        let mut s = Scene::new();
        let m = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let at = |z: f64| Mat4::translation(Vec3::new(0.0, 0.0, z));
        s.add_node(m, at(0.0), Material::lit([1.0; 3]));
        s.add_node(m, at(0.0), Material::unlit([1.0; 3]));
        s.add_node(m, at(3.0), Material::lit([1.0; 3]).with_alpha(0.5));
        s.add_node(m, at(-3.0), Material::lit([1.0; 3]).with_alpha(0.5));
        s.add_node(m, at(0.0), Material::glow([1.0; 3], 0.8));
        s.add_node(m, at(0.0), Material::glow([1.0; 3], 0.0));
        let hidden = s.add_node(m, at(0.0), Material::lit([1.0; 3]));
        s.node_mut(hidden).visible = false;
        s
    }

    fn eye() -> Vec3 {
        Vec3::new(0.0, 0.0, 10.0)
    }

    /// Opaque nodes are grouped by program, unlit before lit, and hidden nodes are left out.
    #[test]
    fn opaque_nodes_group_by_program() {
        let s = scene();
        let mut buf = FrameBuf::new();
        draw_order(&s, eye(), &mut buf);
        let shading: Vec<Shading> = buf
            .opaque
            .iter()
            .map(|&i| s.nodes[i].material.shading)
            .collect();
        assert_eq!(shading, [Shading::Unlit, Shading::Lit]);
    }

    /// Glass is drawn back to front: the far box before the near one.
    #[test]
    fn glass_is_sorted_back_to_front() {
        let s = scene();
        let mut buf = FrameBuf::new();
        draw_order(&s, eye(), &mut buf);
        let z: Vec<f64> = buf
            .glass
            .iter()
            .map(|&i| s.nodes[i].transform.get(2, 3))
            .collect();
        assert_eq!(z, [-3.0, 3.0]);
    }

    /// Only lit halos are drawn.
    #[test]
    fn unlit_glows_are_skipped() {
        let s = scene();
        let mut buf = FrameBuf::new();
        draw_order(&s, eye(), &mut buf);
        assert_eq!(buf.glows.len(), 1);
        assert_eq!(s.nodes[buf.glows[0]].material.emissive, 0.8);
    }

    fn encode(s: &Scene) -> Vec<crate::commands::Command> {
        let mut out = CommandBuffer::new();
        let mut buf = FrameBuf::new();
        encode_frame(s, &OrbitCamera::default(), 640, 400, &mut buf, &mut out);
        CommandBuffer::decode(out.words()).unwrap()
    }

    /// A frame's scene pass starts with the viewport and a clear (after
    /// any render targets it declares), the frame ends with blending off
    /// and depth writes back on, and every visible lit node is drawn.
    #[test]
    fn frame_brackets_its_passes() {
        let cs = encode(&scene());
        let vp = cs
            .iter()
            .position(|c| *c == Command::Viewport(640, 400))
            .unwrap();
        assert!(cs[..vp]
            .iter()
            .all(|c| matches!(c, Command::CreateTarget { .. } | Command::BindTarget(_))));
        assert!(matches!(cs[vp + 1], Command::Clear(_)));
        let blend_off = cs
            .iter()
            .rposition(|c| *c == Command::SetBlend(Blend::Off))
            .unwrap();
        let depth_on = Command::SetDepth {
            test: true,
            write: true,
        };
        assert_eq!(cs.last(), Some(&depth_on));
        assert!(!cs[blend_off..]
            .iter()
            .any(|c| matches!(c, Command::SetBlend(b) if *b != Blend::Off)));
        let draws = cs
            .iter()
            .filter(|c| matches!(c, Command::DrawIndexed { .. }))
            .count();
        assert_eq!(draws, 2 + 2 + 1);
        assert!(cs.contains(&Command::SetBlend(Blend::Alpha)));
        assert!(cs.contains(&Command::SetBlend(Blend::Additive)));
    }

    /// Each program is bound once per pass, not once per node.
    #[test]
    fn programs_are_bound_only_on_change() {
        let mut s = Scene::new();
        let m = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        for _ in 0..3 {
            s.add_node(m, Mat4::IDENTITY, Material::lit([1.0; 3]));
        }
        let binds = encode(&s)
            .iter()
            .filter(|c| matches!(c, Command::SetProgram(_)))
            .count();
        assert_eq!(binds, 1);
    }

    /// Instanced particles draw once with every offset; an empty set draws nothing and skips the additive pass.
    #[test]
    fn instances_draw_in_one_call() {
        let mut s = Scene::new();
        let m = s.add_mesh(Mesh::sphere(1.0, 4, 6));
        s.instances.push(Instances {
            mesh: m,
            material: Material::unlit([1.0; 3]),
            scale: 0.1,
            offsets: vec![],
        });
        assert!(!encode(&s).contains(&Command::SetBlend(Blend::Additive)));
        s.instances[0].offsets = vec![Vec3::X, Vec3::Y];
        let cs = encode(&s);
        let inst: Vec<&Command> = cs
            .iter()
            .filter(|c| matches!(c, Command::DrawInstanced { .. }))
            .collect();
        assert_eq!(
            inst,
            [&Command::DrawInstanced {
                count: s.meshes[0].indices.len() as u32,
                offsets: vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            }]
        );
        assert!(cs.contains(&Command::SetProgram(Program::Instanced)));
        assert!(cs.contains(&Command::SetUniformF32(Uniform::Scale, 0.1)));
    }

    /// Bloom spreads the light of glowing things into their surroundings, and
    /// it costs several full-screen passes per frame. In the display look, a
    /// frame with nothing glowing would pay for an effect that barely changes
    /// a pixel, so it only runs the HDR pipeline (ending in one tone-map pass)
    /// when a lit halo or a particle is actually drawn, and then exactly once.
    /// The physical camera always runs it: its tone curve is not optional.
    #[test]
    fn bloom_is_requested_only_when_something_glows() {
        let blooms = |s: &Scene| {
            encode(s)
                .iter()
                .filter(|c| **c == Command::FullscreenPass(Program::Tonemap))
                .count()
        };

        let mut plain = Scene::new();
        let m = plain.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        plain.add_node(m, Mat4::IDENTITY, Material::lit([1.0; 3]));
        plain.add_node(m, Mat4::IDENTITY, Material::glow([1.0; 3], 0.0));
        assert_eq!(blooms(&plain), 0, "an unlit halo gives off no light");
        let mut camera = plain.clone();
        camera.post = crate::pipeline::Post::filmic();
        assert_eq!(blooms(&camera), 1, "a physical camera always tone-maps");

        assert_eq!(blooms(&scene()), 1, "one lit halo asks for bloom once");

        let mut sparks = Scene::new();
        let m = sparks.add_mesh(Mesh::sphere(1.0, 4, 6));
        sparks.instances.push(Instances {
            mesh: m,
            material: Material::unlit([1.0; 3]),
            scale: 0.1,
            offsets: vec![Vec3::X],
        });
        assert_eq!(blooms(&sparks), 1, "particles glow, so they bloom");
    }

    /// A zero-size viewport is drawn as one pixel rather than dividing by zero.
    #[test]
    fn zero_viewport_is_clamped() {
        let mut out = CommandBuffer::new();
        let mut buf = FrameBuf::new();
        encode_frame(
            &Scene::new(),
            &OrbitCamera::default(),
            0,
            0,
            &mut buf,
            &mut out,
        );
        assert_eq!(
            CommandBuffer::decode(out.words()).unwrap()[0],
            Command::Viewport(1, 1)
        );
    }

    /// Verifies that FrameBuf and CommandBuffer retain their memory allocations across consecutive frames, preventing steady-state allocation overhead.
    #[test]
    fn frame_buf_reuses_allocations() {
        let s = scene();
        let mut out = CommandBuffer::new();
        let mut buf = FrameBuf::new();
        encode_frame(&s, &OrbitCamera::default(), 640, 400, &mut buf, &mut out);

        let buf_cap = buf.capacity();
        let out_cap = out.capacity();
        assert!(buf_cap > 0);
        assert!(out_cap > 0);

        for _ in 0..100 {
            encode_frame(&s, &OrbitCamera::default(), 640, 400, &mut buf, &mut out);
            assert_eq!(buf.capacity(), buf_cap);
            assert_eq!(out.capacity(), out_cap);
        }
    }

    /// A PBR scene with `lights` point bulbs and two PBR boxes of
    /// different roughness.
    fn pbr_scene(lights: usize) -> Scene {
        let mut s = Scene::new();
        s.ev100 = 4.0;
        s.ambient_lux = 18.0;
        let m = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        s.add_node(m, Mat4::IDENTITY, Material::pbr([0.5; 3], 0.8, 0.0));
        s.add_node(m, Mat4::IDENTITY, Material::pbr([0.9; 3], 0.2, 1.0));
        for i in 0..lights {
            s.lights.push(LightSource::Point {
                position: Vec3::new(i as f64, 2.0, 0.0),
                lumens: 800.0,
                range: f64::INFINITY,
                color: [1.0; 3],
            });
        }
        s
    }

    fn light_counts(cs: &[Command]) -> Vec<usize> {
        cs.iter()
            .filter_map(|c| match c {
                Command::SetLights(ls) => Some(ls.len()),
                _ => None,
            })
            .collect()
    }

    /// A lit projector's picture is bound right after the lights it
    /// belongs to, so the shader samples the right texture; a frame with
    /// no projector binds none and leaves the executor's white default.
    #[test]
    fn a_projector_binds_its_picture_after_the_lights() {
        let mut s = pbr_scene(1);
        let pic = s.add_texture(crate::Texture {
            width: 1,
            height: 1,
            pixels: vec![255; 4],
            srgb: true,
        });
        s.lights.push(LightSource::Projector {
            position: Vec3::new(0.0, 1.5, 3.0),
            direction: Vec3::new(0.0, 0.0, -1.0),
            lux: 0.05,
            throw: 3.0,
            half_width: 0.5,
            half_height: 0.33,
            image: pic,
            blur: 0.0,
            range: f64::INFINITY,
            color: [1.0; 3],
        });
        let cs = encode(&s);
        let at = cs
            .iter()
            .position(|c| *c == Command::BindProjector(pic.0))
            .expect("the projector's picture is bound");
        assert!(matches!(cs[at - 1], Command::SetLights(ref ls) if ls.len() == 2));
        let plain = encode(&pbr_scene(1));
        assert!(!plain.iter().any(|c| matches!(c, Command::BindProjector(_))));
    }

    /// Binding the PBR program also sends the camera exposure (EV₁₀₀ 4 →
    /// 1 / (1.2 × 2⁴) = 1/19.2), the ambient lux and the light array, once
    /// per bind rather than once per object, since they are the same for
    /// every surface in the frame.
    #[test]
    fn pbr_bind_sends_exposure_ambient_and_lights_once() {
        let cs = encode(&pbr_scene(1));
        assert!(cs.contains(&Command::SetProgram(Program::Pbr)));
        let exposures: Vec<&Command> = cs
            .iter()
            .filter(|c| matches!(c, Command::SetUniformF32(Uniform::Exposure, _)))
            .collect();
        assert_eq!(
            exposures,
            [&Command::SetUniformF32(
                Uniform::Exposure,
                (1.0 / 19.2_f64) as f32
            )]
        );
        assert!(cs.contains(&Command::SetUniformF32(Uniform::Ambient, 18.0)));
        assert_eq!(light_counts(&cs), [1]);
    }

    /// Every PBR object carries its own roughness and metalness in the
    /// `Surface` uniform, so a rough wooden box and a polished metal box
    /// can share one program.
    #[test]
    fn each_pbr_node_sends_its_surface() {
        let cs = encode(&pbr_scene(1));
        let surfaces: Vec<&Command> = cs
            .iter()
            .filter(|c| matches!(c, Command::SetUniformVec4(Uniform::Surface, _)))
            .collect();
        assert_eq!(surfaces.len(), 2);
        assert!(cs.contains(&Command::SetUniformVec4(
            Uniform::Surface,
            [0.8, 0.0, 0.0, 1.5]
        )));
        assert!(cs.contains(&Command::SetUniformVec4(
            Uniform::Surface,
            [0.2, 1.0, 0.0, 1.5]
        )));
    }

    /// The shader has room for eight lights. A scene with ten still makes a
    /// valid frame: the first eight are sent and the rest left out, rather
    /// than producing a frame the decoder would refuse.
    #[test]
    fn more_than_eight_lights_are_truncated_to_eight() {
        assert_eq!(light_counts(&encode(&pbr_scene(8))), [MAX_LIGHTS]);
        assert_eq!(light_counts(&encode(&pbr_scene(10))), [MAX_LIGHTS]);
    }

    /// Scenes without PBR objects send no exposure, surface or lights, so
    /// the older Lit demos produce exactly the frames they always did.
    #[test]
    fn lit_scenes_send_no_pbr_uniforms() {
        let cs = encode(&scene());
        assert!(light_counts(&cs).is_empty());
        assert!(!cs
            .iter()
            .any(|c| matches!(c, Command::SetUniformF32(Uniform::Exposure, _))));
        assert!(!cs
            .iter()
            .any(|c| matches!(c, Command::SetUniformVec4(Uniform::Surface, _))));
        assert!(!cs.iter().any(|c| matches!(c, Command::BindTextures(_))));
    }

    /// A textured PBR object sends its texture repeats and normal strength
    /// (`UvScale`) and binds its three textures before it is drawn; an
    /// untextured PBR object binds "no texture" in every slot, so it never
    /// inherits the previous object's maps.
    #[test]
    fn pbr_nodes_bind_their_textures() {
        let mut s = pbr_scene(1);
        let tex = s.add_texture(crate::Texture {
            width: 1,
            height: 1,
            pixels: vec![255; 4],
            srgb: true,
        });
        let maps = crate::Maps {
            albedo: Some(tex),
            uv_scale: [4.0, 2.0],
            normal_strength: 0.5,
            ..crate::Maps::NONE
        };
        s.nodes[0].material = s.nodes[0].material.with_maps(maps);
        let cs = encode(&s);
        assert!(cs.contains(&Command::SetUniformVec4(
            Uniform::UvScale,
            [4.0, 2.0, 0.5, 0.0]
        )));
        let binds: Vec<&Command> = cs
            .iter()
            .filter(|c| matches!(c, Command::BindTextures(_)))
            .collect();
        assert_eq!(
            binds,
            [
                &Command::BindTextures([tex.0, crate::NO_TEXTURE, crate::NO_TEXTURE]),
                &Command::BindTextures([crate::NO_TEXTURE; 3]),
            ]
        );
        let bind = cs
            .iter()
            .position(|c| matches!(c, Command::BindTextures(_)));
        let draw = cs
            .iter()
            .position(|c| matches!(c, Command::DrawIndexed { .. }));
        assert!(bind < draw);
    }

    /// One unit box at `at`, seen by a walker at the origin (eye 1.6 m up)
    /// looking toward −z, culled by the walker's frustum alone; the frame's
    /// commands.
    fn culled_frame_with_box_at(at: Vec3) -> Vec<Command> {
        use crate::camera::FirstPersonCamera;
        use crate::portals::{view_frustum, Visibility};
        let mut s = Scene::new();
        let m = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        s.add_node(m, Mat4::translation(at), Material::lit([1.0; 3]));
        let cam = FirstPersonCamera::default();
        let visible = Visibility::frustum_only(&s, &view_frustum(&cam.view_projection(1.6)));
        let mut out = CommandBuffer::new();
        encode_frame_culled(&s, &cam, 640, 400, &visible, &mut FrameBuf::new(), &mut out);
        CommandBuffer::decode(out.words()).unwrap()
    }

    fn draw_count(cs: &[Command]) -> usize {
        cs.iter()
            .filter(|c| matches!(c, Command::DrawIndexed { .. }))
            .count()
    }

    /// Acceptance: a box 5 m behind the camera is wholly outside the near
    /// plane, so frustum culling drops it: zero draws are emitted.
    #[test]
    fn box_behind_camera_is_culled() {
        let cs = culled_frame_with_box_at(Vec3::new(0.0, 1.6, 5.0));
        assert_eq!(draw_count(&cs), 0);
    }

    /// The control for the test above: the same box 5 m in front is drawn
    /// once, so the zero there is culling, not a broken frame.
    #[test]
    fn box_in_front_of_camera_is_drawn() {
        let cs = culled_frame_with_box_at(Vec3::new(0.0, 1.6, -5.0));
        assert_eq!(draw_count(&cs), 1);
    }

    /// `draw_order_kept` with no mask is `draw_order`; with a mask it keeps
    /// only the marked nodes, and nodes past the end of a short mask are
    /// dropped (an out-of-date mask never draws by accident).
    #[test]
    fn draw_order_kept_applies_the_mask() {
        let s = scene();
        let (mut all, mut none) = (FrameBuf::new(), FrameBuf::new());
        draw_order(&s, eye(), &mut all);
        draw_order_kept(&s, eye(), None, &mut none);
        assert_eq!((&all.opaque, &all.glass), (&none.opaque, &none.glass));
        let mut kept = FrameBuf::new();
        draw_order_kept(&s, eye(), Some(&[false, true]), &mut kept);
        assert_eq!(kept.opaque, [1]);
        assert!(kept.glass.is_empty() && kept.glows.is_empty());
    }

    /// A box with half-diagonal r = √3 / 2 ≈ 0.866 m, 10 m away, on a
    /// screen whose scale (height ÷ tan(fov/2)) is 1000 px, is about
    /// 0.866 / 10 × 1000 ≈ 86.6 px tall. From inside it, it fills the
    /// screen.
    #[test]
    fn screen_pixels_by_size_over_distance() {
        let b = crate::pick::Aabb {
            min: Vec3::new(-0.5, -0.5, -10.5),
            max: Vec3::new(0.5, 0.5, -9.5),
        };
        let px = screen_pixels(&b, Vec3::ZERO, 1000.0);
        assert!((px - 3f64.sqrt() / 2.0 * 100.0).abs() < 1e-9);
        assert_eq!(
            screen_pixels(&b, Vec3::new(0.0, 0.0, -10.0), 1000.0),
            f64::INFINITY
        );
    }

    /// A far node with levels of detail binds its coarse mesh, not the full
    /// one: level of detail happens inside the frame compiler.
    #[test]
    fn far_nodes_draw_their_coarse_mesh() {
        let mut s = Scene::new();
        let full = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let coarse = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let n = s.add_node(
            full,
            Mat4::translation(Vec3::new(0.0, 0.0, -80.0)),
            Material::lit([1.0; 3]),
        );
        s.node_mut(n).lod = vec![crate::scene::LodLevel {
            mesh: coarse,
            below_pixels: 40.0,
        }];
        let cam = OrbitCamera {
            distance: 10.0,
            ..OrbitCamera::default()
        };
        let mut out = CommandBuffer::new();
        encode_frame(&s, &cam, 640, 400, &mut FrameBuf::new(), &mut out);
        let cs = CommandBuffer::decode(out.words()).unwrap();
        assert!(cs.contains(&Command::BindMesh(coarse.0)));
        assert!(!cs.contains(&Command::BindMesh(full.0)));
    }

    /// After culling, only the lights the visibility picked are sent: of
    /// ten bulbs, picking bulbs 2 and 7 sends exactly two.
    #[test]
    fn culled_frames_send_only_the_picked_lights() {
        use crate::portals::Visibility;
        let s = pbr_scene(10);
        let visible = Visibility {
            nodes: vec![true; s.nodes.len()],
            lights: vec![2, 7],
            ..Visibility::default()
        };
        let mut out = CommandBuffer::new();
        encode_frame_culled(
            &s,
            &OrbitCamera::default(),
            640,
            400,
            &visible,
            &mut FrameBuf::new(),
            &mut out,
        );
        let cs = CommandBuffer::decode(out.words()).unwrap();
        assert_eq!(light_counts(&cs), [2]);
    }

    /// Culling and shadows together: when the visibility sends only bulb 1
    /// of two, and bulb 1 casts shadows, the one light sent still reads
    /// slot 0 + 1 = 1 in word 14. A light keeps its scene index through
    /// culling, so it never reads another light's shadow map.
    #[test]
    fn culled_lights_keep_their_shadow_slot() {
        use crate::portals::Visibility;
        let mut s = pbr_scene(2);
        s.shadows.push(crate::shadow::Shadow {
            light: 1,
            size: 0.03,
        });
        let visible = Visibility {
            nodes: vec![true; s.nodes.len()],
            lights: vec![1],
            ..Visibility::default()
        };
        let mut out = CommandBuffer::new();
        encode_frame_culled(
            &s,
            &OrbitCamera::default(),
            640,
            400,
            &visible,
            &mut FrameBuf::new(),
            &mut out,
        );
        let cs = CommandBuffer::decode(out.words()).unwrap();
        let words: Vec<f32> = cs
            .iter()
            .find_map(|c| match c {
                Command::SetLights(ls) => Some(ls.iter().map(|l| l[14]).collect()),
                _ => None,
            })
            .unwrap();
        assert_eq!(words, [1.0]);
    }

    /// Shadows are drawn before the picture: every shadow map is finished
    /// and bound before the main pass sets its viewport, and in the light
    /// array the bulb that casts shadows reads slot 0 + 1 = 1 in word 14
    /// while the one that does not reads 0.
    #[test]
    fn shadow_maps_come_first_and_lights_name_their_slot() {
        let mut s = pbr_scene(2);
        s.shadows.push(crate::shadow::Shadow {
            light: 1,
            size: 0.03,
        });
        let cs = encode(&s);
        let bound = cs
            .iter()
            .position(|c| matches!(c, Command::BindShadow { slot: 0, .. }))
            .unwrap();
        let main = cs
            .iter()
            .position(|c| *c == Command::Viewport(640, 400))
            .unwrap();
        assert!(bound < main);
        let words: Vec<f32> = cs
            .iter()
            .find_map(|c| match c {
                Command::SetLights(ls) => Some(ls.iter().map(|l| l[14]).collect()),
                _ => None,
            })
            .unwrap();
        assert_eq!(words, [0.0, 1.0]);
        assert!(cs.contains(&Command::SetProgram(Program::Depth)));
    }

    /// Without any shadow-casting light, a frame has no depth passes at
    /// all, so scenes from before shadows existed cost exactly what they did.
    #[test]
    fn no_shadows_no_depth_program() {
        let cs = encode(&pbr_scene(2));
        assert!(!cs.contains(&Command::SetProgram(Program::Depth)));
        assert!(!cs.iter().any(|c| matches!(c, Command::BindShadow { .. })));
    }

    fn view_projs(cs: &[Command]) -> Vec<[f32; 16]> {
        cs.iter()
            .filter_map(|c| match c {
                Command::SetUniformMat4(Uniform::ViewProj, m) => Some(*m),
                _ => None,
            })
            .collect()
    }

    /// With TAA on, a frame that would otherwise go straight to the screen
    /// (display look, nothing glowing) runs the HDR pipeline and its TAA
    /// pass, and each frame's camera is nudged by a different sub-pixel:
    /// the view-projection differs from frame to frame of a still camera.
    #[test]
    fn taa_frames_jitter_the_camera_and_run_the_taa_pass() {
        let mut s = pbr_scene(1);
        s.post = crate::Post::default().with_taa(true);
        let mut buf = FrameBuf::new();
        let mut frame = || {
            let mut out = CommandBuffer::new();
            encode_frame(&s, &OrbitCamera::default(), 640, 400, &mut buf, &mut out);
            CommandBuffer::decode(out.words()).unwrap()
        };
        let (a, b) = (frame(), frame());
        assert!(a.contains(&Command::FullscreenPass(Program::Taa)));
        assert_ne!(view_projs(&a)[0], view_projs(&b)[0]);
        assert_eq!(buf.taa.frame(), 2);
    }

    /// With TAA off, the camera is never jittered (two frames send the
    /// same view-projection), no TAA pass runs and the history is cleared,
    /// so switching TAA back on starts from a fresh history.
    #[test]
    fn frames_without_taa_are_unjittered_and_reset_history() {
        let s = pbr_scene(1);
        let mut buf = FrameBuf::new();
        buf.taa.begin(&Mat4::IDENTITY, 640, 400);
        let mut frame = || {
            let mut out = CommandBuffer::new();
            encode_frame(&s, &OrbitCamera::default(), 640, 400, &mut buf, &mut out);
            CommandBuffer::decode(out.words()).unwrap()
        };
        let (a, b) = (frame(), frame());
        assert!(!a.contains(&Command::FullscreenPass(Program::Taa)));
        assert_eq!(view_projs(&a), view_projs(&b));
        assert_eq!(buf.taa.frame(), 0);
    }

    /// A mesh listed in `dynamic_meshes` (a cloth) gets an UpdateMesh with
    /// its current vertices before anything is drawn, so every pass,
    /// shadows included, sees this frame's shape. Ordinary meshes get none:
    /// their vertices were uploaded once and never change.
    #[test]
    fn dynamic_meshes_are_updated_before_any_drawing() {
        let mut s = scene();
        let cloth = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        s.dynamic_meshes.push(cloth);
        let mut buf = FrameBuf::new();
        let mut out = CommandBuffer::new();
        encode_frame(&s, &OrbitCamera::default(), 640, 400, &mut buf, &mut out);
        let cmds = CommandBuffer::decode(out.words()).unwrap();
        let updates: Vec<usize> = cmds
            .iter()
            .enumerate()
            .filter(|(_, c)| matches!(c, Command::UpdateMesh { .. }))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(updates.len(), 1);
        let first_draw = cmds
            .iter()
            .position(|c| matches!(c, Command::DrawIndexed { .. }))
            .unwrap();
        assert!(updates[0] < first_draw);
        match &cmds[updates[0]] {
            Command::UpdateMesh { mesh, vertices } => {
                assert_eq!(*mesh, cloth.0);
                assert_eq!(vertices, &s.meshes[cloth.0 as usize].vertices);
            }
            _ => unreachable!(),
        }
    }

    fn marches_air(cmds: &[Command]) -> bool {
        cmds.contains(&Command::FullscreenPass(Program::Air))
    }

    /// The air is marched only when there is air to march and real light
    /// units to march it in: the physical camera with a hazy medium. Clear
    /// air, or the display look, which has no units for scattered light,
    /// draws no air passes and costs nothing.
    #[test]
    fn air_passes_run_only_for_filmic_frames_with_a_medium() {
        let mut s = pbr_scene(1);
        s.post = crate::Post::filmic();
        assert!(!marches_air(&encode(&s)));
        s.medium = crate::media::Medium::fog(0.1);
        let cs = encode(&s);
        assert!(marches_air(&cs));
        assert!(cs.contains(&Command::FullscreenPass(Program::AirInject)));
        assert!(cs.contains(&Command::FullscreenPass(Program::AirIntegrate)));
        assert!(cs.contains(&Command::FullscreenPass(Program::AirApply)));
        assert!(cs
            .iter()
            .any(|c| matches!(c, Command::SetUniformMat4(Uniform::InvViewProj, _))));
        s.post = crate::Post::default();
        assert!(!marches_air(&encode(&s)));
    }

    /// `LookFlags::without_air` removes all four air passes (`AirInject`,
    /// `AirIntegrate`, `Air`, `AirApply`) even when the scene has an active
    /// participating medium or atmosphere.
    #[test]
    fn look_without_air_emits_no_air_passes() {
        let mut s = pbr_scene(1);
        s.medium = crate::media::Medium::fog(0.1);
        crate::Look::teaching(crate::LookFlags::ALL.without_air()).apply_to_scene(&mut s);
        let cs = encode(&s);
        let air_passes = cs
            .iter()
            .filter(|c| {
                matches!(
                    c,
                    Command::FullscreenPass(
                        Program::AirInject
                            | Program::AirIntegrate
                            | Program::Air
                            | Program::AirApply
                    )
                )
            })
            .count();
        assert_eq!(air_passes, 0);
    }

    /// The air froxel injector is lit by the same lights as the surfaces:
    /// binding `Program::AirInject` sends the exposure and light uniforms so
    /// the beam and the floor it lands on are measured in the same units.
    #[test]
    fn air_program_is_sent_the_lights() {
        let mut s = pbr_scene(1);
        s.post = crate::Post::filmic();
        s.medium = crate::media::Medium::fog(0.1);
        let cs = encode(&s);
        let bind = cs
            .iter()
            .position(|c| *c == Command::SetProgram(Program::AirInject))
            .unwrap();
        let pass = cs
            .iter()
            .position(|c| *c == Command::FullscreenPass(Program::AirInject))
            .unwrap();
        assert!(cs[bind..pass]
            .iter()
            .any(|c| matches!(c, Command::SetUniformF32(Uniform::Exposure, _))));
        assert!(cs[bind..pass]
            .iter()
            .any(|c| matches!(c, Command::SetLights(lights) if !lights.is_empty())));
    }

    /// Dust motes draw in one instanced call, one offset per mote, adding
    /// the light they scatter on top of the room; a room without motes binds
    /// no mote program at all.
    #[test]
    fn motes_draw_additively_in_one_call() {
        let mut s = pbr_scene(1);
        let sphere = s.add_mesh(Mesh::sphere(1.0, 4, 6));
        assert!(!encode(&s).contains(&Command::SetProgram(Program::Motes)));
        s.motes = Some(crate::motes::Motes::new(
            sphere,
            5,
            Vec3::new(-1.0, 0.0, -1.0),
            Vec3::new(1.0, 2.0, 1.0),
            0.004,
            7,
        ));
        let cs = encode(&s);
        let bind = cs
            .iter()
            .position(|c| *c == Command::SetProgram(Program::Motes))
            .unwrap();
        assert!(cs[..bind].contains(&Command::SetBlend(Blend::Additive)));
        let offsets = cs[bind..].iter().find_map(|c| match c {
            Command::DrawInstanced { offsets, .. } => Some(offsets.len()),
            _ => None,
        });
        assert_eq!(offsets, Some(5));
    }

    /// Transmissive PBR nodes trigger the back-face thickness pre-pass
    /// (`SetCull(Cull::Front)` + `Program::Depth`) followed by the refraction
    /// pass (`Program::Transmission` + `Uniform::Volume`) and restore back culling.
    #[cfg(feature = "transmission")]
    #[test]
    fn transmissive_nodes_emit_thickness_and_transmission_passes() {
        let mut s = pbr_scene(1);
        s.post = crate::Post::filmic();
        let glass = Material::pbr([0.96, 0.99, 0.97], 0.04, 0.0)
            .with_transmission(1.0)
            .with_ior(1.52)
            .with_attenuation([0.2, 0.8, 0.2], 0.1);
        let sphere = s.add_mesh(Mesh::sphere(0.3, 8, 12));
        s.add_node(sphere, Mat4::translation(Vec3::new(0.0, 0.5, 0.0)), glass);
        let cs = encode(&s);
        assert!(cs.contains(&Command::SetProgram(Program::Transmission)));
        assert!(cs.contains(&Command::SetCull(Cull::Front)));
        assert!(cs.contains(&Command::SetCull(Cull::Back)));
        assert!(cs
            .iter()
            .any(|c| matches!(c, Command::SetUniformVec4(Uniform::Volume, _))));
        // Transmission nodes are not placed in the alpha-blended `glass` bucket.
        let mut buf = FrameBuf::new();
        draw_order(&s, eye(), &mut buf);
        assert_eq!(buf.transmissive.len(), 1);
        assert!(buf.glass.is_empty());
    }

    /// A scene with no visible subsurface-scattering nodes must emit zero SSS
    /// commands (no `Program::Sss` pass, no `Uniform::Subsurface` upload, and
    /// no SSS blur/lit render targets), paying zero cost.
    #[test]
    fn sss_pass_cost_zero_without_sss_nodes() {
        let mut s = pbr_scene(1);
        s.post = crate::Post::filmic();
        let cs = encode(&s);
        let sss_commands = cs
            .iter()
            .filter(|c| {
                matches!(
                    c,
                    Command::SetProgram(Program::Sss)
                        | Command::FullscreenPass(Program::Sss)
                        | Command::SetUniformVec4(Uniform::Subsurface, _)
                        | Command::CreateTarget {
                            id: crate::pipeline::SSS_BLUR_TARGET | crate::pipeline::SSS_LIT_TARGET,
                            ..
                        }
                )
            })
            .count();
        assert_eq!(sss_commands, 0);
    }

    /// When at least one visible PBR node carries subsurface scattering, the
    /// encoder emits the back-face thickness depth pass, uploads
    /// `Uniform::Subsurface`, and runs the two separable `Program::Sss`
    /// fullscreen passes.
    #[cfg(feature = "sss")]
    #[test]
    fn sss_nodes_emit_thickness_uniform_and_separable_passes() {
        let mut s = pbr_scene(1);
        s.post = crate::Post::filmic();
        let marble = Material::pbr([0.80, 0.77, 0.73], 0.24, 0.0).with_subsurface_params(
            [0.00851, 0.00556, 0.00395],
            [0.99904, 0.99844, 0.99764],
            0.0,
            1.6,
        );
        let sphere = s.add_mesh(Mesh::sphere(0.3, 8, 12));
        s.add_node(sphere, Mat4::translation(Vec3::new(0.0, 0.5, 0.0)), marble);
        let cs = encode(&s);
        let sss_passes = cs
            .iter()
            .filter(|c| matches!(c, Command::FullscreenPass(Program::Sss)))
            .count();
        assert_eq!(sss_passes, 2);
        assert!(cs
            .iter()
            .any(|c| matches!(c, Command::SetUniformVec4(Uniform::Subsurface, _))));
        assert!(cs.contains(&Command::SetCull(Cull::Front)));
        assert!(cs.contains(&Command::SetCull(Cull::Back)));
    }

    /// Clear skies (no clouds or `cover == 0`) emit zero volumetric cloud
    /// commands so clear days skip the shadow, march and composite passes.
    #[test]
    fn clear_sky_skips_cloud_passes() {
        let mut s = pbr_scene(1);
        s.post = crate::Post::filmic();
        s.clouds = Some(crate::clouds::CloudLayer::clear());
        let cs = encode(&s);
        let cloud_cmds = cs
            .iter()
            .filter(|c| {
                matches!(
                    c,
                    Command::SetProgram(
                        Program::Clouds | Program::CloudApply | Program::CloudShadow
                    ) | Command::FullscreenPass(
                        Program::Clouds | Program::CloudApply | Program::CloudShadow
                    ) | Command::BindCloudShadow(_)
                )
            })
            .count();
        assert_eq!(cloud_cmds, 0);
    }

    /// Active clouds in a filmic frame emit the 2D cloud shadow pass before
    /// the scene draw, bind the cloud shadow map on PBR, and run the quarter-res
    /// cloud march + full-res composite before the air/fog pass and tonemap.
    #[cfg(feature = "clouds")]
    #[test]
    fn active_clouds_emit_shadow_march_and_apply_before_air() {
        let mut s = pbr_scene(1);
        s.post = crate::Post::filmic();
        s.clouds = Some(crate::clouds::CloudLayer::cumulus(1250.0, 0.6));
        s.medium = crate::media::Medium::fog(0.05);
        let cs = encode(&s);

        let shadow_pass = cs
            .iter()
            .position(|c| *c == Command::FullscreenPass(Program::CloudShadow))
            .expect("cloud shadow pass");
        let bind_shadow = cs
            .iter()
            .position(|c| *c == Command::BindCloudShadow(crate::pipeline::CLOUD_SHADOW_TARGET))
            .expect("BindCloudShadow");
        let cloud_march = cs
            .iter()
            .position(|c| *c == Command::FullscreenPass(Program::Clouds))
            .expect("cloud ray march pass");
        let cloud_apply = cs
            .iter()
            .position(|c| *c == Command::FullscreenPass(Program::CloudApply))
            .expect("cloud composite pass");
        let air_pass = cs
            .iter()
            .position(|c| *c == Command::FullscreenPass(Program::Air))
            .expect("air pass");
        assert!(shadow_pass < bind_shadow);
        assert!(bind_shadow < cloud_march);
        assert!(cloud_march < cloud_apply);
        assert!(cloud_apply < air_pass);
    }

    /// Outdoor scene with clipmap terrain, instanced meshes with LOD + impostor,
    /// aerial perspective atmosphere and floating origin encodes UploadTerrain
    /// only when dirty, draws terrain + instanced + impostors, and runs air pass.
    #[cfg(feature = "outdoor")]
    #[test]
    fn outdoor_scene_encodes_terrain_instances_atmosphere_and_floating_origin() {
        let mut s = Scene::new();
        s.post = crate::Post::filmic();
        s.floating_origin = Vec3::new(1000.0, 0.0, -2000.0);
        let hf = crate::clipmap::FlatHeightfield { height: 0.0 };
        let cfg = crate::clipmap::ClipmapConfig {
            grid_size: 16,
            levels: 3,
            base_spacing: 2.0,
            min_height: -10.0,
            max_height: 100.0,
        };
        {
            let t = s.add_terrain(cfg, Material::pbr([1.0; 3], 0.9, 0.0));
            t.clipmap.update(1000.0, -2000.0, &hf);
        }
        let lod0 = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let lod1 = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let quad = s.add_mesh(crate::scene::Impostor::billboard_quad());
        let atlas = s.add_texture(crate::scene::Texture {
            width: 1,
            height: 1,
            pixels: vec![255, 255, 255, 255],
            srgb: true,
        });
        s.add_instance_set(crate::scene::InstanceSet {
            mesh: lod0,
            material: Material::pbr([0.5; 3], 0.8, 0.0),
            transforms: vec![
                // Near: LOD 0
                crate::scene::InstanceTransform {
                    translation: Vec3::new(1000.0, 0.0, -2010.0),
                    scale: 1.0,
                    ..crate::scene::InstanceTransform::default()
                },
                // Mid: LOD 1
                crate::scene::InstanceTransform {
                    translation: Vec3::new(1000.0, 0.0, -2080.0),
                    scale: 1.0,
                    ..crate::scene::InstanceTransform::default()
                },
                // Far: Impostor
                crate::scene::InstanceTransform {
                    translation: Vec3::new(1000.0, 0.0, -2400.0),
                    scale: 1.0,
                    ..crate::scene::InstanceTransform::default()
                },
                // Behind camera: culled
                crate::scene::InstanceTransform {
                    translation: Vec3::new(1000.0, 0.0, -1950.0),
                    scale: 1.0,
                    ..crate::scene::InstanceTransform::default()
                },
            ],
            lods: vec![crate::scene::LodLevel {
                mesh: lod1,
                below_pixels: 30.0,
            }],
            impostor: Some(crate::scene::Impostor {
                atlas,
                normal_depth_atlas: None,
                quad_mesh: quad,
                grid: 8,
                radius: 0.9,
                center_y_offset: 0.0,
                below_pixels: 8.0,
            }),
            casts_shadow: false,
        });
        s.atmosphere = Some(crate::media::Atmosphere::rayleigh_only(
            Vec3::new(0.0, 0.7, -0.7),
            [1.0; 3],
            100_000.0,
        ));
        let cam = crate::camera::FirstPersonCamera {
            position: Vec3::new(1000.0, 5.0, -2000.0),
            yaw: 0.0,
            pitch: 0.0,
            far: 4000.0,
            ..crate::camera::FirstPersonCamera::default()
        };
        let mut buf = FrameBuf::new();
        let mut out = CommandBuffer::new();
        encode_frame(&s, &cam, 800, 600, &mut buf, &mut out);
        let cs = CommandBuffer::decode(out.words()).expect("valid outdoor frame");
        assert!(cs
            .iter()
            .any(|c| matches!(c, Command::UploadTerrain { .. })));
        assert!(cs.contains(&Command::SetProgram(Program::Terrain)));
        assert!(cs.contains(&Command::SetProgram(Program::InstancedXform)));
        assert!(cs.contains(&Command::SetProgram(Program::Impostor)));
        assert!(cs.contains(&Command::FullscreenPass(Program::Air)));
        assert!(cs.contains(&Command::FullscreenPass(Program::AirApply)));
        assert_eq!(buf.last_instance_stats.lod0, 1);
        assert_eq!(buf.last_instance_stats.lod_coarse, 1);
        assert_eq!(buf.last_instance_stats.impostors, 1);
        assert_eq!(buf.last_instance_stats.culled, 1);

        // Encoding again without changing clipmap version skips UploadTerrain.
        encode_frame(&s, &cam, 800, 600, &mut buf, &mut out);
        let cs2 = CommandBuffer::decode(out.words()).expect("valid second outdoor frame");
        assert!(!cs2
            .iter()
            .any(|c| matches!(c, Command::UploadTerrain { .. })));
    }

    /// Advisory acceptance test: frustum culling + LOD/impostor bucketing +
    /// command encoding of 10 000 instances completes cleanly with zero steady-state
    /// allocations, every instance accounted for, and a machine-independent
    /// same-run ratio against the reference work loop (replacing the previous
    /// 2.0 ms fixed release budget).
    #[cfg(feature = "outdoor")]
    #[test]
    #[ignore = "same_run_ratio"]
    fn ten_thousand_instances_encode_cost() {
        let mut s = Scene::new();
        let lod0 = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let lod1 = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let quad = s.add_mesh(crate::scene::Impostor::billboard_quad());
        let atlas = s.add_texture(crate::scene::Texture {
            width: 1,
            height: 1,
            pixels: vec![255, 255, 255, 255],
            srgb: true,
        });
        let mut transforms = Vec::with_capacity(10_000);
        for i in 0..10_000usize {
            let x = ((i % 100) as f64 - 50.0) * 40.0;
            let z = ((i / 100) as f64 - 50.0) * 40.0;
            transforms.push(crate::scene::InstanceTransform {
                translation: Vec3::new(x, 0.0, z),
                scale: 1.5,
                ..crate::scene::InstanceTransform::default()
            });
        }
        s.add_instance_set(crate::scene::InstanceSet {
            mesh: lod0,
            material: Material::pbr([0.4; 3], 0.85, 0.0),
            transforms,
            lods: vec![crate::scene::LodLevel {
                mesh: lod1,
                below_pixels: 28.0,
            }],
            impostor: Some(crate::scene::Impostor {
                atlas,
                normal_depth_atlas: None,
                quad_mesh: quad,
                grid: 8,
                radius: 0.9,
                center_y_offset: 0.0,
                below_pixels: 9.0,
            }),
            casts_shadow: false,
        });
        let cam = crate::camera::FirstPersonCamera {
            position: Vec3::new(0.0, 20.0, 0.0),
            yaw: 0.0,
            pitch: -0.1,
            far: 4_000.0,
            ..crate::camera::FirstPersonCamera::default()
        };
        let mut buf = FrameBuf::new();
        let mut out = CommandBuffer::new();
        // Warm up buffers.
        encode_frame(&s, &cam, 800, 600, &mut buf, &mut out);
        let st = buf.last_instance_stats;
        assert_eq!(st.lod0 + st.lod_coarse + st.impostors + st.culled, 10_000);
        assert!(
            st.culled > 3_000,
            "frustum should cull behind-camera instances"
        );
        assert!(st.impostors > 0, "distant instances should use impostors");

        // Steady-state culling + encoding reuses all buffer allocations and
        // stays within a same-run ratio against the reference work loop.
        let cap_out = out.capacity();
        const SAMPLES: u32 = 8;
        const REF_ITERS: u32 = 1_200_000;
        const MAX_RATIO: f64 = 4.0;
        let measurement = simbiguity_core::timing::measure_interleaved_ratio(
            5,
            || {
                for _ in 0..SAMPLES {
                    encode_frame(&s, &cam, 800, 600, &mut buf, &mut out);
                }
            },
            || {
                let _ = simbiguity_core::timing::reference_work_loop(REF_ITERS);
            },
        );
        assert_eq!(out.capacity(), cap_out);
        if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
            &measurement,
            MAX_RATIO,
            cfg!(not(coverage)),
            "ten_thousand_instances_encode_cost",
        ) {
            panic!("{msg}");
        }
    }

    /// `Scene::grass` uploads the per-tile bend RGBA8 texture (opcode 32),
    /// binds `Program::Grass`, sets `GrassBounds`/`GrassParams`, disables face
    /// culling for double-sided grass blades, and emits `DrawInstancedTransforms`.
    #[cfg(feature = "outdoor")]
    #[test]
    fn grass_layer_uploads_bend_texture_and_draws_instanced() {
        let mut s = Scene::new();
        let m = s.add_mesh(Mesh::cuboid(Vec3::new(0.1, 0.5, 0.1)));
        s.grass = Some(crate::scene::GrassLayer {
            mesh: m,
            material: Material::pbr([0.3, 0.6, 0.2], 0.6, 0.0).with_transmission_diffuse(0.3),
            origin_xz: [-10.0, -10.0],
            span_xz: [20.0, 20.0],
            max_bend: 0.9,
            thin_start: 28.0,
            grid_width: 2,
            grid_height: 2,
            bend_texels: vec![0xff00_8080; 4],
            transforms: vec![crate::scene::InstanceTransform {
                translation: Vec3::new(0.0, 0.0, 0.0),
                scale: 1.0,
                ..crate::scene::InstanceTransform::default()
            }],
        });
        let cs = encode(&s);
        assert!(cs.iter().any(|c| matches!(
            c,
            Command::UploadGrass {
                width: 2,
                height: 2,
                ..
            }
        )));
        assert!(cs.contains(&Command::SetProgram(Program::Grass)));
        assert!(cs
            .iter()
            .any(|c| matches!(c, Command::SetUniformVec4(Uniform::GrassBounds, _))));
        assert!(cs
            .iter()
            .any(|c| matches!(c, Command::SetUniformVec4(Uniform::GrassParams, _))));
        assert!(cs.contains(&Command::SetCull(Cull::Off)));
        assert!(cs
            .iter()
            .any(|c| matches!(c, Command::DrawInstancedTransforms { .. })));
    }

    /// `Uniform::Snow` is emitted only when a scene has at least one snow-covered
    /// PBR material; scenes without snow emit zero `Uniform::Snow` commands.
    #[test]
    fn snow_uniform_is_emitted_only_when_a_scene_uses_snow() {
        let bare = pbr_scene(1);
        let bare_mat = Material::pbr([0.1, 0.1, 0.12], 0.6, 0.0);
        assert!(!bare_mat.has_snow());
        let bare_snow = encode(&bare)
            .iter()
            .filter(|c| matches!(c, Command::SetUniformVec4(Uniform::Snow, _)))
            .count();
        assert_eq!(bare_snow, 0);

        let mut snowy = pbr_scene(1);
        let roof = snowy.add_mesh(Mesh::cuboid(Vec3::new(2.0, 0.2, 2.0)));
        let snow_mat = bare_mat.with_snow(0.9, 0.85, 0.7, true);
        assert!(snow_mat.has_snow());
        snowy.add_node(roof, Mat4::IDENTITY, snow_mat);
        let cs = encode(&snowy);
        assert!(cs.iter().any(|c| matches!(
            c,
            Command::SetUniformVec4(Uniform::Snow, [cov, alb, glint, mask])
                if (*cov - 0.9).abs() < 1e-6
                    && (*alb - 0.85).abs() < 1e-6
                    && (*glint - 0.7).abs() < 1e-6
                    && (*mask - 1.0).abs() < 1e-6
        )));
    }

    /// Opaque `Lit`/`Pbr` instances with `emissive <= 0` draw in the depth-written
    /// opaque pass with `u_emissive = -1.0` (before any blend switch), while
    /// glowing/unlit instances keep the additive blend pass.
    #[test]
    fn opaque_lit_instances_draw_in_opaque_pass_with_negative_emissive() {
        let mut s = Scene::new();
        let sphere = s.add_mesh(Mesh::sphere(1.0, 4, 6));
        s.instances.push(crate::Instances {
            mesh: sphere,
            material: Material::lit([0.72, 0.59, 0.40]),
            scale: 0.01,
            offsets: vec![Vec3::new(0.0, 0.1, 0.0), Vec3::new(0.02, 0.1, 0.0)],
        });
        let cs = encode(&s);
        let draw_pos = cs
            .iter()
            .position(|c| matches!(c, Command::DrawInstanced { .. }))
            .expect("opaque instanced draw missing");
        assert!(
            cs[..draw_pos].contains(&Command::SetUniformF32(Uniform::Emissive, -1.0)),
            "expected u_emissive = -1.0 sentinel before opaque DrawInstanced"
        );
        assert!(
            !cs[..draw_pos].contains(&Command::SetBlend(Blend::Additive)),
            "opaque lit instances must not switch to additive blend"
        );

        // Adding a glowing instance still routes it to the additive pass with positive emissive.
        s.instances.push(crate::Instances {
            mesh: sphere,
            material: Material::glow([1.0, 0.6, 0.2], 2.5),
            scale: 0.01,
            offsets: vec![Vec3::new(0.1, 0.2, 0.0)],
        });
        let cs2 = encode(&s);
        let add_pos = cs2
            .iter()
            .position(|c| *c == Command::SetBlend(Blend::Additive))
            .expect("glow instance should trigger additive pass");
        assert!(
            cs2[add_pos..]
                .iter()
                .any(|c| matches!(c, Command::DrawInstanced { offsets, .. } if offsets.len() == 1)),
            "glow instance should draw after SetBlend(Additive)"
        );
    }

    /// Physical camera post-processing uploads the 32³ grading LUT on preset
    /// change, renders moving nodes through `Program::Velocity`, runs
    /// `Program::MotionBlur` and `Program::Dof`, and sends `CameraLens` /
    /// `CameraGrade` to the tone-map pass.
    #[test]
    fn physical_camera_post_emits_velocity_motion_blur_dof_and_cached_grading_lut() {
        let mut s = pbr_scene(1);
        s.post = crate::Post::filmic();
        s.post.camera = crate::CameraPost::realistic();
        s.post.camera.lens.f_number = 1.8;
        s.post.camera.grading = crate::GradingPreset::DaylightFilm;
        s.nodes[0].prev_transform = Some(Mat4::translation(Vec3::new(0.2, 0.0, 0.0)));
        let mut buf = FrameBuf::new();
        let mut out = CommandBuffer::new();
        let cam = OrbitCamera::default();
        encode_frame(&s, &cam, 640, 400, &mut buf, &mut out);
        let cs1 = CommandBuffer::decode(out.words()).unwrap();
        assert!(cs1.iter().any(|c| matches!(
            c,
            Command::UploadGradingLut {
                size: crate::tonemap::GRADING_LUT_SIZE,
                ..
            }
        )));
        assert!(cs1.contains(&Command::SetProgram(Program::Velocity)));
        assert!(cs1.contains(&Command::FullscreenPass(Program::MotionBlur)));
        assert!(cs1.contains(&Command::FullscreenPass(Program::Dof)));
        assert!(cs1
            .iter()
            .any(|c| matches!(c, Command::SetUniformVec4(Uniform::CameraLens, _))));
        assert!(cs1
            .iter()
            .any(|c| matches!(c, Command::SetUniformVec4(Uniform::CameraGrade, _))));

        // Second frame with the same grading preset skips re-uploading the 32³ LUT.
        encode_frame(&s, &cam, 640, 400, &mut buf, &mut out);
        let cs2 = CommandBuffer::decode(out.words()).unwrap();
        assert!(!cs2
            .iter()
            .any(|c| matches!(c, Command::UploadGradingLut { .. })));
    }

    /// `FrameBuf::refresh_mesh_bounds` caches static mesh AABBs across frames,
    /// invalidates when a mesh's vertex buffer is resized or replaced, and
    /// always recomputes meshes listed in `scene.dynamic_meshes`.
    #[test]
    fn refresh_mesh_bounds_caches_static_and_updates_dynamic_and_resized_meshes() {
        let mut s = Scene::new();
        let static_id = s.add_mesh(Mesh::cuboid(Vec3::new(2.0, 2.0, 2.0)));
        let dyn_id = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        s.dynamic_meshes.push(dyn_id);

        let mut buf = FrameBuf::new();
        buf.refresh_mesh_bounds(&s);
        assert_eq!(buf.mesh_bounds.len(), 2);
        assert_eq!(
            buf.mesh_bounds[static_id.0 as usize].bounds.max,
            Vec3::new(1.0, 1.0, 1.0)
        );
        assert_eq!(
            buf.mesh_bounds[dyn_id.0 as usize].bounds.max,
            Vec3::new(0.5, 0.5, 0.5)
        );

        // Mutate the dynamic mesh's vertices in place (same pointer and len):
        // refresh_mesh_bounds must still recompute its bounds.
        s.meshes[dyn_id.0 as usize].vertices[0] = 4.0;
        buf.refresh_mesh_bounds(&s);
        assert_eq!(buf.mesh_bounds[dyn_id.0 as usize].bounds.max.x, 4.0);

        // Replace the static mesh with a differently sized cuboid (new buffer):
        // cache key changes so its cached AABB updates automatically.
        s.meshes[static_id.0 as usize] = Mesh::cuboid(Vec3::new(6.0, 2.0, 2.0));
        buf.refresh_mesh_bounds(&s);
        assert_eq!(buf.mesh_bounds[static_id.0 as usize].bounds.max.x, 3.0);
    }

    /// `scene_has_sss` reports `true` only when `feature = "sss"` is enabled
    /// and at least one index in `opaque` references a subsurface material.
    #[test]
    fn scene_has_sss_checks_opaque_indices_and_feature_gate() {
        let mut s = pbr_scene(1);
        assert!(!scene_has_sss(&s, &[]));
        assert!(!scene_has_sss(&s, &[0]));

        let marble = Material::pbr([0.8, 0.77, 0.73], 0.24, 0.0).with_subsurface_params(
            [0.00851, 0.00556, 0.00395],
            [0.99904, 0.99844, 0.99764],
            0.0,
            1.6,
        );
        let mesh = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let sss_node = s.add_node(mesh, Mat4::IDENTITY, marble);

        // Opaque slice excluding the SSS node must still return false.
        assert!(!scene_has_sss(&s, &[0]));
        assert_eq!(scene_has_sss(&s, &[0, sss_node.0]), cfg!(feature = "sss"));
    }

    /// `has_outdoor_triplanar` inspects terrain and instance-set materials when
    /// `feature = "outdoor"` is enabled and returns `false` when gated out.
    #[test]
    fn has_outdoor_triplanar_checks_terrain_and_instance_sets() {
        let mut s = Scene::new();
        assert!(!has_outdoor_triplanar(&s));

        let mesh = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let plain = Material::pbr([0.5; 3], 0.7, 0.0);
        s.add_instance_set(crate::scene::InstanceSet {
            mesh,
            material: plain,
            transforms: vec![],
            lods: vec![],
            impostor: None,
            casts_shadow: false,
        });
        assert!(!has_outdoor_triplanar(&s));

        let mut tri = plain;
        tri.maps.triplanar = true;
        s.add_instance_set(crate::scene::InstanceSet {
            mesh,
            material: tri,
            transforms: vec![],
            lods: vec![],
            impostor: None,
            casts_shadow: false,
        });
        assert_eq!(has_outdoor_triplanar(&s), cfg!(feature = "outdoor"));

        // Terrain triplanar material alone also triggers when outdoor is enabled.
        let mut s_terrain = Scene::new();
        let cfg = crate::clipmap::ClipmapConfig {
            grid_size: 16,
            levels: 2,
            base_spacing: 2.0,
            min_height: -1.0,
            max_height: 10.0,
        };
        s_terrain.add_terrain(cfg, tri);
        assert_eq!(has_outdoor_triplanar(&s_terrain), cfg!(feature = "outdoor"));
    }

    /// `scene_clear_color` returns transparent black only for filmic scenes
    /// with active clouds when `feature = "clouds"` is enabled; clear sky,
    /// display look, and cloud-disabled builds all preserve `scene.clear`.
    #[test]
    fn scene_clear_color_respects_filmic_cloud_activity_and_feature_gate() {
        let mut s = Scene::new();
        s.clear = [0.2, 0.3, 0.4, 1.0];
        assert_eq!(scene_clear_color(&s), [0.2, 0.3, 0.4, 1.0]);

        // Display tone ignores clouds.
        s.clouds = Some(crate::clouds::CloudLayer::cumulus(1250.0, 0.6));
        assert_eq!(scene_clear_color(&s), [0.2, 0.3, 0.4, 1.0]);

        // Filmic tone with clear sky (cover == 0) keeps scene.clear.
        s.post = crate::Post::filmic();
        s.clouds = Some(crate::clouds::CloudLayer::clear());
        assert_eq!(scene_clear_color(&s), [0.2, 0.3, 0.4, 1.0]);

        // Filmic tone with active clouds clears alpha to 0 only when gated on.
        s.clouds = Some(crate::clouds::CloudLayer::cumulus(1250.0, 0.6));
        let expected = if cfg!(feature = "clouds") {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            [0.2, 0.3, 0.4, 1.0]
        };
        assert_eq!(scene_clear_color(&s), expected);
    }

    /// When a camera stands inside a transmissive node's bounding box,
    /// `encode_transmission_pass` flips face culling to `Cull::Front` for the
    /// draw and restores `Cull::Back` afterwards.
    #[cfg(feature = "transmission")]
    #[test]
    fn transmission_pass_flips_cull_when_camera_is_inside_and_restores_back() {
        let mut s = pbr_scene(1);
        s.post = crate::Post::filmic();
        let glass = Material::pbr([0.96, 0.99, 0.97], 0.04, 0.0)
            .with_transmission(1.0)
            .with_ior(1.52);
        // Large box centred at the origin enclosing the camera at (0, 0, 2).
        let big_box = s.add_mesh(Mesh::cuboid(Vec3::new(20.0, 20.0, 20.0)));
        s.add_node(big_box, Mat4::IDENTITY, glass);
        let cam = crate::camera::FirstPersonCamera {
            position: Vec3::new(0.0, 0.0, 2.0),
            ..crate::camera::FirstPersonCamera::default()
        };
        let mut buf = FrameBuf::new();
        let mut out = CommandBuffer::new();
        encode_frame(&s, &cam, 320, 200, &mut buf, &mut out);
        let cs = CommandBuffer::decode(out.words()).unwrap();
        let trans_idx = cs
            .iter()
            .position(|c| *c == Command::SetProgram(Program::Transmission))
            .expect("transmission program");
        let tail = &cs[trans_idx..];
        let front = tail
            .iter()
            .position(|c| *c == Command::SetCull(Cull::Front))
            .expect("front cull while inside transmissive volume");
        let back = tail
            .iter()
            .rposition(|c| *c == Command::SetCull(Cull::Back))
            .expect("restore back cull after transmission");
        assert!(front < back);
    }

    /// When both `sss` and `transmission` nodes appear in the same filmic
    /// frame, `finish_opaque_sss` runs the pre-transmission SSS blur so
    /// transmission copies the blurred scene, and `Uniform::Subsurface` resets
    /// to zero before subsequent draws.
    #[cfg(all(feature = "sss", feature = "transmission"))]
    #[test]
    fn sss_and_transmission_together_run_pre_transmission_sss_blur() {
        let mut s = pbr_scene(1);
        s.post = crate::Post::filmic();
        let marble = Material::pbr([0.8, 0.77, 0.73], 0.24, 0.0).with_subsurface_params(
            [0.00851, 0.00556, 0.00395],
            [0.99904, 0.99844, 0.99764],
            0.0,
            1.6,
        );
        let glass = Material::pbr([0.96, 0.99, 0.97], 0.04, 0.0)
            .with_transmission(1.0)
            .with_ior(1.52);
        let sphere = s.add_mesh(Mesh::sphere(0.3, 8, 12));
        s.add_node(sphere, Mat4::translation(Vec3::new(-1.0, 0.5, 0.0)), marble);
        s.add_node(sphere, Mat4::translation(Vec3::new(1.0, 0.5, 0.0)), glass);

        let cs = encode(&s);
        let first_sss = cs
            .iter()
            .position(|c| *c == Command::FullscreenPass(Program::Sss))
            .expect("pre-transmission SSS blur");
        let trans = cs
            .iter()
            .position(|c| *c == Command::SetProgram(Program::Transmission))
            .expect("transmission program");
        assert!(
            first_sss < trans,
            "SSS blur must precede transmission copy so glass refracts blurred SSS"
        );
        assert!(cs.contains(&Command::SetUniformVec4(Uniform::Subsurface, [0.0; 4])));
    }

    /// With `feature = "clouds"` disabled, active clouds emit zero cloud
    /// programs/bindings and surface shaders receive zero `Uniform::CloudShadow`.
    #[cfg(not(feature = "clouds"))]
    #[test]
    fn clouds_disabled_emits_no_cloud_passes_and_zero_shadow_uniform() {
        let mut s = pbr_scene(1);
        s.post = crate::Post::filmic();
        s.clouds = Some(crate::clouds::CloudLayer::cumulus(1250.0, 0.6));
        let cs = encode(&s);
        assert!(!cs.iter().any(|c| matches!(
            c,
            Command::SetProgram(Program::Clouds | Program::CloudApply | Program::CloudShadow)
                | Command::FullscreenPass(
                    Program::Clouds | Program::CloudApply | Program::CloudShadow
                )
                | Command::BindCloudShadow(_)
        )));
        assert!(cs.contains(&Command::SetUniformVec4(Uniform::CloudShadow, [0.0; 4])));
    }

    /// With `feature = "sss"` disabled, subsurface materials emit zero
    /// `Program::Sss` passes and zero `Uniform::Subsurface` uniforms.
    #[cfg(not(feature = "sss"))]
    #[test]
    fn sss_disabled_emits_no_sss_passes_or_uniforms() {
        let mut s = pbr_scene(1);
        s.post = crate::Post::filmic();
        let marble = Material::pbr([0.8, 0.77, 0.73], 0.24, 0.0).with_subsurface_params(
            [0.00851, 0.00556, 0.00395],
            [0.99904, 0.99844, 0.99764],
            0.0,
            1.6,
        );
        let sphere = s.add_mesh(Mesh::sphere(0.3, 8, 12));
        s.add_node(sphere, Mat4::translation(Vec3::new(0.0, 0.5, 0.0)), marble);
        let cs = encode(&s);
        assert!(!cs.iter().any(|c| matches!(
            c,
            Command::SetProgram(Program::Sss)
                | Command::FullscreenPass(Program::Sss)
                | Command::SetUniformVec4(Uniform::Subsurface, _)
        )));
    }

    /// With `feature = "transmission"` disabled, transmissive nodes are not
    /// routed to `buf.transmissive` and emit zero `Program::Transmission` draws.
    #[cfg(not(feature = "transmission"))]
    #[test]
    fn transmission_disabled_emits_no_transmission_pass() {
        let mut s = pbr_scene(1);
        s.post = crate::Post::filmic();
        let glass = Material::pbr([0.96, 0.99, 0.97], 0.04, 0.0)
            .with_transmission(1.0)
            .with_ior(1.52);
        let sphere = s.add_mesh(Mesh::sphere(0.3, 8, 12));
        s.add_node(sphere, Mat4::translation(Vec3::new(0.0, 0.5, 0.0)), glass);
        let mut buf = FrameBuf::new();
        draw_order(&s, eye(), &mut buf);
        assert!(buf.transmissive.is_empty());
        let cs = encode(&s);
        assert!(!cs.contains(&Command::SetProgram(Program::Transmission)));
    }

    /// With `feature = "outdoor"` disabled, terrain, instance sets, and grass
    /// emit zero outdoor draw or upload commands and leave `last_instance_stats` zeroed.
    #[cfg(not(feature = "outdoor"))]
    #[test]
    fn outdoor_disabled_skips_terrain_instances_and_grass() {
        let mut s = Scene::new();
        s.post = crate::Post::filmic();
        let hf = crate::clipmap::FlatHeightfield { height: 0.0 };
        let cfg = crate::clipmap::ClipmapConfig {
            grid_size: 16,
            levels: 2,
            base_spacing: 2.0,
            min_height: -1.0,
            max_height: 10.0,
        };
        {
            let t = s.add_terrain(cfg, Material::pbr([1.0; 3], 0.9, 0.0));
            t.clipmap.update(0.0, 0.0, &hf);
        }
        let m = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        s.add_instance_set(crate::scene::InstanceSet {
            mesh: m,
            material: Material::pbr([0.5; 3], 0.8, 0.0),
            transforms: vec![crate::scene::InstanceTransform::default()],
            lods: vec![],
            impostor: None,
            casts_shadow: false,
        });
        s.grass = Some(crate::scene::GrassLayer {
            mesh: m,
            material: Material::pbr([0.3, 0.6, 0.2], 0.6, 0.0),
            origin_xz: [-10.0, -10.0],
            span_xz: [20.0, 20.0],
            max_bend: 0.9,
            thin_start: 28.0,
            grid_width: 2,
            grid_height: 2,
            bend_texels: vec![0xff00_8080; 4],
            transforms: vec![crate::scene::InstanceTransform::default()],
        });

        let mut buf = FrameBuf::new();
        let mut out = CommandBuffer::new();
        encode_frame(&s, &OrbitCamera::default(), 320, 200, &mut buf, &mut out);
        let cs = CommandBuffer::decode(out.words()).unwrap();
        assert!(!cs.iter().any(|c| matches!(
            c,
            Command::UploadTerrain { .. }
                | Command::UploadGrass { .. }
                | Command::SetProgram(
                    Program::Terrain | Program::InstancedXform | Program::Impostor | Program::Grass
                )
        )));
        assert_eq!(buf.last_instance_stats, InstanceStats::default());
    }

    /// `CameraFrame::from_camera` and `encode_inner` produce bit-identical
    /// command buffers across distinct `Camera` implementations (`OrbitCamera`,
    /// `FirstPersonCamera`, and a custom wrapper) sharing the same view-projection,
    /// eye position, and vertical field of view.
    #[test]
    fn camera_frame_unpack_gives_identical_output_across_camera_types() {
        struct SnapshotCamera {
            vp: Mat4,
            eye: Vec3,
            fov_y: f64,
        }
        impl Camera for SnapshotCamera {
            fn eye(&self) -> Vec3 {
                self.eye
            }
            fn view_projection(&self, _aspect: f64) -> Mat4 {
                self.vp
            }
            fn fov_y(&self) -> f64 {
                self.fov_y
            }
        }

        let s = pbr_scene(2);
        let (w, h) = (640u32, 400u32);
        let aspect = f64::from(w) / f64::from(h);

        let orbit = OrbitCamera::default();
        let orbit_snap = SnapshotCamera {
            vp: orbit.view_projection(aspect),
            eye: orbit.eye(),
            fov_y: orbit.fov_y(),
        };
        let mut buf_a = FrameBuf::new();
        let mut buf_b = FrameBuf::new();
        let mut out_a = CommandBuffer::new();
        let mut out_b = CommandBuffer::new();
        encode_frame(&s, &orbit, w, h, &mut buf_a, &mut out_a);
        encode_frame(&s, &orbit_snap, w, h, &mut buf_b, &mut out_b);
        assert_eq!(
            out_a.words(),
            out_b.words(),
            "OrbitCamera and equivalent SnapshotCamera must emit bit-identical command words"
        );

        let fp = crate::FirstPersonCamera {
            position: Vec3::new(0.0, 1.6, 4.0),
            pitch: -0.1,
            ..crate::FirstPersonCamera::default()
        };
        let fp_snap = SnapshotCamera {
            vp: fp.view_projection(aspect),
            eye: fp.eye(),
            fov_y: fp.fov_y(),
        };
        buf_a = FrameBuf::new();
        buf_b = FrameBuf::new();
        encode_frame(&s, &fp, w, h, &mut buf_a, &mut out_a);
        encode_frame(&s, &fp_snap, w, h, &mut buf_b, &mut out_b);
        assert_eq!(
            out_a.words(),
            out_b.words(),
            "FirstPersonCamera and equivalent SnapshotCamera must emit bit-identical command words"
        );

        // Zero dimensions clamp cleanly to 1x1 without division by zero.
        let clamped = CameraFrame::from_camera(&orbit, 1, 1);
        encode_frame(&s, &orbit, 0, 0, &mut buf_a, &mut out_a);
        encode_inner(
            &s,
            &clamped,
            1,
            1,
            None,
            #[cfg(feature = "gpu-driven")]
            None,
            #[cfg(feature = "gpu-driven")]
            None,
            &mut buf_b,
            &mut out_b,
        );
        assert_eq!(out_a.words(), out_b.words());
    }

    /// `draw_order_kept` breaks ties on equal `(program, mesh)` opaque nodes and
    /// equal-depth translucent/transmissive nodes by ascending node index,
    /// matching stable sorting despite using in-place heapsort.
    #[test]
    fn draw_order_heapsort_preserves_ascending_index_tie_breaks() {
        let mut s = Scene::new();
        let mesh_a = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let mesh_b = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));

        // Interleave opaque nodes across meshes and shadings so multiple ties exist.
        let mut opaque_lit_b = Vec::new();
        let mut opaque_lit_a = Vec::new();
        for i in 0..8 {
            let mesh = if i % 2 == 0 { mesh_b } else { mesh_a };
            let id = s.add_node(mesh, Mat4::IDENTITY, Material::lit([0.5, 0.5, 0.5]));
            if i % 2 == 0 {
                opaque_lit_b.push(id.0);
            } else {
                opaque_lit_a.push(id.0);
            }
        }

        // Add glass nodes at identical depths and one farther away to exercise
        // depth-desc ordering + ascending index tie-breaking.
        let mut glass_near = Vec::new();
        for _ in 0..6 {
            let mut m = Material::lit([0.8, 0.9, 1.0]);
            m.alpha = 0.4;
            let id = s.add_node(mesh_a, Mat4::translation(Vec3::new(0.0, 0.0, 2.0)), m);
            glass_near.push(id.0);
        }
        let mut m_far = Material::lit([0.8, 0.9, 1.0]);
        m_far.alpha = 0.4;
        let far_id = s
            .add_node(mesh_a, Mat4::translation(Vec3::new(0.0, 0.0, 10.0)), m_far)
            .0;

        let mut buf = FrameBuf::new();
        draw_order(&s, Vec3::ZERO, &mut buf);

        let mut expected_opaque = opaque_lit_a;
        expected_opaque.extend(opaque_lit_b);
        assert_eq!(buf.opaque, expected_opaque);

        let mut expected_glass = alloc::vec![far_id];
        expected_glass.extend(glass_near);
        assert_eq!(buf.glass, expected_glass);
    }

    /// A thin-film PBR material with `film_thickness_map: None` emits the exact
    /// same uniform words (`u_film.w == film_variation_nm`) and emits zero
    /// `BindHeightMap` commands, staying byte-identical to pre-map frames.
    #[test]
    fn material_without_thickness_map_unchanged() {
        let mut s = Scene::new();
        let lut = s.add_texture(crate::Texture {
            width: 4,
            height: 4,
            pixels: vec![128; 64],
            srgb: false,
        });
        let sphere = s.add_mesh(Mesh::sphere(0.3, 8, 12));
        let mat_default = Material::pbr([0.0; 3], 0.04, 1.0)
            .with_alpha(0.75)
            .with_thin_film(lut, 350.0, 1.33, 800.0)
            .with_film_variation(180.0);
        let mut mat_explicit_none = mat_default;
        mat_explicit_none.film_thickness_map = None;

        s.add_node(sphere, Mat4::IDENTITY, mat_default);
        let mut s_explicit = s.clone();
        s_explicit.nodes[0].material = mat_explicit_none;

        let mut out_a = CommandBuffer::new();
        let mut out_b = CommandBuffer::new();
        encode_frame(
            &s,
            &OrbitCamera::default(),
            320,
            200,
            &mut FrameBuf::new(),
            &mut out_a,
        );
        encode_frame(
            &s_explicit,
            &OrbitCamera::default(),
            320,
            200,
            &mut FrameBuf::new(),
            &mut out_b,
        );
        assert_eq!(
            out_a.words(),
            out_b.words(),
            "command buffer must be byte-identical"
        );

        let cmds = CommandBuffer::decode(out_a.words()).unwrap();
        assert!(cmds.contains(&Command::SetUniformVec4(
            Uniform::Film,
            [1.0, 350.0, 800.0, 180.0]
        )));
        assert!(!cmds.iter().any(|c| matches!(c, Command::BindHeightMap(_))));
    }

    /// Binding a `film_thickness_map` encodes `u_film.w == -1.0` and emits
    /// `BindHeightMap(map)` with `Parallax == 0.0`.
    #[test]
    fn material_with_thickness_map_binds_height_map_and_sentinel() {
        let mut s = Scene::new();
        let lut = s.add_texture(crate::Texture {
            width: 4,
            height: 4,
            pixels: vec![128; 64],
            srgb: false,
        });
        let map = s.add_texture(crate::Texture {
            width: 4,
            height: 4,
            pixels: vec![200; 64],
            srgb: false,
        });
        let sphere = s.add_mesh(Mesh::sphere(0.3, 8, 12));
        let mat = Material::pbr([0.0; 3], 0.04, 1.0)
            .with_alpha(0.75)
            .with_thin_film(lut, 350.0, 1.33, 1500.0)
            .with_film_thickness_map(map);
        s.add_node(sphere, Mat4::IDENTITY, mat);

        let cmds = encode(&s);
        assert!(cmds.contains(&Command::SetUniformVec4(
            Uniform::Film,
            [1.0, 350.0, 1500.0, -1.0]
        )));
        assert!(cmds.contains(&Command::BindHeightMap(map.0)));
        assert!(cmds.contains(&Command::SetUniformF32(Uniform::Parallax, 0.0)));
    }

    /// Filmic frames with active clouds upload the `32³` detail + curl volume
    /// once per `FrameBuf`, push `SkyIbl` uniforms into `Program::Clouds`,
    /// ping-pong `CLOUD_TARGET`/`CLOUD_HISTORY_TARGET` across frames, and reset
    /// temporal history when clouds turn off.
    #[cfg(feature = "clouds")]
    #[test]
    fn clouds_upload_detail_once_ping_pong_history_and_push_sky_ibl() {
        let mut s = pbr_scene(1);
        s.post = crate::Post::filmic();
        s.clouds = Some(crate::clouds::CloudLayer::cumulus(1250.0, 0.55));
        s.sky_ibl = Some(crate::SkyIbl::from_radiance(8, |_| [1000.0; 3], 1));

        let cam = OrbitCamera::default();
        let mut buf = FrameBuf::new();
        let mut out = CommandBuffer::new();

        encode_frame(&s, &cam, 320, 200, &mut buf, &mut out);
        let c0 = CommandBuffer::decode(out.words()).unwrap();
        assert!(c0.iter().any(|c| matches!(
            c,
            Command::UploadCloudDetail {
                size,
                texels,
            } if *size == crate::clouds::CLOUD_DETAIL_VOLUME_SIZE
                && texels.len() == (*size as usize).pow(3)
        )));
        assert!(c0.iter().any(|c| matches!(
            c,
            Command::SetUniformVec4(Uniform::SkySh6, v) if v[3] > 0.5
        )));
        assert_eq!(buf.cloud_history.frame(), 1);
        assert!(buf.cloud_detail_sent);

        // Second frame reuses cached detail volume (no second UploadCloudDetail)
        // and enables temporal checkerboard reprojection (`u_pass.y >= 1.0`).
        encode_frame(&s, &cam, 320, 200, &mut buf, &mut out);
        let c1 = CommandBuffer::decode(out.words()).unwrap();
        assert!(!c1
            .iter()
            .any(|c| matches!(c, Command::UploadCloudDetail { .. })));
        assert_eq!(buf.cloud_history.frame(), 2);

        // Turning clouds off resets temporal history cleanly.
        s.clouds = None;
        encode_frame(&s, &cam, 320, 200, &mut buf, &mut out);
        assert_eq!(buf.cloud_history.frame(), 0);
    }

    /// By default (`upload_textures_in_frame == false`), `encode_frame` omits
    /// `Command::UploadTexture` so out-of-band / `.sbtex` streaming demos do
    /// not double-upload textures.
    #[cfg(feature = "texture-uploads")]
    #[test]
    fn encode_frame_omits_upload_texture_by_default() {
        let mut s = Scene::new();
        let albedo = s.add_texture(crate::Texture {
            width: 1,
            height: 1,
            pixels: alloc::vec![220, 180, 140, 255],
            srgb: true,
        });
        let mesh = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let mat = Material::pbr([1.0; 3], 0.5, 0.0).with_albedo_map(albedo);
        s.add_node(mesh, Mat4::IDENTITY, mat);

        let cam = OrbitCamera::default();
        let mut buf = FrameBuf::new();
        let mut out = CommandBuffer::new();
        encode_frame(&s, &cam, 320, 200, &mut buf, &mut out);

        let cmds = CommandBuffer::decode(out.words()).unwrap();
        assert!(!cmds
            .iter()
            .any(|c| matches!(c, Command::UploadTexture { .. })));
        assert_eq!(buf.textures_sent, 0);
        assert!(cmds.contains(&Command::BindTextures([
            albedo.0,
            crate::NO_TEXTURE,
            crate::NO_TEXTURE,
        ])));
    }

    /// Enabling `Scene::upload_textures_in_frame` makes `encode_frame` emit
    /// `Command::UploadTexture` once per newly registered texture before draws,
    /// skip re-uploads on subsequent frames, and reset when disabled.
    #[cfg(feature = "texture-uploads")]
    #[test]
    fn encode_frame_uploads_scene_textures_once_before_draws() {
        let mut s = Scene::new();
        s.upload_textures_in_frame = true;
        let albedo = s.add_texture(crate::Texture {
            width: 2,
            height: 1,
            pixels: alloc::vec![10, 20, 30, 255, 40, 50, 60, 255],
            srgb: true,
        });
        let rough = s.add_texture(crate::Texture {
            width: 1,
            height: 1,
            pixels: alloc::vec![0, 180, 12, 255],
            srgb: false,
        });
        let normal = s.add_texture(crate::Texture {
            width: 1,
            height: 1,
            pixels: alloc::vec![128, 128, 255, 255],
            srgb: false,
        });
        let mesh = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let mat = Material::pbr([1.0; 3], 1.0, 1.0)
            .with_albedo_map(albedo)
            .with_roughness_map(rough)
            .with_normal_map(normal);
        s.add_node(mesh, Mat4::IDENTITY, mat);

        let cam = OrbitCamera::default();
        let mut buf = FrameBuf::new();
        let mut out = CommandBuffer::new();

        encode_frame(&s, &cam, 320, 200, &mut buf, &mut out);
        let c0 = CommandBuffer::decode(out.words()).unwrap();
        let uploads0: alloc::vec::Vec<u32> = c0
            .iter()
            .filter_map(|c| match c {
                Command::UploadTexture { id, .. } => Some(*id),
                _ => None,
            })
            .collect();
        assert_eq!(uploads0, alloc::vec![albedo.0, rough.0, normal.0]);
        assert_eq!(buf.textures_sent, 3);
        let last_upload = c0
            .iter()
            .rposition(|c| matches!(c, Command::UploadTexture { .. }))
            .unwrap();
        let first_bind = c0
            .iter()
            .position(|c| matches!(c, Command::BindTextures(_)))
            .unwrap();
        assert!(
            last_upload < first_bind,
            "textures must upload before BindTextures"
        );
        assert!(c0.contains(&Command::BindTextures([albedo.0, rough.0, normal.0])));

        // Second frame does not re-upload already-sent textures.
        encode_frame(&s, &cam, 320, 200, &mut buf, &mut out);
        let c1 = CommandBuffer::decode(out.words()).unwrap();
        assert!(!c1
            .iter()
            .any(|c| matches!(c, Command::UploadTexture { .. })));
        assert_eq!(buf.textures_sent, 3);

        // Adding another texture uploads only the new slot.
        let extra = s.add_texture(crate::Texture {
            width: 1,
            height: 1,
            pixels: alloc::vec![9, 8, 7, 255],
            srgb: true,
        });
        encode_frame(&s, &cam, 320, 200, &mut buf, &mut out);
        let c2 = CommandBuffer::decode(out.words()).unwrap();
        let uploads2: alloc::vec::Vec<u32> = c2
            .iter()
            .filter_map(|c| match c {
                Command::UploadTexture { id, .. } => Some(*id),
                _ => None,
            })
            .collect();
        assert_eq!(uploads2, alloc::vec![extra.0]);
        assert_eq!(buf.textures_sent, 4);

        // Disabling in-frame texture uploads resets `textures_sent`.
        s.upload_textures_in_frame = false;
        encode_frame(&s, &cam, 320, 200, &mut buf, &mut out);
        assert_eq!(buf.textures_sent, 0);
    }

    /// Meshes listed in `Scene::variable_meshes` report as dynamic and emit
    /// `Command::ReplaceMesh` before draws, reflecting topology changes across frames.
    #[test]
    fn variable_meshes_emit_replace_mesh_before_draws_and_report_dynamic() {
        let mut s = Scene::new();
        let static_id = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let var_id = s.add_mesh(Mesh {
            vertices: alloc::vec![
                0.0, 0.0, 0.0, 0.0, 1.0, 0.0, // v0
                1.0, 0.0, 0.0, 0.0, 1.0, 0.0, // v1
                0.0, 0.0, 1.0, 0.0, 1.0, 0.0, // v2
            ],
            indices: alloc::vec![0, 1, 2],
            ..Mesh::default()
        });
        s.variable_meshes.push(var_id);
        let static_node = s.add_node(static_id, Mat4::IDENTITY, Material::pbr([0.5; 3], 0.5, 0.0));
        let var_node = s.add_node(
            var_id,
            Mat4::IDENTITY,
            Material::pbr([0.2, 0.5, 0.8], 0.1, 0.0),
        );

        assert!(!s.is_dynamic_mesh(static_id));
        assert!(s.is_dynamic_mesh(var_id));
        assert!(!s.is_dynamic_node(static_node));
        assert!(s.is_dynamic_node(var_node));

        let cam = OrbitCamera::default();
        let mut buf = FrameBuf::new();
        let mut out = CommandBuffer::new();
        encode_frame(&s, &cam, 160, 120, &mut buf, &mut out);
        let cmds0 = CommandBuffer::decode(out.words()).unwrap();
        let rep0_pos = cmds0
            .iter()
            .position(|c| matches!(c, Command::ReplaceMesh { mesh, .. } if *mesh == var_id.0))
            .expect("ReplaceMesh emitted for variable mesh");
        let draw0_pos = cmds0
            .iter()
            .position(|c| matches!(c, Command::DrawIndexed { .. }))
            .expect("DrawIndexed emitted");
        assert!(rep0_pos < draw0_pos, "ReplaceMesh must precede draws");
        match &cmds0[rep0_pos] {
            Command::ReplaceMesh {
                vertices, indices, ..
            } => {
                assert_eq!(vertices.len(), 18);
                assert_eq!(indices, &[0, 1, 2]);
            }
            _ => unreachable!(),
        }

        // Grow the variable mesh to 2 triangles and verify the next frame carries the new topology.
        let m = &mut s.meshes[var_id.0 as usize];
        m.vertices
            .extend_from_slice(&[1.0, 0.0, 1.0, 0.0, 1.0, 0.0]);
        m.indices.extend_from_slice(&[1, 3, 2]);
        #[cfg(feature = "shadow-cache")]
        s.bump_mesh_version(var_id);

        encode_frame(&s, &cam, 160, 120, &mut buf, &mut out);
        let cmds1 = CommandBuffer::decode(out.words()).unwrap();
        let rep1 = cmds1
            .iter()
            .find(|c| matches!(c, Command::ReplaceMesh { mesh, .. } if *mesh == var_id.0))
            .expect("ReplaceMesh emitted after topology change");
        match rep1 {
            Command::ReplaceMesh {
                vertices, indices, ..
            } => {
                assert_eq!(vertices.len(), 24);
                assert_eq!(indices, &[0, 1, 2, 1, 3, 2]);
            }
            _ => unreachable!(),
        }
    }
}
