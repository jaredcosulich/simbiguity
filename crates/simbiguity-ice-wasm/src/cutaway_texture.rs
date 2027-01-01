//! Live front cutaway water-column temperature & sinking brine-plume texture baker.

use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_ice::IceColumn;
use simbiguity_math::float::{abs, exp, powf};
use simbiguity_render::Scene;
use simbiguity_texture::Noise;

use crate::textures::{lerp, lerp3, to_u8, IceTextures, CUTAWAY_H, CUTAWAY_W};

/// Lazily-populated static noise fields for the cutaway water-column wall.
///
/// Both fields depend only on the immutable scene [`Noise`] seed and pixel
/// coordinates, so computing each once eliminates 32,768 noise evaluations per
/// live tick while staying byte-identical to a fresh bake.
pub(crate) struct CutawayNoiseCache {
    brine_streamer: Vec<f64>,
    sparkle: Vec<u8>,
}

impl CutawayNoiseCache {
    /// Creates an empty cache; each field is populated on first use of its mode.
    #[cold]
    pub(crate) fn new() -> Self {
        Self {
            brine_streamer: Vec::new(),
            sparkle: Vec::new(),
        }
    }

    #[cold]
    #[inline(never)]
    fn ensure_brine_streamer(&mut self, noise: &Noise) {
        let w = CUTAWAY_W as usize;
        let h = CUTAWAY_H as usize;
        self.brine_streamer.resize(w * h, 0.0);
        for (idx, dst) in self.brine_streamer.iter_mut().enumerate() {
            let u = (idx % w) as f64 / (w - 1) as f64;
            let v = (idx / w) as f64 / (h - 1) as f64;
            let plume = noise.gradient(u * 9.0, v * 2.2 + 0.5, 9, 3);
            *dst = exp(-abs(plume) * 14.0) * (1.0 - (1.0 - v) * 0.55);
        }
    }

    #[cold]
    #[inline(never)]
    fn ensure_sparkle(&mut self, noise: &Noise) {
        let w = CUTAWAY_W as usize;
        let h = CUTAWAY_H as usize;
        self.sparkle.resize(w * h, 0);
        for (idx, dst) in self.sparkle.iter_mut().enumerate() {
            let u = (idx % w) as f64 / (w - 1) as f64;
            let v = (idx / w) as f64 / (h - 1) as f64;
            *dst = u8::from((1.0 - v) < 0.85 && noise.value(u * 22.0, v * 12.0, 22, 12) > 0.89);
        }
    }
}

/// Maps water temperature (`-2 °C..+8 °C`) to a crisp scientific thermal colour
/// ramp on the front cutaway wall:
/// - `−2 °C`: frosty polar indigo-violet
/// - `0 °C`: pale icy cyan
/// - `4 °C`: rich deep warm-teal / amber-emerald density-maximum band
/// - `8 °C`: warm autumn ochre-coral
pub(crate) fn water_temp_color(temp_c: f64) -> [f64; 3] {
    if temp_c <= 0.0 {
        let t = ((temp_c + 2.0) / 2.0).clamp(0.0, 1.0);
        lerp3([0.11, 0.24, 0.58], [0.45, 0.80, 0.94], t)
    } else if temp_c <= 4.0 {
        let t = (temp_c / 4.0).clamp(0.0, 1.0);
        lerp3([0.45, 0.80, 0.94], [0.10, 0.44, 0.56], powf(t, 0.85))
    } else {
        let t = ((temp_c - 4.0) / 5.0).clamp(0.0, 1.0);
        lerp3([0.10, 0.44, 0.56], [0.74, 0.44, 0.22], t)
    }
}

struct CutawayRowStyle {
    row_base: [f64; 3],
    apply_4c: bool,
    near_4c: f64,
    grid_line: f64,
}

#[inline(never)]
fn finish_cutaway_rgba(mut rgb: [f64; 3], style: &CutawayRowStyle) -> [u8; 4] {
    if style.apply_4c {
        rgb = lerp3(rgb, [0.22, 0.62, 0.68], style.near_4c * 0.24);
    }
    rgb = lerp3(rgb, [0.92, 0.97, 1.0], style.grid_line);
    [to_u8(rgb[0]), to_u8(rgb[1]), to_u8(rgb[2]), 255]
}

#[inline]
fn fill_brine_cutaway_row(
    row_pixels: &mut [u8],
    streamers: &[f64],
    sal: f64,
    style: &CutawayRowStyle,
) {
    let sal_boost = ((sal - 34.5) * 0.8 + 0.45).clamp(0.25, 1.0);
    for (&streamer, px_out) in streamers.iter().zip(row_pixels.chunks_exact_mut(4)) {
        let rgb = lerp3(
            style.row_base,
            [0.72, 0.94, 1.0],
            streamer * 0.58 * sal_boost,
        );
        let rgba = finish_cutaway_rgba(rgb, style);
        px_out[0] = rgba[0];
        px_out[1] = rgba[1];
        px_out[2] = rgba[2];
        px_out[3] = rgba[3];
    }
}

#[inline]
fn fill_freshwater_cutaway_row(row_pixels: &mut [u8], sparkles: &[u8], style: &CutawayRowStyle) {
    let plain_rgba = finish_cutaway_rgba(style.row_base, style);
    let sparkle_rgba = finish_cutaway_rgba(lerp3(style.row_base, [0.85, 0.95, 1.0], 0.45), style);
    for (&has_sparkle, px_out) in sparkles.iter().zip(row_pixels.chunks_exact_mut(4)) {
        let rgba = if has_sparkle != 0 {
            sparkle_rgba
        } else {
            plain_rgba
        };
        px_out[0] = rgba[0];
        px_out[1] = rgba[1];
        px_out[2] = rgba[2];
        px_out[3] = rgba[3];
    }
}

/// Bakes the live front cutaway water-column temperature & brine-plume texture
/// using cached static noise fields (byte-identical to an uncached bake).
#[cold]
#[inline(never)]
pub(crate) fn bake_cutaway_texture(
    scene: &mut Scene,
    textures: IceTextures,
    col: &IceColumn,
    noise: &Noise,
    cache: &mut CutawayNoiseCache,
) {
    let s = col.state();
    let temps = &s.temp_c;
    let sals = &s.salinity_psu;
    let n_layers = temps.len().max(1);
    let w = CUTAWAY_W as usize;
    let h = CUTAWAY_H as usize;

    let is_salty = sals.first().copied().unwrap_or(0.0) > 5.0;
    let brine_active = is_salty && s.brine_rejected_g_m2 > 1.0;

    if brine_active {
        if cache.brine_streamer.is_empty() {
            cache.ensure_brine_streamer(noise);
        }
    } else if cache.sparkle.is_empty() {
        cache.ensure_sparkle(noise);
    }

    let Some(tex) = scene.textures.get_mut(textures.cutaway_albedo.0 as usize) else {
        return;
    };
    tex.pixels.resize(w * h * 4, 0);
    let pixels = &mut tex.pixels;

    for py in 0..h {
        let v = py as f64 / (h - 1) as f64;
        let depth_frac = 1.0 - v;
        let f_idx = depth_frac * (n_layers - 1) as f64;
        let i0 = (f_idx as usize).min(n_layers - 1);
        let i1 = (i0 + 1).min(n_layers - 1);
        let frac = f_idx - (i0 as f64);
        let temp = lerp(temps[i0], temps[i1], frac);
        let sal = lerp(sals[i0], sals[i1], frac);

        let mut row_base = water_temp_color(temp);
        if depth_frac > 0.92 {
            let bed_t = ((depth_frac - 0.92) / 0.08).clamp(0.0, 1.0);
            row_base = lerp3(row_base, [0.16, 0.15, 0.14], bed_t * 0.75);
        }

        let grid_line = {
            let d4 = (depth_frac * 4.0) % 1.0;
            if d4 < 0.018 || d4 > 0.982 {
                0.14
            } else {
                0.0
            }
        };
        let near_4c = exp(-((temp - 3.98) * (temp - 3.98)) / 0.25);
        let style = CutawayRowStyle {
            row_base,
            apply_4c: !is_salty && near_4c > 0.2,
            near_4c,
            grid_line,
        };
        let row_off = py * w;
        let row_pixels = &mut pixels[row_off * 4..(row_off + w) * 4];
        if brine_active {
            fill_brine_cutaway_row(
                row_pixels,
                &cache.brine_streamer[row_off..row_off + w],
                sal,
                &style,
            );
        } else {
            fill_freshwater_cutaway_row(row_pixels, &cache.sparkle[row_off..row_off + w], &style);
        }
    }
}
