//! Per-frame visual synchronisation for the 3D firefly meadow.
//!
//! Owns reusable scratch storage and lazy breeze-texel baking so warm
//! `MeadowScene::advance` calls perform zero heap allocations while producing
//! bit-identical instance positions, cluster firelights, and grass bend grids.

use std::vec::Vec;

use simbiguity_math::Vec3;
use simbiguity_render::{LightSource, Material, Scene};
use simbiguity_rhythms::Swarm;

use crate::firelight::{firefly_cell_masks, firelight_into_cached};
use crate::foliage::pack_breeze_texels;
use crate::glow::{flash_bin_index, MAX_FIRELIGHTS, NUM_BRIGHTNESS_BINS};
use crate::presets::FIELD_SIZE;
use crate::scene_build::TORCH_COLOR;
use crate::terrain::meadow_height;

/// Reusable per-frame visual sync scratch buffers owned by
/// [`MeadowScene`](crate::scene::MeadowScene).
///
/// Pre-allocated once so warm `advance` calls perform zero heap allocations
/// and avoid redundant `meadow_height` evaluations for stationary fireflies.
pub(crate) struct SwarmVisualScratch {
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) bins: [Vec<Vec3>; NUM_BRIGHTNESS_BINS],
    pub(crate) lights: Vec<LightSource>,
    pub(crate) cached_xyz_bits: Vec<(u64, u64, u64)>,
    pub(crate) cached_ground_y: Vec<f64>,
    pub(crate) cached_cell_mask: Vec<u64>,
    pub(crate) cached_xz_mask: Vec<u64>,
    pub(crate) last_breeze_time_bits: Option<u64>,
}

impl SwarmVisualScratch {
    /// Creates reusable scratch storage sized for a swarm of `n` fireflies.
    pub(crate) fn with_capacity(n: usize) -> Self {
        Self {
            bins: core::array::from_fn(|_| Vec::with_capacity(n)),
            lights: Vec::with_capacity(MAX_FIRELIGHTS),
            cached_xyz_bits: Vec::with_capacity(n),
            cached_ground_y: Vec::with_capacity(n),
            cached_cell_mask: Vec::with_capacity(n),
            cached_xz_mask: Vec::with_capacity(n),
            last_breeze_time_bits: None,
        }
    }

    /// Ensures `cached_ground_y[i] == meadow_height(positions[i].x, positions[i].z)`
    /// and the 8×8 cluster cell bitmasks match `positions` bit-identically,
    /// evaluating terrain height and grid spans only for new or moved fireflies.
    pub(crate) fn sync_ground_heights(&mut self, positions: &[Vec3]) {
        let n = positions.len();
        if self.cached_xyz_bits.len() != n {
            self.cached_xyz_bits.clear();
            self.cached_ground_y.clear();
            self.cached_cell_mask.clear();
            self.cached_xz_mask.clear();
            self.cached_xyz_bits.reserve(n);
            self.cached_ground_y.reserve(n);
            self.cached_cell_mask.reserve(n);
            self.cached_xz_mask.reserve(n);
            for &p in positions {
                self.cached_xyz_bits
                    .push((p.x.to_bits(), p.y.to_bits(), p.z.to_bits()));
                self.cached_ground_y.push(meadow_height(p.x, p.z));
                let (m3, mxz) = firefly_cell_masks(p, FIELD_SIZE);
                self.cached_cell_mask.push(m3);
                self.cached_xz_mask.push(mxz);
            }
            return;
        }
        for (i, &p) in positions.iter().enumerate() {
            let key = (p.x.to_bits(), p.y.to_bits(), p.z.to_bits());
            if self.cached_xyz_bits[i] != key {
                self.cached_xyz_bits[i] = key;
                self.cached_ground_y[i] = meadow_height(p.x, p.z);
                let (m3, mxz) = firefly_cell_masks(p, FIELD_SIZE);
                self.cached_cell_mask[i] = m3;
                self.cached_xz_mask[i] = mxz;
            }
        }
    }
}

/// Pre-reserves dynamic light and instance offset buffers on `scene` so warm
/// per-frame visual syncs never reallocate.
pub(crate) fn reserve_dynamic_buffers(
    scene: &mut Scene,
    firefly_bin_indices: [usize; NUM_BRIGHTNESS_BINS],
    torch_flame_idx: usize,
    count: usize,
) {
    scene.lights.reserve(1 + MAX_FIRELIGHTS);
    for &bin_idx in &firefly_bin_indices {
        scene.instances[bin_idx].offsets.reserve(count);
    }
    scene.instances[torch_flame_idx].offsets.reserve(1);
}

/// Updates `scene.grass.bend_texels` for `time_s`, skipping work when `time_s`
/// matches the last baked timestamp bit-for-bit.
#[inline]
pub(crate) fn sync_breeze_to_scene(
    scene: &mut Scene,
    time_s: f64,
    scratch: &mut SwarmVisualScratch,
) {
    let time_bits = time_s.to_bits();
    if scratch.last_breeze_time_bits != Some(time_bits) {
        if let Some(grass) = scene.grass.as_mut() {
            pack_breeze_texels(
                time_s,
                grass.grid_width,
                grass.grid_height,
                &mut grass.bend_texels,
            );
        }
        scratch.last_breeze_time_bits = Some(time_bits);
    }
}

/// Updates the amber torch flame instance and injects its dynamic point light
/// into `lights` (replacing the weakest firelight when all 7 slots are full).
fn sync_torch_visual(
    scene: &mut Scene,
    swarm: &Swarm,
    torch_flame_idx: usize,
    torch_pos: Vec3,
    torch_enabled: bool,
    manual_torch_glow: f64,
    lights: &mut Vec<LightSource>,
) {
    let led_flash = swarm
        .leds()
        .first()
        .filter(|l| l.enabled)
        .map_or(0.0, |l| l.flash_intensity);
    let torch_intensity = led_flash.max(manual_torch_glow);
    let torch_inst = &mut scene.instances[torch_flame_idx];
    torch_inst.offsets.clear();
    if torch_enabled || manual_torch_glow > 0.02 {
        let em = (1.5 + 22.0 * torch_intensity) as f32;
        torch_inst.material = Material::unlit(TORCH_COLOR).with_emissive(em);
        torch_inst.offsets.push(torch_pos);
        if torch_intensity > 0.05 {
            if lights.len() >= MAX_FIRELIGHTS {
                lights.pop();
            }
            lights.push(LightSource::sphere(
                torch_pos,
                0.04,
                8.0 * torch_intensity,
                16.0,
                TORCH_COLOR,
            ));
        }
    }
}

/// Synchronises the 8 firefly brightness bins, up to 7 cluster firelights,
/// torch flame, and (optionally) gentle breeze bend texels from `swarm` onto
/// `scene`, reusing caller-owned `scratch` storage with zero heap allocations
/// on warm frames.
#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_swarm_to_scene(
    scene: &mut Scene,
    swarm: &Swarm,
    firefly_bin_indices: [usize; NUM_BRIGHTNESS_BINS],
    firefly_color: [f32; 3],
    torch_flame_idx: usize,
    torch_pos: Vec3,
    torch_enabled: bool,
    manual_torch_glow: f64,
    time_s: f64,
    sync_breeze: bool,
    scratch: &mut SwarmVisualScratch,
) {
    let n = swarm.len();
    scratch.sync_ground_heights(swarm.positions());
    for &bin_idx in &firefly_bin_indices {
        let inst = &mut scene.instances[bin_idx];
        if inst.offsets.capacity() < n {
            inst.offsets.reserve(n - inst.offsets.len());
        }
        inst.offsets.clear();
    }
    let positions = swarm.positions();
    let flashes = swarm.flashes();
    for ((&pos, &flash), &gy) in positions
        .iter()
        .zip(flashes.iter())
        .zip(scratch.cached_ground_y.iter())
    {
        let idx = flash_bin_index(flash);
        scene.instances[firefly_bin_indices[idx]]
            .offsets
            .push(Vec3::new(pos.x, pos.y + gy, pos.z));
    }

    // Slot 0 = moonlight; slots 1..=7 = firefly cluster point lights (<= 7).
    scene.lights.truncate(1);
    firelight_into_cached(
        swarm,
        FIELD_SIZE,
        firefly_color,
        &scratch.cached_cell_mask,
        &scratch.cached_xz_mask,
        &mut scratch.lights,
    );
    sync_torch_visual(
        scene,
        swarm,
        torch_flame_idx,
        torch_pos,
        torch_enabled,
        manual_torch_glow,
        &mut scratch.lights,
    );
    scene.lights.extend_from_slice(&scratch.lights);

    if sync_breeze {
        sync_breeze_to_scene(scene, time_s, scratch);
    }
}
