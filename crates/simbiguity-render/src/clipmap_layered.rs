//! Layered 8-material splat and far-colour toroidal streaming extensions for
//! [`Clipmap`] and [`ClipmapLevel`]. Kept separate from height-only
//! [`Clipmap::update`] so height-only WASM builds (such as `simbiguity-terrain-wasm`)
//! dead-code-strip splat baking cleanly under LTO.

use simbiguity_math::{float, Vec3};

use crate::clipmap::{Clipmap, ClipmapConfig, ClipmapLevel, Heightfield};
#[cfg(not(target_arch = "wasm32"))]
use crate::terrain_atlas::layer_specs::{LayeredSlotPacker, SrgbThresholds};
#[cfg(target_arch = "wasm32")]
use crate::terrain_material::pack_far_ground_rgba;
#[cfg(not(target_arch = "wasm32"))]
use crate::terrain_material::terrain_far_surface;
use crate::terrain_material::{
    compute_terrain_splat_weights, pack_far_rgba, pack_splat_rgba, GroundLayerWeights,
    TerrainCellSample,
};

fn default_terrain_sample(
    hf: &dyn Heightfield,
    wx: f64,
    wz: f64,
    spacing: f64,
    h: f64,
    w_code: u8,
    l_code: u8,
) -> TerrainCellSample {
    let s = spacing.max(1e-3);
    let hx = (hf.height_at(wx + s, wz) - hf.height_at(wx - s, wz)) / (2.0 * s);
    let hz = (hf.height_at(wx, wz + s) - hf.height_at(wx, wz - s)) / (2.0 * s);
    let n = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
    let slope = float::sqrt((1.0 - n.y * n.y).max(0.0)) as f32;
    let flow = if w_code >= 128 {
        1.0
    } else {
        f32::from(w_code) / 127.0
    };
    let snow = (((h as f32) - 185.0) / 55.0).clamp(0.0, 1.0);
    TerrainCellSample {
        elevation: h as f32,
        slope,
        moisture: (0.45 + 0.45 * flow - 0.25 * (h as f32 / 240.0).clamp(0.0, 1.0)).clamp(0.05, 1.0),
        snow,
        flow,
        sediment: (flow * 0.6).clamp(0.0, 1.0),
        path: 0.0,
        strata: l_code,
    }
}

fn pack_layered_words(b0: u8, b1: u8, w: [f32; 8], far_rgba: u32) -> (u16, u32, u32, u32) {
    (
        u16::from(b0) | (u16::from(b1) << 8),
        pack_splat_rgba([w[0], w[1], w[2], w[3]]),
        pack_splat_rgba([w[4], w[5], w[6], w[7]]),
        far_rgba,
    )
}

impl ClipmapLevel {
    pub(crate) fn ensure_layered_buffers(&mut self) {
        let len = self.tile_size * self.tile_size * 3;
        if self.layered_rgba.len() != len {
            self.layered_rgba.resize(len, 0);
        }
    }

    /// Reads the cached packed splat weight words `(layers 0..4, layers 4..8)`
    /// at integer grid coordinate `(gx, gz)` when layered splatting is active.
    pub fn cached_splat_words(&self, gx: i64, gz: i64) -> (u32, u32) {
        let plane = self.tile_size * self.tile_size;
        if self.layered_rgba.len() < plane * 2 {
            return (0, 0);
        }
        let t = self.tile_size as i64;
        let tx = gx.rem_euclid(t) as usize;
        let tz = gz.rem_euclid(t) as usize;
        let slot = tz * self.tile_size + tx;
        (self.layered_rgba[slot], self.layered_rgba[plane + slot])
    }

    /// Reads the cached packed far-colour/roughness RGBA8 word at integer grid
    /// coordinate `(gx, gz)` when layered splatting is active.
    pub fn cached_far_word(&self, gx: i64, gz: i64) -> u32 {
        let plane = self.tile_size * self.tile_size;
        if self.layered_rgba.len() < plane * 3 {
            return 0;
        }
        let t = self.tile_size as i64;
        let tx = gx.rem_euclid(t) as usize;
        let tz = gz.rem_euclid(t) as usize;
        self.layered_rgba[2 * plane + tz * self.tile_size + tx]
    }

    fn fill_slot_layered(
        &mut self,
        slot: usize,
        wx: f64,
        wz: f64,
        config: &ClipmapConfig,
        hf: &dyn Heightfield,
        #[cfg(not(target_arch = "wasm32"))] packer: &mut LayeredSlotPacker<'_>,
    ) {
        let h = hf.height_at(wx, wz);
        self.heights_u16[slot] = config.encode_height_u16(h);
        #[cfg(not(target_arch = "wasm32"))]
        let (attr, s0, s1, far) = if let Some(gl) = hf.ground_layers_at(wx, wz, self.spacing) {
            packer.pack(gl)
        } else {
            let (w_code, l_code) = hf.surface_at(wx, wz);
            let sample = hf
                .terrain_sample_at(wx, wz, self.spacing)
                .unwrap_or_else(|| {
                    default_terrain_sample(hf, wx, wz, self.spacing, h, w_code, l_code)
                });
            let (far_rgb, far_rough) = terrain_far_surface(&sample);
            let far = packer.srgb_lut.pack_far_rgba(far_rgb, far_rough);
            pack_layered_words(w_code, l_code, compute_terrain_splat_weights(&sample), far)
        };
        #[cfg(target_arch = "wasm32")]
        let (attr, s0, s1, far) = {
            let (b0, b1, w, far_rgba) = if let Some(gl) = hf.ground_layers_at(wx, wz, self.spacing)
            {
                let far = pack_far_rgba(gl.far_color, gl.far_roughness);
                (gl.overlay_surface.0, gl.overlay_surface.1, gl.splat, far)
            } else {
                let (w_code, l_code) = hf.surface_at(wx, wz);
                let sample = hf
                    .terrain_sample_at(wx, wz, self.spacing)
                    .unwrap_or_else(|| {
                        default_terrain_sample(hf, wx, wz, self.spacing, h, w_code, l_code)
                    });
                let far = pack_far_ground_rgba(&sample);
                (w_code, l_code, compute_terrain_splat_weights(&sample), far)
            };
            pack_layered_words(b0, b1, w, far_rgba)
        };
        let plane = self.tile_size * self.tile_size;
        self.attrs_u16[slot] = attr;
        self.layered_rgba[slot] = s0;
        self.layered_rgba[plane + slot] = s1;
        self.layered_rgba[2 * plane + slot] = far;
    }

    fn region_grid_bounds(
        &self,
        min_x: f64,
        min_z: f64,
        max_x: f64,
        max_z: f64,
    ) -> Option<(i64, i64, i64, i64)> {
        let s = self.spacing;
        let t = self.tile_size as i64;
        let gx_lo = (float::floor(min_x / s) as i64 - 1).max(self.cache_min_gx);
        let gx_hi = (float::floor(max_x / s) as i64 + 2).min(self.cache_min_gx + t - 1);
        let gz_lo = (float::floor(min_z / s) as i64 - 1).max(self.cache_min_gz);
        let gz_hi = (float::floor(max_z / s) as i64 + 2).min(self.cache_min_gz + t - 1);
        if gx_lo > gx_hi || gz_lo > gz_hi {
            None
        } else {
            Some((gx_lo, gx_hi, gz_lo, gz_hi))
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn write_layered_weights_slot(
        &mut self,
        slot: usize,
        tx: usize,
        tz: usize,
        x_off: usize,
        width: usize,
        tile: usize,
        gl: GroundLayerWeights,
        atlas_rgba: &mut [u32],
    ) -> bool {
        let plane = tile * tile;
        let (new_attr, new_s0, new_s1, new_far) = pack_layered_words(
            gl.overlay_surface.0,
            gl.overlay_surface.1,
            gl.splat,
            pack_far_rgba(gl.far_color, gl.far_roughness),
        );
        if self.attrs_u16[slot] == new_attr
            && self.layered_rgba[slot] == new_s0
            && self.layered_rgba[plane + slot] == new_s1
            && self.layered_rgba[2 * plane + slot] == new_far
        {
            return false;
        }
        self.attrs_u16[slot] = new_attr;
        self.layered_rgba[slot] = new_s0;
        self.layered_rgba[plane + slot] = new_s1;
        self.layered_rgba[2 * plane + slot] = new_far;

        let q = self.heights_u16[slot];
        let hi = (q >> 8) as u32;
        let lo = (q & 0xFF) as u32;
        let water = (new_attr & 0xFF) as u32;
        let layer = (new_attr >> 8) as u32;
        let col = x_off + tx;
        atlas_rgba[tz * width + col] = hi | (lo << 8) | (water << 16) | (layer << 24);
        atlas_rgba[(tile + tz) * width + col] = new_s0;
        atlas_rgba[(2 * tile + tz) * width + col] = new_s1;
        atlas_rgba[(3 * tile + tz) * width + col] = new_far;
        true
    }

    pub(crate) fn update_layered_region_slots(
        &mut self,
        min_x: f64,
        min_z: f64,
        max_x: f64,
        max_z: f64,
        cfg: &ClipmapConfig,
        hf: &dyn Heightfield,
    ) -> usize {
        self.ensure_layered_buffers();
        let Some((gx_lo, gx_hi, gz_lo, gz_hi)) =
            self.region_grid_bounds(min_x, min_z, max_x, max_z)
        else {
            self.last_updated_texels = 0;
            return 0;
        };
        let s = self.spacing;
        let t = self.tile_size as i64;
        let mut count = 0usize;
        #[cfg(not(target_arch = "wasm32"))]
        SrgbThresholds::with_cached(|srgb_lut| {
            let mut packer = LayeredSlotPacker::new(srgb_lut);
            for gz in gz_lo..=gz_hi {
                let tz = gz.rem_euclid(t) as usize;
                let wz = gz as f64 * s;
                let row = tz * self.tile_size;
                for gx in gx_lo..=gx_hi {
                    let tx = gx.rem_euclid(t) as usize;
                    self.fill_slot_layered(row + tx, gx as f64 * s, wz, cfg, hf, &mut packer);
                    count += 1;
                }
            }
        });
        #[cfg(target_arch = "wasm32")]
        for gz in gz_lo..=gz_hi {
            let tz = gz.rem_euclid(t) as usize;
            let wz = gz as f64 * s;
            let row = tz * self.tile_size;
            for gx in gx_lo..=gx_hi {
                let tx = gx.rem_euclid(t) as usize;
                self.fill_slot_layered(row + tx, gx as f64 * s, wz, cfg, hf);
                count += 1;
            }
        }
        self.last_updated_texels = count;
        count
    }
}

impl Clipmap {
    /// Enables or disables per-level 8-layer splat and far-colour/roughness
    /// streaming (Bands 1–3 of the toroidal clipmap atlas). Invalidates the
    /// caches if the mode changed so the next [`Clipmap::update`] repopulates
    /// every band cleanly.
    pub fn set_layered_splat(&mut self, enabled: bool) {
        if self.layered_splat == enabled {
            return;
        }
        self.layered_splat = enabled;
        if enabled {
            for lv in &mut self.levels {
                lv.ensure_layered_buffers();
            }
        }
        self.invalidate();
    }

    #[inline(never)]
    fn update_layered_range_dyn(
        &mut self,
        cam_x: f64,
        cam_z: f64,
        hf: &dyn Heightfield,
        start_level: usize,
        end_level: usize,
    ) -> bool {
        self.set_layered_splat(true);
        let cfg = self.config;
        let end = end_level.min(self.levels.len());
        let start = start_level.min(end);
        let mut dirty = false;
        #[cfg(not(target_arch = "wasm32"))]
        SrgbThresholds::with_cached(|srgb_lut| {
            let mut packer = LayeredSlotPacker::new(srgb_lut);
            for level in &mut self.levels[start..end] {
                level.ensure_layered_buffers();
                if level.update_with(cam_x, cam_z, &cfg, |lv, slot, wx, wz| {
                    lv.fill_slot_layered(slot, wx, wz, &cfg, hf, &mut packer);
                }) {
                    dirty = true;
                }
            }
        });
        #[cfg(target_arch = "wasm32")]
        for level in &mut self.levels[start..end] {
            level.ensure_layered_buffers();
            if level.update_with(cam_x, cam_z, &cfg, |lv, slot, wx, wz| {
                lv.fill_slot_layered(slot, wx, wz, &cfg, hf);
            }) {
                dirty = true;
            }
        }
        if self.finish_update(dirty, 4) {
            self.repack_layered_bands();
            true
        } else {
            false
        }
    }

    /// Re-centers all clipmap rings around `(cam_x, cam_z)`, incrementally
    /// updating toroidal height, 8-layer splat weights, and far-colour/roughness
    /// bands (Bands 0–3 of the GPU atlas). Returns `true` if the atlas changed.
    pub fn update_layered(&mut self, cam_x: f64, cam_z: f64, hf: &impl Heightfield) -> bool {
        let active = self.active_levels.min(self.levels.len());
        self.update_layered_range_dyn(cam_x, cam_z, hf, 0, active)
    }

    /// Updates only clipmap rings in `start_level..end_level` around
    /// `(cam_x, cam_z)` for time-sliced streaming load, repacking the atlas
    /// if any ring in the range changed.
    pub fn update_layered_range(
        &mut self,
        cam_x: f64,
        cam_z: f64,
        hf: &impl Heightfield,
        start_level: usize,
        end_level: usize,
    ) -> bool {
        self.update_layered_range_dyn(cam_x, cam_z, hf, start_level, end_level)
    }

    /// Re-evaluates only the cached layered texels whose finite-difference
    /// sample footprint overlaps the world rectangle `[min_x, max_x] × [min_z, max_z]`,
    /// repacking the GPU atlas and bumping [`Self::version`] only if at least
    /// one slot was updated.
    ///
    /// Falls back to a full [`Self::update_layered`] around `(0.0, 0.0)` if
    /// layered splatting is not yet active or any active level is uninitialised.
    pub fn update_layered_region(
        &mut self,
        min_x: f64,
        min_z: f64,
        max_x: f64,
        max_z: f64,
        hf: &impl Heightfield,
    ) -> bool {
        if !(min_x <= max_x && min_z <= max_z) {
            return false;
        }
        let active = self.active_levels.min(self.levels.len());
        if !self.layered_splat || self.levels[..active].iter().any(|lv| !lv.initialized) {
            return self.update_layered(0.0, 0.0, hf);
        }
        let cfg = self.config;
        let mut dirty = false;
        for lv in &mut self.levels[..active] {
            if lv.update_layered_region_slots(min_x, min_z, max_x, max_z, &cfg, hf) > 0 {
                dirty = true;
            }
        }
        if self.finish_update(dirty, 4) {
            self.repack_layered_bands();
            true
        } else {
            false
        }
    }

    #[inline(never)]
    fn update_layered_weights_region_dyn(
        &mut self,
        min_x: f64,
        min_z: f64,
        max_x: f64,
        max_z: f64,
        eval: &mut dyn FnMut(usize, usize, f64, f64) -> Option<GroundLayerWeights>,
    ) -> bool {
        if !(min_x <= max_x && min_z <= max_z) {
            return false;
        }
        let active = self.active_levels.min(self.levels.len());
        if !self.layered_splat || self.levels[..active].iter().any(|lv| !lv.initialized) {
            return false;
        }
        let tile = self.config.tile_size();
        let plane = tile * tile;
        let width = self.levels.len() * tile;
        if self.atlas_rgba.len() < width * tile * 4 {
            return false;
        }
        let t = tile as i64;
        let mut changed = false;

        for (l, lv) in self.levels[..active].iter_mut().enumerate() {
            if lv.layered_rgba.len() < plane * 3 {
                continue;
            }
            let Some((gx_lo, gx_hi, gz_lo, gz_hi)) =
                lv.region_grid_bounds(min_x, min_z, max_x, max_z)
            else {
                lv.last_updated_texels = 0;
                continue;
            };
            let s = lv.spacing;
            let x_off = l * tile;
            let mut updated = 0usize;
            for gz in gz_lo..=gz_hi {
                let tz = gz.rem_euclid(t) as usize;
                let wz = gz as f64 * s;
                let row = tz * tile;
                for gx in gx_lo..=gx_hi {
                    let tx = gx.rem_euclid(t) as usize;
                    let slot = row + tx;
                    let Some(gl) = eval(l, slot, gx as f64 * s, wz) else {
                        continue;
                    };
                    if lv.write_layered_weights_slot(
                        slot,
                        tx,
                        tz,
                        x_off,
                        width,
                        tile,
                        gl,
                        &mut self.atlas_rgba,
                    ) {
                        updated += 1;
                        changed = true;
                    }
                }
            }
            lv.last_updated_texels = updated;
        }

        if changed {
            self.version = self.version.wrapping_add(1);
        }
        changed
    }

    /// Re-evaluates only the layered surface, splat-weight, and far-colour bands
    /// (preserving cached 16-bit heights) for every cached texel overlapping
    /// `[min_x, max_x] × [min_z, max_z]`.
    ///
    /// For each overlapping slot in level `level`, calls `eval(level, slot, wx, wz)`.
    /// Returning `None` leaves the slot untouched; returning `Some(gl)` packs
    /// the weights and updates the toroidal cache and `atlas_rgba` in place
    /// only when at least one packed word differs from the cached value.
    ///
    /// Bumps [`Self::version`] and returns `true` only if at least one atlas
    /// word changed. Returns `false` if layered splatting is inactive, the
    /// rectangle is inverted, or any active level is uninitialized.
    pub fn update_layered_weights_region(
        &mut self,
        min_x: f64,
        min_z: f64,
        max_x: f64,
        max_z: f64,
        mut eval: impl FnMut(usize, usize, f64, f64) -> Option<GroundLayerWeights>,
    ) -> bool {
        self.update_layered_weights_region_dyn(min_x, min_z, max_x, max_z, &mut eval)
    }

    fn repack_layered_bands(&mut self) {
        let tile = self.config.tile_size();
        let plane = tile * tile;
        let width = self.levels.len() * tile;
        for (l, lv) in self.levels.iter().enumerate() {
            if lv.layered_rgba.len() < plane * 3 {
                continue;
            }
            let x_off = l * tile;
            for tz in 0..tile {
                let src = tz * tile;
                let row1 = (tile + tz) * width + x_off;
                let row2 = (2 * tile + tz) * width + x_off;
                let row3 = (3 * tile + tz) * width + x_off;
                for tx in 0..tile {
                    self.atlas_rgba[row1 + tx] = lv.layered_rgba[src + tx];
                    self.atlas_rgba[row2 + tx] = lv.layered_rgba[plane + src + tx];
                    self.atlas_rgba[row3 + tx] = lv.layered_rgba[2 * plane + src + tx];
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;
    use crate::clipmap::ProceduralTerrain;
    use crate::ground_layers::{eval_ground_layers, GroundFieldSample};
    use crate::terrain_material::{
        dominant_splat_layer, TERRAIN_LAYER_GRASS, TERRAIN_LAYER_ROCK, TERRAIN_LAYER_SNOW,
        TERRAIN_LAYER_WET_SOIL,
    };

    struct ZonedField;

    impl Heightfield for ZonedField {
        fn height_at(&self, x: f64, z: f64) -> f64 {
            if x > 40.0 {
                260.0
            } else if z > 40.0 {
                20.0 + (z - 40.0) * 1.6
            } else {
                35.0
            }
        }

        fn terrain_sample_at(&self, x: f64, z: f64, _spacing: f64) -> Option<TerrainCellSample> {
            if x > 40.0 {
                Some(TerrainCellSample {
                    elevation: 260.0,
                    slope: 0.08,
                    moisture: 0.45,
                    snow: 0.95,
                    ..TerrainCellSample::default()
                })
            } else if z > 40.0 {
                Some(TerrainCellSample {
                    elevation: 90.0,
                    slope: 0.85,
                    moisture: 0.25,
                    ..TerrainCellSample::default()
                })
            } else if x < -40.0 {
                Some(TerrainCellSample {
                    elevation: 25.0,
                    slope: 0.04,
                    moisture: 0.95,
                    ..TerrainCellSample::default()
                })
            } else {
                Some(TerrainCellSample {
                    elevation: 45.0,
                    slope: 0.06,
                    moisture: 0.48,
                    ..TerrainCellSample::default()
                })
            }
        }
    }

    /// `Clipmap::update_layered` streams 4 toroidal bands (height, splat A,
    /// splat B, far colour/roughness), updates incrementally as the camera
    /// moves, preserves zero border cracks, and populates zone-accurate splats.
    #[test]
    fn clipmap_layered_streams_four_bands_incrementally_without_cracks() {
        let cfg = ClipmapConfig {
            grid_size: 16,
            levels: 4,
            base_spacing: 2.0,
            min_height: -10.0,
            max_height: 300.0,
        };
        let mut cm = Clipmap::new(cfg);
        assert_eq!(cm.atlas_size(), (4 * 20, 20));
        assert_eq!(cm.levels[0].cached_splat_words(0, 0), (0, 0));
        assert_eq!(cm.levels[0].cached_far_word(0, 0), 0);

        assert!(cm.update_layered(0.0, 0.0, &ZonedField));
        assert!(cm.layered_splat);
        assert_eq!(cm.atlas_size(), (4 * 20, 80));
        assert_eq!(cm.atlas_words().len(), 4 * 20 * 80);
        assert!(cm.max_ring_border_gap() <= 1e-6);

        let full_texels = cm.levels[0].last_updated_texels;
        assert_eq!(full_texels, 20 * 20);

        // Moving 1 snapped ring step updates only the newly entered strip, not the whole tile.
        assert!(cm.update_layered(4.5, 0.0, &ZonedField));
        let strip_texels = cm.levels[0].last_updated_texels;
        assert!(strip_texels > 0 && strip_texels < full_texels);
        assert!(cm.max_ring_border_gap() <= 1e-6);

        // Staying within the same snapped cell does zero work.
        assert!(!cm.update_layered(5.0, 0.2, &ZonedField));

        // Verify cached splat layers match our physical zones across levels.
        let lv = &cm.levels[2];
        let step = lv.spacing;
        let check_zone = |wx: f64, wz: f64, expected: usize| {
            let gx = (wx / step) as i64;
            let gz = (wz / step) as i64;
            let (sa, sb) = lv.cached_splat_words(gx, gz);
            assert_eq!(dominant_splat_layer(sa, sb), expected);
            assert_ne!(lv.cached_far_word(gx, gz), 0);
        };
        check_zone(0.0, 0.0, TERRAIN_LAYER_GRASS);
        check_zone(64.0, 0.0, TERRAIN_LAYER_SNOW);
        check_zone(0.0, 64.0, TERRAIN_LAYER_ROCK);
        check_zone(-64.0, 0.0, TERRAIN_LAYER_WET_SOIL);

        // Also verifies fallback when a heightfield omits `terrain_sample_at`.
        let mut fallback = Clipmap::new(cfg);
        assert!(fallback.update_layered(0.0, 0.0, &ProceduralTerrain::default()));
        assert_ne!(fallback.levels[0].cached_far_word(0, 0), 0);
        fallback.set_layered_splat(false);
        assert!(!fallback.layered_splat);
    }

    /// `Clipmap::update_layered_region` matches a full `invalidate` +
    /// `update_layered` rebuild bit-for-bit after a localized height change
    /// while updating strictly fewer texels, ignoring inverted boxes, and
    /// falling back to a full update on an uninitialized clipmap.
    #[test]
    fn clipmap_update_layered_region_matches_full_rebuild_and_skips_clean_slots() {
        struct BumpField {
            bump_h: f64,
        }
        impl Heightfield for BumpField {
            fn height_at(&self, x: f64, z: f64) -> f64 {
                let in_box = (-3.0..=3.0).contains(&x) && (-2.0..=2.0).contains(&z);
                if in_box {
                    40.0 + self.bump_h
                } else {
                    40.0
                }
            }
        }

        let cfg = ClipmapConfig {
            grid_size: 16,
            levels: 4,
            base_spacing: 2.0,
            min_height: -10.0,
            max_height: 300.0,
        };

        // Uninitialized clipmap falls back to full layered populate.
        let mut uninit = Clipmap::new(cfg);
        assert!(uninit.update_layered_region(-3.0, -2.0, 3.0, 2.0, &BumpField { bump_h: 0.0 }));
        assert!(uninit.layered_splat);

        // Inverted box is a no-op and does not bump version.
        let v_before = uninit.version;
        assert!(!uninit.update_layered_region(3.0, -2.0, -3.0, 2.0, &BumpField { bump_h: 5.0 }));
        assert_eq!(uninit.version, v_before);

        // Apply a localized bump incrementally vs full rebuild and assert bit-exact atlas.
        let updated_hf = BumpField { bump_h: 18.0 };
        let mut inc = Clipmap::new(cfg);
        assert!(inc.update_layered(0.0, 0.0, &BumpField { bump_h: 0.0 }));
        let full_texels = inc.levels[0].last_updated_texels;
        assert!(inc.update_layered_region(-3.0, -2.0, 3.0, 2.0, &updated_hf));
        assert!(
            inc.levels[0].last_updated_texels > 0
                && inc.levels[0].last_updated_texels < full_texels,
            "expected partial update on level 0, got {} of {}",
            inc.levels[0].last_updated_texels,
            full_texels
        );

        let mut full = Clipmap::new(cfg);
        assert!(full.update_layered(0.0, 0.0, &updated_hf));
        assert_eq!(inc.atlas_words(), full.atlas_words());
    }

    /// `Clipmap::update_layered_weights_region` updates splat/far/overlay bands
    /// in place without altering cached heights, bumps `version` only when a
    /// packed atlas word changes, matches `update_layered_region` bit-for-bit,
    /// and returns `false` on uninitialized or inverted inputs.
    #[test]
    fn clipmap_update_layered_weights_region_updates_bands_without_touching_heights() {
        struct WetRegionField {
            wet: bool,
        }
        impl Heightfield for WetRegionField {
            fn height_at(&self, x: f64, z: f64) -> f64 {
                45.0 + 0.05 * x + 0.03 * z
            }

            fn ground_layers_at(
                &self,
                x: f64,
                z: f64,
                _spacing: f64,
            ) -> Option<GroundLayerWeights> {
                let in_box = (-3.0..=3.0).contains(&x) && (-2.0..=2.0).contains(&z);
                if self.wet && in_box {
                    Some(eval_ground_layers(&GroundFieldSample {
                        elevation: 45.0,
                        slope: 0.08,
                        moisture: 0.92,
                        wetness: 0.95,
                        flow: 0.85,
                        sediment: 0.88,
                        ..GroundFieldSample::default()
                    }))
                } else {
                    Some(eval_ground_layers(&GroundFieldSample {
                        elevation: 45.0,
                        slope: 0.08,
                        moisture: 0.42,
                        wetness: 0.0,
                        flow: 0.0,
                        sediment: 0.28,
                        ..GroundFieldSample::default()
                    }))
                }
            }
        }

        let cfg = ClipmapConfig {
            grid_size: 16,
            levels: 4,
            base_spacing: 2.0,
            min_height: -10.0,
            max_height: 300.0,
        };

        // Uninitialized clipmap is a safe no-op.
        let mut uninit = Clipmap::new(cfg);
        assert!(!uninit.update_layered_weights_region(-2.0, -2.0, 2.0, 2.0, |_, _, _, _| None));

        let dry = WetRegionField { wet: false };
        let wet = WetRegionField { wet: true };
        let mut inc = Clipmap::new(cfg);
        assert!(inc.update_layered(0.0, 0.0, &dry));
        let heights_before: Vec<Vec<u16>> =
            inc.levels.iter().map(|lv| lv.heights_u16.clone()).collect();
        let v0 = inc.version;

        // Inverted box or `None`-returning callback leaves version and atlas unchanged.
        assert!(
            !inc.update_layered_weights_region(3.0, -2.0, -3.0, 2.0, |_, _, wx, wz| {
                wet.ground_layers_at(wx, wz, 2.0)
            })
        );
        assert!(!inc.update_layered_weights_region(-3.0, -2.0, 3.0, 2.0, |_, _, _, _| None));
        assert!(
            !inc.update_layered_weights_region(-3.0, -2.0, 3.0, 2.0, |_, _, wx, wz| {
                dry.ground_layers_at(wx, wz, 2.0)
            })
        );
        assert_eq!(inc.version, v0);

        // Applying wet weights updates atlas words in place, bumps version once, and preserves heights.
        assert!(
            inc.update_layered_weights_region(-3.0, -2.0, 3.0, 2.0, |_, _, wx, wz| {
                wet.ground_layers_at(wx, wz, 2.0)
            })
        );
        assert_eq!(inc.version, v0 + 1);
        for (lv, prev_h) in inc.levels.iter().zip(heights_before.iter()) {
            assert_eq!(&lv.heights_u16, prev_h);
        }

        // Re-applying identical wet weights is a no-op with zero version bump.
        assert!(
            !inc.update_layered_weights_region(-3.0, -2.0, 3.0, 2.0, |_, _, wx, wz| {
                wet.ground_layers_at(wx, wz, 2.0)
            })
        );
        assert_eq!(inc.version, v0 + 1);

        // Matches a full layered rebuild bit-for-bit across all 4 bands.
        let mut full = Clipmap::new(cfg);
        assert!(full.update_layered(0.0, 0.0, &wet));
        assert_eq!(inc.atlas_words(), full.atlas_words());
    }
}
