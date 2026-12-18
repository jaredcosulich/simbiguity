//! Deterministic procedural `4 × 2` terrain material atlas and tiled
//! micro-detail map baker. Provides immediate, zero-network PBR ground
//! textures matching the eight physical layers in [`crate::terrain_material`].

use alloc::vec;

use simbiguity_math::float;

use crate::scene::Texture;
use crate::terrain_material::{
    linear_to_srgb_u8, smoothstep, TERRAIN_LAYER_COUNT, TERRAIN_LAYER_GRASS,
    TERRAIN_LAYER_LINEAR_COLOR, TERRAIN_LAYER_ROUGHNESS, TERRAIN_LAYER_SCREE,
    TERRAIN_LAYER_WET_SOIL,
};

fn hash_u32(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add(y.wrapping_mul(0x85EB_CA77))
        .wrapping_add(seed.wrapping_mul(0xC2B2_AE3D));
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h & 0x00FF_FFFF) as f32 * (1.0 / 16_777_215.0)
}

fn periodic_value(u: f32, v: f32, period: u32, seed: u32) -> f32 {
    let p = period.max(1);
    let pf = p as f32;
    let x = u * pf;
    let y = v * pf;
    let ix = float::floor(f64::from(x)) as i32;
    let iy = float::floor(f64::from(y)) as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let sx = fx * fx * (3.0 - 2.0 * fx);
    let sy = fy * fy * (3.0 - 2.0 * fy);
    let x0 = ix.rem_euclid(p as i32) as u32;
    let y0 = iy.rem_euclid(p as i32) as u32;
    let x1 = (x0 + 1) % p;
    let y1 = (y0 + 1) % p;
    let a = hash_u32(x0, y0, seed);
    let b = hash_u32(x1, y0, seed);
    let c = hash_u32(x0, y1, seed);
    let d = hash_u32(x1, y1, seed);
    (a + (b - a) * sx) + ((c + (d - c) * sx) - (a + (b - a) * sx)) * sy
}

#[inline(never)]
fn periodic_fbm(u: f32, v: f32, base_period: u32, octaves: u32, seed: u32) -> f32 {
    let mut sum = 0.0f32;
    let mut amp = 0.5f32;
    let mut norm = 0.0f32;
    let mut p = base_period.max(2);
    for o in 0..octaves {
        sum += amp * periodic_value(u, v, p, seed.wrapping_add(o * 131));
        norm += amp;
        p = p.saturating_mul(2);
        amp *= 0.5;
    }
    if norm > 0.0 {
        sum / norm
    } else {
        0.5
    }
}

/// Periodic Worley cellular distance `(f1, f2 - f1, cell_hash)` for cobbles,
/// scree gravel, rock fractures and soil clods.
#[inline(never)]
fn periodic_worley(u: f32, v: f32, cells: u32, seed: u32) -> (f32, f32, f32) {
    let c = cells.max(2);
    let cf = c as f32;
    let gx = u * cf;
    let gy = v * cf;
    let ix = float::floor(f64::from(gx)) as i32;
    let iy = float::floor(f64::from(gy)) as i32;
    let mut d1 = 9.0f32;
    let mut d2 = 9.0f32;
    let mut best_id = 0.5f32;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let cx = (ix + dx).rem_euclid(c as i32) as u32;
            let cy = (iy + dy).rem_euclid(c as i32) as u32;
            let ox = hash_u32(cx, cy, seed);
            let oy = hash_u32(cx, cy, seed.wrapping_add(57));
            let px = (ix + dx) as f32 + 0.15 + 0.70 * ox - gx;
            let py = (iy + dy) as f32 + 0.15 + 0.70 * oy - gy;
            let d = float::sqrt(f64::from(px * px + py * py)) as f32;
            if d < d1 {
                d2 = d1;
                d1 = d;
                best_id = hash_u32(cx, cy, seed.wrapping_add(113));
            } else if d < d2 {
                d2 = d;
            }
        }
    }
    (d1.min(1.0), (d2 - d1).clamp(0.0, 1.0), best_id)
}

/// Compact per-layer recipe controlling procedural height, Worley cobbles,
/// strata/ripples, roughness modulation, and normal relief strength.
#[derive(Clone, Copy)]
struct LayerSpec {
    worley_cells: u32,
    worley_seed: u32,
    wave_freq: f32,
    wave_axis_v: bool,
    h_base: f32,
    h_lo: f32,
    h_hi: f32,
    h_feat: f32,
    h_min: f32,
    h_max: f32,
    shade_lo: f32,
    shade_span: f32,
    rough_var: f32,
    rough_min: f32,
    rough_max: f32,
    ao_base: f32,
    normal_strength: f32,
}

const LAYER_SPECS: [LayerSpec; TERRAIN_LAYER_COUNT] = [
    // 0: Grass
    LayerSpec {
        worley_cells: 0,
        worley_seed: 73,
        wave_freq: 0.0,
        wave_axis_v: false,
        h_base: 0.28,
        h_lo: 0.21,
        h_hi: 0.21,
        h_feat: 0.0,
        h_min: 0.05,
        h_max: 0.78,
        shade_lo: 0.76,
        shade_span: 0.48,
        rough_var: 0.10,
        rough_min: 0.55,
        rough_max: 0.96,
        ao_base: 0.68,
        normal_strength: 2.4,
    },
    // 1: Soil
    LayerSpec {
        worley_cells: 8,
        worley_seed: 19,
        wave_freq: 0.0,
        wave_axis_v: false,
        h_base: 0.22,
        h_lo: 0.38,
        h_hi: 0.18,
        h_feat: 0.22,
        h_min: 0.05,
        h_max: 0.84,
        shade_lo: 0.72,
        shade_span: 0.46,
        rough_var: -0.12,
        rough_min: 0.65,
        rough_max: 0.98,
        ao_base: 0.62,
        normal_strength: 2.4,
    },
    // 2: Rock (strata + Worley cracks)
    LayerSpec {
        worley_cells: 5,
        worley_seed: 31,
        wave_freq: 6.0,
        wave_axis_v: true,
        h_base: 0.48,
        h_lo: 0.0,
        h_hi: 0.12,
        h_feat: 0.40,
        h_min: 0.15,
        h_max: 0.99,
        shade_lo: 0.62,
        shade_span: 0.46,
        rough_var: 0.08,
        rough_min: 0.48,
        rough_max: 0.96,
        ao_base: 0.45,
        normal_strength: 3.4,
    },
    // 3: Scree / gravel cobbles
    LayerSpec {
        worley_cells: 9,
        worley_seed: 47,
        wave_freq: 0.0,
        wave_axis_v: false,
        h_base: 0.14,
        h_lo: 0.0,
        h_hi: 0.12,
        h_feat: 0.74,
        h_min: 0.05,
        h_max: 0.99,
        shade_lo: 0.62,
        shade_span: 0.50,
        rough_var: -0.14,
        rough_min: 0.50,
        rough_max: 0.96,
        ao_base: 0.42,
        normal_strength: 3.4,
    },
    // 4: Sand ripples
    LayerSpec {
        worley_cells: 0,
        worley_seed: 0,
        wave_freq: 8.0,
        wave_axis_v: false,
        h_base: 0.32,
        h_lo: 0.18,
        h_hi: 0.10,
        h_feat: 0.26,
        h_min: 0.10,
        h_max: 0.80,
        shade_lo: 0.86,
        shade_span: 0.24,
        rough_var: 0.08,
        rough_min: 0.62,
        rough_max: 0.94,
        ao_base: 0.78,
        normal_strength: 1.6,
    },
    // 5: Snow drift
    LayerSpec {
        worley_cells: 0,
        worley_seed: 0,
        wave_freq: 0.0,
        wave_axis_v: false,
        h_base: 0.42,
        h_lo: 0.23,
        h_hi: 0.13,
        h_feat: 0.0,
        h_min: 0.20,
        h_max: 0.88,
        shade_lo: 0.92,
        shade_span: 0.14,
        rough_var: -0.14,
        rough_min: 0.32,
        rough_max: 0.72,
        ao_base: 0.84,
        normal_strength: 1.6,
    },
    // 6: Wet soil (glossy puddles + moss hints)
    LayerSpec {
        worley_cells: 0,
        worley_seed: 0,
        wave_freq: 0.0,
        wave_axis_v: false,
        h_base: 0.16,
        h_lo: 0.36,
        h_hi: 0.18,
        h_feat: 0.0,
        h_min: 0.05,
        h_max: 0.72,
        shade_lo: 0.68,
        shade_span: 0.42,
        rough_var: 0.14,
        rough_min: 0.10,
        rough_max: 0.68,
        ao_base: 0.64,
        normal_strength: 2.4,
    },
    // 7: Dry ridge crust + lichen
    LayerSpec {
        worley_cells: 6,
        worley_seed: 89,
        wave_freq: 0.0,
        wave_axis_v: false,
        h_base: 0.36,
        h_lo: 0.18,
        h_hi: 0.12,
        h_feat: 0.34,
        h_min: 0.12,
        h_max: 0.95,
        shade_lo: 0.78,
        shade_span: 0.36,
        rough_var: -0.08,
        rough_min: 0.68,
        rough_max: 0.98,
        ao_base: 0.56,
        normal_strength: 2.4,
    },
];

/// Evaluates one seamless texel `(albedo_linear, height, roughness, ao)` for
/// terrain `layer` (`0..8`) at wrapped UV `(u, v) ∈ [0, 1)²`.
#[inline(never)]
fn eval_terrain_layer_texel(layer: usize, u: f32, v: f32, seed: u32) -> ([f32; 3], f32, f32, f32) {
    let idx = layer.min(TERRAIN_LAYER_COUNT - 1);
    let base = TERRAIN_LAYER_LINEAR_COLOR[idx];
    let base_r = TERRAIN_LAYER_ROUGHNESS[idx];
    let sp = LAYER_SPECS[idx];
    let s = seed.wrapping_add((idx as u32).wrapping_mul(997));
    let n_lo = periodic_fbm(u, v, 4, 3, s);
    let n_hi = periodic_fbm(u, v, 12, 3, s.wrapping_add(41));

    let (feat, cid) = if sp.worley_cells > 0 {
        let (d1, edge, cid) =
            periodic_worley(u, v, sp.worley_cells, s.wrapping_add(sp.worley_seed));
        let mask = smoothstep(0.04, 0.22, edge);
        let f = if idx == TERRAIN_LAYER_SCREE {
            (1.0 - d1 * 0.75).clamp(0.0, 1.0) * mask
        } else {
            mask * (1.0 - d1 * 0.35)
        };
        (f, cid)
    } else {
        (0.0, 0.5 * (n_lo + n_hi))
    };

    let wave = if sp.wave_freq > 0.0 {
        let coord = if sp.wave_axis_v {
            v + 0.10 * (n_lo - 0.5)
        } else {
            u + 0.045 * n_lo
        };
        0.5 + 0.5 * float::sin(f64::from(coord * sp.wave_freq * core::f32::consts::TAU)) as f32
    } else {
        0.0
    };

    let combined_feat = if sp.worley_cells > 0 && sp.wave_freq > 0.0 {
        0.60 * feat + 0.40 * wave
    } else if sp.worley_cells > 0 {
        feat
    } else {
        wave
    };

    let h = (sp.h_base + sp.h_lo * n_lo + sp.h_hi * n_hi + sp.h_feat * combined_feat)
        .max(sp.h_min)
        .min(sp.h_max);
    let tone_t = if sp.worley_cells > 0 {
        0.55 * cid + 0.45 * combined_feat
    } else if sp.wave_freq > 0.0 {
        wave
    } else {
        0.60 * n_lo + 0.40 * n_hi
    };
    let mut shade = sp.shade_lo + sp.shade_span * tone_t;
    let mut add = [0.0f32; 3];
    let mut rough = base_r + sp.rough_var * (n_hi - 0.5);
    if idx == TERRAIN_LAYER_GRASS {
        let dry = smoothstep(0.58, 0.85, n_lo);
        add = [0.045 * dry, 0.020 * dry, 0.0];
        rough += 0.06 * dry;
    } else if idx == TERRAIN_LAYER_WET_SOIL {
        let puddle = 1.0 - smoothstep(0.32, 0.56, n_lo);
        let moss = smoothstep(0.62, 0.84, n_lo) * n_hi;
        shade *= 1.0 - 0.28 * puddle;
        add[1] = 0.032 * moss;
        rough = base_r * (1.0 - 0.55 * puddle) + 0.18 * moss;
    }
    let rgb = [
        (base[0] * shade + add[0]).min(0.95),
        (base[1] * shade + add[1]).min(0.96),
        (base[2] * shade + add[2]).min(0.98),
    ];
    let ao_t = if sp.worley_cells > 0 { feat } else { h };
    let ao = (sp.ao_base + (1.0 - sp.ao_base) * ao_t).clamp(0.35, 1.0);
    (rgb, h, rough.max(sp.rough_min).min(sp.rough_max), ao)
}

fn quantize_u8(v: f32) -> u8 {
    (float::floor(f64::from(v.clamp(0.0, 1.0)) * 255.0 + 0.5) as u32).min(255) as u8
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn bake_normal_rough_ao(
    ts: usize,
    dst_w: usize,
    x0: usize,
    y0: usize,
    strength: f32,
    heights: &[f32],
    roughs: &[f32],
    aos: &[f32],
    out_px: &mut [u8],
) {
    for ly in 0..ts {
        let ym = (ly + ts - 1) % ts;
        let yp = (ly + 1) % ts;
        for lx in 0..ts {
            let xm = (lx + ts - 1) % ts;
            let xp = (lx + 1) % ts;
            let gx = (heights[ly * ts + xp] - heights[ly * ts + xm]) * strength;
            let gy = (heights[yp * ts + lx] - heights[ym * ts + lx]) * strength;
            let inv_l = 1.0 / float::sqrt(f64::from(gx * gx + gy * gy + 1.0)) as f32;
            let nx = (-gx * inv_l).clamp(-1.0, 1.0);
            let ny = (-gy * inv_l).clamp(-1.0, 1.0);
            let li = ly * ts + lx;
            let dst = ((y0 + ly) * dst_w + (x0 + lx)) * 4;
            out_px[dst] = quantize_u8(nx * 0.5 + 0.5);
            out_px[dst + 1] = quantize_u8(ny * 0.5 + 0.5);
            out_px[dst + 2] = quantize_u8(roughs[li]);
            out_px[dst + 3] = quantize_u8(aos[li]);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn bake_layer_tile(
    layer: usize,
    ts: usize,
    w: usize,
    seed32: u32,
    heights: &mut [f32],
    roughs: &mut [f32],
    aos: &mut [f32],
    albedo_px: &mut [u8],
    nra_px: &mut [u8],
) {
    let x0 = (layer & 3) * ts;
    let y0 = (layer >> 2) * ts;
    let inv = 1.0 / ts as f32;
    for ly in 0..ts {
        let v = (ly as f32 + 0.5) * inv;
        for lx in 0..ts {
            let u = (lx as f32 + 0.5) * inv;
            let (rgb, elev, rough, ao) = eval_terrain_layer_texel(layer, u, v, seed32);
            let li = ly * ts + lx;
            heights[li] = elev;
            roughs[li] = rough;
            aos[li] = ao;
            let dst = ((y0 + ly) * w + (x0 + lx)) * 4;
            albedo_px[dst] = linear_to_srgb_u8(rgb[0]);
            albedo_px[dst + 1] = linear_to_srgb_u8(rgb[1]);
            albedo_px[dst + 2] = linear_to_srgb_u8(rgb[2]);
            albedo_px[dst + 3] = quantize_u8(elev);
        }
    }
    let strength = LAYER_SPECS[layer.min(TERRAIN_LAYER_COUNT - 1)].normal_strength;
    bake_normal_rough_ao(ts, w, x0, y0, strength, heights, roughs, aos, nra_px);
}

fn bake_detail_tile(ds: usize, seed32: u32) -> Texture {
    let mut detail_h = vec![0.0f32; ds * ds];
    let mut detail_r = vec![0.5f32; ds * ds];
    let mut detail_ao = vec![1.0f32; ds * ds];
    let inv_d = 1.0 / ds as f32;
    for y in 0..ds {
        let v = (y as f32 + 0.5) * inv_d;
        for x in 0..ds {
            let u = (x as f32 + 0.5) * inv_d;
            let n1 = periodic_fbm(u, v, 8, 3, seed32.wrapping_add(7_123));
            let (_d1, edge, _) = periodic_worley(u, v, 14, seed32.wrapping_add(9_311));
            let dh = (0.55 * n1 + 0.45 * smoothstep(0.04, 0.26, edge)).clamp(0.0, 1.0);
            let li = y * ds + x;
            detail_h[li] = dh;
            detail_r[li] = (0.5 + (dh - 0.5) * 0.45).clamp(0.0, 1.0);
            detail_ao[li] = (0.76 + 0.24 * dh).clamp(0.55, 1.0);
        }
    }
    let mut detail_px = vec![0u8; ds * ds * 4];
    bake_normal_rough_ao(
        ds,
        ds,
        0,
        0,
        2.8,
        &detail_h,
        &detail_r,
        &detail_ao,
        &mut detail_px,
    );
    Texture {
        width: ds as u32,
        height: ds as u32,
        pixels: detail_px,
        srgb: false,
    }
}

/// Bakes the deterministic `4 × 2` terrain material atlas and tiled detail map:
///
/// 1. `albedo_height` (`(4*tile) × (2*tile)`, `srgb: true`): sRGB albedo RGB + linear height A.
/// 2. `packed_nra` (`(4*tile) × (2*tile)`, `srgb: false`): packed `(Nx, Ny, Roughness, AO)`.
/// 3. `detail_map` (`detail × detail`, `srgb: false`): fine micro-detail `(dNx, dNy, dRough, dAO)`.
#[inline(never)]
pub fn bake_terrain_material_atlas(
    tile_size: u32,
    detail_size: u32,
    seed: u64,
) -> (Texture, Texture, Texture) {
    let ts = tile_size.clamp(16, 256) as usize;
    let ds = detail_size.clamp(16, 256) as usize;
    let w = ts * 4;
    let h = ts * 2;
    let mut albedo_px = vec![0u8; w * h * 4];
    let mut nra_px = vec![0u8; w * h * 4];
    let mut heights = vec![0.0f32; ts * ts];
    let mut roughs = vec![0.0f32; ts * ts];
    let mut aos = vec![1.0f32; ts * ts];
    let seed32 = (seed ^ (seed >> 32)) as u32;

    for layer in 0..TERRAIN_LAYER_COUNT {
        bake_layer_tile(
            layer,
            ts,
            w,
            seed32,
            &mut heights,
            &mut roughs,
            &mut aos,
            &mut albedo_px,
            &mut nra_px,
        );
    }

    (
        Texture {
            width: w as u32,
            height: h as u32,
            pixels: albedo_px,
            srgb: true,
        },
        Texture {
            width: w as u32,
            height: h as u32,
            pixels: nra_px,
            srgb: false,
        },
        bake_detail_tile(ds, seed32),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain_material::{TERRAIN_LAYER_DRY_RIDGE, TERRAIN_LAYER_SNOW};

    /// Baking the 4x2 terrain atlas is deterministic, sets sRGB only on albedo,
    /// clamps tiny/huge dimensions, and preserves distinct layer physical traits.
    #[test]
    fn bake_terrain_material_atlas_is_deterministic_and_physical() {
        let (alb1, nra1, det1) = bake_terrain_material_atlas(32, 32, 42);
        let (alb2, nra2, det2) = bake_terrain_material_atlas(32, 32, 42);
        assert_eq!(alb1, alb2);
        assert_eq!(nra1, nra2);
        assert_eq!(det1, det2);
        assert!(alb1.srgb);
        assert!(!nra1.srgb);
        assert!(!det1.srgb);
        assert_eq!((alb1.width, alb1.height), (128, 64));
        assert_eq!((det1.width, det1.height), (32, 32));

        let tile_mean = |tex: &Texture, layer: usize, ch: usize| -> f64 {
            let ts = (tex.width / 4) as usize;
            let x0 = (layer & 3) * ts;
            let y0 = (layer >> 2) * ts;
            let mut sum = 0u64;
            for ly in 0..ts {
                for lx in 0..ts {
                    let i = ((y0 + ly) * tex.width as usize + (x0 + lx)) * 4 + ch;
                    sum += u64::from(tex.pixels[i]);
                }
            }
            sum as f64 / (ts * ts) as f64
        };

        // Snow tile is bright; wet soil is much glossier than dry ridge; grass is green-dominant.
        assert!(
            tile_mean(&alb1, TERRAIN_LAYER_SNOW, 0)
                > tile_mean(&alb1, TERRAIN_LAYER_GRASS, 0) + 100.0
        );
        assert!(
            tile_mean(&nra1, TERRAIN_LAYER_WET_SOIL, 2)
                < tile_mean(&nra1, TERRAIN_LAYER_DRY_RIDGE, 2) - 100.0
        );
        assert!(
            tile_mean(&alb1, TERRAIN_LAYER_GRASS, 1) > tile_mean(&alb1, TERRAIN_LAYER_GRASS, 0)
        );

        // Tiny requested sizes clamp safely to 16x16 per tile.
        let (small_alb, _, small_det) = bake_terrain_material_atlas(2, 2, 7);
        assert_eq!((small_alb.width, small_alb.height), (64, 32));
        assert_eq!((small_det.width, small_det.height), (16, 16));
    }
}
