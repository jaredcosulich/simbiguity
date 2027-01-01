//! Layered clipmap [`Heightfield`] adapter for the 3D aeolian dunes showcase.

use core::cell::{Cell, RefCell};
use std::vec::Vec;

use simbiguity_aeolian::DuneField;
use simbiguity_math::float::{clamp_f64, cos, sin, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::{eval_ground_layers, GroundFieldSample, GroundLayerWeights, Heightfield};

use crate::presets::{MaterialKind, GRID_N, METRES_PER_UNIT, VERTICAL_EXAGGERATION, WORLD_SPAN_M};

const HEIGHT_CACHE_SIZE: usize = 512;
const HEIGHT_CACHE_MASK: usize = HEIGHT_CACHE_SIZE - 1;

#[inline(always)]
fn height_cache_slot(kx: u64, kz: u64) -> usize {
    ((kx.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ kz.wrapping_mul(0xBF58_476D_1CE4_E5B9)) >> 55)
        as usize
        & HEIGHT_CACHE_MASK
}

/// [`Heightfield`] adapter mapping `DuneField` loose sand/snow and bedrock into
/// centered render space, with a precomputed saturated-sand splat weight and
/// direct-mapped native height cache.
pub(crate) struct DunesGroundHeightfield<'a> {
    field: &'a DuneField,
    material_kind: MaterialKind,
    has_bedrock: bool,
    full_sand_weights: GroundLayerWeights,
    corner_sand: [f64; 4],
    corner_base_y: [f64; 4],
    last: Cell<(u64, u64, f64, f64)>,
    height_cache: RefCell<Vec<(u64, u64, f64)>>,
}

impl<'a> DunesGroundHeightfield<'a> {
    /// Creates a heightfield adapter over `field` for `material_kind`.
    pub(crate) fn new(field: &'a DuneField, material_kind: MaterialKind) -> Self {
        let has_bedrock = field.bedrock().iter().any(|&b| b != 0.0);
        let full_sand_weights = eval_ground_layers(&GroundFieldSample {
            elevation: 125.0,
            slope: 0.0,
            moisture: 0.06,
            sand_cover: 1.0,
            sediment: 0.75,
            ..GroundFieldSample::default()
        });
        let s_arr = field.sand_depths();
        let b_arr = field.bedrock();
        let last = GRID_N - 1;
        let corner_idx = [0, last, last * GRID_N, last * GRID_N + last];
        let mut corner_sand = [0.0; 4];
        let mut corner_base_y = [0.0; 4];
        for k in 0..4 {
            let i = corner_idx[k];
            let s = s_arr[i];
            let tot = if has_bedrock { b_arr[i] + s } else { s };
            corner_sand[k] = s;
            corner_base_y[k] = (tot * VERTICAL_EXAGGERATION) / METRES_PER_UNIT;
        }
        Self {
            field,
            material_kind,
            has_bedrock,
            full_sand_weights,
            corner_sand,
            corner_base_y,
            last: Cell::new((u64::MAX, u64::MAX, 0.0, 0.0)),
            height_cache: RefCell::new(if material_kind.is_snow() {
                std::vec![(u64::MAX, u64::MAX, 0.0); HEIGHT_CACHE_SIZE]
            } else {
                Vec::new()
            }),
        }
    }

    #[inline]
    fn sample_grid(arr: &[f64], u: f64, v: f64) -> f64 {
        let max_idx = GRID_N - 1;
        let max_f = max_idx as f64;
        let gx = clamp_f64(u * max_f, 0.0, max_f);
        let gz = clamp_f64(v * max_f, 0.0, max_f);
        let x0 = (gx as usize).min(max_idx);
        let z0 = (gz as usize).min(max_idx);
        let tx = gx - x0 as f64;
        let tz = gz - z0 as f64;
        if tx == 0.0 && tz == 0.0 {
            return arr[z0 * GRID_N + x0];
        }
        let x1 = (x0 + 1).min(max_idx);
        let z1 = (z0 + 1).min(max_idx);
        let a = arr[z0 * GRID_N + x0];
        let b = arr[z0 * GRID_N + x1];
        let c = arr[z1 * GRID_N + x0];
        let d = arr[z1 * GRID_N + x1];
        (a + (b - a) * tx) * (1.0 - tz) + (c + (d - c) * tx) * tz
    }

    #[inline]
    fn sample_state(&self, rx: f64, rz: f64) -> (f64, f64, bool) {
        let half = 0.5 * WORLD_SPAN_M;
        let wx = rx * METRES_PER_UNIT + half;
        let wz = rz * METRES_PER_UNIT + half;
        let inside_x = (0.0..=WORLD_SPAN_M).contains(&wx);
        let inside_z = (0.0..=WORLD_SPAN_M).contains(&wz);
        let (base_y, sand) = if !inside_x && !inside_z {
            let ci = usize::from(wx > 0.0) | (usize::from(wz > 0.0) << 1);
            (self.corner_base_y[ci], self.corner_sand[ci])
        } else {
            let inv_span = 1.0 / WORLD_SPAN_M;
            let u = if inside_x {
                wx * inv_span
            } else if wx < 0.0 {
                0.0
            } else {
                1.0
            };
            let v = if inside_z {
                wz * inv_span
            } else if wz < 0.0 {
                0.0
            } else {
                1.0
            };
            let s = Self::sample_grid(self.field.sand_depths(), u, v);
            let total = if self.has_bedrock {
                Self::sample_grid(self.field.bedrock(), u, v) + s
            } else {
                s
            };
            ((total * VERTICAL_EXAGGERATION) / METRES_PER_UNIT, s)
        };
        if !(inside_x && inside_z) {
            let cx = clamp_f64(wx, 0.0, WORLD_SPAN_M);
            let cz = clamp_f64(wz, 0.0, WORLD_SPAN_M);
            let ox = (wx - cx) / METRES_PER_UNIT;
            let oz = (wz - cz) / METRES_PER_UNIT;
            let d2 = ox * ox + oz * oz;
            let fade = if d2 >= 36.0 {
                1.0
            } else {
                clamp_f64(sqrt(d2) / 6.0, 0.0, 1.0)
            };
            let swells =
                (0.55 * sin(rx * 0.14 + rz * 0.09) + 0.35 * cos(rx * 0.23 - rz * 0.16)) * fade;
            return ((base_y + swells).clamp(-1.5, 10.0), sand.max(0.25), false);
        }
        (base_y, sand, true)
    }

    #[inline]
    fn eval_height_cached(&self, rx: f64, rz: f64) -> f64 {
        let mut cache = self.height_cache.borrow_mut();
        if !cache.is_empty() {
            let kx = rx.to_bits();
            let kz = rz.to_bits();
            let slot = height_cache_slot(kx, kz);
            let entry = cache[slot];
            if entry.0 == kx && entry.1 == kz {
                return entry.2;
            }
            let y = self.sample_state(rx, rz).0;
            cache[slot] = (kx, kz, y);
            return y;
        }
        self.sample_state(rx, rz).0
    }
}

impl Heightfield for DunesGroundHeightfield<'_> {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        let (y, depth, _) = self.sample_state(x, z);
        let kx = x.to_bits();
        let kz = z.to_bits();
        self.last.set((kx, kz, y, depth));
        if self.material_kind.is_snow() {
            let slot = height_cache_slot(kx, kz);
            self.height_cache.borrow_mut()[slot] = (kx, kz, y);
        }
        y
    }

    fn ground_layers_at(&self, x: f64, z: f64, spacing: f64) -> Option<GroundLayerWeights> {
        let (lx, lz, ly, ld) = self.last.get();
        let (y, depth) = if lx == x.to_bits() && lz == z.to_bits() {
            (ly, ld)
        } else {
            let (yy, dd, _) = self.sample_state(x, z);
            (yy, dd)
        };

        // For non-snow presets, `sand_cover = clamp(depth / 0.10, 0.18, 1.0)` saturates
        // at `1.0` for all `depth >= 0.10`, making the splat weights and far-ground
        // surface identical regardless of slope or elevation.
        if !self.material_kind.is_snow() && depth >= 0.10 {
            return Some(self.full_sand_weights);
        }

        let s = spacing.max(0.05);
        let hx =
            (self.eval_height_cached(x + s, z) - self.eval_height_cached(x - s, z)) / (2.0 * s);
        let hz =
            (self.eval_height_cached(x, z + s) - self.eval_height_cached(x, z - s)) / (2.0 * s);
        let n = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
        let slope = sqrt((1.0 - n.y * n.y).max(0.0)) as f32;

        if self.material_kind.is_snow() {
            Some(eval_ground_layers(&GroundFieldSample {
                elevation: (y as f32) * 20.0 + 180.0,
                slope: (slope * 0.85).clamp(0.0, 0.72),
                moisture: 0.35,
                snow_depth_m: (depth as f32 * 2.2).max(0.0),
                sediment: 0.35,
                ..GroundFieldSample::default()
            }))
        } else {
            let sand_cover = clamp_f64(depth / 0.10, 0.18, 1.0) as f32;
            Some(eval_ground_layers(&GroundFieldSample {
                elevation: (y as f32) * 18.0 + 125.0,
                slope: (slope * 0.65).clamp(0.0, 0.55),
                moisture: 0.06,
                sand_cover,
                sediment: 0.75,
                ..GroundFieldSample::default()
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{build_preset_field, SceneKind};
    use simbiguity_aeolian::GrainMaterial;

    /// Verifies `DunesGroundHeightfield` evaluates identical `height_at` and
    /// `ground_layers_at` values across thick sand (full-sand fast path), thin
    /// scoured sand, snow, outside-grid swells, and non-zero bedrock.
    #[test]
    fn dunes_ground_heightfield_handles_sand_thin_snow_and_bedrock() {
        let (barchans, _) =
            build_preset_field(SceneKind::Barchans, MaterialKind::Sand, 0.48, 270.0)
                .expect("barchans");
        let hf_sand = DunesGroundHeightfield::new(&barchans, MaterialKind::Sand);
        assert!(!hf_sand.has_bedrock);
        let h_in = hf_sand.height_at(0.0, 0.0);
        assert!(h_in.is_finite());
        // Calling ground_layers_at right after height_at hits the 1-slot cache.
        let w_in = hf_sand
            .ground_layers_at(0.0, 0.0, 0.48)
            .expect("sand weights");
        assert_eq!(w_in, hf_sand.full_sand_weights);
        // Outside-grid sample hits the swell blend (both near fade and d2 >= 36.0).
        let h_near = hf_sand.height_at(11.0, 0.0);
        let h_far = hf_sand.height_at(30.0, 30.0);
        assert!((-1.5..=10.0).contains(&h_near));
        assert!((-1.5..=10.0).contains(&h_far));
        assert_eq!(
            hf_sand.ground_layers_at(30.0, 30.0, 1.0),
            Some(hf_sand.full_sand_weights)
        );

        // Thin sand (< 0.10 m) bypasses the saturated-sand shortcut.
        let thin = vec![0.02; GRID_N * GRID_N];
        let mut bedrock = vec![0.0; GRID_N * GRID_N];
        bedrock[0] = 1.5;
        let thin_field = DuneField::new(GRID_N, GRID_N, &thin, 1.0, GrainMaterial::sand())
            .expect("thin field")
            .with_bedrock(&bedrock)
            .expect("bedrock");
        let hf_thin = DunesGroundHeightfield::new(&thin_field, MaterialKind::Sand);
        assert!(hf_thin.has_bedrock);
        let w_thin = hf_thin
            .ground_layers_at(0.0, 0.0, 0.48)
            .expect("thin sand weights");
        assert_ne!(w_thin, hf_thin.full_sand_weights);

        // Snow preset always evaluates the alpine snow layer sample.
        let (snow, _) =
            build_preset_field(SceneKind::SnowFence, MaterialKind::FreshSnow, 0.34, 270.0)
                .expect("snowfence");
        let hf_snow = DunesGroundHeightfield::new(&snow, MaterialKind::FreshSnow);
        let w_snow = hf_snow
            .ground_layers_at(0.0, 0.0, 0.48)
            .expect("snow weights");
        assert_ne!(w_snow, hf_snow.full_sand_weights);
    }
}
