//! Test-only uncached full-rebuild reference bakers and byte-exact scene visual
//! comparators. Compiled only under `#[cfg(test)]` so release WASM stays lean.

use std::vec;

use simbiguity_core::Simulation;
use simbiguity_ice::{IceColumn, IcePack};
use simbiguity_math::float::{abs, clamp_f64, exp, powf, sqrt};
use simbiguity_render::Scene;
use simbiguity_texture::Noise;

use crate::cutaway_texture::water_temp_color;
use crate::presets::PACK_N;
use crate::textures::{
    bubble_field, crack_field, ice_crack_intensity, lerp, lerp3, to_u8, IceTextures, CUTAWAY_H,
    CUTAWAY_W, ICE_TEX_SIZE,
};

/// Uncached reference implementation of the original `bake_ice_surface_textures`
/// used to prove 0 differing bytes and measure exact live-tick speedup.
pub(crate) fn bake_ice_surface_textures_uncached(
    scene: &mut Scene,
    textures: IceTextures,
    col: &IceColumn,
    pack: &IcePack,
    noise: &Noise,
    is_polar: bool,
) {
    let s = col.state();
    let total_ice = s.total_ice_m();
    let snow_ice_frac = if total_ice > 1e-4 {
        (s.snow_ice_m / total_ice).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let snow_cover = (s.snow_depth_m / 0.18).clamp(0.0, 1.0);
    let crack_intensity = ice_crack_intensity(total_ice);

    let n = ICE_TEX_SIZE as usize;
    let mut albedo = vec![0u8; n * n * 4];
    let mut height = vec![0.0_f64; n * n];

    let ps = pack.state();
    let depth_tint = (total_ice / 0.40).clamp(0.0, 1.0);
    let base_black = lerp3([0.035, 0.095, 0.16], [0.07, 0.18, 0.27], depth_tint);

    for py in 0..n {
        let v = py as f64 / (n - 1) as f64;
        for px in 0..n {
            let u = px as f64 / (n - 1) as f64;
            let crack = crack_field(noise, u, v) * crack_intensity;
            let bubbles = bubble_field(noise, u, v);
            let patch_noise = 0.5 + 0.5 * noise.gradient(u * 4.0 + 1.3, v * 4.0 + 0.7, 4, 4);
            let fine = noise.value(u * 16.0, v * 16.0, 16, 16);

            let rgb = if is_polar {
                let gx = ((u * (PACK_N - 1) as f64) as usize).min(PACK_N - 1);
                let gy = ((v * (PACK_N - 1) as f64) as usize).min(PACK_N - 1);
                let pidx = gy * PACK_N + gx;
                let a = ps.concentration[pidx];
                let ridge = ps.ridge_thickness[pidx];
                if ps.land[pidx] {
                    lerp3([0.24, 0.27, 0.31], [0.90, 0.94, 0.98], 0.65 + 0.25 * fine)
                } else if a < 0.45 {
                    lerp3(
                        [0.025, 0.075, 0.145],
                        [0.16, 0.30, 0.44],
                        (a / 0.45) * 0.55 + fine * 0.08,
                    )
                } else {
                    let floe = lerp3(
                        [0.56, 0.72, 0.84],
                        [0.85, 0.91, 0.96],
                        0.45 + 0.35 * patch_noise,
                    );
                    let ridge_t = (ridge / 0.35).clamp(0.0, 1.0);
                    let ridged = lerp3(floe, [0.76, 0.91, 1.0], ridge_t * 0.65);
                    let ridged = lerp3(ridged, [0.96, 0.98, 1.0], powf(ridge_t, 1.5) * 0.7);
                    lerp3(ridged, [0.92, 0.97, 1.0], crack * 0.55)
                }
            } else if total_ice < 0.004 {
                lerp3(
                    [0.03, 0.085, 0.155],
                    [0.06, 0.14, 0.23],
                    0.35 * fine + 0.25 * patch_noise,
                )
            } else {
                let clarity_var = lerp3(base_black, [0.11, 0.24, 0.35], 0.35 * patch_noise);
                let with_bubbles = lerp3(clarity_var, [0.84, 0.93, 0.98], bubbles * 0.88);
                let with_cracks = lerp3(with_bubbles, [0.86, 0.95, 1.0], crack * 0.85);
                let with_si = if snow_ice_frac > 0.02 {
                    let si_mask =
                        clamp_f64(snow_ice_frac * 1.45 + (patch_noise - 0.45) * 0.65, 0.0, 1.0);
                    let snow_ice_col = lerp3([0.76, 0.83, 0.89], [0.91, 0.94, 0.97], fine);
                    lerp3(with_cracks, snow_ice_col, si_mask)
                } else {
                    with_cracks
                };
                let drift_mask =
                    clamp_f64(snow_cover * 1.25 + (patch_noise - 0.5) * 0.7, 0.0, 1.0) * 0.9;
                lerp3(with_si, [0.93, 0.96, 0.99], drift_mask)
            };

            let idx = py * n + px;
            height[idx] = -crack * 0.8 + fine * 0.12 + bubbles * 0.15;
            let off = idx * 4;
            albedo[off] = to_u8(rgb[0]);
            albedo[off + 1] = to_u8(rgb[1]);
            albedo[off + 2] = to_u8(rgb[2]);
            albedo[off + 3] = 255;
        }
    }

    let mut normals = vec![0u8; n * n * 4];
    let strength = 2.6;
    for py in 0..n {
        let ym = py.saturating_sub(1);
        let yp = (py + 1).min(n - 1);
        for px in 0..n {
            let xm = px.saturating_sub(1);
            let xp = (px + 1).min(n - 1);
            let dx = (height[py * n + xp] - height[py * n + xm]) * strength;
            let dy = (height[yp * n + px] - height[ym * n + px]) * strength;
            let nx = -dx;
            let ny = -dy;
            let nz = 1.0;
            let inv = 1.0 / sqrt(nx * nx + ny * ny + nz * nz);
            let off = (py * n + px) * 4;
            normals[off] = to_u8(0.5 + 0.5 * nx * inv);
            normals[off + 1] = to_u8(0.5 + 0.5 * ny * inv);
            normals[off + 2] = to_u8(0.5 + 0.5 * nz * inv);
            normals[off + 3] = 255;
        }
    }

    if let Some(tex) = scene.textures.get_mut(textures.ice_albedo.0 as usize) {
        tex.pixels = albedo;
    }
    if let Some(tex) = scene.textures.get_mut(textures.ice_normal.0 as usize) {
        tex.pixels = normals;
    }
}

/// Uncached reference implementation of the original `bake_cutaway_texture`.
pub(crate) fn bake_cutaway_texture_uncached(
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

        for px in 0..w {
            let u = px as f64 / (w - 1) as f64;
            let mut rgb = row_base;

            if brine_active {
                let plume = noise.gradient(u * 9.0, v * 2.2 + 0.5, 9, 3);
                let streamer = exp(-abs(plume) * 14.0) * (1.0 - depth_frac * 0.55);
                let sal_boost = ((sal - 34.5) * 0.8 + 0.45).clamp(0.25, 1.0);
                rgb = lerp3(rgb, [0.72, 0.94, 1.0], streamer * 0.58 * sal_boost);
            } else if depth_frac < 0.85 {
                let sparkle = noise.value(u * 22.0, v * 12.0, 22, 12);
                if sparkle > 0.89 {
                    rgb = lerp3(rgb, [0.85, 0.95, 1.0], 0.45);
                }
            }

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

/// Counts differing bytes across every texture pixel buffer and every mesh
/// vertex, surface, and index buffer between two scenes.
pub(crate) fn diff_scene_visual_bytes(a: &Scene, b: &Scene) -> usize {
    let mut diffs = 0usize;
    assert_eq!(a.textures.len(), b.textures.len());
    for (ta, tb) in a.textures.iter().zip(b.textures.iter()) {
        assert_eq!(ta.width, tb.width);
        assert_eq!(ta.height, tb.height);
        assert_eq!(ta.srgb, tb.srgb);
        assert_eq!(ta.pixels.len(), tb.pixels.len());
        diffs += ta
            .pixels
            .iter()
            .zip(tb.pixels.iter())
            .filter(|(x, y)| x != y)
            .count();
    }

    assert_eq!(a.meshes.len(), b.meshes.len());
    for (ma, mb) in a.meshes.iter().zip(b.meshes.iter()) {
        assert_eq!(ma.vertices.len(), mb.vertices.len());
        for (va, vb) in ma.vertices.iter().zip(mb.vertices.iter()) {
            diffs += va
                .to_le_bytes()
                .iter()
                .zip(vb.to_le_bytes().iter())
                .filter(|(x, y)| x != y)
                .count();
        }
        assert_eq!(ma.surface.len(), mb.surface.len());
        for (sa, sb) in ma.surface.iter().zip(mb.surface.iter()) {
            diffs += sa
                .to_le_bytes()
                .iter()
                .zip(sb.to_le_bytes().iter())
                .filter(|(x, y)| x != y)
                .count();
        }
        assert_eq!(ma.indices.len(), mb.indices.len());
        for (ia, ib) in ma.indices.iter().zip(mb.indices.iter()) {
            diffs += ia
                .to_le_bytes()
                .iter()
                .zip(ib.to_le_bytes().iter())
                .filter(|(x, y)| x != y)
                .count();
        }
    }

    assert_eq!(a.nodes.len(), b.nodes.len());
    for (na, nb) in a.nodes.iter().zip(b.nodes.iter()) {
        if na.material.color != nb.material.color
            || na.material.roughness.to_bits() != nb.material.roughness.to_bits()
            || na.material.transmission.to_bits() != nb.material.transmission.to_bits()
            || na.material.ior.to_bits() != nb.material.ior.to_bits()
        {
            diffs += 1;
        }
    }
    diffs
}

/// Deterministic 64-bit FNV-1a hash over all scene texture pixels and mesh buffers.
pub(crate) fn hash_scene_visuals(scene: &Scene) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    let mix = |h: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *h ^= u64::from(b);
            *h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for t in &scene.textures {
        mix(&mut h, &t.width.to_le_bytes());
        mix(&mut h, &t.height.to_le_bytes());
        mix(&mut h, &[u8::from(t.srgb)]);
        mix(&mut h, &t.pixels);
    }
    for m in &scene.meshes {
        mix(&mut h, &(m.vertices.len() as u64).to_le_bytes());
        for &v in &m.vertices {
            mix(&mut h, &v.to_le_bytes());
        }
        mix(&mut h, &(m.surface.len() as u64).to_le_bytes());
        for &s in &m.surface {
            mix(&mut h, &s.to_le_bytes());
        }
        mix(&mut h, &(m.indices.len() as u64).to_le_bytes());
        for &i in &m.indices {
            mix(&mut h, &i.to_le_bytes());
        }
    }
    h
}
