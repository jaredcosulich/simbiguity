#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-render
//!
//! Renderer-agnostic 3D: Rust decides *what* to draw, a backend only issues
//! the GPU calls.
//!
//! - [`mesh`] — the GPU-side mesh: interleaved position + normal vertices,
//!   plus texture coordinates and tangents for normal mapping, built from
//!   `simbiguity-geometry`'s shared `TriMesh` (box, cylinder, sphere,
//!   capsule, tube, room shell) so engines and the renderer share one shape.
//! - Textures: a [`Scene`] holds RGBA8 [`Texture`]s; a PBR [`Material`]'s
//!   [`Maps`] samples them for colour, roughness/metalness and normals.
//! - [`scene`] — meshes, nodes with transforms and materials, instanced
//!   particles, a directional light for simple shading, and up to
//!   [`MAX_LIGHTS`] physically based lights in real units (lux, lumens).
//! - [`brdf`] — the physically based reflectance model (GGX, Smith,
//!   Schlick, Lambert) and photometry (inverse-square illuminance,
//!   exposure), tested in `f64`; the PBR shader is a port of it.
//! - [`camera`] — a perspective orbit camera: project points to pixels,
//!   cast rays from pixels.
//! - [`commands`] — the **draw-command buffer**: a versioned, documented
//!   `u32` word stream (`SetProgram`, `SetUniformMat4`, `BindMesh`,
//!   `DrawIndexed` …). The web executor (`site/js/webgl2-executor.js`)
//!   replays it with WebGL2; a native or software backend could replay the
//!   same words.
//! - [`pick`] — ray vs. bounding box, nearest pickable node wins.
//! - [`sbmesh`] — the compact binary `.sbmesh` model format: meshes plus
//!   PBR material factors, imported offline from Blender's `.glb`.
//! - [`frame`] — compiles a scene + camera into one frame's commands.
//! - [`tonemap`] — a physical camera's exposure (aperture, shutter, ISO →
//!   EV₁₀₀) and the filmic tone curve that fits bright light onto a screen.
//! - [`bloom`] — the energy-preserving, threshold-free glow around bright
//!   light, as a tested CPU reference of the GPU's dual-filter chain.
//! - [`lens_glare`] — aperture-blade diffraction starbursts, collinear
//!   internal-reflection ghosts and lens presets (`Modern`, `NightFast`),
//!   redistributed inside the bloom budget without adding light.
//! - [`pipeline`] — the HDR frame graph: half-float targets, the bloom
//!   chain and the tone-map pass, emitted as commands.
//! - [`camera`] also has a [`FirstPersonCamera`] for walking around.
//! - [`cull`] — frustum culling: planes, frustums, clipping a doorway to
//!   the view.
//! - [`portals`] — rooms joined by doorways: draw only the rooms (and the
//!   lights) you could see through open doors. Nodes can carry levels of
//!   detail ([`LodLevel`]) chosen by their size on screen.
//! - [`shadow`] — shadow maps for the sun, spot and point lights: the
//!   light cameras, the depth bias, and soft penumbrae sized by the light.
//! - [`shadow_pass`] — a frame's shadow passes: which lights get a map,
//!   drawing every caster into it, and binding the maps for shading.
//! - [`media`] — light in the air: fog, smoke and dust that scatter and
//!   absorb light (Beer–Lambert, Henyey–Greenstein), marched through a
//!   froxel grid so sunbeams are carved by the shadow maps.
//! - [`motes`] — seeded, drifting dust motes that sparkle only in a beam.
//! - [`taa`] — temporal anti-aliasing: Halton sub-pixel jitter, depth
//!   reprojection and neighbourhood clamping, so thin edges stop shimmering.
//! - [`spectral`] — opt-in 8-band spectral shading for lights and
//!   surfaces that carry spectra, so paints that match under one lamp can
//!   part under another (metamerism).
//! - [`vision`] — night vision: rods and cones (CIE mesopic photometry),
//!   the Purkinje shift, loss of colour and detail in the dark, and the
//!   eye's slow adaptation, as a stage before the tone curve.
//! - [`probes`] — indirect light that updates live: irradiance probes on
//!   a grid per room, refreshed a few at a time by rays through a BVH, so
//!   switching a lamp relights the room by bounce within half a second.
//! - [`screen_gi`] — ground-truth ambient occlusion and screen-space
//!   reflections, worked out from each frame's depth.
//! - [`pathtrace`] — a reference path tracer the probes are checked
//!   against (tests and offline tools only).
//!
//! Geometry and transforms are `f64` (from `simbiguity-math`) until the
//! command buffer, which is `f32` — the GPU's native width.
//!
//! `#![no_std]` with `alloc`.
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

/// The colour of a hot glowing body. It lives in `simbiguity-colour` with
/// the rest of the colour science, and is re-exported here so the renderer
/// keeps its old path `simbiguity_render::blackbody`.
pub use simbiguity_colour::blackbody;
pub mod bake;
pub mod bloom;
pub mod brdf;
mod brdf_fresnel;
mod brdf_layers;
mod brdf_spectral;
pub mod camera;
pub mod catalog_material;
pub mod clipmap;
mod clipmap_layered;
mod cloud_coverage;
mod cloud_lighting;
mod cloud_march;
mod cloud_noise;
mod cloud_noise_worley;
mod cloud_temporal;
mod cloud_volumes;
pub mod clouds;
pub mod commands;
pub mod cull;
pub mod decode;
pub mod device_tier;
pub mod eye;
mod eye_histogram;
pub mod frame;
#[cfg(feature = "outdoor")]
mod frame_outdoor;
mod froxel_volume;
mod ground_layers;
pub mod ibl;
mod ibl_clouds;
mod ibl_pyramid;
#[cfg(not(target_arch = "wasm32"))]
mod ibl_pyramid_native;
mod ibl_pyramid_sample;
#[cfg(target_arch = "wasm32")]
mod ibl_pyramid_wasm;
mod impostor_bake;
pub mod interp;
pub mod lens_glare;
#[cfg(feature = "spectral-shading")]
mod light_emitter;
pub mod look;
mod look_flags;
pub mod ltc;
pub mod luminaire;
mod material_cache;
#[cfg(feature = "outdoor")]
pub mod meadow;
pub mod media;
pub mod media_temporal;
pub mod mesh;
pub mod motes;
pub mod ocean;
mod ocean_foam;
mod ocean_foam_tex;
mod ocean_spray;
mod outdoor_ground;
pub mod path;
pub mod pathtrace;
pub mod photometry;
mod photometry_lm63;
pub mod physical_camera;
pub mod pick;
pub mod pipeline;
mod pipeline_luminance;
pub mod portals;
mod portals_query;
pub mod probes;
pub mod projector;
pub mod rain;
#[cfg(feature = "reflection-probes")]
pub mod reflection_probes;
pub mod sbmesh;
pub mod scanned_material;
pub mod scene;
pub mod screen_gi;
pub mod shadow;
#[cfg(feature = "shadow-cache")]
mod shadow_cache;
mod shadow_cascades;
mod shadow_filter;
#[cfg(feature = "instanced-shadows")]
mod shadow_instances;
pub mod shadow_pass;
pub mod skinning;
pub mod sky_dome;
mod sky_dome_mesh;
pub mod spectral;
#[cfg(feature = "gpu-driven")]
pub mod static_segments;
pub mod subsurface;
#[cfg(feature = "surface-weather")]
pub mod surface_weather;
pub mod taa;
mod terrain_atlas;
pub mod terrain_material;
mod texture_recipe;
pub mod texture_residency;
pub mod tonemap;
pub mod trace;
pub mod vision;
#[cfg(feature = "wear")]
pub mod wear;
pub mod wire;

pub use bake::{
    bake_scene, bake_scene_combined, baked_geometry_hash, charlie_directional_albedo,
    prepare_scene_for_bake, BakeConfig, BakeError, BakedLight, BAKE_MAGIC, BAKE_VERSION,
    MAX_BAKED_LIGHTS,
};
pub use camera::{Camera, ExposureMode, FirstPersonCamera, OrbitCamera, PhysicalCamera};
pub use catalog_material::{
    bevel_radius_for, catalog_material, catalog_specular_aa_roughness,
    format_texture_bindings_json, pack_material_maps, render_material, scanned_set_for,
    seed_uv_offset, seed_variation, set_scene_surface_detail, triplanar_weights, CachedMaps,
    Finish, MaterialCache, MaterialError, MaterialSource, ScannedSet, TextureBinding,
    TextureRecipe, DEFAULT_BEVEL_RADIUS, DEFAULT_TEXTURE_SIZE, PREVIEW_TEXTURE_SIZE,
};
pub use clipmap::{
    Clipmap, ClipmapConfig, ClipmapLevel, DemHeightfield, FlatHeightfield, FnHeightfield,
    Heightfield, ProceduralTerrain, RingIndexSlices, Terrain,
};
pub use clouds::{
    CloudDetailVolume, CloudFrame, CloudHistory, CloudLayer, CloudNoiseVolume, CloudType,
};
pub use commands::{
    Blend, Command, CommandBuffer, Cull, Program, TargetFormat, Uniform, INSTANCE_TRANSFORM_STRIDE,
};
pub use cull::{
    bayer_4x4, bayer_passes_coarse, bayer_passes_fine, projected_error_pixels,
    projected_height_pixels, select_lod_chain, switch_pixels_for_error, Frustum, LodChoice, Plane,
    DEFAULT_LOD_FADE_BAND,
};
pub use decode::DecodeError;
pub use device_tier::{DeviceTier, TierProbe, TierSettings};
pub use eye::{AutoExposure, Eye, LuminanceHistogram};
#[cfg(feature = "gpu-driven")]
pub use frame::encode_frame_with_cells;
#[cfg(feature = "reflection-probes")]
pub use frame::gi::ensure_auto_reflection_probes;
pub use frame::{encode_frame, encode_frame_culled, FrameBuf, InstanceStats};
pub use ibl::{Sh9, SkyIbl};
pub use ibl_pyramid::box_parallax_direction;
pub use interp::{decompose_trs, interpolate_mat4, interpolate_pose, StepTransforms};
pub use lens_glare::LensPreset;
pub use look::{Look, LookFlags};
pub use ltc::LtcTables;
pub use luminaire::{cc0_sample_profiles, Bulb, BulbSpectrum, Fabric, Luminaire, Shade};
#[cfg(feature = "outdoor")]
pub use meadow::{
    build_blade_clump_mesh, build_blade_clump_mesh_shaped, estimate_meadow_cover, scatter_meadow,
    MeadowExclusion, MeadowSpec, DEFAULT_BLADE_WIDTH_RATIO, DEFAULT_CLUMP_RADIUS_RATIO,
    DEFAULT_GRASS_THIN_START,
};
pub use media::{
    froxel_inject_cell, froxel_integrate_column, froxel_lookup_column, froxel_volume, Atmosphere,
    DensityVolume, FroxelCamera, FroxelIntegrated, FroxelSample, FroxelVolume, Froxels, Medium,
    ScatterRgb,
};
pub use media_temporal::{blend_froxel_sample, FroxelFrame, FroxelHistory};
pub use mesh::Mesh;
pub use motes::Motes;
pub use ocean::{
    f16_to_f32, f32_to_f16, generate_foam_texture, OceanDetail, OceanFoamField, OceanLayer,
    OceanSprayField, OceanSprayParticle,
};
pub use photometry::{IesError, IesId, IesProfile};
pub use pick::{Aabb, Hit, Ray};
pub use pipeline::{
    CameraPost, HdrPipeline, Post, Tone, LUM_MID_SIZE, LUM_MID_TARGET, LUM_REDUCE_SIZE,
    LUM_REDUCE_TARGET,
};
pub use portals::{Cell, CellId, Level, Portal, Visibility};
pub use probes::{
    GiBox, GiGeometryMode, GiScene, GpuProbeGridParams, ProbeGrid, ProbeSettings, Probes,
};
#[cfg(feature = "reflection-probes")]
pub use reflection_probes::{
    box_influence_weight, LiveReflectionProbe, ReflectionProbeSpec, ReflectionProbeUniforms,
    ReflectionProbes, MAX_REFL_PROBES, REFL_PROBE_FACE_SIZE, REFL_PROBE_MIP_COUNT,
    REFL_PROBE_TOP_INNER,
};
pub use sbmesh::{Model, ModelLod, Part, PartMaterial, SbmeshError};
#[cfg(feature = "spectral-shading")]
pub use scene::LightEmitter;
pub use scene::{
    Daylight, GrassLayer, Impostor, InstanceSet, InstanceTransform, Instances, Light, LightShape,
    LightSource, LodLevel, Maps, Material, MeshId, Node, NodeId, Scene, Shading, Subsurface,
    Texture, TextureId, MAX_LIGHTS, NO_TEXTURE,
};
pub use screen_gi::ScreenGi;
pub use shadow::{Shadow, MAX_SHADOWS};
#[cfg(feature = "shadow-cache")]
pub use shadow_cache::ShadowCache;
pub use shadow_pass::{ShadowAllocation, ShadowBudget};
pub use simbiguity_colour::Spectrum;
#[cfg(feature = "wear")]
pub use simbiguity_texture::{Environment, LivedIn, VertexWearGeometry, WearFamily};
pub use skinning::{
    bone_segment_transform, invert_affine_mat4, mat4_to_f32, max_vertex_displacement,
    normalise_weights, pack_skin_buffer, skin_mesh_cpu, skin_vertex_cpu, BonePalette,
    BonePaletteId, SkinVertex, IDENTITY_MAT4_F32, MAX_BONES, MAX_INFLUENCES, SKIN_STRIDE,
};
pub use sky_dome::{
    bright_limb_tangent, build_disc_mesh, build_moon_phase_mesh, build_star_orb_mesh,
    horizontal_to_dir, limiting_magnitude_for_ev100, moon_basis, moon_transform,
    write_moon_phase_vertices, MoonDisc, SkyDome, SkyDomeConfig, StarPoint, StarTier,
    DEFAULT_MOON_SEGMENTS, MAX_STAR_MAGNITUDE,
};
#[cfg(feature = "gpu-driven")]
pub use static_segments::StaticSegments;
#[cfg(feature = "surface-weather")]
pub use surface_weather::{MaterialWeather, SurfaceWeather, WeatheredSurface};
pub use taa::{RenderScaleConfig, RenderScaleGovernor};
pub use terrain_material::{
    apply_outdoor_atmosphere, attach_layered_ground, bake_terrain_material_atlas,
    build_outdoor_sky_ibl, compute_terrain_splat_weights, dominant_terrain_layer,
    eval_ground_layers, height_blend_weights, pack_far_ground_rgba, pack_far_rgba, pack_splat_rgba,
    terrain_far_surface, GroundField, GroundFieldSample, GroundLayerWeights, GroundLayers,
    TerrainCellSample, TERRAIN_LAYER_COUNT, TERRAIN_LAYER_DRY_RIDGE, TERRAIN_LAYER_GRASS,
    TERRAIN_LAYER_LINEAR_COLOR, TERRAIN_LAYER_ROCK, TERRAIN_LAYER_ROUGHNESS, TERRAIN_LAYER_SAND,
    TERRAIN_LAYER_SCREE, TERRAIN_LAYER_SNOW, TERRAIN_LAYER_SOIL, TERRAIN_LAYER_WET_SOIL,
    TERRAIN_OVERLAY_BASALT, TERRAIN_OVERLAY_CHAR, TERRAIN_OVERLAY_ICE, TERRAIN_OVERLAY_NONE,
    TERRAIN_OVERLAY_TINT,
};
pub use texture_residency::{
    mip_chain_texels, texel_need, tier_bytes, tier_for_need, ResidencyBudget, TextureResidency,
    DEFAULT_DESKTOP_BUDGET_BYTES, DEFAULT_DETAIL_SIZE, DEFAULT_MOBILE_BUDGET_BYTES,
    DEMOTION_HYSTERESIS_FRAMES, MAX_TIER, MIN_TIER,
};
pub use tonemap::GradingPreset;
pub use trace::{
    caustic_texture_slot, doubling_noise_estimate, format_caustics_hud, Bsdf, CausticConfig,
    CausticFrame, CausticMap, CausticTextureSlot, LiveGpuScene, PhotoModeError, PhotoPhase,
    PhotoRenderer, PhotoStillGate, SpectralMode, SphereLight, TraceScene, PHOTO_MAX_SPP,
    PHOTO_NOISE_TARGET, PHOTO_SETTLE_FRAMES,
};
#[cfg(feature = "wear")]
pub use wear::{
    apply_wear_to_material, bake_scene_wear, bake_wear_geometry, compute_daylight_factor,
    min_traffic_distance, restyle_scene_wear, NodeWearGeometry, WearGeometry, WearInputs,
    WearStats,
};
pub use wire::{
    wire_asset_payload_bytes, SceneMirror, SceneWriter, WireCamera, WireError, WIRE_MAGIC,
    WIRE_VERSION,
};
