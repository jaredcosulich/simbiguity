//! Live dispersive RGB caustic lightmap baking and outdoor sunlit `SkyIbl`
//! lighting for the 3D pool and pebble creek scene.

use simbiguity_math::{float, Vec3};
use simbiguity_optics::SpectralCausticMap;
use simbiguity_render::{Daylight, Scene, SkyIbl, Texture};

use crate::caustics_geometry::{CreekStoneRecord, COPING_HEIGHT};
use crate::caustics_textures::{hash_2d, sun_rgb_for_altitude, SrgbLut};

/// Pope & Fry (1997) pure-water absorption coefficients `σ_a` (m⁻¹) for RGB.
pub(crate) const WATER_SIGMA_A: [f64; 3] = [0.430_783, 0.072_571, 0.040_822];

/// Computes Beer–Lambert RGB transmittance `exp(-σ_a * depth * path_scale)`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn beer_lambert_rgb(depth: f64, path_scale: f64) -> [f64; 3] {
    [
        float::exp(-WATER_SIGMA_A[0] * depth * path_scale),
        float::exp(-WATER_SIGMA_A[1] * depth * path_scale),
        float::exp(-WATER_SIGMA_A[2] * depth * path_scale),
    ]
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn write_srgb_pixel(px: &mut [u8], rgb: [f64; 3], srgb_lut: &SrgbLut) {
    if px.len() >= 4 {
        px[0] = srgb_lut.lookup(rgb[0]);
        px[1] = srgb_lut.lookup(rgb[1]);
        px[2] = srgb_lut.lookup(rgb[2]);
        px[3] = 255;
    }
}

/// Bakes the live dispersive RGB floor caustic texture with Beer–Lambert
/// absorption and solar altitude tint onto `tex`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn bake_floor_caustics_texture(
    tex: &mut Texture,
    base_albedo: &[[f64; 3]],
    spectral: &SpectralCausticMap,
    beer_floor: [f64; 3],
    sun_tint: [f64; 3],
    tex_w: usize,
    tex_h: usize,
    srgb_lut: &SrgbLut,
) {
    let count = (tex_w * tex_h)
        .min(base_albedo.len())
        .min(spectral.channels[0].len())
        .min(spectral.channels[1].len())
        .min(spectral.channels[2].len())
        .min(tex.pixels.len() / 4);
    let fr = spectral.flat_irradiance[0].max(1e-6);
    let fg = spectral.flat_irradiance[1].max(1e-6);
    let fb = spectral.flat_irradiance[2].max(1e-6);
    let ch0 = &spectral.channels[0][..count];
    let ch1 = &spectral.channels[1][..count];
    let ch2 = &spectral.channels[2][..count];
    let glow_k = [
        0.48 + 0.52 * beer_floor[0],
        0.48 + 0.52 * beer_floor[1],
        0.48 + 0.52 * beer_floor[2],
    ];
    let pixels = &mut tex.pixels[..count * 4];
    for (idx, (&alb, px)) in base_albedo
        .iter()
        .take(count)
        .zip(pixels.chunks_exact_mut(4))
        .enumerate()
    {
        let r_ratio = ch0[idx] / fr;
        let g_ratio = ch1[idx] / fg;
        let b_ratio = ch2[idx] / fb;
        let mean_r = (r_ratio + g_ratio + b_ratio) * (1.0 / 3.0);
        let ratios = [r_ratio, g_ratio, b_ratio];
        let mut out_rgb = [0.0_f64; 3];
        for c in 0..3 {
            let disp_diff = (ratios[c] - mean_r) * 1.45;
            let ratio = (mean_r + disp_diff).max(0.0);
            let direct = 0.22 + 0.78 * ratio;
            let lin = if ratio > 0.95 {
                let filament = ratio - 0.95;
                let caustic_glow = filament / (1.0 + 0.26 * filament);
                (alb[c] * direct * beer_floor[c] + caustic_glow * glow_k[c] * 0.92) * sun_tint[c]
            } else {
                (alb[c] * direct * beer_floor[c]) * sun_tint[c]
            };
            out_rgb[c] = lin / (0.64 + 0.48 * lin.max(0.0));
        }
        write_srgb_pixel(px, out_rgb, srgb_lut);
    }
}

/// Modulates submerged 3D river cobble materials by local caustic irradiance
/// and Beer–Lambert depth attenuation.
#[allow(clippy::too_many_arguments)]
pub(crate) fn update_creek_cobble_caustics(
    scene: &mut Scene,
    creek_stone_nodes: &[CreekStoneRecord],
    span: f64,
    nx: usize,
    ny: usize,
    spectral: &SpectralCausticMap,
    beer_floor: [f64; 3],
    sun_tint: [f64; 3],
) {
    let half = span * 0.5;
    let fr = spectral.flat_irradiance[0].max(1e-6);
    let fg = spectral.flat_irradiance[1].max(1e-6);
    let fb = spectral.flat_irradiance[2].max(1e-6);
    for &(node, rx, rz, _, _, _, _, base_col) in creek_stone_nodes {
        let ci = (float::clamp_f64((rx + half) / span, 0.0, 0.999) * nx as f64) as usize;
        let cj = (float::clamp_f64((rz + half) / span, 0.0, 0.999) * ny as f64) as usize;
        let idx = cj * nx + ci;
        let rr = float::clamp_f64(spectral.channels[0][idx] / fr, 0.35, 3.0);
        let rg = float::clamp_f64(spectral.channels[1][idx] / fg, 0.35, 3.0);
        let rb = float::clamp_f64(spectral.channels[2][idx] / fb, 0.35, 3.0);
        let mat = &mut scene.nodes[node.0].material;
        mat.color = [
            float::clamp_f64(
                f64::from(base_col[0]) * beer_floor[0] * (0.45 + 0.55 * rr) * sun_tint[0],
                0.05,
                1.0,
            ) as f32,
            float::clamp_f64(
                f64::from(base_col[1]) * beer_floor[1] * (0.45 + 0.55 * rg) * sun_tint[1],
                0.05,
                1.0,
            ) as f32,
            float::clamp_f64(
                f64::from(base_col[2]) * beer_floor[2] * (0.45 + 0.55 * rb) * sun_tint[2],
                0.05,
                1.0,
            ) as f32,
        ];
        let avg_c = (rr + rg + rb) * (1.0 / 3.0);
        mat.emissive = (0.28 + 0.42 * (avg_c - 0.7).max(0.0)).min(1.1) as f32;
    }
}

/// Bakes the submerged wall texture (`nx × 64`): dry cobalt waterline mosaic
/// band above `y = 0`, submerged tile / earthy bank with dancing caustics below.
#[allow(clippy::too_many_arguments)]
pub(crate) fn bake_wall_caustics_texture(
    wtex: &mut Texture,
    is_pool: bool,
    nx: usize,
    ny: usize,
    depth: f64,
    spectral: &SpectralCausticMap,
    sun_tint: [f64; 3],
    srgb_lut: &SrgbLut,
) {
    let w = wtex.width as usize;
    let h = wtex.height as usize;
    let total_wall_h = depth + COPING_HEIGHT;
    let waterline_frac = depth / total_wall_h.max(0.1);
    let fr = spectral.flat_irradiance[0].max(1e-6);
    let fg = spectral.flat_irradiance[1].max(1e-6);
    let fb = spectral.flat_irradiance[2].max(1e-6);
    let ch0 = &spectral.channels[0];
    let ch1 = &spectral.channels[1];
    let ch2 = &spectral.channels[2];
    let inv_w = 1.0 / w as f64;
    let inv_h = 1.0 / h as f64;
    let edge_band = (ny / 4).max(4);
    let max_nx = nx.saturating_sub(1);
    let pixels = &mut wtex.pixels[..w * h * 4];
    for (j, row_px) in pixels.chunks_exact_mut(w * 4).enumerate() {
        let v = (j as f64 + 0.5) * inv_h;
        let sub_depth = ((waterline_frac - v) * total_wall_h).max(0.0);
        let is_submerged = v < waterline_frac;
        let beer = beer_lambert_rgb(sub_depth, 1.35);
        let wall_caustic_weight = if is_submerged {
            0.68 * float::exp(-sub_depth * 0.38)
        } else {
            0.0
        };
        let one_minus_w = 1.0 - wall_caustic_weight;
        let v_tiles = v * total_wall_h * 4.5;
        let tile_row = (v_tiles as usize) & 1;
        let grout_y = float::abs((v_tiles - float::floor(v_tiles)) - 0.5) > 0.45;
        let src_j = ((sub_depth / depth.max(0.1)).min(1.0) * (edge_band - 1) as f64) as usize;
        let src_row = src_j.min(ny - 1) * nx;
        for (i, px) in row_px.chunks_exact_mut(4).enumerate() {
            let u8 = (i as f64 + 0.5) * inv_w * 8.0;
            let tile_col = (u8 as usize) & 1;
            let grout_x = float::abs((u8 - float::floor(u8)) - 0.5) > 0.45;
            let grout = grout_x || grout_y;

            let base = if is_pool {
                if !is_submerged {
                    if grout {
                        [0.22, 0.30, 0.40]
                    } else if ((i / 4) + (j / 3)) & 1 == 0 {
                        [0.06, 0.22, 0.52]
                    } else {
                        [0.09, 0.28, 0.60]
                    }
                } else if grout {
                    [0.26, 0.44, 0.54]
                } else if (tile_row ^ tile_col) == 0 {
                    [0.32, 0.68, 0.84]
                } else {
                    [0.28, 0.62, 0.78]
                }
            } else {
                let n = hash_2d(i as u32, j as u32);
                if !is_submerged {
                    [0.24 + 0.08 * n, 0.22 + 0.06 * n, 0.16 + 0.04 * n]
                } else {
                    [0.20 + 0.07 * n, 0.22 + 0.06 * n, 0.17 + 0.05 * n]
                }
            };

            let mut rgb = [0.0_f64; 3];
            if is_submerged {
                let idx = src_row + i.min(max_nx);
                let ratios = [ch0[idx] / fr, ch1[idx] / fg, ch2[idx] / fb];
                for c in 0..3 {
                    let r = ratios[c];
                    let direct = 0.34 + 0.64 * (one_minus_w + wall_caustic_weight * r);
                    let lin = if r > 1.0 {
                        let excess = r - 1.0;
                        let glow = (excess * wall_caustic_weight) / (1.0 + 0.30 * excess);
                        (base[c] * direct * beer[c] + glow * 0.74 * beer[c]) * sun_tint[c]
                    } else {
                        (base[c] * direct * beer[c]) * sun_tint[c]
                    };
                    rgb[c] = lin / (0.68 + 0.48 * lin.max(0.0));
                }
            } else {
                for c in 0..3 {
                    rgb[c] = (base[c] * 0.92 * sun_tint[c]).clamp(0.0, 1.0);
                }
            }
            write_srgb_pixel(px, rgb, srgb_lut);
        }
    }
}

/// Applies sunlit outdoor `Daylight`, `SkyIbl`, exposure, and sky clear color
/// to `scene` for `(sun_alt_deg, sun_az_deg)`.
pub(crate) fn apply_sunlit_lighting(
    scene: &mut Scene,
    sky_version: &mut u64,
    sun_alt_deg: f64,
    sun_az_deg: f64,
) {
    let alt = float::clamp_f64(sun_alt_deg, 5.0, 90.0).to_radians();
    let az = sun_az_deg.to_radians();
    let (sin_alt, cos_alt) = float::sin_cos(alt);
    let (sin_az, cos_az) = float::sin_cos(az);
    let sun_dir = Vec3::new(cos_alt * sin_az, sin_alt, cos_alt * cos_az)
        .normalize()
        .unwrap_or(Vec3::Y);

    let golden = (1.0 - ((sun_alt_deg - 15.0) / 30.0).clamp(0.0, 1.0)) as f32;
    let sun_tint = sun_rgb_for_altitude(sun_alt_deg);
    let sun_color = [sun_tint[0] as f32, sun_tint[1] as f32, sun_tint[2] as f32];
    let sun_lux = 26_000.0 + 58_000.0 * sin_alt;
    let sky_lux = 7_500.0 + 11_000.0 * sin_alt;

    scene.set_daylight(&Daylight {
        sun_toward: sun_dir,
        sun_lux,
        sun_color,
        ambient_lux: sky_lux,
    });

    let zenith = [
        0.14 + 0.14 * golden,
        0.40 + 0.04 * golden,
        0.88 - 0.26 * golden,
    ];
    let horizon = [
        0.62 + 0.34 * golden,
        0.76 - 0.14 * golden,
        0.94 - 0.44 * golden,
    ];
    let ground = [0.22, 0.24, 0.24];
    let sky_nits = (sky_lux / core::f64::consts::PI).max(1200.0);

    *sky_version = sky_version.wrapping_add(1);
    let mut ibl = SkyIbl::from_radiance(
        8,
        |dir| {
            if dir.y >= 0.0 {
                let t = float::powf(float::clamp_f64(dir.y, 0.0, 1.0), 0.55) as f32;
                let sun_dot = float::clamp_f64(dir.dot(sun_dir), 0.0, 1.0);
                let halo = float::powf(sun_dot, 24.0) * 1.4 + float::powf(sun_dot, 180.0) * 5.0;
                [
                    (f64::from(horizon[0] + (zenith[0] - horizon[0]) * t) + halo * sun_tint[0])
                        * sky_nits,
                    (f64::from(horizon[1] + (zenith[1] - horizon[1]) * t) + halo * sun_tint[1])
                        * sky_nits,
                    (f64::from(horizon[2] + (zenith[2] - horizon[2]) * t) + halo * sun_tint[2])
                        * sky_nits,
                ]
            } else {
                [
                    ground[0] * sky_nits * 0.35,
                    ground[1] * sky_nits * 0.35,
                    ground[2] * sky_nits * 0.35,
                ]
            }
        },
        *sky_version,
    );
    ibl.outdoor = true;
    scene.sky_ibl = Some(ibl);

    let total_lux = (sun_lux * sin_alt + sky_lux).max(3000.0);
    let ev = float::ln((total_lux * 0.18) / (core::f64::consts::PI * 0.14)) / float::ln(2.0);
    scene.ev100 = float::clamp_f64(ev, 10.5, 14.5);

    scene.clear = [
        horizon[0] * 0.65 + zenith[0] * 0.35,
        horizon[1] * 0.65 + zenith[1] * 0.35,
        horizon[2] * 0.65 + zenith[2] * 0.35,
        1.0,
    ];
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Beer-Lambert water absorption attenuates red significantly faster than blue.
    #[test]
    fn beer_lambert_attenuates_red_stronger_than_blue() {
        let t = beer_lambert_rgb(1.5, 1.25);
        assert!(t[0] < t[1] && t[1] < t[2]);
        assert!(t[0] > 0.0 && t[2] < 1.0);
    }
}
