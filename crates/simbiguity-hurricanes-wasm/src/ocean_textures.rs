//! Tropical spectral ocean clipmap attachment, dynamic wave atlas baking, and
//! 2D hurricane cloud coverage texture rasterization.

use std::vec;

use simbiguity_hurricanes::Storm;
use simbiguity_math::float::{clamp_f64, cos, sin, sqrt};
use simbiguity_render::clipmap::{build_center_mesh, build_ring_mesh, Clipmap, ClipmapConfig};
use simbiguity_render::{FlatHeightfield, Maps, Material, OceanLayer, Scene, Texture, TextureId};

use crate::scene::COVERAGE_TEX_SIZE;

/// Per-cascade resolution of the procedural ocean wave atlas (`32`, total `96 × 64`).
pub(crate) const OCEAN_ATLAS_RES: usize = 32;

/// Attaches the 7-level spectral [`OceanLayer`] clipmap and wave/normal/roughness
/// textures to `scene`.
pub(crate) fn attach_tropical_ocean(scene: &mut Scene) -> (TextureId, TextureId, TextureId) {
    let cfg = ClipmapConfig {
        grid_size: 32,
        levels: 7,
        base_spacing: 18.0,
        min_height: -40.0,
        max_height: 40.0,
    };
    let mut clipmap = Clipmap::new(cfg);
    clipmap.update(0.0, 0.0, &FlatHeightfield::default());
    let center_mesh = scene.add_mesh(build_center_mesh(cfg.validated_grid_size()));
    let (ring_m, _) = build_ring_mesh(cfg.validated_grid_size());
    let ring_mesh = scene.add_mesh(ring_m);

    let atlas_w = (OCEAN_ATLAS_RES * 3) as u32;
    let atlas_h = (OCEAN_ATLAS_RES * 2) as u32;
    let atlas_tex = scene.add_texture(Texture {
        width: atlas_w,
        height: atlas_h,
        pixels: vec![128u8; (atlas_w * atlas_h * 4) as usize],
        srgb: false,
    });
    let normal_tex = scene.add_texture(Texture {
        width: OCEAN_ATLAS_RES as u32,
        height: OCEAN_ATLAS_RES as u32,
        pixels: vec![128u8; OCEAN_ATLAS_RES * OCEAN_ATLAS_RES * 4],
        srgb: false,
    });
    let mr_tex = scene.add_texture(Texture {
        width: OCEAN_ATLAS_RES as u32,
        height: OCEAN_ATLAS_RES as u32,
        pixels: vec![255u8; OCEAN_ATLAS_RES * OCEAN_ATLAS_RES * 4],
        srgb: false,
    });

    let water_mat = Material::textured(
        Maps {
            albedo: None,
            metal_rough: Some(mr_tex),
            normal: Some(normal_tex),
            height: None,
            uv_scale: [1.0, 1.0],
            normal_strength: 0.95,
            parallax_scale: 0.0,
            ..Maps::NONE
        },
        0.26,
        0.0,
    )
    .with_ior(1.333);

    scene.ocean = Some(OceanLayer {
        clipmap,
        center_mesh,
        ring_mesh,
        material: water_mat,
        atlas_texture: atlas_tex,
        cascade_sizes: [260.0, 72.0, 18.0],
        atlas_res: OCEAN_ATLAS_RES as u32,
        max_disp_xz: 4.5,
        max_height: 5.0,
        choppiness: 1.2,
        foam_strength: 1.35,
        water_color: [0.018, 0.145, 0.285],
        depth: 45.0,
        visible: true,
        detail: simbiguity_render::OceanDetail::default(),
    });

    (atlas_tex, normal_tex, mr_tex)
}

/// Bakes `Storm::cloud_coverage()` into the 2D linear coverage map texture.
pub(crate) fn bake_coverage_texture(scene: &mut Scene, tex_id: TextureId, storm: &Storm) {
    let (gw, gh) = storm.grid_dims();
    let cov = storm.cloud_coverage();
    let size = COVERAGE_TEX_SIZE as usize;
    let mut pixels = vec![0u8; size * size * 4];

    for tz in 0..size {
        // Render Z increases southward, while physics Y increases northward.
        let v_render = (tz as f64 + 0.5) / size as f64;
        let v_phys = 1.0 - v_render;
        let gy = clamp_f64(v_phys * (gh - 1) as f64, 0.0, (gh - 1) as f64);
        let y0 = (gy as usize).min(gh - 1);
        let y1 = (y0 + 1).min(gh - 1);
        let ty = gy - y0 as f64;

        for tx in 0..size {
            let u = (tx as f64 + 0.5) / size as f64;
            let gx = clamp_f64(u * (gw - 1) as f64, 0.0, (gw - 1) as f64);
            let x0 = (gx as usize).min(gw - 1);
            let x1 = (x0 + 1).min(gw - 1);
            let tx_f = gx - x0 as f64;

            let a = cov[y0 * gw + x0];
            let b = cov[y0 * gw + x1];
            let c = cov[y1 * gw + x0];
            let d = cov[y1 * gw + x1];
            let val = (a + (b - a) * tx_f) * (1.0 - ty) + (c + (d - c) * tx_f) * ty;
            let byte = to_u8(val);

            let off = (tz * size + tx) * 4;
            pixels[off] = byte;
            pixels[off + 1] = byte;
            pixels[off + 2] = byte;
            pixels[off + 3] = 255;
        }
    }

    if let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) {
        tex.pixels = pixels;
    }
}

/// Bakes deterministic multi-harmonic tropical ocean waves and wind-roughened
/// whitecap foam into the `3N × 2N` OceanLayer atlas and detail maps.
pub(crate) fn bake_ocean_textures(
    scene: &mut Scene,
    atlas_tex: TextureId,
    normal_tex: TextureId,
    mr_tex: TextureId,
    vmax_m_s: f64,
    time_s: f64,
) {
    let n = OCEAN_ATLAS_RES;
    let atlas_w = n * 3;
    let atlas_h = n * 2;
    let mut atlas = vec![128u8; atlas_w * atlas_h * 4];
    let mut normal = vec![128u8; n * n * 4];
    let mut mr = vec![255u8; n * n * 4];

    let wind_norm = clamp_f64(vmax_m_s / 62.0, 0.18, 1.3);
    let tau = core::f64::consts::TAU;
    let phase = time_s * 0.4;

    for cascade in 0..3 {
        let freq = match cascade {
            0 => 1.0,
            1 => 2.0,
            _ => 3.0,
        };
        let amp = match cascade {
            0 => 0.42 * wind_norm,
            1 => 0.28 * wind_norm,
            _ => 0.16 * wind_norm,
        };
        for j in 0..n {
            let v = j as f64 / n as f64;
            for i in 0..n {
                let u = i as f64 / n as f64;
                let w1 = sin(tau * (u * freq + 0.5 * v * freq) + phase * (1.0 + 0.3 * freq));
                let w2 = cos(tau * (-0.5 * u * freq + v * freq) + phase * 0.7);
                let w3 = sin(tau * (2.0 * u * freq - v * freq) - phase * 1.2);
                let h = amp * (0.55 * w1 + 0.30 * w2 + 0.15 * w3);
                let dx = amp * 0.35 * cos(tau * (u * freq + 0.5 * v * freq) + phase);
                let dz = amp * 0.35 * sin(tau * (-0.5 * u * freq + v * freq) + phase * 0.7);
                let foam = clamp_f64((h / (amp.max(0.05)) - 0.35) * 1.4 * wind_norm, 0.0, 1.0);

                // Top half (row 0..n): displacement (dx, dy, dz, foam).
                let top_off = (j * atlas_w + cascade * n + i) * 4;
                atlas[top_off] = to_u8(0.5 + 0.45 * dx);
                atlas[top_off + 1] = to_u8(0.5 + 0.45 * h);
                atlas[top_off + 2] = to_u8(0.5 + 0.45 * dz);
                atlas[top_off + 3] = to_u8(foam);

                // Bottom half (row n..2n): slope normals (nx, ny, nz, foam).
                let sx = -amp * 0.65 * cos(tau * (u * freq + 0.5 * v * freq) + phase);
                let sz = -amp * 0.65 * sin(tau * (-0.5 * u * freq + v * freq) + phase * 0.7);
                let inv_l = 1.0 / sqrt(sx * sx + 1.0 + sz * sz);
                let bot_off = ((n + j) * atlas_w + cascade * n + i) * 4;
                atlas[bot_off] = to_u8(0.5 + 0.5 * sx * inv_l);
                atlas[bot_off + 1] = to_u8(0.5 + 0.5 * inv_l);
                atlas[bot_off + 2] = to_u8(0.5 + 0.5 * sz * inv_l);
                atlas[bot_off + 3] = to_u8(foam);

                if cascade == 2 {
                    let off = (j * n + i) * 4;
                    normal[off] = to_u8(0.5 + 0.45 * sx * inv_l);
                    normal[off + 1] = to_u8(0.5 + 0.45 * sz * inv_l);
                    normal[off + 2] = 240;
                    normal[off + 3] = 255;

                    // Crisp low-roughness sea surface for realistic orbital sun glint,
                    // roughening locally where high winds and whitecaps churn the waves.
                    let rough = clamp_f64(0.065 + 0.14 * wind_norm + 0.18 * foam, 0.06, 0.44);
                    mr[off] = 255;
                    mr[off + 1] = to_u8(rough);
                    mr[off + 2] = 0;
                    mr[off + 3] = 255;
                }
            }
        }
    }

    if let Some(tex) = scene.textures.get_mut(atlas_tex.0 as usize) {
        tex.pixels = atlas;
    }
    if let Some(tex) = scene.textures.get_mut(normal_tex.0 as usize) {
        tex.pixels = normal;
    }
    if let Some(tex) = scene.textures.get_mut(mr_tex.0 as usize) {
        tex.pixels = mr;
    }
}

#[inline]
pub(crate) fn to_u8(v: f64) -> u8 {
    (clamp_f64(v, 0.0, 1.0) * 255.0 + 0.5).min(255.0) as u8
}
