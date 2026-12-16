//! Black-body incandescence LUT (`simbiguity-colour`) and 128×128 bilinear
//! surface + incandescent glow texture baking for `simbiguity-lava-wasm`.

use std::vec;

use simbiguity_colour::blackbody_rgb;
use simbiguity_lava::{crust_surface_temp, open_crust_fraction, LavaFlow};
use simbiguity_math::float::{clamp_f64, powf, sin};
use simbiguity_render::{Scene, Texture, TextureId};

use crate::presets::{CELL_SIZE_M, GRID_N};

/// Dynamic texture resolution (upsampled from `GRID_N` for smooth curved levées).
pub const LAVA_TEX_SIZE: u32 = 128;

/// Number of precomputed entries in the `simbiguity-colour` black-body LUT.
const BB_LUT_LEN: usize = 128;
pub(crate) const BB_MIN_K: f64 = 750.0;
const BB_MAX_K: f64 = 1550.0;

/// Precomputed black-body RGB table powered by `simbiguity_colour::blackbody_rgb`.
pub(crate) struct BlackbodyLut {
    entries: [[f64; 3]; BB_LUT_LEN],
}

impl BlackbodyLut {
    /// Builds the 750 K – 1550 K incandescent black-body table from
    /// `simbiguity_colour::blackbody_rgb`.
    pub(crate) fn new() -> Self {
        let mut entries = [[0.0; 3]; BB_LUT_LEN];
        for (i, slot) in entries.iter_mut().enumerate() {
            let t = BB_MIN_K + (BB_MAX_K - BB_MIN_K) * (i as f64 / (BB_LUT_LEN - 1) as f64);
            let rgb = blackbody_rgb(t);
            // Visible incandescence rises steeply above ~800 K (Wien tail);
            // the hottest molten core (>1380 K) shifts from orange into bright yellow-gold.
            let norm = clamp_f64((t - BB_MIN_K) / (BB_MAX_K - BB_MIN_K), 0.0, 1.0);
            let lum = powf(norm, 1.35);
            let hot = clamp_f64((t - 1260.0) / 200.0, 0.0, 1.0);
            *slot = [
                clamp_f64((rgb[0] * 1.15 + 0.15 * hot) * lum, 0.0, 1.0),
                clamp_f64((rgb[1] * 0.95 + 0.62 * hot * hot) * lum, 0.0, 1.0),
                clamp_f64((rgb[2] + 0.42 * hot * hot * hot) * lum, 0.0, 1.0),
            ];
        }
        Self { entries }
    }

    #[inline]
    pub(crate) fn sample(&self, temp_k: f64) -> [f64; 3] {
        if temp_k <= BB_MIN_K {
            return [0.0, 0.0, 0.0];
        }
        let u = clamp_f64((temp_k - BB_MIN_K) / (BB_MAX_K - BB_MIN_K), 0.0, 1.0);
        let f = u * (BB_LUT_LEN - 1) as f64;
        let i0 = (f as usize).min(BB_LUT_LEN - 1);
        let i1 = (i0 + 1).min(BB_LUT_LEN - 1);
        let frac = f - i0 as f64;
        let a = self.entries[i0];
        let b = self.entries[i1];
        [
            a[0] + (b[0] - a[0]) * frac,
            a[1] + (b[1] - a[1]) * frac,
            a[2] + (b[2] - a[2]) * frac,
        ]
    }
}

/// Computes the glowing surface incandescence strength (`0..=1`) and effective
/// radiating colour from core temperature and crust thickness.
#[inline]
pub(crate) fn cell_incandescence(
    h: f64,
    temp_k: f64,
    crust_m: f64,
    ix: usize,
    iz: usize,
    lut: &BlackbodyLut,
) -> (f64, [f64; 3]) {
    if h <= 0.02 || temp_k <= BB_MIN_K {
        return (0.0, [0.0, 0.0, 0.0]);
    }
    let f_open = open_crust_fraction(crust_m);
    let t_crust = crust_surface_temp(temp_k, crust_m, 295.0);
    // Subtle ropy pahoehoe fissure modulation so crusted channels show glowing cracks.
    let fissure = 0.5 + 0.5 * sin(ix as f64 * 1.7 + sin(iz as f64 * 1.3));
    let crack_boost = if crust_m > 0.03 {
        f_open * (0.65 + 0.70 * fissure)
    } else {
        1.0
    };
    let core_rgb = lut.sample(temp_k);
    let skin_rgb = lut.sample(t_crust);
    let w_open = clamp_f64(crack_boost, 0.0, 1.0);
    let rgb = [
        core_rgb[0] * w_open + skin_rgb[0] * (1.0 - w_open),
        core_rgb[1] * w_open + skin_rgb[1] * (1.0 - w_open),
        core_rgb[2] * w_open + skin_rgb[2] * (1.0 - w_open),
    ];
    let strength = rgb[0].max(rgb[1]).max(rgb[2]);
    (strength, rgb)
}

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

/// Bilinearly samples combined `(bed, thickness, temp, crust)` at world metres `(wx, wz)`.
#[inline]
fn sample_combined(
    wx: f64,
    wz: f64,
    primary: &LavaFlow,
    secondary: Option<&LavaFlow>,
) -> (f64, f64, f64, f64) {
    let bed = primary.bed_at(wx, wz);
    let h1 = primary.thickness_at(wx, wz);
    if let Some(sec) = secondary {
        let h2 = sec.thickness_at(wx, wz);
        if h2 > h1 {
            return (bed, h2, sec.temperature_at(wx, wz), sec.crust_at(wx, wz));
        }
    }
    (
        bed,
        h1,
        primary.temperature_at(wx, wz),
        primary.crust_at(wx, wz),
    )
}

/// Bakes both the lit volcanic-flank + dark-crust albedo texture and the
/// incandescent black-body glow texture using smooth bilinear point queries.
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
    let mut terrain_px = vec![0u8; ts * ts * 4];
    let mut glow_px = vec![0u8; ts * ts * 4];

    for tz in 0..ts {
        let wz = (tz as f64 + 0.5) * (domain / ts as f64);
        for tx in 0..ts {
            let wx = (tx as f64 + 0.5) * (domain / ts as f64);
            let idx = tz * ts + tx;
            let (bed, h, temp, crust) = sample_combined(wx, wz, primary, secondary);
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

                let lava_r = clamp_f64(crust_r + glow_rgb[0] * 0.85, 0.0, 1.0);
                let lava_g = clamp_f64(crust_g + glow_rgb[1] * 0.72, 0.0, 1.0);
                let lava_b = clamp_f64(crust_b + glow_rgb[2] * 0.55, 0.0, 1.0);

                r = r * (1.0 - cover) + lava_r * cover;
                g = g * (1.0 - cover) + lava_g * cover;
                b = b * (1.0 - cover) + lava_b * cover;
            }

            let off = idx * 4;
            terrain_px[off] = (clamp_f64(r, 0.0, 1.0) * 255.0) as u8;
            terrain_px[off + 1] = (clamp_f64(g, 0.0, 1.0) * 255.0) as u8;
            terrain_px[off + 2] = (clamp_f64(b, 0.0, 1.0) * 255.0) as u8;
            terrain_px[off + 3] = 255;

            if glow_s > 0.025 && h > 0.02 {
                let edge_fade = clamp_f64((h - 0.02) / 0.14, 0.0, 1.0);
                glow_px[off] = (clamp_f64(glow_rgb[0] * edge_fade, 0.0, 1.0) * 255.0) as u8;
                glow_px[off + 1] = (clamp_f64(glow_rgb[1] * edge_fade, 0.0, 1.0) * 255.0) as u8;
                glow_px[off + 2] = (clamp_f64(glow_rgb[2] * edge_fade, 0.0, 1.0) * 255.0) as u8;
                glow_px[off + 3] = 255;
            } else {
                glow_px[off] = 10;
                glow_px[off + 1] = 8;
                glow_px[off + 2] = 9;
                glow_px[off + 3] = 255;
            }
        }
    }

    if let Some(tex) = scene.textures.get_mut(terrain_tex.0 as usize) {
        tex.pixels = terrain_px;
    }
    if let Some(tex) = scene.textures.get_mut(glow_tex.0 as usize) {
        tex.pixels = glow_px;
    }
}
