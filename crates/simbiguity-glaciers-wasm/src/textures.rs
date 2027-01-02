//! 128×128 upsampled alpine rock, snowfield, blue glacial ice, ELA contour,
//! historical retreat moraine, and scoured U-valley bedrock texture baking for
//! `simbiguity-glaciers-wasm`.

use std::vec;

use simbiguity_glaciers::Glacier;
use simbiguity_math::float::{abs, clamp_f64, sin, sqrt};
use simbiguity_render::{Scene, Texture, TextureId};

use crate::presets::{has_bed_carving, SceneKind, TerminusRecord, CELL_SIZE_M, GRID_N};

/// Dynamic texture resolution (upsampled ~3.3× from `GRID_N` for crisp
/// granite ridges, moraine arcs, crevasse ogives, and snowline contours
/// while staying sub-50 ms per bake in WASM).
pub const GLACIER_TEX_SIZE: u32 = 160;

/// Allocates one dynamic `GLACIER_TEX_SIZE × GLACIER_TEX_SIZE` sRGB texture.
pub(crate) fn create_surface_texture(scene: &mut Scene) -> TextureId {
    let pixels = vec![128u8; (GLACIER_TEX_SIZE * GLACIER_TEX_SIZE * 4) as usize];
    scene.add_texture(Texture {
        width: GLACIER_TEX_SIZE,
        height: GLACIER_TEX_SIZE,
        pixels,
        srgb: true,
    })
}

/// Deterministic micro-noise in `[-1, 1]` for alpine granite and scree texture.
#[inline]
fn hash_noise(tx: usize, tz: usize) -> f64 {
    let mut h = (tx as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (tz as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    ((h & 0xffff) as f64 / 32767.5) - 1.0
}

#[inline]
fn lerp_rgb(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    let u = clamp_f64(t, 0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * u,
        a[1] + (b[1] - a[1]) * u,
        a[2] + (b[2] - a[2]) * u,
    ]
}

#[inline]
fn to_u8(c: f64) -> u8 {
    (clamp_f64(c, 0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Bilinearly samples a `GRID_N × GRID_N` slice using precomputed corner
/// indices and weights.
#[inline]
fn sample_at(
    field: &[f64],
    i00: usize,
    i10: usize,
    i01: usize,
    i11: usize,
    tx: f64,
    tz: f64,
) -> f64 {
    let a = field[i00];
    let b = field[i10];
    let c = field[i01];
    let d = field[i11];
    let top = a + (b - a) * tx;
    let bot = c + (d - c) * tx;
    top + (bot - top) * tz
}

/// Shades exposed alpine valley terrain (meadow, scree, granite, and scoured U-trough bedrock).
fn shade_alpine_rock(b: f64, carved: f64, u: f64, v: f64, noise: f64) -> [f64; 3] {
    let valley_green = [0.27, 0.39, 0.23];
    let scree_ochre = [0.47, 0.44, 0.37];
    let granite_mid = [0.45, 0.47, 0.50];
    let alpine_dark = [0.32, 0.35, 0.40];

    let mut rock = if b < 2200.0 {
        lerp_rgb(valley_green, scree_ochre, (b - 1800.0) / 400.0)
    } else if b < 2850.0 {
        lerp_rgb(scree_ochre, granite_mid, (b - 2200.0) / 650.0)
    } else {
        lerp_rgb(granite_mid, alpine_dark, (b - 2850.0) / 700.0)
    };

    let strata = 0.04 * sin(b * 0.045) + 0.035 * noise;
    rock = [
        clamp_f64(rock[0] + strata, 0.0, 1.0),
        clamp_f64(rock[1] + strata, 0.0, 1.0),
        clamp_f64(rock[2] + strata, 0.0, 1.0),
    ];

    if carved > 3.0 {
        let polish = clamp_f64((carved - 3.0) / 55.0, 0.0, 1.0);
        let striation = 0.04 * sin(v * 220.0 + u * 8.0);
        let scoured = [0.67 + striation, 0.70 + striation, 0.74 + striation];
        rock = lerp_rgb(rock, scoured, polish * 0.85);
    }

    rock
}

/// Paints parabolic terminal-moraine retreat arcs onto exposed bedrock in Retreat mode.
fn overlay_retreat_moraines(
    mut rock: [f64; 3],
    wx: f64,
    wz: f64,
    history: &[TerminusRecord],
) -> [f64; 3] {
    for (rec_idx, rec) in history.iter().enumerate() {
        let dx_m = wx - rec.x_m;
        let dz_m = wz - rec.z_m;
        let arc_x = dx_m + 0.00024 * dz_m * dz_m;
        let dist = abs(arc_x);
        if dist < 95.0 && abs(dz_m) < 1250.0 {
            let band = 1.0 - dist / 95.0;
            let frac = if history.len() > 1 {
                rec_idx as f64 / (history.len() - 1) as f64
            } else {
                0.0
            };
            let moraine_col = lerp_rgb([0.68, 0.28, 0.14], [0.92, 0.62, 0.14], frac);
            rock = lerp_rgb(rock, moraine_col, band * 0.90);
        }
    }
    rock
}

/// Blends snow/firn above the ELA and blue glacial ice with ogive crevasses onto `rock`.
fn shade_glacial_ice(
    rock: [f64; 3],
    surf: f64,
    h: f64,
    ub: f64,
    ela: f64,
    u: f64,
    v: f64,
) -> [f64; 3] {
    let ice_cover = clamp_f64((h - 0.6) / 6.0, 0.0, 1.0);
    let accum_blend = clamp_f64((surf - (ela - 90.0)) / 240.0, 0.0, 1.0);
    let depth_tint = clamp_f64(h / 180.0, 0.0, 1.0);

    let thin_ice = [0.70, 0.86, 0.96];
    let deep_glacier_blue = [0.36, 0.68, 0.89];
    let ablation_ice = lerp_rgb(thin_ice, deep_glacier_blue, depth_tint);
    let firn_snow = [0.95, 0.97, 1.0];

    let mut ice_col = lerp_rgb(ablation_ice, firn_snow, accum_blend);

    let speed_yr = ub * simbiguity_glaciers::SECONDS_PER_YEAR;
    let ogive = sin(u * 68.0 - 16.0 * (v - 0.5) * (v - 0.5));
    let crevasse_strength = clamp_f64(speed_yr / 28.0, 0.0, 1.0) * (1.0 - 0.65 * accum_blend);
    let crevasse_tint = 0.07 * ogive * crevasse_strength;
    ice_col = [
        clamp_f64(ice_col[0] - crevasse_tint * 1.1, 0.0, 1.0),
        clamp_f64(ice_col[1] - crevasse_tint * 0.5, 0.0, 1.0),
        clamp_f64(ice_col[2] + crevasse_tint * 0.25, 0.0, 1.0),
    ];

    let edge_dust = (1.0 - clamp_f64((h - 1.0) / 14.0, 0.0, 1.0)) * (1.0 - accum_blend);
    ice_col = lerp_rgb(ice_col, [0.56, 0.58, 0.60], edge_dust * 0.45);

    lerp_rgb(rock, ice_col, ice_cover)
}

/// Precomputes column-axis bilinear indices, weights, normalized `u`, and world
/// `x` coordinate for each texel column in `0..GLACIER_TEX_SIZE`.
fn precompute_tex_x_table(
    inv_size: f64,
    span_m: f64,
) -> [(usize, usize, f64, f64, f64); GLACIER_TEX_SIZE as usize] {
    let mut x_tab = [(0usize, 0usize, 0.0_f64, 0.0_f64, 0.0_f64); GLACIER_TEX_SIZE as usize];
    for (tx, slot) in x_tab.iter_mut().enumerate() {
        let u = tx as f64 * inv_size;
        let wx = u * span_m;
        let gx = clamp_f64(u * (GRID_N - 1) as f64, 0.0, (GRID_N - 1) as f64);
        let x0 = (gx as usize).min(GRID_N - 1);
        let x1 = (x0 + 1).min(GRID_N - 1);
        let fx = gx - x0 as f64;
        *slot = (x0, x1, fx, u, wx);
    }
    x_tab
}

/// Bakes the alpine terrain + glacial ice + ELA contour + retreat moraines +
/// scoured bedrock albedo texture into `scene`.
pub(crate) fn bake_glacier_texture(
    scene: &mut Scene,
    tex_id: TextureId,
    kind: SceneKind,
    glacier: &Glacier,
    initial_bed: &[f64],
    history: &[TerminusRecord],
    hide_ice: bool,
) {
    let size = GLACIER_TEX_SIZE as usize;
    let bed = glacier.bed();
    let thick = glacier.thickness();
    let sliding = glacier.basal_sliding();
    let ela = glacier.effective_ela();
    let has_carving = has_bed_carving(bed, initial_bed);
    let inv_size = 1.0 / (size - 1) as f64;
    let span_m = (GRID_N - 1) as f64 * CELL_SIZE_M;
    let x_tab = precompute_tex_x_table(inv_size, span_m);

    let mut pixels = vec![255u8; size * size * 4];

    for tz in 0..size {
        let v = tz as f64 * inv_size;
        let wz = v * span_m;
        let gz = clamp_f64(v * (GRID_N - 1) as f64, 0.0, (GRID_N - 1) as f64);
        let z0 = (gz as usize).min(GRID_N - 1);
        let z1 = (z0 + 1).min(GRID_N - 1);
        let fz = gz - z0 as f64;
        let row0 = z0 * GRID_N;
        let row1 = z1 * GRID_N;
        for (tx, &(x0, x1, fx, u, wx)) in x_tab.iter().enumerate() {
            let i00 = row0 + x0;
            let i10 = row0 + x1;
            let i01 = row1 + x0;
            let i11 = row1 + x1;

            let b = sample_at(bed, i00, i10, i01, i11, fx, fz);
            let carved = if has_carving {
                let b0 = sample_at(initial_bed, i00, i10, i01, i11, fx, fz);
                (b0 - b).max(0.0)
            } else {
                0.0
            };
            let h = sample_at(thick, i00, i10, i01, i11, fx, fz);

            let mut rock = shade_alpine_rock(b, carved, u, v, hash_noise(tx, tz));
            if kind == SceneKind::Retreat {
                rock = overlay_retreat_moraines(rock, wx, wz, history);
            }

            let surf = b + h;
            let mut rgb = if !hide_ice && h > 0.6 {
                let ub = sample_at(sliding, i00, i10, i01, i11, fx, fz);
                shade_glacial_ice(rock, surf, h, ub, ela, u, v)
            } else {
                rock
            };

            let elev_for_ela = if hide_ice { b } else { surf };
            let ela_dist = abs(elev_for_ela - ela);
            if ela_dist < 16.0 && sin((u + v) * 90.0) > -0.15 {
                let w = (1.0 - ela_dist / 16.0) * 0.78;
                rgb = lerp_rgb(rgb, [0.96, 0.68, 0.14], w);
            }

            let off = (tz * size + tx) * 4;
            if carved > 0.0 {
                let ao = clamp_f64(1.0 - 0.06 * sqrt(carved / 120.0), 0.90, 1.0);
                pixels[off] = to_u8(rgb[0] * ao);
                pixels[off + 1] = to_u8(rgb[1] * ao);
                pixels[off + 2] = to_u8(rgb[2] * ao);
            } else {
                pixels[off] = to_u8(rgb[0]);
                pixels[off + 1] = to_u8(rgb[1]);
                pixels[off + 2] = to_u8(rgb[2]);
            }
            pixels[off + 3] = 255;
        }
    }

    if let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) {
        tex.pixels = pixels;
    }
}
