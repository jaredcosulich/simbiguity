//! Cached per-texel and per-grass-tile steady wind terms and in-place terrain
//! gust texture baking for `simbiguity-wind-wasm`.

use std::vec;
use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_math::float::sqrt;
use simbiguity_math::{Vec2, Vec3};
use simbiguity_plants::GrassConfig;
use simbiguity_render::{Scene, TextureId};
use simbiguity_wind::{CachedWindSample, WindField};

use crate::geometry::WIND_TEX_SIZE;
use crate::presets::{
    render_xz_to_world, PresetTerrain, SceneKind, CELL_SIZE_M, GRID_N, WORLD_SPAN_M,
};

const TEX_N: usize = WIND_TEX_SIZE as usize;

/// Fixed meadow grass oscillator grid width/height (`20 × 20`).
pub(crate) const GRASS_GRID_N: usize = 20;

/// Fixed-position wind sample cache for the terrain gust texture (`48 × 48`)
/// and meadow grass grid (`20 × 20`), refreshed only when wind speed, wind
/// direction, or surface roughness changes.
pub(crate) struct WindSampleCache {
    texel_wind: Vec<CachedWindSample>,
    texel_rgb: Vec<f64>,
    texel_coords: [f64; TEX_N],
    texel_vel_scratch: Vec<Vec2>,
    texel_gust_scratch: Vec<f64>,
    grass_wind: Vec<CachedWindSample>,
    grass_vel_scratch: Vec<Vec2>,
    grass_xs: [f64; GRASS_GRID_N],
    grass_zs: [f64; GRASS_GRID_N],
    grass_cols: usize,
    grass_rows: usize,
}

impl WindSampleCache {
    /// Builds the per-texel and per-grass-tile steady caches for `wf` and
    /// `terrain`.
    pub(crate) fn new(wf: &WindField, terrain: &PresetTerrain, grass_cfg: GrassConfig) -> Self {
        let texel_count = TEX_N * TEX_N;
        let grass_count = grass_cfg.cols * grass_cfg.rows;
        let mut texel_coords = [0.0; TEX_N];
        for (i, coord) in texel_coords.iter_mut().enumerate() {
            *coord = ((i as f64 + 0.5) / TEX_N as f64) * WORLD_SPAN_M;
        }
        let mut cache = Self {
            texel_wind: Vec::with_capacity(texel_count),
            texel_rgb: Vec::with_capacity(texel_count * 3),
            texel_coords,
            texel_vel_scratch: vec![Vec2::ZERO; texel_count],
            texel_gust_scratch: vec![0.0; texel_count],
            grass_wind: Vec::with_capacity(grass_count),
            grass_vel_scratch: vec![Vec2::ZERO; grass_count],
            grass_xs: [0.0; GRASS_GRID_N],
            grass_zs: [0.0; GRASS_GRID_N],
            grass_cols: grass_cfg.cols.min(GRASS_GRID_N),
            grass_rows: grass_cfg.rows.min(GRASS_GRID_N),
        };
        cache.refresh(wf, terrain, grass_cfg);
        cache
    }

    /// Recomputes all cached steady terms in place, reusing existing vector
    /// storage.
    pub(crate) fn refresh(
        &mut self,
        wf: &WindField,
        terrain: &PresetTerrain,
        grass_cfg: GrassConfig,
    ) {
        self.refresh_texels(wf, terrain);
        self.refresh_grass_tiles(wf, grass_cfg);
    }

    /// Rebuilds the `WIND_TEX_SIZE × WIND_TEX_SIZE` terrain texel cache in place.
    fn refresh_texels(&mut self, wf: &WindField, terrain: &PresetTerrain) {
        self.texel_wind.clear();
        self.texel_rgb.clear();
        for &wz in &self.texel_coords {
            let iz = ((wz / CELL_SIZE_M) as usize).min(GRID_N - 1);
            for &wx in &self.texel_coords {
                let ix = ((wx / CELL_SIZE_M) as usize).min(GRID_N - 1);
                let h = wf.terrain_height_at(wx, wz);
                let forest = terrain.is_forest[iz * GRID_N + ix];
                let pos = Vec3::new(wx, h + 10.0, wz);
                self.texel_wind.push(wf.cache_wind_sample(pos));
                let rgb = base_biome_rgb(h, forest);
                self.texel_rgb.extend_from_slice(&rgb);
            }
        }
    }

    /// Rebuilds the `cols × rows` meadow grass tile cache in place.
    fn refresh_grass_tiles(&mut self, wf: &WindField, grass_cfg: GrassConfig) {
        self.grass_wind.clear();
        let cols = grass_cfg.cols.min(GRASS_GRID_N);
        let rows = grass_cfg.rows.min(GRASS_GRID_N);
        self.grass_cols = cols;
        self.grass_rows = rows;
        let dx = grass_cfg.span_xz.x / grass_cfg.cols as f64;
        let dz = grass_cfg.span_xz.y / grass_cfg.rows as f64;
        for (c, slot) in self.grass_xs.iter_mut().take(cols).enumerate() {
            let rx = grass_cfg.origin_xz.x + (c as f64 + 0.5) * dx;
            *slot = render_xz_to_world(rx, 0.0).0;
        }
        for (r, slot) in self.grass_zs.iter_mut().take(rows).enumerate() {
            let rz = grass_cfg.origin_xz.y + (r as f64 + 0.5) * dz;
            *slot = render_xz_to_world(0.0, rz).1;
        }
        for r in 0..rows {
            let wz = self.grass_zs[r];
            for c in 0..cols {
                let wx = self.grass_xs[c];
                let ground = wf.terrain_height_at(wx, wz);
                let pos = Vec3::new(wx, ground + 2.0, wz);
                self.grass_wind.push(wf.cache_wind_sample(pos));
            }
        }
    }

    /// Evaluates horizontal wind `(vx, vz)` for every cached grass tile into
    /// the reusable scratch buffer and returns the slice.
    pub(crate) fn sample_grass_velocities(&mut self, wf: &WindField) -> &[Vec2] {
        let cols = self.grass_cols;
        let rows = self.grass_rows;
        let count = cols * rows;
        wf.sample_cached_horiz_grid(
            &self.grass_wind,
            &self.grass_xs[..cols],
            &self.grass_zs[..rows],
            &mut self.grass_vel_scratch[..count],
        );
        &self.grass_vel_scratch[..count]
    }

    /// Cached per-texel steady wind samples in row-major order.
    #[cfg(test)]
    #[inline]
    pub(crate) fn texel_wind(&self) -> &[CachedWindSample] {
        &self.texel_wind
    }

    /// Cached per-grass-tile wind samples in row-major `(row, col)` order.
    #[cfg(test)]
    #[inline]
    pub(crate) fn grass_tiles(&self) -> &[CachedWindSample] {
        &self.grass_wind
    }
}

/// Computes the base sRGB biome colour for a terrain texel at elevation `h`
/// (m) and forest cover flag `forest`.
#[inline]
fn base_biome_rgb(h: f64, forest: bool) -> [f64; 3] {
    if forest {
        [0.14, 0.26, 0.13]
    } else if h > 30.0 {
        let rock = ((h - 30.0) / 24.0).clamp(0.0, 1.0);
        [0.26 + 0.22 * rock, 0.41 + 0.06 * rock, 0.18 + 0.22 * rock]
    } else {
        let hill_tint = (h / 30.0).clamp(0.0, 1.0);
        [
            0.22 + 0.06 * hill_tint,
            0.46 - 0.05 * hill_tint,
            0.16 + 0.04 * hill_tint,
        ]
    }
}

/// Bakes the dynamic terrain albedo texture in place using batch-sampled
/// cached wind/gust grids and precomputed base biome colours, allocating nothing.
pub(crate) fn bake_terrain_texture_cached(
    scene: &mut Scene,
    tex_id: TextureId,
    wf: &WindField,
    cache: &mut WindSampleCache,
    kind: SceneKind,
) {
    let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) else {
        return;
    };
    let count = TEX_N * TEX_N;
    let expected = count * 4;
    if tex.pixels.len() != expected {
        tex.pixels.resize(expected, 0);
    }

    let pixels = &mut tex.pixels;
    let rgb = &cache.texel_rgb;
    let is_ridge = kind == SceneKind::WindOverRidge;
    if is_ridge {
        wf.sample_cached_horiz_grid(
            &cache.texel_wind,
            &cache.texel_coords,
            &cache.texel_coords,
            &mut cache.texel_vel_scratch,
        );
    } else {
        wf.sample_gust_grid(
            &cache.texel_coords,
            &cache.texel_coords,
            &mut cache.texel_gust_scratch,
        );
    }
    let mean_ref = wf.state().mean_speed_m_s.max(1.0);
    let (gust_scale, r_scale, g_scale, b_scale) = match kind {
        SceneKind::GustyAfternoon => (0.42, 0.65, 0.85, 0.35),
        SceneKind::ForestEdge => (0.22, 0.45, 0.55, 0.20),
        SceneKind::CalmMorning | SceneKind::WindOverRidge => (0.14, 0.40, 0.50, 0.25),
    };

    for idx in 0..count {
        let c = idx * 3;
        let (mut r, mut g, mut b) = (rgb[c], rgb[c + 1], rgb[c + 2]);
        if is_ridge {
            let vel = cache.texel_vel_scratch[idx];
            let speed = sqrt(vel.x * vel.x + vel.y * vel.y);
            let speed_ratio = (speed / mean_ref).clamp(0.0, 2.0);
            let boost = ((speed_ratio - 1.0) * 0.55).clamp(-0.25, 0.35);
            if boost > 0.0 {
                r += boost * 0.70;
                g += boost * 0.40;
                b -= boost * 0.12;
            } else {
                r += boost * 0.35;
                g += boost * 0.15;
                b -= boost * 0.45;
            }
        } else {
            let g_shift = (cache.texel_gust_scratch[idx] - 0.5) * gust_scale;
            r += g_shift * r_scale;
            g += g_shift * g_scale;
            b += g_shift * b_scale;
        }
        let out = idx * 4;
        pixels[out] = (r.clamp(0.0, 1.0) * 255.0) as u8;
        pixels[out + 1] = (g.clamp(0.0, 1.0) * 255.0) as u8;
        pixels[out + 2] = (b.clamp(0.0, 1.0) * 255.0) as u8;
        pixels[out + 3] = 255;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::create_terrain_texture;
    use crate::presets::{build_preset_terrain, build_wind_field, METRES_PER_UNIT};
    use simbiguity_core::Seconds;
    use simbiguity_math::Vec2;

    fn test_grass_cfg() -> GrassConfig {
        let render_span = WORLD_SPAN_M / METRES_PER_UNIT;
        let half_r = render_span * 0.5;
        GrassConfig {
            cols: 20,
            rows: 20,
            origin_xz: Vec2::new(-half_r + 2.0, -half_r + 2.0),
            span_xz: Vec2::new(render_span - 4.0, render_span - 4.0),
            blade_frequency_hz: 2.2,
            damping_ratio: 0.36,
            drag_sensitivity: 0.016,
        }
    }

    fn reference_bake_pixels(wf: &WindField, terrain: &PresetTerrain, kind: SceneKind) -> Vec<u8> {
        let n = WIND_TEX_SIZE;
        let mut pixels = std::vec![0u8; (n * n * 4) as usize];
        let mean_ref = wf.state().mean_speed_m_s.max(1.0);
        for py in 0..n {
            let v = (py as f64 + 0.5) / f64::from(n);
            let wz = v * WORLD_SPAN_M;
            let iz = ((wz / CELL_SIZE_M) as usize).min(GRID_N - 1);
            for px_i in 0..n {
                let u = (px_i as f64 + 0.5) / f64::from(n);
                let wx = u * WORLD_SPAN_M;
                let ix = ((wx / CELL_SIZE_M) as usize).min(GRID_N - 1);
                let h = wf.terrain_height_at(wx, wz);
                let forest = terrain.is_forest[iz * GRID_N + ix];
                let vel = wf.wind_at(Vec3::new(wx, h + 10.0, wz));
                let speed = sqrt(vel.x * vel.x + vel.z * vel.z);
                let gust = wf.gust_envelope_at(Vec3::new(wx, h + 10.0, wz));
                let [mut r, mut g, mut b] = base_biome_rgb(h, forest);
                match kind {
                    SceneKind::WindOverRidge => {
                        let speed_ratio = (speed / mean_ref).clamp(0.0, 2.0);
                        let boost = ((speed_ratio - 1.0) * 0.55).clamp(-0.25, 0.35);
                        if boost > 0.0 {
                            r += boost * 0.70;
                            g += boost * 0.40;
                            b -= boost * 0.12;
                        } else {
                            r += boost * 0.35;
                            g += boost * 0.15;
                            b -= boost * 0.45;
                        }
                    }
                    SceneKind::GustyAfternoon => {
                        let g_shift = (gust - 0.5) * 0.42;
                        r += g_shift * 0.65;
                        g += g_shift * 0.85;
                        b += g_shift * 0.35;
                    }
                    SceneKind::ForestEdge => {
                        let g_shift = (gust - 0.5) * 0.22;
                        r += g_shift * 0.45;
                        g += g_shift * 0.55;
                        b += g_shift * 0.20;
                    }
                    SceneKind::CalmMorning => {
                        let g_shift = (gust - 0.5) * 0.14;
                        r += g_shift * 0.40;
                        g += g_shift * 0.50;
                        b += g_shift * 0.25;
                    }
                }
                let idx = ((py * n + px_i) * 4) as usize;
                pixels[idx] = (r.clamp(0.0, 1.0) * 255.0) as u8;
                pixels[idx + 1] = (g.clamp(0.0, 1.0) * 255.0) as u8;
                pixels[idx + 2] = (b.clamp(0.0, 1.0) * 255.0) as u8;
                pixels[idx + 3] = 255;
            }
        }
        pixels
    }

    /// Verifies `bake_terrain_texture_cached` produces byte-identical RGBA8
    /// pixels to uncached baking across all four presets and multiple time
    /// steps, and ignores out-of-range texture IDs safely.
    #[test]
    fn bake_terrain_texture_cached_matches_uncached_across_all_presets() {
        let grass_cfg = test_grass_cfg();
        for kind in [
            SceneKind::CalmMorning,
            SceneKind::GustyAfternoon,
            SceneKind::WindOverRidge,
            SceneKind::ForestEdge,
        ] {
            let terrain = build_preset_terrain(kind, kind.default_roughness_m());
            let mut wf = build_wind_field(
                kind,
                &terrain,
                kind.default_speed_m_s(),
                kind.default_from_deg(),
            )
            .expect("field");
            let mut scene = Scene::new();
            let tex_id = create_terrain_texture(&mut scene);
            let mut cache = WindSampleCache::new(&wf, &terrain, grass_cfg);

            for step in 0..3 {
                if step > 0 {
                    wf.step(Seconds(0.2));
                }
                bake_terrain_texture_cached(&mut scene, tex_id, &wf, &mut cache, kind);
                let expected = reference_bake_pixels(&wf, &terrain, kind);
                assert_eq!(
                    scene.textures[tex_id.0 as usize].pixels, expected,
                    "cached bake mismatch on {kind:?} step {step}"
                );
            }

            // Invalid TextureId is a safe no-op.
            bake_terrain_texture_cached(&mut scene, TextureId(999), &wf, &mut cache, kind);
        }
    }

    /// Verifies `WindSampleCache::refresh` reuses existing vector allocations
    /// and updates cached velocities when wind speed changes.
    #[test]
    fn wind_sample_cache_refresh_reuses_capacity_and_updates_values() {
        let grass_cfg = test_grass_cfg();
        let terrain = build_preset_terrain(SceneKind::WindOverRidge, 0.03);
        let mut wf =
            build_wind_field(SceneKind::WindOverRidge, &terrain, 11.0, 270.0).expect("ridge field");
        let mut cache = WindSampleCache::new(&wf, &terrain, grass_cfg);
        assert_eq!(
            cache.texel_wind().len(),
            (WIND_TEX_SIZE * WIND_TEX_SIZE) as usize
        );
        assert_eq!(cache.grass_tiles().len(), 400);

        let tex_ptr = cache.texel_wind().as_ptr();
        let grass_ptr = cache.grass_tiles().as_ptr();
        let old_vel = cache.texel_wind()[0].base_velocity;

        wf.set_mean_wind(20.0, 210.0, 10.0).expect("new wind");
        cache.refresh(&wf, &terrain, grass_cfg);
        assert_eq!(cache.texel_wind().as_ptr(), tex_ptr);
        assert_eq!(cache.grass_tiles().as_ptr(), grass_ptr);
        assert_ne!(cache.texel_wind()[0].base_velocity, old_vel);
    }

    /// Verifies `base_biome_rgb` returns distinct colours for forest, rocky
    /// crest (> 30 m), and valley meadow elevations.
    #[test]
    fn base_biome_rgb_covers_forest_rock_and_meadow() {
        let forest = base_biome_rgb(10.0, true);
        let meadow = base_biome_rgb(10.0, false);
        let rock = base_biome_rgb(48.0, false);
        assert_eq!(forest, [0.14, 0.26, 0.13]);
        assert!(meadow[1] > meadow[0]);
        assert!(rock[0] > meadow[0] && rock[2] > meadow[2]);
    }
}
