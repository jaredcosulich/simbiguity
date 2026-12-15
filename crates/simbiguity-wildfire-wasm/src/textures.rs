//! Black-body incandescence LUT (`simbiguity-colour`) and PBR terrain albedo +
//! HDR emissive fireline texture baking for `simbiguity-wildfire-wasm`.

use alloc::vec;

use simbiguity_colour::blackbody_rgb;
use simbiguity_core::Simulation;
use simbiguity_math::float::{clamp_f64, exp, powf};
use simbiguity_render::{Scene, Texture, TextureId};
use simbiguity_wildfire::CellBurnState;

use crate::presets::{GRID_H, GRID_W};
use crate::scenes::WildfireScene;

/// Dynamic surface texture width (`192`, 2× upsampled from the `96`-wide grid).
pub const WILDFIRE_TEX_W: u32 = (GRID_W * 2) as u32;
/// Dynamic surface texture height (`144`, 2× upsampled from the `72`-tall grid).
pub const WILDFIRE_TEX_H: u32 = (GRID_H * 2) as u32;

const BB_LUT_LEN: usize = 64;
const BB_MIN_K: f64 = 850.0;
const BB_MAX_K: f64 = 1900.0;

/// Precomputed black-body RGB table powered by `simbiguity_colour::blackbody_rgb`.
pub struct BlackbodyLut {
    entries: [[f64; 3]; BB_LUT_LEN],
}

impl BlackbodyLut {
    /// Builds the 850 K – 1900 K flame/ember black-body lookup table.
    pub fn new() -> Self {
        let mut entries = [[0.0; 3]; BB_LUT_LEN];
        for (i, slot) in entries.iter_mut().enumerate() {
            let t = BB_MIN_K + (BB_MAX_K - BB_MIN_K) * (i as f64 / (BB_LUT_LEN - 1) as f64);
            let rgb = blackbody_rgb(t);
            let norm = clamp_f64((t - BB_MIN_K) / (BB_MAX_K - BB_MIN_K), 0.0, 1.0);
            let lum = powf(norm, 1.15);
            let hot = clamp_f64((t - 1450.0) / 450.0, 0.0, 1.0);
            *slot = [
                clamp_f64((rgb[0] * 1.15 + 0.18 * hot) * lum, 0.0, 1.0),
                clamp_f64((rgb[1] * 0.96 + 0.58 * hot * hot) * lum, 0.0, 1.0),
                clamp_f64((rgb[2] + 0.45 * hot * hot * hot) * lum, 0.0, 1.0),
            ];
        }
        Self { entries }
    }

    /// Samples linear RGB radiation colour for a temperature in Kelvin.
    pub fn sample(&self, temp_k: f64) -> [f64; 3] {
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

impl Default for BlackbodyLut {
    fn default() -> Self {
        Self::new()
    }
}

/// Allocates a `WILDFIRE_TEX_W × WILDFIRE_TEX_H` RGBA8 sRGB texture in `scene`.
pub fn create_surface_texture(scene: &mut Scene) -> TextureId {
    let pixels = vec![32u8; (WILDFIRE_TEX_W * WILDFIRE_TEX_H * 4) as usize];
    scene.add_texture(Texture {
        width: WILDFIRE_TEX_W,
        height: WILDFIRE_TEX_H,
        pixels,
        srgb: true,
    })
}

/// Maps a standard Anderson / Scott-Burgan fuel model code to an `[r, g, b]` cover albedo (`0..=1`).
pub fn base_fuel_rgb(code: u16) -> [f64; 3] {
    if code == 0 {
        // Cleared mineral-earth firebreak (warm sandy soil).
        [0.72, 0.65, 0.54]
    } else if code <= 3 || (101..=109).contains(&code) {
        // Cured dry grass (golden ochre).
        [0.64, 0.59, 0.34]
    } else if code <= 7 || (121..=149).contains(&code) {
        // Chaparral / dry brush (olive sage).
        [0.36, 0.42, 0.24]
    } else {
        // Timber / conifer litter (deep forest floor).
        [0.20, 0.30, 0.20]
    }
}

#[inline]
fn ground_grain(tx: usize, tz: usize) -> f64 {
    let mut h = (tx as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (tz as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    let u = ((h >> 11) as f64) * (1.0 / ((1_u64 << 53) as f64));
    (u * 2.0 - 1.0) * 0.045
}

/// Bakes both the terrain PBR albedo texture (fuel cover, mineral-earth firebreaks,
/// wet drops, ash/charcoal scars, smoldering edges) and the HDR black-body flame
/// glow texture from the current [`WildfireScene`].
pub fn bake_wildfire_textures(
    scene: &mut Scene,
    terrain_tex: TextureId,
    glow_tex: TextureId,
    ws: &WildfireScene,
    lut: &BlackbodyLut,
) {
    let tw = WILDFIRE_TEX_W as usize;
    let th = WILDFIRE_TEX_H as usize;
    let mut terrain_px = vec![0u8; tw * th * 4];
    let mut glow_px = vec![0u8; tw * th * 4];

    let burns = ws.fire.burn_states();
    let flames = ws.fire.flame_length_map();
    let arrival = ws.fire.arrival_times();
    let fuels = ws.fire.fuel_codes();
    let moisture = &ws.moisture_f64;
    let now_s = ws.fire.state().elapsed_s;
    let base_m = ws.dead_moisture;

    for tz in 0..th {
        let iz = (tz * GRID_H / th).min(GRID_H - 1);
        for tx in 0..tw {
            let ix = (tx * GRID_W / tw).min(GRID_W - 1);
            let idx = iz * GRID_W + ix;
            let off = (tz * tw + tx) * 4;
            let grain = ground_grain(tx, tz);

            let (tr, tg, tb, gr, gg, gb) = match burns[idx] {
                CellBurnState::Burning => {
                    let fl = clamp_f64(flames[idx] / 3.2, 0.0, 1.0);
                    let temp_k = 1150.0 + fl * 750.0;
                    let bb = lut.sample(temp_k);
                    (
                        clamp_f64(0.16 + bb[0] * 0.84, 0.0, 1.0),
                        clamp_f64(0.08 + bb[1] * 0.78, 0.0, 1.0),
                        clamp_f64(0.04 + bb[2] * 0.55, 0.0, 1.0),
                        bb[0],
                        bb[1],
                        bb[2],
                    )
                }
                CellBurnState::Burned => {
                    // Freshly burned charcoal retains a warm smoldering ember glow that cools into ash.
                    let age = (now_s - arrival[idx]).max(0.0);
                    let ember = exp(-age / 24.0);
                    let bb = lut.sample(850.0 + ember * 340.0);
                    let ash = 0.085 + 0.025 * (1.0 - ember) + grain * 0.5;
                    (
                        clamp_f64(ash + bb[0] * 0.55 * ember, 0.0, 1.0),
                        clamp_f64(ash * 0.94 + bb[1] * 0.35 * ember, 0.0, 1.0),
                        clamp_f64(ash * 0.90 + bb[2] * 0.20 * ember, 0.0, 1.0),
                        bb[0] * 0.35 * ember,
                        bb[1] * 0.20 * ember,
                        bb[2] * 0.10 * ember,
                    )
                }
                CellBurnState::Unburned => {
                    let mut rgb = base_fuel_rgb(fuels[idx]);
                    rgb[0] += grain;
                    rgb[1] += grain * 0.9;
                    rgb[2] += grain * 0.7;

                    // Dampened water/retardant drop zones shift toward cool wet slate-blue.
                    let excess_m = moisture[idx] - base_m;
                    if excess_m > 0.06 && fuels[idx] != 0 {
                        let wt = clamp_f64(excess_m * 1.9, 0.0, 0.68);
                        rgb[0] = rgb[0] * (1.0 - wt) + 0.22 * wt;
                        rgb[1] = rgb[1] * (1.0 - wt) + 0.44 * wt;
                        rgb[2] = rgb[2] * (1.0 - wt) + 0.64 * wt;
                    }
                    (
                        clamp_f64(rgb[0], 0.0, 1.0),
                        clamp_f64(rgb[1], 0.0, 1.0),
                        clamp_f64(rgb[2], 0.0, 1.0),
                        0.0,
                        0.0,
                        0.0,
                    )
                }
            };

            terrain_px[off] = (tr * 255.0) as u8;
            terrain_px[off + 1] = (tg * 255.0) as u8;
            terrain_px[off + 2] = (tb * 255.0) as u8;
            terrain_px[off + 3] = 255;

            glow_px[off] = (clamp_f64(gr, 0.0, 1.0) * 255.0) as u8;
            glow_px[off + 1] = (clamp_f64(gg, 0.0, 1.0) * 255.0) as u8;
            glow_px[off + 2] = (clamp_f64(gb, 0.0, 1.0) * 255.0) as u8;
            glow_px[off + 3] = 255;
        }
    }

    if let Some(tex) = scene.textures.get_mut(terrain_tex.0 as usize) {
        tex.pixels = terrain_px;
    }
    if let Some(tex) = scene.textures.get_mut(glow_tex.0 as usize) {
        tex.pixels = glow_px;
    }
}
