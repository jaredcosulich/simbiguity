//! Layered 8-material splat and far-colour toroidal streaming extensions for
//! [`Clipmap`] and [`ClipmapLevel`]. Kept separate from height-only
//! [`Clipmap::update`] so height-only WASM builds (such as `simbiguity-terrain-wasm`)
//! dead-code-strip splat baking cleanly under LTO.

use simbiguity_math::{float, Vec3};

use crate::clipmap::{Clipmap, ClipmapConfig, ClipmapLevel, Heightfield};
use crate::terrain_material::{
    compute_terrain_splat_weights, pack_far_ground_rgba, pack_far_rgba, pack_splat_rgba,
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

    pub(crate) fn fill_slot_layered(
        &mut self,
        slot: usize,
        wx: f64,
        wz: f64,
        config: &ClipmapConfig,
        hf: &dyn Heightfield,
    ) {
        let h = hf.height_at(wx, wz);
        self.heights_u16[slot] = config.encode_height_u16(h);
        let (b0, b1, w, far_rgba) = if let Some(gl) = hf.ground_layers_at(wx, wz, self.spacing) {
            (
                gl.overlay_surface.0,
                gl.overlay_surface.1,
                gl.splat,
                pack_far_rgba(gl.far_color, gl.far_roughness),
            )
        } else {
            let (w_code, l_code) = hf.surface_at(wx, wz);
            let sample = hf
                .terrain_sample_at(wx, wz, self.spacing)
                .unwrap_or_else(|| {
                    default_terrain_sample(hf, wx, wz, self.spacing, h, w_code, l_code)
                });
            (
                w_code,
                l_code,
                compute_terrain_splat_weights(&sample),
                pack_far_ground_rgba(&sample),
            )
        };
        let plane = self.tile_size * self.tile_size;
        self.attrs_u16[slot] = u16::from(b0) | (u16::from(b1) << 8);
        self.layered_rgba[slot] = pack_splat_rgba([w[0], w[1], w[2], w[3]]);
        self.layered_rgba[plane + slot] = pack_splat_rgba([w[4], w[5], w[6], w[7]]);
        self.layered_rgba[2 * plane + slot] = far_rgba;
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
        let s = self.spacing;
        let t = self.tile_size as i64;
        let gx_lo = (float::floor(min_x / s) as i64 - 1).max(self.cache_min_gx);
        let gx_hi = (float::floor(max_x / s) as i64 + 2).min(self.cache_min_gx + t - 1);
        let gz_lo = (float::floor(min_z / s) as i64 - 1).max(self.cache_min_gz);
        let gz_hi = (float::floor(max_z / s) as i64 + 2).min(self.cache_min_gz + t - 1);
        if gx_lo > gx_hi || gz_lo > gz_hi {
            self.last_updated_texels = 0;
            return 0;
        }
        let mut count = 0usize;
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
        let mut dirty = false;
        let cfg = self.config;
        let end = end_level.min(self.levels.len());
        let start = start_level.min(end);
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
    use super::*;
    use crate::clipmap::ProceduralTerrain;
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
}
