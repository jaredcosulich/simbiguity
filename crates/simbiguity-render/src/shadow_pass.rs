//! The shadow passes of one frame: which lights get a shadow map, drawing
//! every shadow caster into those maps, and handing the maps to the PBR
//! shader.
//!
//! The math of a single map (its cameras, bias, penumbra) is in
//! [`crate::shadow`]; this module is the bookkeeping that turns a
//! [`Scene`]'s [`Scene::shadows`] list into draw commands. [`crate::frame`]
//! calls it before the main pass, so the maps are ready when the scene is
//! shaded.

use alloc::vec::Vec;

#[cfg(any(test, not(feature = "shadow-cache")))]
use simbiguity_math::Mat4;
use simbiguity_math::Vec3;

use crate::brdf::{point_candela, spot_candela};
#[cfg(not(feature = "shadow-cache"))]
use crate::commands::Blend;
use crate::commands::{CommandBuffer, Uniform};
#[cfg(any(test, not(feature = "shadow-cache")))]
use crate::commands::{Program, TargetFormat};
use crate::frame::CachedMeshBounds;
use crate::pick::Aabb;
use crate::scene::{LightShape, LightSource, Node, Scene, MAX_LIGHTS};
#[cfg(any(test, not(feature = "shadow-cache")))]
use crate::shadow::MapKind;
use crate::shadow::{
    self, CascadeView, ShadowMap, CASCADE_MAP_SIZE, CUBE_SIZE, MAP_SIZE, MAX_SHADOWS,
};
#[cfg(feature = "shadow-cache")]
pub use crate::shadow_cache::ShadowCache;
#[cfg(feature = "instanced-shadows")]
use crate::shadow_instances::append_instanced_caster_bounds;
#[cfg(all(feature = "instanced-shadows", not(feature = "shadow-cache")))]
use crate::shadow_instances::draw_instanced_casters;

/// Default shadow-atlas texel budget: one 2048 × 2048 atlas (4 194 304 texels).
///
/// A single sun/spot map at 1024² uses 1 048 576 texels; a point light's 6-face
/// cube at 512² uses 1 572 864 texels. When more lights compete for shadow
/// maps, lower-contribution lights tier down in resolution or fall back to
/// probe-baked visibility so total allocation never exceeds the budget.
pub const DEFAULT_ATLAS_TEXELS: u64 = 2048 * 2048;

/// Per-frame shadow-atlas budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShadowBudget {
    /// Maximum hardware shadow slots bound in one frame (capped at [`MAX_SHADOWS`]).
    pub max_slots: usize,
    /// Maximum total shadow-map texels across all allocated maps and cube faces.
    pub max_atlas_texels: u64,
}

impl Default for ShadowBudget {
    fn default() -> ShadowBudget {
        ShadowBudget {
            max_slots: MAX_SHADOWS,
            max_atlas_texels: DEFAULT_ATLAS_TEXELS,
        }
    }
}

/// One light's allocated slice of the shadow budget.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShadowAllocation {
    /// Index into [`Scene::lights`].
    pub light: usize,
    /// Light physical/angular size ([`crate::Shadow::size`]).
    pub size: f64,
    /// Chosen per-face map resolution (pixels).
    pub resolution: u32,
    /// Total texels consumed (`resolution²` for Sun/Spot/Projector, `6 × resolution²` for Point).
    pub texels: u64,
    /// Screen-contribution ranking score (higher gets priority).
    pub score: f64,
}

fn range_fade(distance: f64, range: f64) -> f64 {
    if !range.is_finite() || range <= 0.0 {
        return 1.0;
    }
    let ratio = distance / range;
    if ratio >= 1.0 {
        return 0.0;
    }
    let r2 = ratio * ratio;
    let f = (1.0 - r2 * r2).max(0.0);
    f * f
}

/// Estimates a light's screen contribution relative to `eye` and caster `bounds`
/// for shadow-budget ranking (largest contribution gets a shadow map first).
pub fn light_contribution(light: &LightSource, eye: Vec3, bounds: &Aabb) -> f64 {
    let focus = if bounds.is_empty() {
        eye
    } else {
        let centre = (bounds.min + bounds.max) * 0.5;
        // Blend camera eye and scene centre so nearby lamps dominate without
        // starving the main light illuminating what the camera faces.
        eye * 0.7 + centre * 0.3
    };
    let color_lum = |c: [f32; 3]| {
        (0.2126 * f64::from(c[0]) + 0.7152 * f64::from(c[1]) + 0.0722 * f64::from(c[2])).max(0.0)
    };
    match light.without_spectrum() {
        LightSource::Sun { lux, color, .. } => lux.max(0.0) * color_lum(color),
        LightSource::Point {
            position,
            lumens,
            range,
            color,
        } => {
            let d = (position - focus).length();
            let fade = range_fade(d, range);
            if fade <= 0.0 {
                return 0.0;
            }
            point_candela(lumens.max(0.0)) * fade * color_lum(color) / (d * d + 0.25)
        }
        LightSource::Spot {
            position,
            lumens,
            outer,
            range,
            color,
            ..
        } => {
            let d = (position - focus).length();
            let fade = range_fade(d, range);
            if fade <= 0.0 {
                return 0.0;
            }
            spot_candela(lumens.max(0.0), outer) * fade * color_lum(color) / (d * d + 0.25)
        }
        LightSource::Projector {
            position,
            lux,
            throw,
            range,
            color,
            ..
        } => {
            let d = (position - focus).length();
            let fade = range_fade(d, range);
            if fade <= 0.0 {
                return 0.0;
            }
            (lux.max(0.0) * throw * throw) * fade * color_lum(color) / (d * d + 0.25)
        }
        LightSource::Area {
            position,
            lumens,
            range,
            color,
            ..
        } => {
            let d = (position - focus).length();
            let fade = range_fade(d, range);
            if fade <= 0.0 {
                return 0.0;
            }
            point_candela(lumens.max(0.0)) * fade * color_lum(color) / (d * d + 0.25)
        }
        #[cfg(feature = "spectral-shading")]
        LightSource::Spectral { .. } => 0.0,
    }
}

/// Allocates shadow maps from `budget` for `scene.shadows`, ranked by
/// [`light_contribution`] (largest first).
///
/// Returns `(allocated, probe_fallback)` where `allocated` is guaranteed never
/// to exceed `budget.max_slots.min(MAX_SHADOWS)` or `budget.max_atlas_texels`,
/// and `probe_fallback` lists the light indices that missed out and rely on
/// probes' baked visibility instead.
pub fn allocate_shadow_budget(
    scene: &Scene,
    eye: Vec3,
    bounds: &Aabb,
    active_lights: Option<&[usize]>,
    budget: &ShadowBudget,
) -> (Vec<ShadowAllocation>, Vec<usize>) {
    let mut candidates: Vec<(usize, f64, f64)> = Vec::new();
    let max_light = scene.lights.len();
    for sh in &scene.shadows {
        if sh.light >= max_light {
            continue;
        }
        if let Some(active) = active_lights {
            if !active.contains(&sh.light) {
                continue;
            }
        }
        if candidates.iter().any(|(l, _, _)| *l == sh.light) {
            continue;
        }
        let score = light_contribution(&scene.lights[sh.light], eye, bounds);
        candidates.push((sh.light, sh.size, score));
    }

    // Highest contribution first; deterministic tie-break by light index.
    // Insertion sort avoids linking driftsort/quicksort into every 3D WASM
    // bridge for this small (typically ≤ 8) candidate list.
    for i in 1..candidates.len() {
        let mut j = i;
        while j > 0 {
            let ord = candidates[j]
                .2
                .total_cmp(&candidates[j - 1].2)
                .then_with(|| candidates[j - 1].0.cmp(&candidates[j].0));
            if ord == core::cmp::Ordering::Greater {
                candidates.swap(j - 1, j);
                j -= 1;
            } else {
                break;
            }
        }
    }

    let slot_cap = budget.max_slots.min(MAX_SHADOWS);
    let mut allocated = Vec::new();
    let mut probe_fallback = Vec::new();
    let mut used_texels: u64 = 0;

    for (light_idx, size, score) in candidates {
        // Hardware PBR shader only receives the first MAX_LIGHTS (or active_lights)
        // lights; lights beyond MAX_LIGHTS when unculled fall back to probes.
        let reachable = match active_lights {
            Some(active) => active.iter().take(MAX_LIGHTS).any(|&l| l == light_idx),
            None => light_idx < MAX_LIGHTS,
        };
        if !reachable || allocated.len() >= slot_cap || score <= 0.0 {
            probe_fallback.push(light_idx);
            continue;
        }
        let is_point = matches!(
            scene.lights[light_idx],
            LightSource::Point { .. }
                | LightSource::Area {
                    shape: LightShape::Point | LightShape::Sphere { .. } | LightShape::Tube { .. },
                    ..
                }
        );
        let is_sun = matches!(scene.lights[light_idx], LightSource::Sun { .. });
        let faces: u64 = if is_point { 6 } else { 1 };
        let sun_cap = effective_sun_cascade_size(scene);
        let tiers: &[u32] = if is_point {
            &[CUBE_SIZE, 256, 128]
        } else if is_sun {
            &[CASCADE_MAP_SIZE, MAP_SIZE, 512, 256]
        } else {
            &[MAP_SIZE, 512, 256]
        };
        let remaining = budget.max_atlas_texels.saturating_sub(used_texels);
        let picked = tiers
            .iter()
            .copied()
            .filter(|&res| !is_sun || res <= sun_cap)
            .find(|&res| faces * u64::from(res) * u64::from(res) <= remaining);
        match picked {
            Some(resolution) => {
                let texels = faces * u64::from(resolution) * u64::from(resolution);
                used_texels += texels;
                allocated.push(ShadowAllocation {
                    light: light_idx,
                    size,
                    resolution,
                    texels,
                    score,
                });
            }
            None => probe_fallback.push(light_idx),
        }
    }

    (allocated, probe_fallback)
}

/// Effective directional sun shadow-cascade resolution cap clamped to `[256, CASCADE_MAP_SIZE]`.
fn effective_sun_cascade_size(scene: &Scene) -> u32 {
    if scene.shadow_cascade_size > 0 {
        scene.shadow_cascade_size.clamp(256, CASCADE_MAP_SIZE)
    } else {
        CASCADE_MAP_SIZE
    }
}

/// Whether node `n` casts shadows: drawn opaque, and not itself glowing
/// (a glowing surface is the light, like a bulb's glass around its own
/// filament, and must not block it).
pub fn casts_shadow(n: &Node) -> bool {
    n.visible && !n.material.is_blended() && n.material.emissive <= 0.0
}

#[inline]
pub(crate) fn exclude_transmissive_for_sun(scene: &Scene, shadow_light_w: f64) -> bool {
    #[cfg(feature = "caustics")]
    {
        scene.caustics.is_some() && shadow_light_w == 0.0
    }
    #[cfg(not(feature = "caustics"))]
    {
        let _ = (scene, shadow_light_w);
        false
    }
}

/// Whether node `n` casts opaque shadows when a caustic map may be active.
///
/// When `has_caustic_map` is `true`, transmissive nodes stop casting opaque
/// sun shadows so the light-space caustic transmittance-ratio map provides
/// their true Fresnel, absorption, and focusing attenuation instead. Without
/// a caustic map (`false`), behaviour is identical to [`casts_shadow`].
pub fn casts_shadow_for(n: &Node, has_caustic_map: bool) -> bool {
    casts_shadow(n) && !(has_caustic_map && n.material.is_transmissive())
}

/// The shadow maps of one frame: up to [`MAX_SHADOWS`], in slot order.
/// Fixed-size, so planning them allocates nothing.
#[derive(Debug, Clone, Copy)]
pub struct Shadows {
    /// How many slots are in use.
    pub count: usize,
    /// The light (index into [`Scene::lights`]) each slot serves.
    pub light: [usize; MAX_SHADOWS],
    /// Each slot's map.
    pub maps: [ShadowMap; MAX_SHADOWS],
    /// Total atlas texels consumed across all planned maps and cube faces.
    pub allocated_texels: u64,
    /// Number of shadow-casting lights that missed the budget and fell back to probes.
    pub probe_fallback_count: usize,
}

impl Shadows {
    /// No shadow maps at all.
    pub const NONE: Shadows = Shadows {
        count: 0,
        light: [0; MAX_SHADOWS],
        maps: [ShadowMap::NONE; MAX_SHADOWS],
        allocated_texels: 0,
        probe_fallback_count: 0,
    };

    /// The shadow maps `scene` asks for, fitted around the casters among
    /// `opaque` (node indices). Entries naming a light that does not exist
    /// (or is beyond [`MAX_LIGHTS`]) or one already served are skipped.
    pub fn plan(scene: &Scene, opaque: &[usize]) -> Shadows {
        if scene.shadows.is_empty() {
            return Shadows::NONE;
        }
        let bounds = caster_bounds(scene, opaque);
        Self::plan_for_bounds(scene, &bounds)
    }

    /// Like [`Self::plan`], reusing precomputed per-mesh local AABBs.
    #[cfg(test)]
    pub(crate) fn plan_with_bounds(
        scene: &Scene,
        opaque: &[usize],
        mesh_bounds: &[CachedMeshBounds],
    ) -> Shadows {
        Self::plan_with_bounds_and_camera(scene, opaque, mesh_bounds, None)
    }

    /// Like [`Self::plan_with_bounds`], fitting directional cascades to `view`
    /// when provided.
    #[inline(never)]
    pub(crate) fn plan_with_bounds_and_camera(
        scene: &Scene,
        opaque: &[usize],
        mesh_bounds: &[CachedMeshBounds],
        view: Option<&CascadeView>,
    ) -> Shadows {
        if scene.shadows.is_empty() {
            return Shadows::NONE;
        }
        let bounds = caster_bounds_cached(scene, opaque, mesh_bounds);
        Self::plan_for_bounds_with_camera(scene, &bounds, view)
    }

    fn plan_for_bounds(scene: &Scene, bounds: &Aabb) -> Shadows {
        Self::plan_for_bounds_with_camera(scene, bounds, None)
    }

    fn plan_for_bounds_with_camera(
        scene: &Scene,
        bounds: &Aabb,
        view: Option<&CascadeView>,
    ) -> Shadows {
        let mut s = Shadows::NONE;
        if bounds.is_empty() {
            return s;
        }
        let lights = scene.lights.len().min(MAX_LIGHTS);
        for sh in &scene.shadows {
            if s.count == MAX_SHADOWS {
                s.probe_fallback_count += 1;
                continue;
            }
            if sh.light >= lights || s.light[..s.count].contains(&sh.light) {
                continue;
            }
            let light = &scene.lights[sh.light];
            let map = if view.is_some() && matches!(light, LightSource::Sun { .. }) {
                shadow::plan_sized_with_camera(
                    light,
                    sh.size,
                    bounds,
                    effective_sun_cascade_size(scene),
                    view,
                )
            } else {
                shadow::plan(light, sh.size, bounds)
            };
            s.light[s.count] = sh.light;
            s.allocated_texels += map.faces() as u64 * u64::from(map.size) * u64::from(map.size);
            s.maps[s.count] = map;
            s.count += 1;
        }
        s
    }

    /// Plans shadow maps ranked by screen contribution relative to `eye`,
    /// obeying `budget` (both slot count and total atlas texels). Lights that
    /// miss out are counted in [`Self::probe_fallback_count`] and rely on
    /// probes' baked visibility.
    pub fn plan_ranked(
        scene: &Scene,
        opaque: &[usize],
        eye: Vec3,
        active_lights: Option<&[usize]>,
        budget: &ShadowBudget,
    ) -> Shadows {
        if scene.shadows.is_empty() {
            return Shadows::NONE;
        }
        let bounds = caster_bounds(scene, opaque);
        Self::plan_ranked_for_bounds_with_camera(scene, &bounds, eye, active_lights, budget, None)
    }

    /// Like [`Self::plan_ranked`], reusing precomputed per-mesh local AABBs.
    #[cfg(test)]
    pub(crate) fn plan_ranked_with_bounds(
        scene: &Scene,
        opaque: &[usize],
        eye: Vec3,
        active_lights: Option<&[usize]>,
        budget: &ShadowBudget,
        mesh_bounds: &[CachedMeshBounds],
    ) -> Shadows {
        Self::plan_ranked_with_bounds_and_camera(
            scene,
            opaque,
            eye,
            active_lights,
            budget,
            mesh_bounds,
            None,
        )
    }

    /// Like [`Self::plan_ranked_with_bounds`], fitting directional cascades to
    /// `view` when provided.
    #[inline(never)]
    pub(crate) fn plan_ranked_with_bounds_and_camera(
        scene: &Scene,
        opaque: &[usize],
        eye: Vec3,
        active_lights: Option<&[usize]>,
        budget: &ShadowBudget,
        mesh_bounds: &[CachedMeshBounds],
        view: Option<&CascadeView>,
    ) -> Shadows {
        if scene.shadows.is_empty() {
            return Shadows::NONE;
        }
        let bounds = caster_bounds_cached(scene, opaque, mesh_bounds);
        Self::plan_ranked_for_bounds_with_camera(scene, &bounds, eye, active_lights, budget, view)
    }

    fn plan_ranked_for_bounds_with_camera(
        scene: &Scene,
        bounds: &Aabb,
        eye: Vec3,
        active_lights: Option<&[usize]>,
        budget: &ShadowBudget,
        view: Option<&CascadeView>,
    ) -> Shadows {
        let mut s = Shadows::NONE;
        if bounds.is_empty() {
            return s;
        }
        let (allocs, fallback) = allocate_shadow_budget(scene, eye, bounds, active_lights, budget);
        s.probe_fallback_count = fallback.len();
        for a in allocs {
            if s.count >= MAX_SHADOWS {
                break;
            }
            let map = shadow::plan_sized_with_camera(
                &scene.lights[a.light],
                a.size,
                bounds,
                a.resolution,
                view,
            );
            s.light[s.count] = a.light;
            s.maps[s.count] = map;
            s.allocated_texels += a.texels;
            s.count += 1;
        }
        s
    }

    /// The shadow slot + 1 that light `i` reads, or 0 for none (the word
    /// packed into its `SetLights` entry).
    pub fn slot_word(&self, i: usize) -> f32 {
        self.light[..self.count]
            .iter()
            .position(|&l| l == i)
            .map_or(0.0, |s| (s + 1) as f32)
    }

    /// Draws every map: each visible caster among `opaque` is drawn into each
    /// light view (once, or once per cube face / cascade), then the maps are
    /// bound to their slots for the PBR pass. Emits nothing when no light casts
    /// shadows.
    #[inline(never)]
    pub fn encode(&self, scene: &Scene, opaque: &[usize], out: &mut CommandBuffer) {
        #[cfg(feature = "shadow-cache")]
        {
            self.encode_with_bounds_and_cache(
                scene,
                opaque,
                &[],
                (0, 0),
                None,
                #[cfg(feature = "gpu-driven")]
                None,
                out,
            );
        }
        #[cfg(not(feature = "shadow-cache"))]
        {
            if self.count == 0 {
                return;
            }
            out.push_op2(11, 1, 1);
            out.push_op1(10, Blend::Off as u32);
            out.push_op1(3, Program::Depth as u32);
            let flat_size = self.maps[..self.count]
                .iter()
                .filter(|m| m.kind != MapKind::Point)
                .map(|m| m.size)
                .max()
                .unwrap_or(0);
            let has_flat = flat_size > 0;
            if has_flat {
                let array_size = flat_size.max(shadow::MAP_SIZE);
                out.push_op4(
                    15,
                    shadow::ARRAY_TARGET,
                    array_size,
                    array_size,
                    TargetFormat::ShadowMap as u32,
                );
            }
            for (slot, map) in self.maps[..self.count].iter().enumerate() {
                let cube = map.kind == MapKind::Point;
                let target = if cube {
                    shadow::FIRST_TARGET + slot as u32
                } else {
                    shadow::ARRAY_TARGET
                };
                if cube {
                    out.push_op4(
                        15,
                        target,
                        map.size,
                        map.size,
                        TargetFormat::ShadowCube as u32,
                    );
                }
                out.push_vec4(Uniform::ShadowLight, f32x4(map.light));
                if map.is_cascaded() {
                    out.push_op2(37, target, slot as u32);
                    clear_shadow_view(map.size, out);
                    let q = map.quadrant_size();
                    let quadrants = [(0, 0), (q, 0), (0, q)];
                    let count = usize::from(map.cascade_count).min(quadrants.len());
                    for (c, &(qx, qy)) in quadrants.iter().enumerate().take(count) {
                        out.push_op4(36, qx, qy, q, q);
                        draw_shadow_view_uncached(scene, opaque, &map.view_proj[c], map.light, out);
                        #[cfg(feature = "instanced-shadows")]
                        draw_instanced_casters(scene, &map.view_proj[c], map.light, c, out);
                    }
                } else {
                    for face in 0..map.faces() {
                        if cube {
                            out.push_op2(19, target, face as u32);
                        } else {
                            out.push_op2(37, target, slot as u32);
                        }
                        clear_shadow_view(map.size, out);
                        draw_shadow_view_uncached(
                            scene,
                            opaque,
                            &map.view_proj[face],
                            map.light,
                            out,
                        );
                        #[cfg(feature = "instanced-shadows")]
                        draw_instanced_casters(scene, &map.view_proj[face], map.light, 0, out);
                    }
                }
            }
            out.push_op1(16, crate::commands::SCREEN);
            if has_flat {
                out.push_op2(20, 0, shadow::ARRAY_TARGET);
            }
            for (slot, map) in self.maps[..self.count].iter().enumerate() {
                if map.kind == MapKind::Point {
                    out.push_op2(20, slot as u32, shadow::FIRST_TARGET + slot as u32);
                }
            }
        }
    }

    /// Like [`Self::encode`], reusing `cache` across frames so shadow maps
    /// whose light parameters, view-projection matrices, and frustum-visible
    /// casters are unchanged skip target creation, clearing, and depth draws
    /// while staying bound for PBR sampling.
    #[cfg(feature = "shadow-cache")]
    #[inline(never)]
    pub fn encode_cached(
        &self,
        scene: &Scene,
        opaque: &[usize],
        cache: &mut ShadowCache,
        out: &mut CommandBuffer,
    ) {
        self.encode_with_bounds_and_cache(
            scene,
            opaque,
            &[],
            (0, 0),
            Some(cache),
            #[cfg(feature = "gpu-driven")]
            None,
            out,
        );
    }

    /// Encodes shadow passes using precomputed per-mesh local AABBs, an
    /// optional persistent [`ShadowCache`], and optional GPU-driven
    /// static segments, invalidating the cache on viewport resize or
    /// target recreation and skipping unchanged flat layers and cube faces when
    /// `cache` is `Some`.
    #[cfg(feature = "shadow-cache")]
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn encode_with_bounds_and_cache(
        &self,
        scene: &Scene,
        opaque: &[usize],
        mesh_bounds: &[CachedMeshBounds],
        viewport: (u32, u32),
        cache: Option<&mut ShadowCache>,
        #[cfg(feature = "gpu-driven")] static_segments: Option<
            &mut crate::static_segments::StaticSegments,
        >,
        out: &mut CommandBuffer,
    ) {
        crate::shadow_cache::encode_shadows_cached(
            self,
            scene,
            opaque,
            mesh_bounds,
            viewport,
            cache,
            #[cfg(feature = "gpu-driven")]
            static_segments,
            out,
        );
    }

    /// The per-slot uniforms the PBR shader samples the maps with: each
    /// map's world → clip matrix and its [`ShadowMap::params`].
    pub fn push_uniforms(&self, out: &mut CommandBuffer) {
        for (slot, m) in self.maps[..self.count].iter().enumerate() {
            out.push_mat4_f64(Uniform::shadow_mat(slot), &m.view_proj[0].m);
            out.push_vec4(Uniform::shadow_params(slot), f32x4(m.params));
        }
    }

    /// Like [`Self::push_uniforms`], also sending the TAA frame index for
    /// per-frame PCF disc rotation and any active directional cascade matrices
    /// and split parameters.
    #[inline(never)]
    pub fn push_uniforms_with_frame(&self, frame: u64, out: &mut CommandBuffer) {
        self.push_uniforms(out);
        let frame_step = (frame % crate::taa::JITTER_PERIOD) as f32;
        out.push_f32(Uniform::ShadowFrame, frame_step);
        if let Some((slot, m)) = self.maps[..self.count]
            .iter()
            .enumerate()
            .find(|(_, m)| m.is_cascaded())
        {
            out.push_mat4_f64(Uniform::ShadowCascadeMat1, &m.view_proj[1].m);
            out.push_mat4_f64(Uniform::ShadowCascadeMat2, &m.view_proj[2].m);
            out.push_vec4(
                Uniform::ShadowCascadeSplits,
                [
                    m.cascade_splits[0],
                    m.cascade_splits[1],
                    m.cascade_splits[2],
                    (slot + 1) as f32,
                ],
            );
            out.push_vec4(
                Uniform::ShadowCascadeTexels,
                [
                    m.cascade_texels[0],
                    m.cascade_texels[1],
                    m.cascade_texels[2],
                    m.quadrant_size() as f32,
                ],
            );
            out.push_vec4(
                Uniform::ShadowCascadeDir,
                [
                    m.camera_forward[0],
                    m.camera_forward[1],
                    m.camera_forward[2],
                    m.camera_near,
                ],
            );
        } else {
            out.push_vec4_zero(Uniform::ShadowCascadeSplits);
        }
    }
}

/// Combines the world-space AABBs of every shadow-casting node in `opaque`
/// and every shadow-casting [`crate::InstanceSet`] using `mesh_aabb` to look
/// up each mesh's local bounding box.
fn combine_caster_bounds(
    scene: &Scene,
    opaque: &[usize],
    mesh_aabb: impl Fn(usize) -> Aabb,
) -> Aabb {
    let mut bounds = Aabb::EMPTY;
    for &i in opaque {
        let n = &scene.nodes[i];
        if casts_shadow(n) {
            let b = mesh_aabb(n.mesh.0 as usize).transformed(&n.transform);
            bounds = bounds.including(b.min).including(b.max);
        }
    }
    #[cfg(feature = "instanced-shadows")]
    {
        bounds = append_instanced_caster_bounds(scene, &mesh_aabb, bounds);
    }
    bounds
}

/// The box around every shadow caster among `opaque`: what the sun's map
/// must cover and how far a lamp's camera must see.
fn caster_bounds(scene: &Scene, opaque: &[usize]) -> Aabb {
    let mesh_bounds: alloc::vec::Vec<Aabb> = scene.meshes.iter().map(|m| m.bounds()).collect();
    combine_caster_bounds(scene, opaque, |idx| mesh_bounds[idx])
}

fn caster_bounds_cached(scene: &Scene, opaque: &[usize], mesh_bounds: &[CachedMeshBounds]) -> Aabb {
    combine_caster_bounds(scene, opaque, |idx| mesh_bounds[idx].bounds)
}

/// Sets a square shadow viewport and clears it to far depth.
#[inline(never)]
pub(crate) fn clear_shadow_view(size: u32, out: &mut CommandBuffer) {
    out.push_op2(2, size, size);
    let far_bits = shadow::FAR.to_bits();
    out.push_op4(1, far_bits, far_bits, far_bits, 1.0f32.to_bits());
}

/// Binds alpha-cutout texture/UV uniforms when `material.alpha_cutoff > 0.0`
/// and clears `Uniform::Foliage` when transitioning back to opaque casters.
#[inline(never)]
pub(crate) fn bind_alpha_cutout_shadow(
    material: &crate::scene::Material,
    alpha_active: &mut bool,
    out: &mut CommandBuffer,
) {
    let cutoff = material.alpha_cutoff;
    if cutoff > 0.0 {
        let t = &material.maps;
        let tw = t.words();
        out.push_op3(14, tw[0], tw[1], tw[2]);
        out.push_vec4(
            Uniform::UvScale,
            [t.uv_scale[0], t.uv_scale[1], t.normal_strength, 0.0],
        );
        out.push_vec4(
            Uniform::Triplanar,
            [t.uv_offset[0], t.uv_offset[1], 0.0, 0.0],
        );
        out.push_vec4(Uniform::Foliage, [cutoff, 0.0, 0.0, 0.0]);
        *alpha_active = true;
    } else if *alpha_active {
        out.push_vec4_zero(Uniform::Foliage);
        *alpha_active = false;
    }
}

#[cfg(not(feature = "shadow-cache"))]
#[inline(never)]
fn draw_shadow_view_uncached(
    scene: &Scene,
    opaque: &[usize],
    vp: &Mat4,
    shadow_light: [f64; 4],
    out: &mut CommandBuffer,
) {
    out.push_mat4_f64(Uniform::ViewProj, &vp.m);
    let mut alpha_active = false;
    #[cfg(feature = "skinning")]
    let mut has_skinned = false;
    let exclude_transmissive = exclude_transmissive_for_sun(scene, shadow_light[3]);
    for &i in opaque {
        let n = &scene.nodes[i];
        if !casts_shadow_for(n, exclude_transmissive) {
            continue;
        }
        #[cfg(feature = "skinning")]
        if n.bone_palette.is_some() {
            has_skinned = true;
            continue;
        }
        bind_alpha_cutout_shadow(&n.material, &mut alpha_active, out);
        let count = scene.meshes[n.mesh.0 as usize].indices.len() as u32;
        out.push_depth_draw(&n.transform.m, n.mesh.0, count);
    }
    if alpha_active {
        out.push_vec4_zero(Uniform::Foliage);
    }
    #[cfg(not(feature = "skinning"))]
    let _ = shadow_light;
    #[cfg(feature = "skinning")]
    if has_skinned {
        draw_skinned_shadow_casters(scene, opaque, vp, shadow_light, out);
    }
}

#[cfg(all(feature = "skinning", any(test, not(feature = "shadow-cache"))))]
#[inline(never)]
fn draw_skinned_shadow_casters(
    scene: &Scene,
    opaque: &[usize],
    vp: &Mat4,
    shadow_light: [f64; 4],
    out: &mut CommandBuffer,
) {
    out.push_op1(3, Program::DepthSkinned as u32);
    out.push_mat4_f64(Uniform::ViewProj, &vp.m);
    out.push_vec4(Uniform::ShadowLight, f32x4(shadow_light));
    out.push_vec4_zero(Uniform::Foliage);
    let exclude_transmissive = exclude_transmissive_for_sun(scene, shadow_light[3]);
    for &i in opaque {
        let n = &scene.nodes[i];
        if !casts_shadow_for(n, exclude_transmissive) {
            continue;
        }
        let Some(pal) = n
            .bone_palette
            .and_then(|pid| scene.bone_palette(pid))
            .filter(|p| !p.is_empty())
        else {
            continue;
        };
        pal.encode(out);
        let count = scene.meshes[n.mesh.0 as usize].indices.len() as u32;
        out.push_depth_draw(&n.transform.m, n.mesh.0, count);
    }
    out.push_op1(3, Program::Depth as u32);
    out.push_vec4(Uniform::ShadowLight, f32x4(shadow_light));
}

pub(crate) fn f32x4(v: [f64; 4]) -> [f32; 4] {
    [v[0] as f32, v[1] as f32, v[2] as f32, v[3] as f32]
}

/// CPU twin of `pbr.frag`'s perspective shadow-map comparison (`shadow_factor`)
/// on a cube map of resolution `res` (`texel = 2 * d / res`), used to verify
/// zero shadow acne on flat grazing ceilings such as the Foyer ceiling.
///
/// `sample_stored(dir)` returns the quantized shadow-map depth stored along
/// direction `dir` from `light_pos`. Returns the visibility in `[0, 1]`
/// (`1.0` = fully lit).
pub fn evaluate_point_shadow_factor(
    x: Vec3,
    n: Vec3,
    light_pos: Vec3,
    light_size: f64,
    res: u32,
    sample_stored: impl Fn(Vec3) -> f64,
) -> f64 {
    let to_light = light_pos - x;
    let dist = to_light.length();
    if dist <= 1e-9 {
        return 1.0;
    }
    let l = to_light * (1.0 / dist);
    let nl = n.dot(l).clamp(0.0, 1.0);
    let texel = (2.0 / f64::from(res.max(16))) * dist;
    let n_off = shadow::normal_offset_bias(texel, nl);
    let p = x + n * n_off;
    let dr = (p - light_pos).length();
    let bias = shadow::depth_bias(texel, nl);
    let ray = -l;
    let helper = if simbiguity_math::float::abs(ray.y) < 0.99 {
        Vec3::Y
    } else {
        Vec3::X
    };
    let ta = ray.cross(helper).normalize().unwrap_or(Vec3::X);
    let tb = ray.cross(ta);
    let limit = shadow::MAX_FILTER_TEXELS * texel;
    let search = (light_size * 3.0).clamp(texel, limit);

    let mut sum = 0.0;
    let mut found = 0.0;
    for &[ox, oy] in &shadow::POISSON_DISK {
        let off = ta * (ox * search) + tb * (oy * search);
        let d = sample_stored((p + off) - light_pos);
        let expected = shadow::receiver_depth_perspective(light_pos, p, off, n, dr);
        if d < expected - bias {
            sum += d;
            found += 1.0;
        }
    }
    if found == 0.0 {
        return 1.0;
    }
    let radius = simbiguity_math::float::clamp_f64(
        shadow::penumbra_width(light_size, dr, sum / found, false),
        texel,
        limit,
    );
    let mut lit = 0.0;
    for &[ox, oy] in &shadow::POISSON_DISK {
        let off = ta * (ox * radius) + tb * (oy * radius);
        let d = sample_stored((p + off) - light_pos);
        let expected = shadow::receiver_depth_perspective(light_pos, p, off, n, dr);
        if d >= expected - bias {
            lit += 1.0;
        }
    }
    lit / 16.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Command;
    use crate::mesh::Mesh;
    use crate::scene::{LightSource, Material};
    use crate::shadow::Shadow;
    use alloc::vec::Vec;
    use simbiguity_math::{Mat4, Vec3};

    fn bulb(y: f64) -> LightSource {
        LightSource::Point {
            position: Vec3::new(0.0, y, 0.0),
            lumens: 800.0,
            range: f64::INFINITY,
            color: [1.0; 3],
        }
    }

    fn sun() -> LightSource {
        LightSource::Sun {
            direction: Vec3::Y,
            lux: 10_000.0,
            color: [1.0; 3],
        }
    }

    /// A 1 m box on a floor slab, lit by `lights`, each casting shadows.
    fn room(lights: &[LightSource]) -> (Scene, Vec<usize>) {
        let mut s = Scene::new();
        let cube = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        s.add_node(cube, Mat4::IDENTITY, Material::lit([1.0; 3]));
        s.add_node(
            cube,
            Mat4::translation(Vec3::new(0.0, -1.0, 0.0)),
            Material::lit([1.0; 3]),
        );
        for (i, l) in lights.iter().enumerate() {
            s.lights.push(*l);
            s.shadows.push(Shadow {
                light: i,
                size: 0.03,
            });
        }
        (s, alloc::vec![0, 1])
    }

    fn commands(s: &Scene, opaque: &[usize]) -> Vec<Command> {
        let mut out = CommandBuffer::new();
        Shadows::plan(s, opaque).encode(s, opaque, &mut out);
        CommandBuffer::decode(out.words()).unwrap_or_default()
    }

    /// Opaque, visible, non-glowing surfaces block light. A bulb's glowing
    /// glass, a see-through pane and a hidden node do not: if the glass
    /// around a filament cast a shadow, the bulb would sit in its own dark.
    #[test]
    fn only_solid_dark_visible_nodes_cast_shadows() {
        let mut s = Scene::new();
        let m = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let solid = s.add_node(m, Mat4::IDENTITY, Material::lit([1.0; 3]));
        let glowing = s.add_node(
            m,
            Mat4::IDENTITY,
            Material::lit([1.0; 3]).with_emissive(2.0),
        );
        let glass = s.add_node(m, Mat4::IDENTITY, Material::lit([1.0; 3]).with_alpha(0.5));
        let hidden = s.add_node(m, Mat4::IDENTITY, Material::lit([1.0; 3]));
        s.node_mut(hidden).visible = false;
        let casts: Vec<bool> = [solid, glowing, glass, hidden]
            .iter()
            .map(|id| casts_shadow(&s.nodes[id.0]))
            .collect();
        assert_eq!(casts, [true, false, false, false]);
    }

    /// A scene that asks for no shadows costs nothing: no maps are planned
    /// and not a single command is written.
    #[test]
    fn no_shadow_lights_means_no_commands() {
        let (mut s, opaque) = room(&[sun()]);
        s.shadows.clear();
        assert_eq!(Shadows::plan(&s, &opaque).count, 0);
        assert!(commands(&s, &opaque).is_empty());
    }

    /// With nothing solid to cast a shadow there is nothing to draw, so no
    /// map is planned even though a light asked for one.
    #[test]
    fn no_casters_means_no_maps() {
        let (s, _) = room(&[sun()]);
        assert_eq!(Shadows::plan(&s, &[]).count, 0);
    }

    /// A bulb shines every way, so its map is a cube drawn six times, once
    /// per face; the sun's is one flat image drawn once.
    #[test]
    fn a_point_light_draws_six_faces_and_the_sun_one() {
        let (s, opaque) = room(&[bulb(2.0)]);
        let cs = commands(&s, &opaque);
        let faces: Vec<u32> = cs
            .iter()
            .filter_map(|c| match c {
                Command::BindCubeFace { face, .. } => Some(*face),
                _ => None,
            })
            .collect();
        assert_eq!(faces, [0, 1, 2, 3, 4, 5]);
        // `Shadows::encode` always draws every caster across all 6 faces (12)
        // regardless of feature unification; `Shadows::encode_cached` applies
        // per-view frustum culling so both boxes sit solely in the -Y face (2).
        let draws = cs
            .iter()
            .filter(|c| matches!(c, Command::DrawIndexed { .. }))
            .count();
        assert_eq!(draws, 12);
        #[cfg(feature = "shadow-cache")]
        {
            let mut buf = CommandBuffer::new();
            let mut cache = ShadowCache::new();
            Shadows::plan(&s, &opaque).encode_cached(&s, &opaque, &mut cache, &mut buf);
            let culled_draws = CommandBuffer::decode(buf.words())
                .unwrap()
                .iter()
                .filter(|c| matches!(c, Command::DrawIndexed { .. }))
                .count();
            assert_eq!(culled_draws, 2);
        }

        let (s, opaque) = room(&[sun()]);
        let cs = commands(&s, &opaque);
        assert!(!cs.iter().any(|c| matches!(c, Command::BindCubeFace { .. })));
        assert_eq!(
            cs.iter()
                .filter(|c| **c
                    == Command::BindShadowLayer {
                        target: shadow::ARRAY_TARGET,
                        layer: 0,
                    })
                .count(),
            1
        );
    }

    /// The passes end by returning to the screen and binding the shared flat
    /// shadow array plus each point light's cube map, so the main pass that
    /// follows can sample them.
    #[test]
    fn passes_end_on_the_screen_with_maps_bound() {
        let (s, opaque) = room(&[sun(), bulb(2.0)]);
        let cs = commands(&s, &opaque);
        let n = cs.len();
        assert_eq!(cs[n - 3], Command::BindTarget(None));
        assert_eq!(
            cs[n - 2],
            Command::BindShadow {
                slot: 0,
                target: shadow::ARRAY_TARGET
            }
        );
        assert_eq!(
            cs[n - 1],
            Command::BindShadow {
                slot: 1,
                target: shadow::FIRST_TARGET + 1
            }
        );
    }

    /// Multiple flat shadow maps (sun and spot) share one `ARRAY_TARGET`
    /// allocated once at `MAP_SIZE`, draw into their respective layers via
    /// `BindShadowLayer`, and bind the array once at the end.
    #[test]
    fn multiple_flat_lights_share_one_shadow_array_target() {
        let spot = LightSource::Spot {
            position: Vec3::new(1.0, 3.0, 0.0),
            direction: -Vec3::Y,
            lumens: 1200.0,
            inner: 0.3,
            outer: 0.7,
            range: 15.0,
            color: [1.0; 3],
        };
        let (s, opaque) = room(&[sun(), spot]);
        let cs = commands(&s, &opaque);
        let array_creates = cs
            .iter()
            .filter(|c| {
                **c == Command::CreateTarget {
                    id: shadow::ARRAY_TARGET,
                    width: shadow::MAP_SIZE,
                    height: shadow::MAP_SIZE,
                    format: TargetFormat::ShadowMap,
                }
            })
            .count();
        assert_eq!(array_creates, 1);
        let layers: Vec<u32> = cs
            .iter()
            .filter_map(|c| match c {
                Command::BindShadowLayer { target, layer } if *target == shadow::ARRAY_TARGET => {
                    Some(*layer)
                }
                _ => None,
            })
            .collect();
        assert_eq!(layers, [0, 1]);
        let array_binds = cs
            .iter()
            .filter(|c| {
                **c == Command::BindShadow {
                    slot: 0,
                    target: shadow::ARRAY_TARGET,
                }
            })
            .count();
        assert_eq!(array_binds, 1);
    }

    /// Each light learns which slot holds its map through one word, slot + 1,
    /// so 0 can mean "no shadow". A light listed twice gets one map, and one
    /// that does not exist gets none.
    #[test]
    fn slot_words_name_each_lights_map() {
        let (mut s, opaque) = room(&[sun(), bulb(2.0), bulb(3.0)]);
        s.shadows = alloc::vec![
            Shadow {
                light: 2,
                size: 0.0
            },
            Shadow {
                light: 2,
                size: 0.0
            },
            Shadow {
                light: 9,
                size: 0.0
            },
            Shadow {
                light: 0,
                size: 0.0
            },
        ];
        let sh = Shadows::plan(&s, &opaque);
        assert_eq!(sh.count, 2);
        assert_eq!(
            [sh.slot_word(0), sh.slot_word(1), sh.slot_word(2)],
            [2.0, 0.0, 1.0]
        );
    }

    /// Each map costs a full extra drawing of the scene (six for a bulb),
    /// so at most MAX_SHADOWS lights cast shadows; the rest are skipped.
    #[test]
    fn at_most_max_shadows_lights_get_maps() {
        let lights: Vec<LightSource> = (0..6).map(|i| bulb(2.0 + f64::from(i))).collect();
        let (s, opaque) = room(&lights);
        let sh = Shadows::plan(&s, &opaque);
        assert_eq!(sh.count, MAX_SHADOWS);
        assert_eq!(sh.slot_word(4), 0.0);
    }

    /// The PBR pass gets one matrix and one parameter set per map, named
    /// by slot, and nothing at all without shadows.
    #[test]
    fn uniforms_follow_the_slots() {
        let (s, opaque) = room(&[sun(), bulb(2.0)]);
        let mut out = CommandBuffer::new();
        Shadows::plan(&s, &opaque).push_uniforms(&mut out);
        let cs = CommandBuffer::decode(out.words()).unwrap_or_default();
        assert_eq!(cs.len(), 4);
        assert!(matches!(cs[0], Command::SetUniformMat4(u, _) if u == Uniform::shadow_mat(0)));
        assert!(matches!(cs[3], Command::SetUniformVec4(u, p)
            if u == Uniform::shadow_params(1) && p[2] == MapKind::Point as u32 as f32));

        let mut out = CommandBuffer::new();
        Shadows::NONE.push_uniforms(&mut out);
        assert_eq!(out.words(), CommandBuffer::new().words());
    }

    /// With 32 lights competing for shadows, total allocated atlas texels and
    /// active slots never exceed the budget (0 over-allocation); lights that
    /// miss out fall back to probes.
    #[test]
    fn shadow_budget_never_exceeded() {
        let mut lights = Vec::with_capacity(32);
        lights.push(sun());
        for i in 1..32 {
            let d = 1.0 + f64::from(i) * 0.5;
            if i % 3 == 0 {
                lights.push(LightSource::Spot {
                    position: Vec3::new(d, 3.0, 0.0),
                    direction: -Vec3::Y,
                    lumens: 1200.0,
                    inner: 0.3,
                    outer: 0.7,
                    range: 25.0,
                    color: [1.0; 3],
                });
            } else {
                lights.push(LightSource::Point {
                    position: Vec3::new(d, 2.5, 0.5),
                    lumens: 900.0,
                    range: 20.0,
                    color: [1.0; 3],
                });
            }
        }
        let (s, opaque) = room(&lights);
        let eye = Vec3::new(0.0, 1.6, 2.0);

        for budget in [
            ShadowBudget::default(),
            ShadowBudget {
                max_slots: MAX_SHADOWS,
                max_atlas_texels: 512 * 512,
            },
            ShadowBudget {
                max_slots: 2,
                max_atlas_texels: 256 * 256 * 2,
            },
        ] {
            let sh = Shadows::plan_ranked(&s, &opaque, eye, None, &budget);
            assert!(
                sh.allocated_texels <= budget.max_atlas_texels,
                "allocated {} > budget {}",
                sh.allocated_texels,
                budget.max_atlas_texels
            );
            assert!(sh.count <= budget.max_slots.min(MAX_SHADOWS));
            assert_eq!(sh.count + sh.probe_fallback_count, lights.len());
            let sum_texels: u64 = sh.maps[..sh.count]
                .iter()
                .map(|m| m.faces() as u64 * u64::from(m.size) * u64::from(m.size))
                .sum();
            assert_eq!(sum_texels, sh.allocated_texels);
        }
    }

    /// Lights with larger screen contribution claim shadow slots ahead of dim
    /// or distant lights regardless of index order, and unreachable lights
    /// fall back to probes.
    #[test]
    fn shadow_budget_ranks_by_contribution_and_falls_back_to_probes() {
        let far_dim = LightSource::Point {
            position: Vec3::new(15.0, 2.0, 0.0),
            lumens: 50.0,
            range: 30.0,
            color: [1.0; 3],
        };
        let near_bright = LightSource::Point {
            position: Vec3::new(0.5, 2.0, 0.5),
            lumens: 4000.0,
            range: 30.0,
            color: [1.0; 3],
        };
        let out_of_range = LightSource::Point {
            position: Vec3::new(50.0, 2.0, 0.0),
            lumens: 4000.0,
            range: 5.0,
            color: [1.0; 3],
        };
        let (s, opaque) = room(&[far_dim, near_bright, out_of_range]);
        let budget = ShadowBudget {
            max_slots: 1,
            max_atlas_texels: DEFAULT_ATLAS_TEXELS,
        };
        let sh = Shadows::plan_ranked(&s, &opaque, Vec3::new(0.0, 1.5, 0.0), None, &budget);
        assert_eq!(sh.count, 1);
        assert_eq!(sh.light[0], 1, "bright nearby light must win slot 0");
        assert_eq!(sh.probe_fallback_count, 2);

        let eye = Vec3::new(0.0, 1.5, 0.0);
        let bounds = Aabb {
            min: Vec3::new(-4.0, 0.0, -4.0),
            max: Vec3::new(4.0, 3.0, 4.0),
        };
        assert!(
            light_contribution(&near_bright, eye, &bounds)
                > light_contribution(&far_dim, eye, &bounds)
        );
        assert_eq!(light_contribution(&out_of_range, eye, &bounds), 0.0);
        let (alloc, fallback) = allocate_shadow_budget(&s, eye, &bounds, None, &budget);
        assert_eq!(alloc.len(), 1);
        assert_eq!(alloc[0].light, 1);
        assert_eq!(fallback.len(), 2);
    }

    /// Acceptance test (`required`, ≤ 0.1%): across the entire Foyer ceiling
    /// (`y = 3.0`, `x, z ∈ [-1.9, 1.9]`) lit by its pendant lamp (`0.42 m`
    /// below the ceiling) with a quantized cube shadow map, at most 0.1% of
    /// lit ceiling pixels suffer false self-shadowing (acne).
    #[test]
    fn no_shadow_acne_on_foyer_ceiling() {
        let ceiling_y = 3.0;
        let lamp_pos = Vec3::new(0.0, ceiling_y - 0.42, 0.0);
        let n = -Vec3::Y;
        let light_size = 0.06;

        for res in [512u32, 256u32] {
            // Quantize cube-map lookup to the exact texel-centre ray hitting
            // the flat ceiling plane `y = ceiling_y` (what the shadow cube
            // depth pass rasterizes for an unobstructed room ceiling).
            let sample_stored = |dir: Vec3| -> f64 {
                let d = dir.normalize().unwrap_or(Vec3::Y);
                let ax = d.x.abs();
                let ay = d.y.abs();
                let az = d.z.abs();
                let q = |u: f64| {
                    let s = f64::from(res);
                    let idx = (((u * 0.5 + 0.5) * s).floor()).clamp(0.0, s - 1.0);
                    ((idx + 0.5) / s) * 2.0 - 1.0
                };
                let qdir = if ay >= ax && ay >= az {
                    let sgn = if d.y >= 0.0 { 1.0 } else { -1.0 };
                    Vec3::new(q(d.x / ay), sgn, q(d.z / ay))
                } else if ax >= ay && ax >= az {
                    let sgn = if d.x >= 0.0 { 1.0 } else { -1.0 };
                    Vec3::new(sgn, q(d.y / ax), q(d.z / ax))
                } else {
                    let sgn = if d.z >= 0.0 { 1.0 } else { -1.0 };
                    Vec3::new(q(d.x / az), q(d.y / az), sgn)
                }
                .normalize()
                .unwrap();
                if qdir.y > 1e-4 {
                    (ceiling_y - lamp_pos.y) / qdir.y
                } else {
                    100.0
                }
            };

            let grid = 64usize;
            let mut total = 0usize;
            let mut falsely_shadowed = 0usize;
            for iz in 0..grid {
                let z = -1.9 + 3.8 * (iz as f64 + 0.5) / grid as f64;
                for ix in 0..grid {
                    let x = -1.9 + 3.8 * (ix as f64 + 0.5) / grid as f64;
                    let pt = Vec3::new(x, ceiling_y, z);
                    let vis = evaluate_point_shadow_factor(
                        pt,
                        n,
                        lamp_pos,
                        light_size,
                        res,
                        sample_stored,
                    );
                    total += 1;
                    if vis < 0.999 {
                        falsely_shadowed += 1;
                    }
                }
            }
            let frac = falsely_shadowed as f64 / total as f64;
            assert!(
                frac <= 0.001,
                "res={res}: {falsely_shadowed}/{total} ({:.3}%) ceiling pixels falsely shadowed (limit 0.1%)",
                frac * 100.0
            );
        }
    }

    /// Area lights participate in shadow budget allocation (sphere/tube get
    /// 6-face cube maps; rectangular emitters get single-face maps).
    #[test]
    fn shadow_budget_allocates_cube_for_sphere_and_single_map_for_rect() {
        let sphere = LightSource::sphere(Vec3::new(0.0, 2.0, 0.0), 0.06, 800.0, 12.0, [1.0; 3]);
        let rect = LightSource::rect(
            Vec3::new(1.5, 1.5, 0.0),
            Vec3::Z,
            Vec3::Y,
            1.2,
            1.0,
            1200.0,
            12.0,
            [1.0; 3],
        );
        let (s, _) = room(&[sphere, rect]);
        let bounds = Aabb {
            min: Vec3::new(-3.0, 0.0, -3.0),
            max: Vec3::new(3.0, 3.0, 3.0),
        };
        let budget = ShadowBudget::default();
        let (alloc, fallback) = allocate_shadow_budget(&s, Vec3::ZERO, &bounds, None, &budget);
        assert_eq!(alloc.len(), 2);
        assert!(fallback.is_empty());
    }

    /// Cached shadow planning (`plan_with_bounds` and `plan_ranked_with_bounds`)
    /// produces the exact same shadow maps and texel counts as uncached
    /// `plan` and `plan_ranked`, including empty-shadow scenes.
    #[test]
    fn cached_shadow_planning_matches_uncached_planning() {
        let (s, opaque) = room(&[sun(), bulb(2.5)]);
        let mut buf = crate::FrameBuf::new();
        buf.refresh_mesh_bounds(&s);

        let uncached = Shadows::plan(&s, &opaque);
        let cached = Shadows::plan_with_bounds(&s, &opaque, &buf.mesh_bounds);
        assert_eq!(cached.count, uncached.count);
        assert_eq!(cached.light, uncached.light);
        assert_eq!(cached.allocated_texels, uncached.allocated_texels);
        for slot in 0..cached.count {
            assert_eq!(cached.maps[slot].view_proj, uncached.maps[slot].view_proj);
            assert_eq!(cached.maps[slot].params, uncached.maps[slot].params);
        }

        let budget = ShadowBudget::default();
        let eye = Vec3::new(0.0, 1.6, 3.0);
        let uncached_r = Shadows::plan_ranked(&s, &opaque, eye, None, &budget);
        let cached_r =
            Shadows::plan_ranked_with_bounds(&s, &opaque, eye, None, &budget, &buf.mesh_bounds);
        assert_eq!(cached_r.count, uncached_r.count);
        assert_eq!(cached_r.light, uncached_r.light);
        assert_eq!(cached_r.allocated_texels, uncached_r.allocated_texels);
        for slot in 0..cached_r.count {
            assert_eq!(
                cached_r.maps[slot].view_proj,
                uncached_r.maps[slot].view_proj
            );
        }

        let mut no_shadows = s;
        no_shadows.shadows.clear();
        assert_eq!(
            Shadows::plan_with_bounds(&no_shadows, &opaque, &buf.mesh_bounds).count,
            0
        );
        assert_eq!(
            Shadows::plan_ranked_with_bounds(
                &no_shadows,
                &opaque,
                eye,
                None,
                &budget,
                &buf.mesh_bounds
            )
            .count,
            0
        );
    }

    /// With a camera view provided, a directional sun shadow plans a 3-cascade
    /// 2048² atlas, encodes three 1024² `ViewportRect` quadrant passes, and
    /// emits `ShadowFrame` plus all five cascade uniforms.
    #[test]
    fn cascaded_sun_encodes_quadrant_viewports_and_frame_uniforms() {
        let (s, opaque) = room(&[sun()]);
        let mut buf = crate::FrameBuf::new();
        buf.refresh_mesh_bounds(&s);
        let cam = crate::camera::FirstPersonCamera {
            position: Vec3::new(0.0, 1.5, 3.0),
            ..crate::camera::FirstPersonCamera::default()
        };
        let view = CascadeView::from_camera(&cam, 16.0 / 10.0);
        let shadows =
            Shadows::plan_with_bounds_and_camera(&s, &opaque, &buf.mesh_bounds, Some(&view));
        assert_eq!(shadows.count, 1);
        let m = shadows.maps[0];
        assert!(m.is_cascaded());
        assert_eq!(m.size, CASCADE_MAP_SIZE);
        assert_eq!(m.quadrant_size(), MAP_SIZE);

        let mut out = CommandBuffer::new();
        shadows.encode(&s, &opaque, &mut out);
        shadows.push_uniforms_with_frame(19, &mut out);
        let cmds = CommandBuffer::decode(out.words()).unwrap();
        let rects: Vec<(u32, u32, u32, u32)> = cmds
            .iter()
            .filter_map(|c| match *c {
                Command::ViewportRect {
                    x,
                    y,
                    width,
                    height,
                } => Some((x, y, width, height)),
                _ => None,
            })
            .collect();
        assert_eq!(
            rects,
            alloc::vec![
                (0, 0, MAP_SIZE, MAP_SIZE),
                (MAP_SIZE, 0, MAP_SIZE, MAP_SIZE),
                (0, MAP_SIZE, MAP_SIZE, MAP_SIZE),
            ]
        );
        assert!(cmds.iter().any(|c| matches!(
            *c,
            Command::SetUniformF32(Uniform::ShadowFrame, v) if (v - 3.0).abs() < 1e-6
        )));
        assert!(cmds
            .iter()
            .any(|c| matches!(*c, Command::SetUniformMat4(Uniform::ShadowCascadeMat1, _))));
        assert!(cmds
            .iter()
            .any(|c| matches!(*c, Command::SetUniformMat4(Uniform::ShadowCascadeMat2, _))));
        assert!(cmds.iter().any(|c| matches!(
            *c,
            Command::SetUniformVec4(Uniform::ShadowCascadeSplits, v) if (v[3] - 1.0).abs() < 1e-6
        )));
        assert!(cmds
            .iter()
            .any(|c| matches!(*c, Command::SetUniformVec4(Uniform::ShadowCascadeTexels, _))));
        assert!(cmds
            .iter()
            .any(|c| matches!(*c, Command::SetUniformVec4(Uniform::ShadowCascadeDir, _))));
    }

    /// With `casts_shadow = false`, an `InstanceSet` produces a bit-identical
    /// shadow command stream to a scene with no instanced casters (0 differing words).
    #[test]
    fn instance_set_shadow_off_is_bit_identical() {
        let (base_scene, opaque) = room(&[sun()]);
        let mut with_set = room(&[sun()]).0;
        let cube = with_set.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        with_set.add_instance_set(crate::scene::InstanceSet {
            mesh: cube,
            material: Material::lit([0.4, 0.7, 0.3]),
            transforms: alloc::vec![crate::scene::InstanceTransform {
                translation: Vec3::new(0.0, 3.0, 0.0),
                rotation: simbiguity_math::Quat::IDENTITY,
                scale: 1.0,
                tint: [1.0; 4],
            }],
            lods: Vec::new(),
            impostor: None,
            casts_shadow: false,
        });

        let mut base_out = CommandBuffer::new();
        Shadows::plan(&base_scene, &opaque).encode(&base_scene, &opaque, &mut base_out);

        let mut set_out = CommandBuffer::new();
        Shadows::plan(&with_set, &opaque).encode(&with_set, &opaque, &mut set_out);

        let diff_words = base_out
            .words()
            .iter()
            .zip(set_out.words().iter())
            .filter(|(a, b)| a != b)
            .count()
            + base_out.words().len().abs_diff(set_out.words().len());
        assert_eq!(diff_words, 0);
    }

    /// One shadow-casting `InstanceSet` above a ground plane emits exactly one
    /// extra instanced depth draw (`Program::InstancedDepth` + coarsest LOD)
    /// per sun cascade.
    #[cfg(feature = "instanced-shadows")]
    #[test]
    fn instance_set_shadow_adds_one_depth_draw_per_cascade() {
        let mut s = Scene::new();
        let floor = s.add_mesh(Mesh::cuboid(Vec3::new(40.0, 0.2, 40.0)));
        s.add_node(
            floor,
            Mat4::translation(Vec3::new(0.0, -0.1, 0.0)),
            Material::lit([0.5; 3]),
        );
        let fine_cube = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let coarse_cube = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        s.add_instance_set(crate::scene::InstanceSet {
            mesh: fine_cube,
            material: Material::lit([0.3, 0.6, 0.2]),
            transforms: alloc::vec![crate::scene::InstanceTransform {
                translation: Vec3::new(0.0, 3.0, 0.0),
                rotation: simbiguity_math::Quat::IDENTITY,
                scale: 1.5,
                tint: [1.0; 4],
            }],
            lods: alloc::vec![crate::scene::LodLevel {
                mesh: coarse_cube,
                below_pixels: 24.0,
            }],
            impostor: None,
            casts_shadow: true,
        });
        s.lights.push(LightSource::Sun {
            direction: Vec3::new(0.3, 0.85, 0.4).normalize().unwrap(),
            lux: 60_000.0,
            color: [1.0; 3],
        });
        s.shadows.push(Shadow {
            light: 0,
            size: 0.01,
        });

        let opaque = alloc::vec![0usize];
        let mut buf = crate::frame::FrameBuf::new();
        buf.refresh_mesh_bounds(&s);
        let cam = crate::camera::FirstPersonCamera {
            position: Vec3::new(0.0, 4.0, 14.0),
            yaw: 0.0,
            pitch: -0.15,
            near: 0.2,
            far: 80.0,
            ..crate::camera::FirstPersonCamera::default()
        };
        let view = CascadeView::from_camera(&cam, 16.0 / 10.0);
        let shadows =
            Shadows::plan_with_bounds_and_camera(&s, &opaque, &buf.mesh_bounds, Some(&view));
        assert_eq!(shadows.count, 1);
        let cascades = shadows.maps[0].cascade_count as usize;
        assert_eq!(cascades, shadow::CASCADE_COUNT);

        let mut out = CommandBuffer::new();
        shadows.encode(&s, &opaque, &mut out);
        let cmds = CommandBuffer::decode(out.words()).unwrap();

        let mut in_instanced_depth = false;
        let mut bound_mesh = None;
        let mut instanced_depth_draws = 0usize;
        for c in &cmds {
            match *c {
                Command::SetProgram(p) => in_instanced_depth = p == Program::InstancedDepth,
                Command::BindMesh(m) => bound_mesh = Some(m),
                Command::DrawInstancedTransforms { .. } if in_instanced_depth => {
                    assert_eq!(bound_mesh, Some(coarse_cube.0));
                    instanced_depth_draws += 1;
                }
                _ => {}
            }
        }
        assert_eq!(instanced_depth_draws, cascades);
    }

    /// Alpha-cutout foliage casters emit `Uniform::Foliage` with their cutoff,
    /// bind their albedo alpha texture, use LOD0 on near cascade 0 for dappled
    /// shadows, and reset `Uniform::Foliage` back to zero afterwards.
    #[cfg(feature = "instanced-shadows")]
    #[test]
    fn alpha_cutout_shadow_casters_emit_foliage_uniform_and_lod0_on_cascade_zero() {
        let mut s = Scene::new();
        let floor = s.add_mesh(Mesh::cuboid(Vec3::new(40.0, 0.2, 40.0)));
        s.add_node(
            floor,
            Mat4::translation(Vec3::new(0.0, -0.1, 0.0)),
            Material::lit([0.5; 3]),
        );
        let leaf_tex = s.add_texture(crate::scene::Texture {
            width: 2,
            height: 2,
            pixels: alloc::vec![255; 16],
            srgb: true,
        });
        let maps = crate::scene::Maps {
            albedo: Some(leaf_tex),
            ..crate::scene::Maps::NONE
        };
        let leaf_mat = Material::textured(maps, 0.7, 0.0).with_alpha_cutoff(0.45);
        let leaf_lod0 = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let leaf_lod1 = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        s.add_node(
            leaf_lod0,
            Mat4::translation(Vec3::new(2.0, 2.0, 0.0)),
            leaf_mat,
        );
        s.add_instance_set(crate::scene::InstanceSet {
            mesh: leaf_lod0,
            material: leaf_mat,
            transforms: alloc::vec![crate::scene::InstanceTransform {
                translation: Vec3::new(-2.0, 3.0, 0.0),
                rotation: simbiguity_math::Quat::IDENTITY,
                scale: 1.5,
                tint: [1.0; 4],
            }],
            lods: alloc::vec![crate::scene::LodLevel {
                mesh: leaf_lod1,
                below_pixels: 24.0,
            }],
            impostor: None,
            casts_shadow: true,
        });
        s.lights.push(LightSource::Sun {
            direction: Vec3::new(0.3, 0.85, 0.4).normalize().unwrap(),
            lux: 60_000.0,
            color: [1.0; 3],
        });
        s.shadows.push(Shadow {
            light: 0,
            size: 0.01,
        });

        let opaque = alloc::vec![0usize, 1usize];
        let mut buf = crate::frame::FrameBuf::new();
        buf.refresh_mesh_bounds(&s);
        let cam = crate::camera::FirstPersonCamera {
            position: Vec3::new(0.0, 4.0, 14.0),
            yaw: 0.0,
            pitch: -0.15,
            near: 0.2,
            far: 80.0,
            ..crate::camera::FirstPersonCamera::default()
        };
        let view = CascadeView::from_camera(&cam, 16.0 / 10.0);
        let shadows =
            Shadows::plan_with_bounds_and_camera(&s, &opaque, &buf.mesh_bounds, Some(&view));
        let mut out = CommandBuffer::new();
        shadows.encode(&s, &opaque, &mut out);
        let cmds = CommandBuffer::decode(out.words()).unwrap();

        let mut saw_cutoff = false;
        let mut saw_reset = false;
        let mut instanced_meshes = alloc::vec::Vec::new();
        let mut in_inst = false;
        let mut bound = None;
        for c in &cmds {
            match *c {
                Command::SetProgram(p) => in_inst = p == Program::InstancedDepth,
                Command::BindMesh(m) => bound = Some(m),
                Command::SetUniformVec4(Uniform::Foliage, v) => {
                    if (v[0] - 0.45).abs() < 1e-4 {
                        saw_cutoff = true;
                    } else if saw_cutoff && v[0] == 0.0 {
                        saw_reset = true;
                    }
                }
                Command::DrawInstancedTransforms { .. } if in_inst => {
                    if let Some(m) = bound {
                        instanced_meshes.push(m);
                    }
                }
                _ => {}
            }
        }
        assert!(
            saw_cutoff,
            "expected Uniform::Foliage cutoff in shadow pass"
        );
        assert!(saw_reset, "expected Uniform::Foliage reset to 0");
        assert_eq!(instanced_meshes.first().copied(), Some(leaf_lod0.0));
        assert!(instanced_meshes.iter().skip(1).all(|&m| m == leaf_lod1.0));
    }

    /// Lowering `Scene::shadow_cascade_size` caps directional sun shadow allocation
    /// and cascade planning to the requested resolution while falling back cleanly
    /// to `CASCADE_MAP_SIZE` when zero and clamping tiny values to 256 px.
    #[test]
    fn sun_shadow_cascade_size_respects_scene_cap() {
        let (mut s, opaque) = room(&[sun()]);
        let mut buf = crate::frame::FrameBuf::new();
        buf.refresh_mesh_bounds(&s);
        let cam = crate::camera::FirstPersonCamera::default();
        let view = CascadeView::from_camera(&cam, 16.0 / 10.0);
        let bounds = caster_bounds(&s, &opaque);

        assert_eq!(effective_sun_cascade_size(&s), CASCADE_MAP_SIZE);
        let full = Shadows::plan_with_bounds_and_camera(&s, &opaque, &buf.mesh_bounds, Some(&view));
        assert_eq!(full.maps[0].size, CASCADE_MAP_SIZE);

        s.shadow_cascade_size = 1024;
        assert_eq!(effective_sun_cascade_size(&s), 1024);
        let (alloc, fallback) =
            allocate_shadow_budget(&s, cam.position, &bounds, None, &ShadowBudget::default());
        assert!(fallback.is_empty());
        assert_eq!(alloc[0].resolution, 1024);
        let capped =
            Shadows::plan_with_bounds_and_camera(&s, &opaque, &buf.mesh_bounds, Some(&view));
        assert_eq!(capped.maps[0].size, 1024);

        s.shadow_cascade_size = 0;
        assert_eq!(effective_sun_cascade_size(&s), CASCADE_MAP_SIZE);
        s.shadow_cascade_size = 64;
        assert_eq!(effective_sun_cascade_size(&s), 256);
    }

    /// Uncached skinned shadow pass emits `DepthSkinned`, bone palettes, and
    /// indexed depth draws only for shadow-casting nodes with non-empty palettes,
    /// then restores `Program::Depth`.
    #[cfg(feature = "skinning")]
    #[test]
    fn draw_skinned_shadow_casters_encodes_depth_skinned_and_restores_depth() {
        use crate::skinning::{pack_skin_buffer, BonePalette, SkinVertex};

        let mut s = Scene::new();
        let mesh = Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0));
        let skin = pack_skin_buffer(&alloc::vec![SkinVertex::rigid(0); mesh.vertex_count()]);
        let mid = s.add_skinned_mesh(mesh, skin);
        let pid = s.add_bone_palette(BonePalette::identity(2));
        let empty_pid = s.add_bone_palette(BonePalette::from_mat4s(&[]));
        let mat = Material::pbr([0.5, 0.5, 0.5], 0.5, 0.0);
        s.add_skinned_node(mid, Mat4::IDENTITY, mat, pid);
        // Hidden skinned node and empty-palette node must both be skipped.
        let non_caster = s.add_skinned_node(mid, Mat4::IDENTITY, mat, pid);
        s.node_mut(non_caster).visible = false;
        s.add_skinned_node(mid, Mat4::IDENTITY, mat, empty_pid);
        let opaque: Vec<usize> = (0..s.nodes.len()).collect();
        let mut out = CommandBuffer::new();
        draw_skinned_shadow_casters(&s, &opaque, &Mat4::IDENTITY, [0.0, 5.0, 0.0, 0.0], &mut out);
        let cmds = CommandBuffer::decode(out.words()).unwrap();
        assert_eq!(
            cmds.first(),
            Some(&Command::SetProgram(Program::DepthSkinned))
        );
        assert!(cmds
            .iter()
            .any(|c| matches!(c, Command::SetBonePalette { .. })));
        assert_eq!(
            cmds.iter()
                .filter(|c| matches!(c, Command::DrawIndexed { .. }))
                .count(),
            1
        );
        assert!(cmds
            .iter()
            .rev()
            .any(|c| matches!(c, Command::SetProgram(Program::Depth))));
    }
}
