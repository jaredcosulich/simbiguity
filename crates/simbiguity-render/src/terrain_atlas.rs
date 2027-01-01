//! Deterministic procedural `4 × 2` terrain material atlas and tiled
//! micro-detail map baker. Provides immediate, zero-network PBR ground
//! textures matching the eight physical layers in [`crate::terrain_material`].

#[cfg(not(target_arch = "wasm32"))]
mod fast_layer;
#[cfg(not(target_arch = "wasm32"))]
mod fast_noise;
pub(crate) mod layer_specs;

use alloc::vec;

#[cfg(target_arch = "wasm32")]
use simbiguity_math::float;

use crate::scene::Texture;
#[cfg(target_arch = "wasm32")]
use crate::terrain_material::{
    linear_to_srgb_u8, smoothstep, TERRAIN_LAYER_COUNT, TERRAIN_LAYER_GRASS,
    TERRAIN_LAYER_LINEAR_COLOR, TERRAIN_LAYER_ROUGHNESS, TERRAIN_LAYER_SCREE,
    TERRAIN_LAYER_WET_SOIL,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::terrain_material::{smoothstep, TERRAIN_LAYER_COUNT};
#[cfg(not(target_arch = "wasm32"))]
use layer_specs::SrgbThresholds;
use layer_specs::LAYER_SPECS;

#[cfg(target_arch = "wasm32")]
type WorleyCtx = u32;

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(super) fn hash_u32(x: u32, y: u32, seed: u32) -> f32 {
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

#[cfg(target_arch = "wasm32")]
#[inline(never)]
fn periodic_fbm(u: f32, v: f32, base_period: u32, octaves: u32, seed: u32) -> f32 {
    let mut sum = 0.0f32;
    let mut amp = 0.5f32;
    let mut norm = 0.0f32;
    let mut p = base_period.max(2);
    for o in 0..octaves {
        let pf = p as f32;
        let x = u * pf;
        let y = v * pf;
        let ix = x as u32;
        let iy = y as u32;
        let fx = x - ix as f32;
        let fy = y - iy as f32;
        let sx = fx * fx * (3.0 - 2.0 * fx);
        let sy = fy * fy * (3.0 - 2.0 * fy);
        let x0 = ix % p;
        let y0 = iy % p;
        let x1 = (x0 + 1) % p;
        let y1 = (y0 + 1) % p;
        let os = seed.wrapping_add(o * 131);
        let a = hash_u32(x0, y0, os);
        let b = hash_u32(x1, y0, os);
        let c = hash_u32(x0, y1, os);
        let d = hash_u32(x1, y1, os);
        let top = a + (b - a) * sx;
        sum += amp * (top + ((c + (d - c) * sx) - top) * sy);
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

/// Periodic Worley cellular distance `(f1, f2 - f1, cell_hash)` using squared
/// distances (2 `sqrt`s instead of 9).
#[cfg(target_arch = "wasm32")]
#[inline(never)]
fn periodic_worley(u: f32, v: f32, cells: u32, ctx: u32) -> (f32, f32, f32) {
    let c = cells.max(2) as i32;
    let cf = c as f32;
    let gx = u * cf;
    let gy = v * cf;
    let ix = gx as i32;
    let iy = gy as i32;
    let mut d1_sq = 81.0f32;
    let mut d2_sq = 81.0f32;
    let mut best_id = 0.5f32;
    for dy in -1..=1 {
        let cy = ((iy + dy + c) % c) as u32;
        let py_base = (iy + dy) as f32 + 0.15;
        for dx in -1..=1 {
            let cx = ((ix + dx + c) % c) as u32;
            let px = (ix + dx) as f32 + 0.15 + 0.70 * hash_u32(cx, cy, ctx) - gx;
            let py = py_base + 0.70 * hash_u32(cx, cy, ctx.wrapping_add(57)) - gy;
            let d_sq = px * px + py * py;
            if d_sq < d1_sq {
                d2_sq = d1_sq;
                d1_sq = d_sq;
                best_id = hash_u32(cx, cy, ctx.wrapping_add(113));
            } else if d_sq < d2_sq {
                d2_sq = d_sq;
            }
        }
    }
    let d1 = float::sqrt(f64::from(d1_sq)) as f32;
    let d2 = float::sqrt(f64::from(d2_sq)) as f32;
    (d1.min(1.0), (d2 - d1).clamp(0.0, 1.0), best_id)
}

/// Evaluates one seamless texel `(albedo_linear, height, roughness, ao)` for
/// terrain `layer` (`0..8`) at wrapped UV `(u, v) ∈ [0, 1)²` given fBm noise
/// `(n_lo, n_hi)` and Worley context.
#[cfg(target_arch = "wasm32")]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn eval_terrain_layer_texel(
    layer: usize,
    u: f32,
    v: f32,
    n_lo: f32,
    n_hi: f32,
    worley_ctx: WorleyCtx,
) -> ([f32; 3], f32, f32, f32) {
    let idx = layer.min(TERRAIN_LAYER_COUNT - 1);
    let base = TERRAIN_LAYER_LINEAR_COLOR[idx];
    let base_r = TERRAIN_LAYER_ROUGHNESS[idx];
    let sp = LAYER_SPECS[idx];

    let (feat, cid) = if sp.worley_cells > 0 {
        #[cfg(not(target_arch = "wasm32"))]
        let (w_d1, w_edge, w_cid) = worley_ctx;
        #[cfg(target_arch = "wasm32")]
        let (w_d1, w_edge, w_cid) = periodic_worley(u, v, sp.worley_cells, worley_ctx);
        let mask = smoothstep(0.04, 0.22, w_edge);
        let f = if idx == TERRAIN_LAYER_SCREE {
            (1.0 - w_d1 * 0.75).clamp(0.0, 1.0) * mask
        } else {
            mask * (1.0 - w_d1 * 0.35)
        };
        (f, w_cid)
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

#[cfg(target_arch = "wasm32")]
fn quantize_u8(v: f32) -> u8 {
    ((f64::from(v.clamp(0.0, 1.0)) * 255.0 + 0.5) as u32).min(255) as u8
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
    #[cfg(not(target_arch = "wasm32"))]
    {
        fast_noise::bake_normal_rough_ao_simd(
            ts, dst_w, x0, y0, strength, heights, roughs, aos, out_px,
        );
    }
    #[cfg(target_arch = "wasm32")]
    for ly in 0..ts {
        let ym = if ly == 0 { ts - 1 } else { ly - 1 };
        let yp = if ly + 1 == ts { 0 } else { ly + 1 };
        let row_cur = ly * ts;
        let row_ym = ym * ts;
        let row_yp = yp * ts;
        let row_dst = (y0 + ly) * dst_w + x0;
        for lx in 0..ts {
            let xm = if lx == 0 { ts - 1 } else { lx - 1 };
            let xp = if lx + 1 == ts { 0 } else { lx + 1 };
            let gx = (heights[row_cur + xp] - heights[row_cur + xm]) * strength;
            let gy = (heights[row_yp + lx] - heights[row_ym + lx]) * strength;
            let inv_l = 1.0 / float::sqrt(f64::from(gx * gx + gy * gy + 1.0)) as f32;
            let nx = (-gx * inv_l).clamp(-1.0, 1.0);
            let ny = (-gy * inv_l).clamp(-1.0, 1.0);
            let li = row_cur + lx;
            let dst = (row_dst + lx) * 4;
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
    #[cfg(not(target_arch = "wasm32"))] srgb_lut: &SrgbThresholds,
    #[cfg(not(target_arch = "wasm32"))] hash_grid: &mut alloc::vec::Vec<f32>,
    #[cfg(not(target_arch = "wasm32"))] n_lo_plane: &mut [f32],
    #[cfg(not(target_arch = "wasm32"))] n_hi_plane: &mut [f32],
    heights: &mut [f32],
    roughs: &mut [f32],
    aos: &mut [f32],
    albedo_px: &mut [u8],
    nra_px: &mut [u8],
) {
    let idx = layer.min(TERRAIN_LAYER_COUNT - 1);
    let sp = LAYER_SPECS[idx];
    let s = seed32.wrapping_add((idx as u32).wrapping_mul(997));
    #[cfg(not(target_arch = "wasm32"))]
    let worley_table = {
        fast_noise::fill_periodic_fbm_plane(ts, 4, 3, s, hash_grid, n_lo_plane);
        fast_noise::fill_periodic_fbm_plane(ts, 12, 3, s.wrapping_add(41), hash_grid, n_hi_plane);
        if sp.worley_cells > 0 {
            fast_noise::build_worley_table(sp.worley_cells, s.wrapping_add(sp.worley_seed))
        } else {
            [[0.0; 3]; 256]
        }
    };
    #[cfg(target_arch = "wasm32")]
    let worley_seed = s.wrapping_add(sp.worley_seed);

    let x0 = (layer & 3) * ts;
    let y0 = (layer >> 2) * ts;
    let inv = 1.0 / ts as f32;
    #[cfg(not(target_arch = "wasm32"))]
    let mut worley_row = [(0.0f32, 0.0f32, 0.0f32); 256];
    for ly in 0..ts {
        let v = (ly as f32 + 0.5) * inv;
        let row_li = ly * ts;
        let row_dst = (y0 + ly) * w + x0;
        #[cfg(not(target_arch = "wasm32"))]
        {
            if sp.worley_cells > 0 {
                fast_noise::fill_worley_row(
                    ts,
                    v,
                    sp.worley_cells,
                    &worley_table,
                    &mut worley_row[..ts],
                );
            }
            fast_layer::eval_layer_row_native(
                layer,
                ts,
                inv,
                v,
                &n_lo_plane[row_li..row_li + ts],
                &n_hi_plane[row_li..row_li + ts],
                &worley_row[..ts],
                srgb_lut,
                &mut heights[row_li..row_li + ts],
                &mut roughs[row_li..row_li + ts],
                &mut aos[row_li..row_li + ts],
                &mut albedo_px[row_dst * 4..(row_dst + ts) * 4],
            );
        }
        #[cfg(target_arch = "wasm32")]
        #[allow(clippy::needless_range_loop)]
        for lx in 0..ts {
            let u = (lx as f32 + 0.5) * inv;
            let li = row_li + lx;
            let (n_lo, n_hi, wctx) = (
                periodic_fbm(u, v, 4, 3, s),
                periodic_fbm(u, v, 12, 3, s.wrapping_add(41)),
                worley_seed,
            );
            let (rgb, elev, rough, ao) = eval_terrain_layer_texel(layer, u, v, n_lo, n_hi, wctx);
            heights[li] = elev;
            roughs[li] = rough;
            aos[li] = ao;
            let dst = (row_dst + lx) * 4;
            albedo_px[dst] = linear_to_srgb_u8(rgb[0]);
            albedo_px[dst + 1] = linear_to_srgb_u8(rgb[1]);
            albedo_px[dst + 2] = linear_to_srgb_u8(rgb[2]);
            albedo_px[dst + 3] = quantize_u8(elev);
        }
    }
    bake_normal_rough_ao(
        ts,
        w,
        x0,
        y0,
        sp.normal_strength,
        heights,
        roughs,
        aos,
        nra_px,
    );
}

fn bake_detail_tile(
    ds: usize,
    seed32: u32,
    #[cfg(not(target_arch = "wasm32"))] hash_grid: &mut alloc::vec::Vec<f32>,
) -> Texture {
    let count = ds * ds;
    #[cfg(not(target_arch = "wasm32"))]
    let (n1_plane, worley_table) = {
        let mut n1_plane = vec![0.0f32; count];
        fast_noise::fill_periodic_fbm_plane(
            ds,
            8,
            3,
            seed32.wrapping_add(7_123),
            hash_grid,
            &mut n1_plane,
        );
        let wt = fast_noise::build_worley_table(14, seed32.wrapping_add(9_311));
        (n1_plane, wt)
    };
    let mut detail_h = vec![0.0f32; count];
    let mut detail_r = vec![0.5f32; count];
    let mut detail_ao = vec![1.0f32; count];
    let inv_d = 1.0 / ds as f32;
    #[cfg(not(target_arch = "wasm32"))]
    let mut worley_row = [(0.0f32, 0.0f32, 0.0f32); 256];
    for y in 0..ds {
        let v = (y as f32 + 0.5) * inv_d;
        #[cfg(not(target_arch = "wasm32"))]
        fast_noise::fill_worley_row(ds, v, 14, &worley_table, &mut worley_row[..ds]);
        #[allow(clippy::needless_range_loop)]
        for x in 0..ds {
            let li = y * ds + x;
            #[cfg(not(target_arch = "wasm32"))]
            let (n1, edge) = (n1_plane[li], worley_row[x].1);
            #[cfg(target_arch = "wasm32")]
            let (n1, edge) = {
                let u = (x as f32 + 0.5) * inv_d;
                (
                    periodic_fbm(u, v, 8, 3, seed32.wrapping_add(7_123)),
                    periodic_worley(u, v, 14, seed32.wrapping_add(9_311)).1,
                )
            };
            let dh = (0.55 * n1 + 0.45 * smoothstep(0.04, 0.26, edge)).clamp(0.0, 1.0);
            detail_h[li] = dh;
            detail_r[li] = (0.5 + (dh - 0.5) * 0.45).clamp(0.0, 1.0);
            detail_ao[li] = (0.76 + 0.24 * dh).clamp(0.55, 1.0);
        }
    }
    let mut detail_px = vec![0u8; count * 4];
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
    #[cfg(not(target_arch = "wasm32"))]
    let mut hash_grid = alloc::vec::Vec::new();
    #[cfg(not(target_arch = "wasm32"))]
    let mut n_lo_plane = vec![0.0f32; ts * ts];
    #[cfg(not(target_arch = "wasm32"))]
    let mut n_hi_plane = vec![0.0f32; ts * ts];
    let mut heights = vec![0.0f32; ts * ts];
    let mut roughs = vec![0.0f32; ts * ts];
    let mut aos = vec![1.0f32; ts * ts];
    let seed32 = (seed ^ (seed >> 32)) as u32;
    #[cfg(not(target_arch = "wasm32"))]
    SrgbThresholds::with_cached(|srgb_lut| {
        for layer in 0..TERRAIN_LAYER_COUNT {
            bake_layer_tile(
                layer,
                ts,
                w,
                seed32,
                srgb_lut,
                &mut hash_grid,
                &mut n_lo_plane,
                &mut n_hi_plane,
                &mut heights,
                &mut roughs,
                &mut aos,
                &mut albedo_px,
                &mut nra_px,
            );
        }
    });
    #[cfg(target_arch = "wasm32")]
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
        bake_detail_tile(
            ds,
            seed32,
            #[cfg(not(target_arch = "wasm32"))]
            &mut hash_grid,
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain_material::{
        linear_to_srgb_u8, TERRAIN_LAYER_DRY_RIDGE, TERRAIN_LAYER_GRASS, TERRAIN_LAYER_SNOW,
        TERRAIN_LAYER_WET_SOIL,
    };
    use simbiguity_math::float;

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

    /// Verifies `SrgbThresholds::encode` matches `linear_to_srgb_u8`
    /// bit-for-bit across all 255 thresholds, NaN, out-of-range values, and
    /// dense interior samples, and confirms `periodic_worley` matches the
    /// naive 9-`sqrt` reference formula bit-for-bit.
    #[test]
    fn fast_srgb_lut_and_worley_match_reference_bit_for_bit() {
        let lut = SrgbThresholds::build();
        for &edge in &[f32::NAN, -1.0, -0.0, 0.0, 0.003_130_8, 0.5, 1.0, 2.5] {
            assert_eq!(
                lut.encode(edge),
                linear_to_srgb_u8(edge),
                "sRGB LUT mismatch at edge {edge:?}"
            );
        }
        for &t in &lut.thresholds[..255] {
            let below = f32::from_bits(t.to_bits() - 1);
            assert_eq!(lut.encode(below), linear_to_srgb_u8(below));
            assert_eq!(lut.encode(t), linear_to_srgb_u8(t));
        }
        for i in 0..=4096 {
            let x = i as f32 / 4096.0;
            assert_eq!(lut.encode(x), linear_to_srgb_u8(x));
        }

        // Compare squared-distance `periodic_worley` against 9-sqrt reference.
        let ref_worley = |u: f32, v: f32, cells: u32, seed: u32| -> (f32, f32, f32) {
            let c = cells.max(2) as i32;
            let gx = u * c as f32;
            let gy = v * c as f32;
            let ix = float::floor(f64::from(gx)) as i32;
            let iy = float::floor(f64::from(gy)) as i32;
            let mut d1 = 9.0f32;
            let mut d2 = 9.0f32;
            let mut best_id = 0.5f32;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let cx = (ix + dx).rem_euclid(c) as u32;
                    let cy = (iy + dy).rem_euclid(c) as u32;
                    let ox = hash_u32(cx, cy, seed);
                    let oy = hash_u32(cx, cy, seed.wrapping_add(57));
                    let px = ((ix + dx) as f32 + 0.15 + 0.70 * ox) - gx;
                    let py = ((iy + dy) as f32 + 0.15 + 0.70 * oy) - gy;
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
        };
        for cells in [5u32, 8, 9, 14] {
            let table = fast_noise::build_worley_table(cells, 705);
            let mut row = [(0.0f32, 0.0f32, 0.0f32); 16];
            for ly in 0..16 {
                let v = (ly as f32 + 0.5) / 16.0;
                fast_noise::fill_worley_row(16, v, cells, &table, &mut row);
                for (lx, &row_val) in row.iter().enumerate() {
                    let u = (lx as f32 + 0.5) / 16.0;
                    let slow = ref_worley(u, v, cells, 705);
                    assert_eq!(row_val.0.to_bits(), slow.0.to_bits());
                    assert_eq!(row_val.1.to_bits(), slow.1.to_bits());
                    assert_eq!(row_val.2.to_bits(), slow.2.to_bits());
                }
            }
        }
    }
}
