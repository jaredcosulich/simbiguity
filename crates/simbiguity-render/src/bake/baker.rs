//! Offline deterministic path-traced baker using full-geometry [`TraceScene`].
//!
//! For each light source in a [`Scene`], traces:
//! 1. **Per-light diffuse indirect lightmaps** (cosine-weighted hemisphere
//!    integration over texels rasterised from the packed lightmap UV atlas,
//!    with gutter dilation so bilinear filtering never bleeds dark seams),
//! 2. **Per-light GGX-prefiltered octahedral reflection probes** (parallax-
//!    corrected to the room box at runtime), and
//! 3. **Per-light octahedral irradiance volumes** (for movable objects carried
//!    through the room, with Chebyshev visibility moments).
//!
//! All random draws are seeded deterministically per `(seed, channel, item)` so
//! single-threaded (`no_std`) and multi-threaded (`std`) bakes produce
//! bit-identical output.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_geometry::{
    pack_scene_lightmap_uvs, LightmapAtlasConfig, LightmapAtlasStats, Transform, TriMesh,
};
use simbiguity_math::{Mat4, Vec3};

use crate::mesh::Mesh;
use crate::scene::{LightShape, LightSource, Scene, Shading};
use crate::trace::scene::{SphereLight, TraceScene};

use super::lightmap::{bake_lightmap_layer, rasterize_lightmap_surfaces};
use super::probes::{
    bake_irradiance_volume, bake_reflection_probe_layer, choose_volume_grid, static_room_bounds,
};
use super::{BakeConfig, BakedLight, MAX_BAKED_LIGHTS};

/// Returns `true` when `scene.nodes[node_idx]` is static opaque PBR geometry
/// eligible to receive baked lightmaps.
pub(crate) fn is_static_baked_node(scene: &Scene, node_idx: usize) -> bool {
    let Some(node) = scene.nodes.get(node_idx) else {
        return false;
    };
    if !node.visible
        || !node.baked_lightmap
        || node.material.shading != Shading::Pbr
        || node.material.is_blended()
        || node.material.is_transmissive()
    {
        return false;
    }
    if scene.dynamic_meshes.contains(&node.mesh) {
        return false;
    }
    scene
        .meshes
        .get(node.mesh.0 as usize)
        .is_some_and(|m| m.triangle_count() > 0)
}

/// Deterministic 64-bit FNV-1a hash of the static baked geometry in `scene`.
/// Stored in `.sbbake` headers so runtime loading can verify the scene matches.
pub fn baked_geometry_hash(scene: &Scene) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    mix(b"sbbake-geom-v1");
    for (ni, node) in scene.nodes.iter().enumerate() {
        if !is_static_baked_node(scene, ni) {
            continue;
        }
        mix(&(ni as u64).to_le_bytes());
        for c in node.transform.m {
            mix(&c.to_bits().to_le_bytes());
        }
        if let Some(m) = scene.meshes.get(node.mesh.0 as usize) {
            mix(&(m.triangle_count() as u64).to_le_bytes());
            let b = m.bounds();
            for c in [b.min.x, b.min.y, b.min.z, b.max.x, b.max.y, b.max.z] {
                mix(&c.to_bits().to_le_bytes());
            }
        }
    }
    h
}

/// Prepares `scene` for baked lightmapping by giving every static baked node a
/// unique [`crate::scene::MeshId`] and packing all static geometry into ONE deterministic,
/// non-overlapping lightmap UV atlas (`scene.mesh_lightmap_uvs`).
///
/// Running this with the same `config` on the browser scene before loading a
/// `.sbbake` asset reproduces the exact vertex layout and lightmap UVs used
/// during offline baking.
pub fn prepare_scene_for_bake(
    scene: &mut Scene,
    config: LightmapAtlasConfig,
) -> LightmapAtlasStats {
    let static_nodes: Vec<usize> = (0..scene.nodes.len())
        .filter(|&ni| is_static_baked_node(scene, ni))
        .collect();
    if static_nodes.is_empty() {
        return LightmapAtlasStats {
            chart_count: 0,
            texels_per_metre: 0.0,
            occupancy: 0.0,
            resolution: config.resolution.max(16),
            padding: config.padding.max(1),
        };
    }

    // Ensure every static baked node owns a unique MeshId so two instances of
    // the same prop never overwrite each other's atlas coordinates.
    let mut seen_meshes = vec![false; scene.meshes.len()];
    for &ni in &static_nodes {
        let mid = scene.nodes[ni].mesh.0 as usize;
        if mid < seen_meshes.len() && seen_meshes[mid] {
            let cloned = scene.meshes[mid].clone();
            let new_id = scene.add_mesh(cloned);
            scene.nodes[ni].mesh = new_id;
            seen_meshes.push(true);
        } else if mid < seen_meshes.len() {
            seen_meshes[mid] = true;
        }
    }

    // Extract world-space TriMeshes for uniform world-metre atlas packing.
    let mut items: Vec<(TriMesh, Transform)> = Vec::with_capacity(static_nodes.len());
    let mut world_meshes: Vec<TriMesh> = Vec::with_capacity(static_nodes.len());
    for &ni in &static_nodes {
        let node = &scene.nodes[ni];
        let mesh = &scene.meshes[node.mesh.0 as usize];
        let local_tm = mesh.to_trimesh();
        let world_tm = transform_trimesh_mat4(&local_tm, &node.transform);
        world_meshes.push(world_tm);
        items.push((local_tm, Transform::IDENTITY));
    }

    // Pack using world-transformed meshes for exact world-metre chart sizing,
    // then map the resulting split vertices back onto each node's local space
    // via the inverse model transform (or keep exact local coordinates by
    // running chart packing on world positions and inverting only positions/normals).
    // Even simpler and exact: pass world-transformed meshes into
    // `pack_scene_lightmap_uvs` and store the packed lightmap UVs alongside the
    // exact local-space coordinates by storing inverse-transformed copies, OR
    // keep identity-transformed meshes with their node transform.
    let world_items: Vec<(TriMesh, Transform)> = world_meshes
        .into_iter()
        .map(|m| (m, Transform::IDENTITY))
        .collect();
    let (packed_world, stats) = pack_scene_lightmap_uvs(&world_items, config);

    // Ensure `scene.mesh_lightmap_uvs` has slots for all meshes.
    if scene.mesh_lightmap_uvs.len() < scene.meshes.len() {
        scene
            .mesh_lightmap_uvs
            .resize_with(scene.meshes.len(), Vec::new);
    }

    for (&ni, packed_w) in static_nodes.iter().zip(packed_world.iter()) {
        let node = &scene.nodes[ni];
        let inv = node.transform.inverse().unwrap_or(Mat4::IDENTITY);
        let local_tm = transform_trimesh_mat4(packed_w, &inv);
        let new_mesh = Mesh::from_trimesh(&local_tm);
        let lm_uvs: Vec<f32> = packed_w
            .lightmap_uvs
            .iter()
            .flat_map(|uv| [uv[0] as f32, uv[1] as f32])
            .collect();
        let mid = node.mesh.0 as usize;
        scene.meshes[mid] = new_mesh;
        scene.mesh_lightmap_uvs[mid] = lm_uvs;
    }

    stats
}

fn transform_trimesh_mat4(src: &TriMesh, m: &Mat4) -> TriMesh {
    let normal_m = m.inverse().map(|inv| inv.transpose()).unwrap_or(*m);
    let mut dst = src.clone();
    for p in &mut dst.positions {
        *p = m.transform_point(*p);
    }
    for n in &mut dst.normals {
        *n = normal_m.transform_vector(*n).normalize().unwrap_or(Vec3::Y);
    }
    for t in &mut dst.tangents {
        let d = m
            .transform_vector(Vec3::new(t[0], t[1], t[2]))
            .normalize()
            .unwrap_or(Vec3::X);
        *t = [d.x, d.y, d.z, t[3]];
    }
    dst
}

/// One isolated light channel to bake independently.
pub(super) struct ChannelSpec {
    pub(super) trace_scene: TraceScene,
    default_weight: [f32; 3],
    ref_intensity: f64,
    is_sky_channel: bool,
}

fn light_color_and_intensity(light: &LightSource) -> ([f32; 3], f64) {
    match *light {
        LightSource::Sun { lux, color, .. } => (color, lux),
        LightSource::Point { lumens, color, .. }
        | LightSource::Spot { lumens, color, .. }
        | LightSource::Area { lumens, color, .. } => (color, lumens),
        LightSource::Projector { lux, color, .. } => (color, lux),
    }
}

fn with_white_color(mut light: LightSource) -> LightSource {
    match &mut light {
        LightSource::Sun { color, .. }
        | LightSource::Point { color, .. }
        | LightSource::Spot { color, .. }
        | LightSource::Area { color, .. }
        | LightSource::Projector { color, .. } => *color = [1.0, 1.0, 1.0],
    }
    light
}

/// Builds per-light isolated [`TraceScene`] channels (each with white colour
/// `[1, 1, 1]` so runtime weights control both intensity and RGB tint), plus
/// an optional sky/emissive channel when `scene.ambient_lux > 0` or emissive
/// geometry is present.
fn build_channel_specs(
    scene: &Scene,
    base_trace: &TraceScene,
    include_sky: bool,
) -> Vec<ChannelSpec> {
    let mut specs = Vec::new();
    let max_light_channels = if include_sky {
        MAX_BAKED_LIGHTS.saturating_sub(1)
    } else {
        MAX_BAKED_LIGHTS
    };

    // Match the exact promotion logic of `TraceScene::from_scene`: walk
    // `scene.lights` and pair each light with either its promoted `SphereLight`
    // or its analytic `LightSource` entry.
    let mut area_cursor = 0usize;
    let mut analytic_cursor = 0usize;
    let mut promoted_nodes = vec![false; scene.nodes.len()];

    for &light in scene.lights.iter().take(max_light_channels) {
        let (default_weight, ref_intensity) = light_color_and_intensity(&light);
        let mut ch_scene = base_trace.clone();
        ch_scene.lights.clear();
        ch_scene.area_lights.clear();
        ch_scene.sky = [0.0; 3];
        for m in &mut ch_scene.materials {
            m.emission = [0.0; 3];
        }

        let is_promoted = match light {
            LightSource::Point { position, .. } | LightSource::Spot { position, .. } => {
                if let Some(idx) = find_bulb_node_index(scene, position, &promoted_nodes) {
                    promoted_nodes[idx] = true;
                    true
                } else {
                    false
                }
            }
            LightSource::Area {
                position,
                shape: LightShape::Sphere { .. },
                ies: None,
                ..
            } => {
                if let Some(idx) = find_bulb_node_index(scene, position, &promoted_nodes) {
                    promoted_nodes[idx] = true;
                }
                true
            }
            _ => false,
        };

        if is_promoted {
            if let Some(sl) = base_trace.area_lights.get(area_cursor).copied() {
                area_cursor += 1;
                let white_sl = white_sphere_light(sl, default_weight);
                ch_scene.area_lights.push(white_sl);
            }
        } else if analytic_cursor < base_trace.lights.len() {
            let l = base_trace.lights[analytic_cursor];
            analytic_cursor += 1;
            ch_scene.lights.push(with_white_color(l));
        }

        specs.push(ChannelSpec {
            trace_scene: ch_scene,
            default_weight,
            ref_intensity,
            is_sky_channel: false,
        });
    }

    let has_emissive = base_trace
        .materials
        .iter()
        .any(|m| m.emission[0] > 0.0 || m.emission[1] > 0.0 || m.emission[2] > 0.0);
    let has_sky = base_trace.sky[0] > 0.0 || base_trace.sky[1] > 0.0 || base_trace.sky[2] > 0.0;
    if include_sky && (has_sky || has_emissive) && specs.len() < MAX_BAKED_LIGHTS {
        let mut sky_scene = base_trace.clone();
        sky_scene.lights.clear();
        sky_scene.area_lights.clear();
        specs.push(ChannelSpec {
            trace_scene: sky_scene,
            default_weight: [1.0, 1.0, 1.0],
            ref_intensity: scene.ambient_lux,
            is_sky_channel: true,
        });
    }

    // Ensure at least one channel exists even on an unlit test scene.
    if specs.is_empty() {
        specs.push(ChannelSpec {
            trace_scene: base_trace.clone(),
            default_weight: [1.0, 1.0, 1.0],
            ref_intensity: 1.0,
            is_sky_channel: true,
        });
    }

    specs
}

fn find_bulb_node_index(scene: &Scene, position: Vec3, promoted: &[bool]) -> Option<usize> {
    for (i, node) in scene.nodes.iter().enumerate() {
        if promoted[i] || !node.visible || node.material.shading != Shading::Unlit {
            continue;
        }
        let Some(mesh) = scene.meshes.get(node.mesh.0 as usize) else {
            continue;
        };
        let bounds = mesh.bounds().transformed(&node.transform);
        let ext = (bounds.max - bounds.min) * 0.5;
        let radius = (ext.x + ext.y + ext.z) / 3.0;
        if (bounds.centre() - position).length() <= 0.01 && radius > 1e-4 && radius < 0.5 {
            return Some(i);
        }
    }
    None
}

pub(super) fn white_sphere_light(mut sl: SphereLight, orig_color: [f32; 3]) -> SphereLight {
    // Divide out `orig_color` per channel to recover the uncoloured sphere
    // radiance (handling zero components safely by falling back to max channel).
    let mut scalar = 0.0f64;
    for (c, &col) in orig_color.iter().enumerate() {
        let cc = f64::from(col);
        if cc > 1e-6 {
            scalar = sl.radiance[c] / cc;
            break;
        }
    }
    sl.radiance = [scalar, scalar, scalar];
    sl
}

/// Bakes per-light indirect lightmaps, per-light parallax-corrected reflection
/// probes, and a per-light irradiance volume for `scene`.
///
/// Calls [`prepare_scene_for_bake`] so every static node in `scene` receives
/// unique non-overlapping lightmap UVs, then path-traces each light channel
/// independently from the full [`TraceScene`].
pub fn bake_scene(scene: &mut Scene, config: BakeConfig) -> (BakedLight, LightmapAtlasStats) {
    let atlas_cfg = LightmapAtlasConfig {
        resolution: config.atlas_resolution.max(16),
        padding: config.atlas_padding.max(1),
        max_chart_triangles: 128,
    };
    let stats = prepare_scene_for_bake(scene, atlas_cfg);
    let base_trace = TraceScene::from_scene(scene);
    let channels = build_channel_specs(scene, &base_trace, config.include_sky_channel);
    let baked = bake_with_channels(scene, &base_trace, &channels, config, atlas_cfg);
    (baked, stats)
}

/// Bakes all active lights in `scene` into ONE combined channel (reference
/// baseline for verifying [`bake_scene`]'s per-light linear additivity).
pub fn bake_scene_combined(
    scene: &mut Scene,
    config: BakeConfig,
) -> (BakedLight, LightmapAtlasStats) {
    let atlas_cfg = LightmapAtlasConfig {
        resolution: config.atlas_resolution.max(16),
        padding: config.atlas_padding.max(1),
        max_chart_triangles: 128,
    };
    let stats = prepare_scene_for_bake(scene, atlas_cfg);
    let base_trace = TraceScene::from_scene(scene);
    let channels = vec![ChannelSpec {
        trace_scene: base_trace.clone(),
        default_weight: [1.0, 1.0, 1.0],
        ref_intensity: 1.0,
        is_sky_channel: false,
    }];
    let baked = bake_with_channels(scene, &base_trace, &channels, config, atlas_cfg);
    (baked, stats)
}

fn bake_with_channels(
    scene: &Scene,
    base_trace: &TraceScene,
    channels: &[ChannelSpec],
    config: BakeConfig,
    atlas_cfg: LightmapAtlasConfig,
) -> BakedLight {
    let lm_w = atlas_cfg.resolution;
    let lm_h = atlas_cfg.resolution;
    let surfaces = rasterize_lightmap_surfaces(scene, lm_w, lm_h);
    let bounds = static_room_bounds(scene);
    let refl_pos = bounds.centre();
    let vol_grid = choose_volume_grid(&bounds, config.vol_spacing);
    let vol_normal_bias = 0.15;

    let mut lightmap_texels =
        Vec::with_capacity(channels.len() * (lm_w as usize) * (lm_h as usize) * 4);
    let refl_inner = config.refl_inner.max(4);
    let refl_mips = config.refl_mips.max(1);
    let refl_tile = refl_inner + 2;
    let refl_width = refl_mips * refl_tile;
    let refl_height = refl_tile;
    let mut refl_texels =
        Vec::with_capacity(channels.len() * (refl_width as usize) * (refl_height as usize) * 4);

    for (ci, ch) in channels.iter().enumerate() {
        let layer_lm = bake_lightmap_layer(
            &ch.trace_scene,
            &surfaces,
            lm_w,
            lm_h,
            config.samples_per_texel,
            config.max_bounces,
            config.seed,
            ci,
        );
        for px in layer_lm {
            lightmap_texels.extend_from_slice(&[px[0], px[1], px[2], 1.0]);
        }

        let layer_refl = bake_reflection_probe_layer(
            &ch.trace_scene,
            refl_pos,
            refl_inner,
            refl_mips,
            config.refl_samples,
            config.max_bounces,
            config.seed,
            ci,
        );
        refl_texels.extend_from_slice(&layer_refl);
    }

    let (vol_width, vol_height, vol_texels) = bake_irradiance_volume(
        base_trace,
        channels,
        &vol_grid,
        config.vol_rays,
        config.max_bounces,
        config.seed,
    );

    let default_weights: Vec<[f32; 3]> = channels.iter().map(|c| c.default_weight).collect();
    let weights = default_weights.clone();
    let ref_intensities: Vec<f64> = channels.iter().map(|c| c.ref_intensity).collect();
    let is_sky_channel: Vec<bool> = channels.iter().map(|c| c.is_sky_channel).collect();
    let geometry_hash = baked_geometry_hash(scene);

    BakedLight {
        seed: config.seed,
        geometry_hash,
        atlas_resolution: atlas_cfg.resolution,
        atlas_padding: atlas_cfg.padding,
        light_count: channels.len(),
        lm_width: lm_w,
        lm_height: lm_h,
        lightmap_texels,
        refl_pos,
        refl_box_min: bounds.min,
        refl_box_max: bounds.max,
        refl_inner,
        refl_mips,
        refl_width,
        refl_height,
        refl_texels,
        vol_grid,
        vol_normal_bias,
        vol_width,
        vol_height,
        vol_texels,
        weights,
        default_weights,
        ref_intensities,
        is_sky_channel,
        version: 1,
    }
}
