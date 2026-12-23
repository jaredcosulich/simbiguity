//! Deterministic screen-space texture residency planner for streamed scanned
//! PBR surfaces (`64`..`2048` px) inside a fixed GPU memory budget.
//!
//! Pure, `#![no_std]` Rust logic: given the scene's nodes, camera eye, vertical
//! FOV, render height, texture bindings, and GPU memory budget, decides one
//! requested power-of-two tier per binding. Advances strictly on encoded
//! frames (never wall-clock time), with 30-frame demotion hysteresis and
//! immediate deterministic budget demotion (smallest need first, tie-broken by
//! ascending binding index).

use alloc::vec::Vec;

use simbiguity_math::{float, Vec3};

use crate::frame::{refresh_mesh_bounds, CachedMeshBounds};
use crate::pick::Aabb;
use crate::scanned_material::{MaterialSource, TextureBinding};
use crate::scene::Scene;

/// Coarsest streamed texture tier (texels per side).
pub const MIN_TIER: u32 = 64;

/// Finest streamed texture tier supported by the planner (texels per side).
pub const MAX_TIER: u32 = 2048;

/// Default fine-scale detail map resolution (texels per side) bundled with
/// every scanned material (`256²` mip chain down to `4×4` = `87,376` texels).
pub const DEFAULT_DETAIL_SIZE: u32 = 256;

/// Consecutive low-need frames (`need <= tier / 2`) required before a binding
/// demotes voluntarily (prevents thrashing when walking back and forth).
pub const DEMOTION_HYSTERESIS_FRAMES: u32 = 30;

/// Default desktop compressed-texture GPU residency budget (`48 MiB`).
pub const DEFAULT_DESKTOP_BUDGET_BYTES: u64 = 48 * 1024 * 1024;

/// Default mobile compressed-texture GPU residency budget (`16 MiB`).
pub const DEFAULT_MOBILE_BUDGET_BYTES: u64 = 16 * 1024 * 1024;

/// GPU memory budget and format byte-density multiplier for [`TextureResidency`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResidencyBudget {
    /// Maximum total resident bytes across all streamed scanned bindings.
    pub bytes: u64,
    /// Bytes per texel multiplied by 4 (`4` = `1 B/texel` for BC3 / ETC2 / ASTC
    /// 4×4; `16` = `4 B/texel` for pure-JS RGBA8 decode fallback).
    pub bytes_per_texel_x4: u32,
}

impl ResidencyBudget {
    /// Creates a residency budget from an explicit byte cap and `bytes_per_texel_x4`
    /// (`4` for BC3/ETC2/ASTC, `16` for RGBA8 fallback).
    pub const fn new(bytes: u64, bytes_per_texel_x4: u32) -> Self {
        Self {
            bytes,
            bytes_per_texel_x4: if bytes_per_texel_x4 == 0 {
                4
            } else {
                bytes_per_texel_x4
            },
        }
    }

    /// Default desktop budget (`48 MiB`, compressed `1 B/texel`).
    pub const fn desktop() -> Self {
        Self {
            bytes: DEFAULT_DESKTOP_BUDGET_BYTES,
            bytes_per_texel_x4: 4,
        }
    }

    /// Default mobile budget (`16 MiB`, compressed `1 B/texel`).
    pub const fn mobile() -> Self {
        Self {
            bytes: DEFAULT_MOBILE_BUDGET_BYTES,
            bytes_per_texel_x4: 4,
        }
    }

    /// Desktop budget when falling back to pure-JS BC3→RGBA8 decoding (`4 B/texel`).
    pub const fn desktop_rgba8_fallback() -> Self {
        Self {
            bytes: DEFAULT_DESKTOP_BUDGET_BYTES,
            bytes_per_texel_x4: 16,
        }
    }

    /// Mobile budget when falling back to pure-JS BC3→RGBA8 decoding (`4 B/texel`).
    pub const fn mobile_rgba8_fallback() -> Self {
        Self {
            bytes: DEFAULT_MOBILE_BUDGET_BYTES,
            bytes_per_texel_x4: 16,
        }
    }
}

impl Default for ResidencyBudget {
    fn default() -> Self {
        Self::desktop()
    }
}

/// Counts total texels in a square power-of-two mip chain from `top_dim` down
/// to `4×4` (the `.sbtex` block-compressed mip floor).
///
/// For example:
/// - `256` → `256² + 128² + 64² + 32² + 16² + 8² + 4² = 87,376`
/// - `512` → `349,520`
/// - `1024` → `1,398,096`
/// - `2048` → `5,592,400`
pub fn mip_chain_texels(top_dim: u32) -> u64 {
    if top_dim == 0 {
        return 0;
    }
    if top_dim < 4 {
        let s = u64::from(top_dim);
        return s * s;
    }
    let mut sum = 0u64;
    let mut s = u64::from(top_dim);
    while s >= 4 {
        sum = sum.saturating_add(s * s);
        s /= 2;
    }
    sum
}

/// GPU bytes required for one scanned material at resolution `tier` (two maps:
/// `albedo+height` and `packed_surface`) plus its `detail` mip chain, under
/// `budget.bytes_per_texel_x4`.
///
/// At `detail = 256` and `bytes_per_texel_x4 = 4` (BC3 / ASTC 4×4):
/// - `tier = 512`  → `786,416` B
/// - `tier = 1024` → `2,883,568` B (`2.75 MiB`)
/// - `tier = 2048` → `11,272,176` B (`10.75 MiB`)
#[inline(never)]
pub fn tier_bytes(tier: u32, detail: u32, budget: &ResidencyBudget) -> u64 {
    if tier == 0 {
        return 0;
    }
    let texels = mip_chain_texels(tier)
        .saturating_mul(2)
        .saturating_add(mip_chain_texels(detail));
    let bpt4 = u64::from(budget.bytes_per_texel_x4.max(1));
    texels.saturating_mul(bpt4).saturating_add(3) / 4
}

/// Required texels across one tile repeat of physical span `tile_metres` seen
/// from `distance_m` through a perspective camera with vertical field of view
/// `fov_y` (radians) and render height `height_px` pixels.
///
/// Formula: `tile_metres * height_px / (2 * distance_m * tan(fov_y / 2))`.
/// Ignores grazing angle, making the estimate conservative (errs sharp).
#[inline(never)]
pub fn texel_need(tile_metres: f64, distance_m: f64, fov_y: f64, height_px: u32) -> f64 {
    if !tile_metres.is_finite()
        || tile_metres <= 0.0
        || height_px == 0
        || !fov_y.is_finite()
        || fov_y <= 0.0
        || !distance_m.is_finite()
    {
        return 0.0;
    }
    let tan_half = float::tan(fov_y * 0.5);
    if !tan_half.is_finite() || tan_half <= 1e-9 {
        return 0.0;
    }
    let d = distance_m.max(1e-3);
    tile_metres * f64::from(height_px) / (2.0 * d * tan_half)
}

/// Smallest power-of-two tier in `[MIN_TIER, clamped_max_tier]` that is at
/// least `need`.
pub fn tier_for_need(need: f64, max_tier: u32) -> u32 {
    let top = clamp_pow2_tier(max_tier);
    if !need.is_finite() || need <= f64::from(MIN_TIER) {
        return MIN_TIER;
    }
    let mut t = MIN_TIER;
    while t < top && f64::from(t) < need {
        t *= 2;
    }
    t
}

fn clamp_pow2_tier(tier: u32) -> u32 {
    let clamped = tier.clamp(MIN_TIER, MAX_TIER);
    let mut t = MIN_TIER;
    while t * 2 <= clamped {
        t *= 2;
    }
    t
}

fn point_aabb_distance(eye: Vec3, aabb: &Aabb) -> f64 {
    let dx = (aabb.min.x - eye.x).max(0.0).max(eye.x - aabb.max.x);
    let dy = (aabb.min.y - eye.y).max(0.0).max(eye.y - aabb.max.y);
    let dz = (aabb.min.z - eye.z).max(0.0).max(eye.z - aabb.max.z);
    float::sqrt(dx * dx + dy * dy + dz * dz)
}

#[derive(Debug, Clone, Copy, Default)]
struct SlotState {
    low_need_frames: u32,
    max_tier: u32,
    last_need: f64,
    min_dist: f64,
}

/// Per-frame deterministic texture residency planner.
///
/// Tracks per-binding `requested_tier`, `low_need_frames` (hysteresis counter),
/// `max_tier`, and cached mesh AABBs so repeated frames inspect scene bounds
/// without rescanning static mesh vertices.
#[derive(Debug, Clone, Default)]
pub struct TextureResidency {
    requested_tier: Vec<u32>,
    slots: Vec<SlotState>,
    settled_bytes: u64,
    mesh_bounds: Vec<CachedMeshBounds>,
}

impl TextureResidency {
    /// Creates an empty texture residency planner.
    pub fn new() -> Self {
        Self::default()
    }

    /// Requested tier per binding from the most recent [`Self::step`] call
    /// (`0` for procedural-only bindings, power-of-two `64..=2048` for scanned
    /// bindings).
    pub fn requested_tiers(&self) -> &[u32] {
        &self.requested_tier
    }

    /// Total GPU bytes for all scanned bindings at their currently requested
    /// tiers under the budget supplied to the most recent [`Self::step`] call.
    pub fn settled_target_bytes(&self) -> u64 {
        self.settled_bytes
    }

    /// Advances the planner by one encoded frame, updating and returning the
    /// requested tier slice (one entry per binding in `bindings` order).
    #[inline(never)]
    pub fn step(
        &mut self,
        scene: &Scene,
        eye: Vec3,
        fov_y: f64,
        height_px: u32,
        bindings: &[TextureBinding],
        budget: &ResidencyBudget,
    ) -> &[u32] {
        self.sync_binding_slots(bindings);
        refresh_mesh_bounds(&mut self.mesh_bounds, scene);
        self.compute_min_binding_distances(scene, eye, bindings);
        self.update_tiers_with_hysteresis(fov_y, height_px, bindings);
        self.settled_bytes = self.enforce_budget(bindings, budget);
        &self.requested_tier
    }

    fn sync_binding_slots(&mut self, bindings: &[TextureBinding]) {
        let n = bindings.len();
        if self.requested_tier.len() != n {
            self.requested_tier.clear();
            self.requested_tier.resize(n, 0);
            self.slots.clear();
            self.slots.resize(n, SlotState::default());
        }
        for (i, b) in bindings.iter().enumerate() {
            let slot = &mut self.slots[i];
            slot.min_dist = f64::INFINITY;
            match b.source {
                MaterialSource::Scanned(_) => {
                    let mt = clamp_pow2_tier(b.max_tier);
                    slot.max_tier = mt;
                    let r = self.requested_tier[i];
                    if r == 0 {
                        self.requested_tier[i] = MIN_TIER;
                    } else if r > mt {
                        self.requested_tier[i] = mt;
                    }
                }
                MaterialSource::Procedural(_) => {
                    self.requested_tier[i] = 0;
                    slot.low_need_frames = 0;
                    slot.max_tier = 0;
                    slot.last_need = 0.0;
                }
            }
        }
    }

    fn compute_min_binding_distances(
        &mut self,
        scene: &Scene,
        eye: Vec3,
        bindings: &[TextureBinding],
    ) {
        for node in &scene.nodes {
            if !node.visible {
                continue;
            }
            let Some(albedo_id) = node.material.maps.albedo else {
                continue;
            };
            let Some(cached) = self.mesh_bounds.get(node.mesh.0 as usize) else {
                continue;
            };
            if cached.bounds.is_empty() {
                continue;
            }
            let mut world_aabb: Option<Aabb> = None;
            for (i, b) in bindings.iter().enumerate() {
                if !matches!(b.source, MaterialSource::Scanned(_)) || b.albedo != albedo_id {
                    continue;
                }
                let aabb =
                    *world_aabb.get_or_insert_with(|| cached.bounds.transformed(&node.transform));
                let d = point_aabb_distance(eye, &aabb);
                if d < self.slots[i].min_dist {
                    self.slots[i].min_dist = d;
                }
            }
        }
    }

    fn update_tiers_with_hysteresis(
        &mut self,
        fov_y: f64,
        height_px: u32,
        bindings: &[TextureBinding],
    ) {
        for (i, b) in bindings.iter().enumerate() {
            if !matches!(b.source, MaterialSource::Scanned(_)) {
                continue;
            }
            let slot = &mut self.slots[i];
            let need = if slot.min_dist.is_finite() {
                texel_need(b.tile_metres, slot.min_dist, fov_y, height_px)
            } else {
                0.0
            };
            slot.last_need = need;
            let max_t = slot.max_tier;
            let desired = tier_for_need(need, max_t);
            let cur = self.requested_tier[i].max(MIN_TIER).min(max_t);

            if need > f64::from(cur) && desired > cur {
                self.requested_tier[i] = desired;
                slot.low_need_frames = 0;
            } else if cur > MIN_TIER && need <= f64::from(cur / 2) {
                slot.low_need_frames = slot.low_need_frames.saturating_add(1);
                if slot.low_need_frames >= DEMOTION_HYSTERESIS_FRAMES {
                    self.requested_tier[i] = desired.max(MIN_TIER);
                    slot.low_need_frames = 0;
                }
            } else {
                self.requested_tier[i] = cur;
                slot.low_need_frames = 0;
            }
        }
    }

    fn enforce_budget(&mut self, bindings: &[TextureBinding], budget: &ResidencyBudget) -> u64 {
        let mut total: u64 = 0;
        for (i, b) in bindings.iter().enumerate() {
            if matches!(b.source, MaterialSource::Scanned(_)) {
                total = total.saturating_add(tier_bytes(
                    self.requested_tier[i],
                    DEFAULT_DETAIL_SIZE,
                    budget,
                ));
            }
        }

        while total > budget.bytes {
            let mut victim: Option<usize> = None;
            for (i, b) in bindings.iter().enumerate() {
                if !matches!(b.source, MaterialSource::Scanned(_))
                    || self.requested_tier[i] <= MIN_TIER
                {
                    continue;
                }
                match victim {
                    None => victim = Some(i),
                    Some(v) => {
                        if self.slots[i].last_need < self.slots[v].last_need {
                            victim = Some(i);
                        }
                    }
                }
            }
            let Some(idx) = victim else {
                break;
            };
            let old_tier = self.requested_tier[idx];
            let new_tier = (old_tier / 2).max(MIN_TIER);
            let old_bytes = tier_bytes(old_tier, DEFAULT_DETAIL_SIZE, budget);
            let new_bytes = tier_bytes(new_tier, DEFAULT_DETAIL_SIZE, budget);
            self.requested_tier[idx] = new_tier;
            self.slots[idx].low_need_frames = 0;
            total = total.saturating_sub(old_bytes).saturating_add(new_bytes);
        }

        total
    }
}

#[cfg(test)]
#[path = "texture_residency_tests.rs"]
mod tests;
