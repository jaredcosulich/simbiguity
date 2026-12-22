//! Live front cutaway water-column temperature & sinking brine-plume texture baker.

use std::vec;

use simbiguity_core::Simulation;
use simbiguity_ice::IceColumn;
use simbiguity_math::float::{abs, exp, powf};
use simbiguity_render::Scene;
use simbiguity_texture::Noise;

use crate::textures::{lerp, lerp3, to_u8, IceTextures, CUTAWAY_H, CUTAWAY_W};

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

/// Bakes the live front cutaway water-column temperature & brine-plume texture.
#[inline(never)]
pub(crate) fn bake_cutaway_texture(
    scene: &mut Scene,
    textures: IceTextures,
    col: &IceColumn,
    noise: &Noise,
) {
    let s = col.state();
    let temps = &s.temp_c;
    let sals = &s.salinity_psu;
    let n_layers = temps.len().max(1);
    let w = CUTAWAY_W as usize;
    let h = CUTAWAY_H as usize;
    let mut pixels = vec![0u8; w * h * 4];

    let is_salty = sals.first().copied().unwrap_or(0.0) > 5.0;
    let brine_active = is_salty && s.brine_rejected_g_m2 > 1.0;

    for py in 0..h {
        let v = py as f64 / (h - 1) as f64;
        let depth_frac = 1.0 - v;
        let f_idx = depth_frac * (n_layers - 1) as f64;
        let i0 = (f_idx as usize).min(n_layers - 1);
        let i1 = (i0 + 1).min(n_layers - 1);
        let frac = f_idx - (i0 as f64);
        let temp = lerp(temps[i0], temps[i1], frac);
        let sal = lerp(sals[i0], sals[i1], frac);

        let base_col = water_temp_color(temp);
        let grid_line = {
            let d4 = (depth_frac * 4.0) % 1.0;
            if d4 < 0.018 || d4 > 0.982 {
                0.14
            } else {
                0.0
            }
        };

        for px in 0..w {
            let u = px as f64 / (w - 1) as f64;
            let mut rgb = base_col;

            if depth_frac > 0.92 {
                let bed_t = ((depth_frac - 0.92) / 0.08).clamp(0.0, 1.0);
                rgb = lerp3(rgb, [0.16, 0.15, 0.14], bed_t * 0.75);
            }

            if brine_active {
                let plume = noise.gradient(u * 9.0, v * 2.2 + 0.5, 9, 3);
                let streamer = exp(-abs(plume) * 14.0) * (1.0 - depth_frac * 0.55);
                let sal_boost = ((sal - 34.5) * 0.8 + 0.45).clamp(0.25, 1.0);
                rgb = lerp3(rgb, [0.72, 0.94, 1.0], streamer * 0.58 * sal_boost);
            } else {
                let col_n = noise.value(u * 22.0, v * 12.0, 22, 12);
                if col_n > 0.89 && depth_frac < 0.85 {
                    rgb = lerp3(rgb, [0.85, 0.95, 1.0], 0.45);
                }
            }

            let near_4c = exp(-((temp - 3.98) * (temp - 3.98)) / 0.25);
            if !is_salty && near_4c > 0.2 {
                rgb = lerp3(rgb, [0.22, 0.62, 0.68], near_4c * 0.24);
            }

            rgb = lerp3(rgb, [0.92, 0.97, 1.0], grid_line);

            let off = (py * w + px) * 4;
            pixels[off] = to_u8(rgb[0]);
            pixels[off + 1] = to_u8(rgb[1]);
            pixels[off + 2] = to_u8(rgb[2]);
            pixels[off + 3] = 255;
        }
    }

    if let Some(tex) = scene.textures.get_mut(textures.cutaway_albedo.0 as usize) {
        tex.pixels = pixels;
    }
}
