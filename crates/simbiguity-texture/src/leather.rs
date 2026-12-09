//! Full-grain vegetable-tanned leather: tileable cellular pebble grain,
//! creases, micro-pores and soft pull-up sheen.

use simbiguity_math::float;

use crate::maps::{MaterialMaps, Sample};
use crate::noise::Noise;
use crate::{mix3, scale3, smoothstep, TextureError};

/// Tile side in metres (a 20 cm square of hide).
const TILE_METRES: f64 = 0.20;
/// Pebble cells across one tile (about 4.5 mm per pebble).
const CELLS: u32 = 44;

/// Deterministic 2D hash in `[0, 1)²` for periodic cell `(cx, cy)` under `seed`.
#[inline]
fn cell_jitter(seed: u64, cx: u32, cy: u32) -> (f64, f64) {
    let mut h = seed
        ^ (u64::from(cx).wrapping_mul(0x9E37_79B9_7F4A_7C15))
        ^ (u64::from(cy).wrapping_mul(0xBF58_476D_1CE4_E5B9));
    h ^= h >> 30;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    let x = f64::from((h & 0xFFFF) as u32) / 65535.0;
    let y = f64::from(((h >> 16) & 0xFFFF) as u32) / 65535.0;
    (0.15 + 0.70 * x, 0.15 + 0.70 * y)
}

/// Periodic Worley cellular distance `(f1, f2 - f1)` on `[0, 1)²` with
/// `cells × cells` pebbles. `f2 - f1` is zero right on the crease between two
/// neighbouring pebbles and rises smoothly toward each pebble crown.
#[inline]
fn cellular_pebble(seed: u64, u: f64, v: f64, cells: u32) -> (f64, f64) {
    let cf = f64::from(cells);
    let gx = u * cf;
    let gy = v * cf;
    let ix = float::floor(gx) as i64;
    let iy = float::floor(gy) as i64;
    let fx = gx - float::floor(gx);
    let fy = gy - float::floor(gy);
    let p = i64::from(cells);

    let mut d1 = f64::INFINITY;
    let mut d2 = f64::INFINITY;
    for dy in -1..=1 {
        let cy = (iy + dy).rem_euclid(p) as u32;
        for dx in -1..=1 {
            let cx = (ix + dx).rem_euclid(p) as u32;
            let (jx, jy) = cell_jitter(seed, cx, cy);
            let rx = dx as f64 + jx - fx;
            let ry = dy as f64 + jy - fy;
            let dist = float::sqrt(rx * rx + ry * ry);
            if dist < d1 {
                d2 = d1;
                d1 = dist;
            } else if dist < d2 {
                d2 = dist;
            }
        }
    }
    (d1, (d2 - d1).max(0.0))
}

/// A `size × size` tile of vegetable-tanned saddle leather covering 20 cm × 20 cm.
pub fn leather(seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    let noise = Noise::new(seed);
    let cell_seed = seed.wrapping_mul(0x517C_C1B7_2722_0A95).wrapping_add(13);
    MaterialMaps::bake(size, TILE_METRES, |u, v| {
        // Gentle hide warp keeps pebbles organic rather than grid-aligned.
        let wu = u + 0.006 * noise.fbm(u, v, 4, 4, 2, 0.5);
        let wv = v + 0.006 * noise.fbm(u + 0.41, v + 0.73, 4, 4, 2, 0.5);
        let (_, edge) = cellular_pebble(cell_seed, wu, wv, CELLS);
        // Rounded pebble crown separated by crisp recessed creases.
        let dome = smoothstep(0.02, 0.24, edge);
        let crease = 1.0 - smoothstep(0.0, 0.09, edge);
        let pullup = noise.fbm(u, v, 3, 3, 3, 0.5) * 0.5 + 0.5;
        let micro = noise.value(u * 190.0, v * 190.0, 190, 190);
        let pore = smoothstep(0.90, 0.99, micro) * dome;

        let crown_col = [0.24, 0.11, 0.048];
        let warm_pullup = [0.31, 0.15, 0.065];
        let crease_col = [0.09, 0.038, 0.016];

        let mut col = mix3(crown_col, warm_pullup, 0.45 * pullup);
        col = mix3(col, crease_col, crease);
        col = scale3(col, 1.0 - 0.35 * pore);

        // Burnished pebble tops are smoother than the dry creases between them.
        let roughness =
            (0.36 + 0.38 * crease + 0.10 * (1.0 - pullup) + 0.12 * pore).clamp(0.24, 0.88);
        let height = 0.00042 * dome - 0.00018 * crease - 0.00008 * pore;
        Sample {
            albedo: col,
            roughness,
            metallic: 0.0,
            height,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Leather bakes periodic pebble relief with measurable height variation,
    /// warm brown dielectric albedo, and roughness variation between burnished
    /// pebble crowns and creases.
    #[test]
    fn leather_has_pebble_relief_and_rough_creases() {
        assert!(leather(1, 0).is_err());
        let Ok(m) = leather(2, 64) else {
            panic!("leather bake failed")
        };
        assert!(m.height_range > 0.0003, "height_range={}", m.height_range);
        assert!(m.metal_rough.pixels.chunks(4).all(|p| p[2] == 0));
        let (mut r_min, mut r_max) = (255u8, 0u8);
        for p in m.metal_rough.pixels.chunks(4) {
            r_min = r_min.min(p[1]);
            r_max = r_max.max(p[1]);
        }
        assert!(r_max - r_min > 40, "roughness range {r_min}..{r_max}");
    }
}
