//! 128×128 bilinear volcanic surface and incandescent glow texture baking for
//! `simbiguity-lava-wasm`.

use std::vec;

#[cfg(not(target_arch = "wasm32"))]
use simbiguity_core::Simulation;
use simbiguity_lava::LavaFlow;
use simbiguity_math::float::{clamp_f64, floor};
use simbiguity_render::{Scene, Texture, TextureId};

use crate::blackbody::{cell_incandescence, BlackbodyLut};
use crate::presets::{CELL_SIZE_M, GRID_N};

/// Dynamic texture resolution (upsampled from `GRID_N` for smooth curved levées).
pub const LAVA_TEX_SIZE: u32 = 128;

/// Allocates one dynamic `LAVA_TEX_SIZE × LAVA_TEX_SIZE` sRGB texture in `scene`.
pub(crate) fn create_surface_texture(scene: &mut Scene) -> TextureId {
    let pixels = vec![40u8; (LAVA_TEX_SIZE * LAVA_TEX_SIZE * 4) as usize];
    scene.add_texture(Texture {
        width: LAVA_TEX_SIZE,
        height: LAVA_TEX_SIZE,
        pixels,
        srgb: true,
    })
}

/// Deterministic low-discrepancy volcanic scoria micro-noise in `[-1, 1]`.
#[inline]
fn rock_noise(tx: usize, tz: usize) -> f64 {
    let mut h = (tx as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (tz as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    let u = ((h >> 11) as f64) * (1.0 / ((1_u64 << 53) as f64));
    u * 2.0 - 1.0
}

/// Mutably borrows two distinct texture pixel buffers without allocating.
fn get_two_pixels_mut(
    textures: &mut [Texture],
    a: usize,
    b: usize,
) -> Option<(&mut Vec<u8>, &mut Vec<u8>)> {
    if a == b || a >= textures.len() || b >= textures.len() {
        return None;
    }
    if a < b {
        let (left, right) = textures.split_at_mut(b);
        Some((&mut left[a].pixels, &mut right[0].pixels))
    } else {
        let (left, right) = textures.split_at_mut(a);
        Some((&mut right[0].pixels, &mut left[b].pixels))
    }
}

/// Bilinear interpolation using precomputed corner indices and fractional weights
/// matching `LavaState::sample_bilinear` bit for bit.
#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn bilerp(field: &[f64], i00: usize, i10: usize, i01: usize, i11: usize, tx: f64, tz: f64) -> f64 {
    let v00 = field[i00];
    let v10 = field[i10];
    let v01 = field[i01];
    let v11 = field[i11];
    let top = v00 + (v10 - v00) * tx;
    let bot = v01 + (v11 - v01) * tx;
    top + (bot - top) * tz
}

/// Compact `wasm32` pixel evaluator delegating bilinear queries to `LavaFlow`
/// to avoid duplicating interpolation logic in WASM binaries.
#[cfg(target_arch = "wasm32")]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn bake_lava_pixel_wasm(
    tx: usize,
    tz: usize,
    wx: f64,
    wz: f64,
    primary: &LavaFlow,
    secondary: Option<&LavaFlow>,
    lut: &BlackbodyLut,
) -> ([u8; 4], [u8; 4]) {
    let bed = primary.bed_at(wx, wz);
    let h1 = primary.thickness_at(wx, wz);
    let (h, use_sec) = if let Some(sec) = secondary {
        let h2 = sec.thickness_at(wx, wz);
        if h2 > h1 {
            (h2, true)
        } else {
            (h1, false)
        }
    } else {
        (h1, false)
    };
    let elev_norm = clamp_f64(bed / 32.0, 0.0, 1.0);
    let rn = rock_noise(tx, tz);
    let grain = 0.018 * rn + 0.014 * rock_noise(tx / 2, tz / 2);
    let mut r = 0.31 + 0.12 * elev_norm + grain;
    let mut g = 0.29 + 0.10 * elev_norm + grain * 0.9;
    let mut b = 0.28 + 0.08 * elev_norm + grain * 0.8;
    if h <= 0.008 {
        return (
            [
                (clamp_f64(r, 0.0, 1.0) * 255.0) as u8,
                (clamp_f64(g, 0.0, 1.0) * 255.0) as u8,
                (clamp_f64(b, 0.0, 1.0) * 255.0) as u8,
                255,
            ],
            [10, 8, 9, 255],
        );
    }
    let src = if use_sec {
        secondary.unwrap_or(primary)
    } else {
        primary
    };
    let temp = src.temperature_at(wx, wz);
    let crust = src.crust_at(wx, wz);
    let (glow_s, glow_rgb) = cell_incandescence(h, temp, crust, tx / 3, tz / 3, lut);
    let cover = clamp_f64((h - 0.008) / 0.12, 0.0, 1.0);
    let crust_frac = clamp_f64(crust / h.max(0.01), 0.0, 1.0);
    let crust_r = 0.075 + 0.03 * (1.0 - crust_frac) + 0.012 * rn;
    let crust_g = 0.070 + 0.02 * (1.0 - crust_frac) + 0.010 * rn;
    let crust_b = 0.078 + 0.015 * (1.0 - crust_frac) + 0.010 * rn;
    r = r * (1.0 - cover) + clamp_f64(crust_r + glow_rgb[0] * 0.85, 0.0, 1.0) * cover;
    g = g * (1.0 - cover) + clamp_f64(crust_g + glow_rgb[1] * 0.72, 0.0, 1.0) * cover;
    b = b * (1.0 - cover) + clamp_f64(crust_b + glow_rgb[2] * 0.55, 0.0, 1.0) * cover;
    let terrain_rgba = [
        (clamp_f64(r, 0.0, 1.0) * 255.0) as u8,
        (clamp_f64(g, 0.0, 1.0) * 255.0) as u8,
        (clamp_f64(b, 0.0, 1.0) * 255.0) as u8,
        255,
    ];
    let glow_rgba = if glow_s > 0.025 && h > 0.02 {
        let edge_fade = clamp_f64((h - 0.02) / 0.14, 0.0, 1.0);
        [
            (clamp_f64(glow_rgb[0] * edge_fade, 0.0, 1.0) * 255.0) as u8,
            (clamp_f64(glow_rgb[1] * edge_fade, 0.0, 1.0) * 255.0) as u8,
            (clamp_f64(glow_rgb[2] * edge_fade, 0.0, 1.0) * 255.0) as u8,
            255,
        ]
    } else {
        [10, 8, 9, 255]
    };
    (terrain_rgba, glow_rgba)
}

/// Evaluates the `(terrain_rgba, glow_rgba)` bytes for one texture pixel
/// `(tx, tz)` using precomputed bilinear indices/weights, skipping
/// temperature/crust/incandescence work on dry pixels.
#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn bake_lava_pixel_precomp(
    tx: usize,
    tz: usize,
    row0: usize,
    row1: usize,
    x0: usize,
    x1: usize,
    fx: f64,
    fz: f64,
    coarse_grain: f64,
    primary: &LavaFlow,
    secondary: Option<&LavaFlow>,
    lut: &BlackbodyLut,
) -> ([u8; 4], [u8; 4]) {
    let ps = primary.state();
    let i00 = row0 + x0;
    let i10 = row0 + x1;
    let i01 = row1 + x0;
    let i11 = row1 + x1;

    let bed = bilerp(ps.bed(), i00, i10, i01, i11, fx, fz);
    let h1 = bilerp(ps.thickness(), i00, i10, i01, i11, fx, fz);
    let (h, use_sec) = if let Some(sec) = secondary {
        let h2 = bilerp(sec.state().thickness(), i00, i10, i01, i11, fx, fz);
        if h2 > h1 {
            (h2, true)
        } else {
            (h1, false)
        }
    } else {
        (h1, false)
    };

    let elev_norm = clamp_f64(bed / 32.0, 0.0, 1.0);
    let rn = rock_noise(tx, tz);
    let grain = 0.018 * rn + coarse_grain;

    let mut r = 0.31 + 0.12 * elev_norm + grain;
    let mut g = 0.29 + 0.10 * elev_norm + grain * 0.9;
    let mut b = 0.28 + 0.08 * elev_norm + grain * 0.8;

    if h <= 0.008 {
        let terrain_rgba = [
            (clamp_f64(r, 0.0, 1.0) * 255.0) as u8,
            (clamp_f64(g, 0.0, 1.0) * 255.0) as u8,
            (clamp_f64(b, 0.0, 1.0) * 255.0) as u8,
            255,
        ];
        return (terrain_rgba, [10, 8, 9, 255]);
    }

    let st = if use_sec {
        secondary.map_or(ps, Simulation::state)
    } else {
        ps
    };
    let temp = bilerp(st.temperature(), i00, i10, i01, i11, fx, fz);
    let crust = bilerp(st.crust(), i00, i10, i01, i11, fx, fz);

    let (glow_s, glow_rgb) = cell_incandescence(h, temp, crust, tx / 3, tz / 3, lut);

    let cover = clamp_f64((h - 0.008) / 0.12, 0.0, 1.0);
    let crust_frac = clamp_f64(crust / h.max(0.01), 0.0, 1.0);
    let crust_r = 0.075 + 0.03 * (1.0 - crust_frac) + 0.012 * rn;
    let crust_g = 0.070 + 0.02 * (1.0 - crust_frac) + 0.010 * rn;
    let crust_b = 0.078 + 0.015 * (1.0 - crust_frac) + 0.010 * rn;

    let lava_r = clamp_f64(crust_r + glow_rgb[0] * 0.85, 0.0, 1.0);
    let lava_g = clamp_f64(crust_g + glow_rgb[1] * 0.72, 0.0, 1.0);
    let lava_b = clamp_f64(crust_b + glow_rgb[2] * 0.55, 0.0, 1.0);

    r = r * (1.0 - cover) + lava_r * cover;
    g = g * (1.0 - cover) + lava_g * cover;
    b = b * (1.0 - cover) + lava_b * cover;

    let terrain_rgba = [
        (clamp_f64(r, 0.0, 1.0) * 255.0) as u8,
        (clamp_f64(g, 0.0, 1.0) * 255.0) as u8,
        (clamp_f64(b, 0.0, 1.0) * 255.0) as u8,
        255,
    ];

    let glow_rgba = if glow_s > 0.025 && h > 0.02 {
        let edge_fade = clamp_f64((h - 0.02) / 0.14, 0.0, 1.0);
        [
            (clamp_f64(glow_rgb[0] * edge_fade, 0.0, 1.0) * 255.0) as u8,
            (clamp_f64(glow_rgb[1] * edge_fade, 0.0, 1.0) * 255.0) as u8,
            (clamp_f64(glow_rgb[2] * edge_fade, 0.0, 1.0) * 255.0) as u8,
            255,
        ]
    } else {
        [10, 8, 9, 255]
    };

    (terrain_rgba, glow_rgba)
}

/// Bakes both the lit volcanic-flank + dark-crust albedo texture and the
/// incandescent black-body glow texture in place using smooth bilinear point
/// queries, reusing the existing texture pixel buffers without allocating.
pub(crate) fn bake_lava_textures(
    scene: &mut Scene,
    terrain_tex: TextureId,
    glow_tex: TextureId,
    primary: &LavaFlow,
    secondary: Option<&LavaFlow>,
    lut: &BlackbodyLut,
) {
    let ts = LAVA_TEX_SIZE as usize;
    let domain = (GRID_N as f64) * CELL_SIZE_M;
    let expected = ts * ts * 4;
    let Some((terrain_px, glow_px)) = get_two_pixels_mut(
        &mut scene.textures,
        terrain_tex.0 as usize,
        glow_tex.0 as usize,
    ) else {
        return;
    };
    if terrain_px.len() != expected {
        terrain_px.resize(expected, 0);
    }
    if glow_px.len() != expected {
        glow_px.resize(expected, 0);
    }

    #[cfg(target_arch = "wasm32")]
    {
        let step_w = domain / ts as f64;
        for tz in 0..ts {
            let wz = (tz as f64 + 0.5) * step_w;
            for tx in 0..ts {
                let wx = (tx as f64 + 0.5) * step_w;
                let off = (tz * ts + tx) * 4;
                let (t_rgba, g_rgba) =
                    bake_lava_pixel_wasm(tx, tz, wx, wz, primary, secondary, lut);
                terrain_px[off..off + 4].copy_from_slice(&t_rgba);
                glow_px[off..off + 4].copy_from_slice(&g_rgba);
            }
        }
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let max_idx = (GRID_N - 1) as f64;
        let step_w = domain / ts as f64;
        let mut x_coords = [(0usize, 0usize, 0.0f64); LAVA_TEX_SIZE as usize];
        for (tx, slot) in x_coords.iter_mut().enumerate() {
            let wx = (tx as f64 + 0.5) * step_w;
            let gx = clamp_f64(wx / CELL_SIZE_M - 0.5, 0.0, max_idx);
            let x0 = gx as usize;
            *slot = (x0, (x0 + 1).min(GRID_N - 1), gx - x0 as f64);
        }

        for tz in 0..ts {
            let wz = (tz as f64 + 0.5) * step_w;
            let gz = clamp_f64(wz / CELL_SIZE_M - 0.5, 0.0, max_idx);
            let z0 = gz as usize;
            let z1 = (z0 + 1).min(GRID_N - 1);
            let fz = gz - z0 as f64;
            let row0 = z0 * GRID_N;
            let row1 = z1 * GRID_N;
            for (tx, &(x0, x1, fx)) in x_coords.iter().enumerate() {
                let coarse = 0.014 * rock_noise(tx / 2, tz / 2);
                let off = (tz * ts + tx) * 4;
                let (t_rgba, g_rgba) = bake_lava_pixel_precomp(
                    tx, tz, row0, row1, x0, x1, fx, fz, coarse, primary, secondary, lut,
                );
                terrain_px[off..off + 4].copy_from_slice(&t_rgba);
                glow_px[off..off + 4].copy_from_slice(&g_rgba);
            }
        }
    }
}

/// Reference pre-change texture bake calling `bed_at`/`thickness_at`/
/// `temperature_at`/`crust_at` per pixel, used by legacy boot cost baselines.
#[cfg(test)]
pub(crate) fn bake_lava_textures_legacy(
    scene: &mut Scene,
    terrain_tex: TextureId,
    glow_tex: TextureId,
    primary: &LavaFlow,
    secondary: Option<&LavaFlow>,
    lut: &BlackbodyLut,
) {
    let ts = LAVA_TEX_SIZE as usize;
    let domain = (GRID_N as f64) * CELL_SIZE_M;
    let expected = ts * ts * 4;
    let Some((terrain_px, glow_px)) = get_two_pixels_mut(
        &mut scene.textures,
        terrain_tex.0 as usize,
        glow_tex.0 as usize,
    ) else {
        return;
    };
    if terrain_px.len() != expected {
        terrain_px.resize(expected, 0);
    }
    if glow_px.len() != expected {
        glow_px.resize(expected, 0);
    }
    for tz in 0..ts {
        let wz = (tz as f64 + 0.5) * (domain / ts as f64);
        for tx in 0..ts {
            let wx = (tx as f64 + 0.5) * (domain / ts as f64);
            let bed = primary.bed_at(wx, wz);
            let h1 = primary.thickness_at(wx, wz);
            let (h, temp, crust) = if let Some(sec) = secondary {
                let h2 = sec.thickness_at(wx, wz);
                if h2 > h1 {
                    (h2, sec.temperature_at(wx, wz), sec.crust_at(wx, wz))
                } else {
                    (h1, primary.temperature_at(wx, wz), primary.crust_at(wx, wz))
                }
            } else {
                (h1, primary.temperature_at(wx, wz), primary.crust_at(wx, wz))
            };
            let elev_norm = clamp_f64(bed / 32.0, 0.0, 1.0);
            let grain = 0.018 * rock_noise(tx, tz) + 0.014 * rock_noise(tx / 2, tz / 2);
            let mut r = 0.31 + 0.12 * elev_norm + grain;
            let mut g = 0.29 + 0.10 * elev_norm + grain * 0.9;
            let mut b = 0.28 + 0.08 * elev_norm + grain * 0.8;
            let (glow_s, glow_rgb) = cell_incandescence(h, temp, crust, tx / 3, tz / 3, lut);
            if h > 0.008 {
                let cover = clamp_f64((h - 0.008) / 0.12, 0.0, 1.0);
                let crust_frac = clamp_f64(crust / h.max(0.01), 0.0, 1.0);
                let crust_r = 0.075 + 0.03 * (1.0 - crust_frac) + 0.012 * rock_noise(tx, tz);
                let crust_g = 0.070 + 0.02 * (1.0 - crust_frac) + 0.010 * rock_noise(tx, tz);
                let crust_b = 0.078 + 0.015 * (1.0 - crust_frac) + 0.010 * rock_noise(tx, tz);
                r = r * (1.0 - cover) + clamp_f64(crust_r + glow_rgb[0] * 0.85, 0.0, 1.0) * cover;
                g = g * (1.0 - cover) + clamp_f64(crust_g + glow_rgb[1] * 0.72, 0.0, 1.0) * cover;
                b = b * (1.0 - cover) + clamp_f64(crust_b + glow_rgb[2] * 0.55, 0.0, 1.0) * cover;
            }
            let off = (tz * ts + tx) * 4;
            terrain_px[off..off + 4].copy_from_slice(&[
                (clamp_f64(r, 0.0, 1.0) * 255.0) as u8,
                (clamp_f64(g, 0.0, 1.0) * 255.0) as u8,
                (clamp_f64(b, 0.0, 1.0) * 255.0) as u8,
                255,
            ]);
            let glow_rgba = if glow_s > 0.025 && h > 0.02 {
                let edge_fade = clamp_f64((h - 0.02) / 0.14, 0.0, 1.0);
                [
                    (clamp_f64(glow_rgb[0] * edge_fade, 0.0, 1.0) * 255.0) as u8,
                    (clamp_f64(glow_rgb[1] * edge_fade, 0.0, 1.0) * 255.0) as u8,
                    (clamp_f64(glow_rgb[2] * edge_fade, 0.0, 1.0) * 255.0) as u8,
                    255,
                ]
            } else {
                [10, 8, 9, 255]
            };
            glow_px[off..off + 4].copy_from_slice(&glow_rgba);
        }
    }
}

/// Maps inclusive dirty grid-cell bounds `(min_ix, max_ix, min_iz, max_iz)` to
/// inclusive texel bounds `(tx_lo, tx_hi, tz_lo, tz_hi)` covering every 2×2
/// bilinear stencil that can touch a dirty cell.
fn dirty_texel_bounds(
    dirty_bounds: (usize, usize, usize, usize),
    ts: usize,
) -> (usize, usize, usize, usize) {
    let (min_ix, max_ix, min_iz, max_iz) = dirty_bounds;
    let scale = ts as f64 / GRID_N as f64;
    let tx_lo = if min_ix == 0 {
        0
    } else {
        (floor((min_ix as f64 - 0.5) * scale) as isize - 1).max(0) as usize
    };
    let tx_hi = if max_ix + 1 >= GRID_N {
        ts - 1
    } else {
        (floor((max_ix as f64 + 1.5) * scale) as usize + 2).min(ts - 1)
    };
    let tz_lo = if min_iz == 0 {
        0
    } else {
        (floor((min_iz as f64 - 0.5) * scale) as isize - 1).max(0) as usize
    };
    let tz_hi = if max_iz + 1 >= GRID_N {
        ts - 1
    } else {
        (floor((max_iz as f64 + 1.5) * scale) as usize + 2).min(ts - 1)
    };
    (tx_lo, tx_hi, tz_lo, tz_hi)
}

/// Re-bakes only the pixels whose bilinear 2×2 grid-cell stencil touches at
/// least one `dirty_cells` entry within inclusive grid bounds
/// `(min_ix, max_ix, min_iz, max_iz)`, writing in place and returning `true`
/// if at least one RGBA byte changed.
#[allow(clippy::too_many_arguments)]
pub(crate) fn bake_lava_textures_dirty(
    scene: &mut Scene,
    terrain_tex: TextureId,
    glow_tex: TextureId,
    primary: &LavaFlow,
    secondary: Option<&LavaFlow>,
    lut: &BlackbodyLut,
    dirty_cells: &[bool],
    dirty_bounds: (usize, usize, usize, usize),
) -> bool {
    let (min_ix, max_ix, min_iz, max_iz) = dirty_bounds;
    if min_ix > max_ix || min_iz > max_iz || dirty_cells.len() < GRID_N * GRID_N {
        return false;
    }
    let ts = LAVA_TEX_SIZE as usize;
    let domain = (GRID_N as f64) * CELL_SIZE_M;
    let expected = ts * ts * 4;
    let Some((terrain_px, glow_px)) = get_two_pixels_mut(
        &mut scene.textures,
        terrain_tex.0 as usize,
        glow_tex.0 as usize,
    ) else {
        return false;
    };
    if terrain_px.len() != expected || glow_px.len() != expected {
        bake_lava_textures(scene, terrain_tex, glow_tex, primary, secondary, lut);
        return true;
    }

    let (tx_lo, tx_hi, tz_lo, tz_hi) = dirty_texel_bounds(dirty_bounds, ts);
    let max_idx = (GRID_N - 1) as f64;
    let mut changed = false;
    for tz in tz_lo..=tz_hi {
        let wz = (tz as f64 + 0.5) * (domain / ts as f64);
        let gz = clamp_f64(wz / CELL_SIZE_M - 0.5, 0.0, max_idx);
        let z0 = gz as usize;
        let z1 = (z0 + 1).min(GRID_N - 1);
        #[cfg(not(target_arch = "wasm32"))]
        let fz = gz - z0 as f64;
        let row0 = z0 * GRID_N;
        let row1 = z1 * GRID_N;
        for tx in tx_lo..=tx_hi {
            let wx = (tx as f64 + 0.5) * (domain / ts as f64);
            let gx = clamp_f64(wx / CELL_SIZE_M - 0.5, 0.0, max_idx);
            let x0 = gx as usize;
            let x1 = (x0 + 1).min(GRID_N - 1);
            if !(dirty_cells[row0 + x0]
                || dirty_cells[row0 + x1]
                || dirty_cells[row1 + x0]
                || dirty_cells[row1 + x1])
            {
                continue;
            }
            let off = (tz * ts + tx) * 4;
            #[cfg(target_arch = "wasm32")]
            let (t_rgba, g_rgba) = bake_lava_pixel_wasm(tx, tz, wx, wz, primary, secondary, lut);
            #[cfg(not(target_arch = "wasm32"))]
            let (t_rgba, g_rgba) = bake_lava_pixel_precomp(
                tx,
                tz,
                row0,
                row1,
                x0,
                x1,
                gx - x0 as f64,
                fz,
                0.014 * rock_noise(tx / 2, tz / 2),
                primary,
                secondary,
                lut,
            );
            if terrain_px[off..off + 4] != t_rgba {
                terrain_px[off..off + 4].copy_from_slice(&t_rgba);
                changed = true;
            }
            if glow_px[off..off + 4] != g_rgba {
                glow_px[off..off + 4].copy_from_slice(&g_rgba);
                changed = true;
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{build_preset_flows, SceneKind};
    use crate::visual_cache::VisualInputCache;
    use simbiguity_core::{Seconds, Simulation};

    /// Verifies `dirty_texel_bounds` clamps full-grid bounds to `0..ts` and
    /// maps an interior cell to a tight sub-rectangle.
    #[test]
    fn dirty_texel_bounds_clamps_edges_and_narrows_interior() {
        let ts = LAVA_TEX_SIZE as usize;
        assert_eq!(
            dirty_texel_bounds((0, GRID_N - 1, 0, GRID_N - 1), ts),
            (0, ts - 1, 0, ts - 1)
        );
        let (x0, x1, z0, z1) = dirty_texel_bounds((12, 12, 20, 20), ts);
        assert!(x0 > 0 && x1 < ts - 1 && x0 < x1);
        assert!(z0 > 0 && z1 < ts - 1 && z0 < z1);
    }

    /// Verifies `bake_lava_textures_dirty` writes bit-identical pixels to a
    /// full `bake_lava_textures` pass, returns `false` when no cells are dirty,
    /// and reuses existing pixel buffers without reallocating.
    #[test]
    fn bake_lava_textures_dirty_matches_full_bake_and_skips_clean_ticks() {
        let (mut primary, secondary) =
            build_preset_flows(SceneKind::Channel).expect("channel flows");
        let lut = BlackbodyLut::new();

        let mut inc_scene = Scene::new();
        let inc_t = create_surface_texture(&mut inc_scene);
        let inc_g = create_surface_texture(&mut inc_scene);
        bake_lava_textures(
            &mut inc_scene,
            inc_t,
            inc_g,
            &primary,
            secondary.as_ref(),
            &lut,
        );
        let mut cache = VisualInputCache::capture(&primary, secondary.as_ref());

        // Clean tick performs zero changes.
        let clean = cache.diff_and_update(&primary, secondary.as_ref());
        assert!(!bake_lava_textures_dirty(
            &mut inc_scene,
            inc_t,
            inc_g,
            &primary,
            secondary.as_ref(),
            &lut,
            cache.dirty_cells(),
            clean.t_bounds,
        ));

        // Step active flow and compare incremental dirty bake against a full bake.
        let t_ptr_before = inc_scene.textures[inc_t.0 as usize].pixels.as_ptr();
        let g_ptr_before = inc_scene.textures[inc_g.0 as usize].pixels.as_ptr();
        primary.step(Seconds(6.0));
        let diff = cache.diff_and_update(&primary, secondary.as_ref());
        assert!(bake_lava_textures_dirty(
            &mut inc_scene,
            inc_t,
            inc_g,
            &primary,
            secondary.as_ref(),
            &lut,
            cache.dirty_cells(),
            diff.t_bounds,
        ));
        assert_eq!(
            inc_scene.textures[inc_t.0 as usize].pixels.as_ptr(),
            t_ptr_before
        );
        assert_eq!(
            inc_scene.textures[inc_g.0 as usize].pixels.as_ptr(),
            g_ptr_before
        );

        let mut full_scene = Scene::new();
        let full_t = create_surface_texture(&mut full_scene);
        let full_g = create_surface_texture(&mut full_scene);
        bake_lava_textures(
            &mut full_scene,
            full_t,
            full_g,
            &primary,
            secondary.as_ref(),
            &lut,
        );

        assert_eq!(
            inc_scene.textures[inc_t.0 as usize].pixels,
            full_scene.textures[full_t.0 as usize].pixels
        );
        assert_eq!(
            inc_scene.textures[inc_g.0 as usize].pixels,
            full_scene.textures[full_g.0 as usize].pixels
        );
    }
}
