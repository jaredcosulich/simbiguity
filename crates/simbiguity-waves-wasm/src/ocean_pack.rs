//! Four-cascade half-float (`RGBA16F`) ocean texture packing (`4N × 2N`
//! displacement/foam + slope/LEAN-variance atlas, `256²` tileable cellular foam
//! texture, `N × N` detail maps) and spectral cascade builder.

use std::vec;
use std::vec::Vec;

use simbiguity_render::clipmap::{build_center_mesh, build_ring_mesh, Clipmap, ClipmapConfig};
use simbiguity_render::{
    f32_to_f16, generate_foam_texture, FlatHeightfield, Maps, Material, OceanDetail,
    OceanFoamField, OceanLayer, Scene, Texture, TextureId,
};
use simbiguity_waves::{
    OceanCascades4F32, OceanF32, OceanParams, SpectrumKind, WaveError, DEFAULT_CASCADE_SIZES_4,
};

use crate::ocean_lighting::water_body_color;
use crate::ocean_scene::LIVE_OCEAN_RES;

/// Water index of refraction (matching `simbiguity-materials` `"water"`).
const WATER_IOR: f32 = 1.333;

/// Number of breaking-crest sea-spray droplets drawn in gale conditions.
pub(crate) const SPRAY_COUNT: usize = 320;

/// Resolution of the deterministic seamless tileable cellular foam texture.
pub(crate) const FOAM_TEX_SIZE: u32 = 256;

/// Constructs a 4-cascade `f32` spectral ocean configured for the given
/// 10 m wind speed, direction, fetch, water depth, and RNG seed.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn build_ocean_cascades(
    wind_speed: f64,
    wind_dir: f64,
    fetch: f64,
    depth: f64,
    seed: u64,
) -> Result<OceanCascades4F32, WaveError> {
    let chop = (0.78 + 0.048 * wind_speed).clamp(0.78, 1.50);
    let foam_thresh = (0.48 + 0.020 * wind_speed).clamp(0.48, 0.84);
    let params = OceanParams {
        wind_speed,
        wind_dir,
        fetch,
        depth,
        patch_size: DEFAULT_CASCADE_SIZES_4[0],
        resolution: LIVE_OCEAN_RES,
        seed,
        choppiness: chop,
        foam_threshold: foam_thresh,
        swell: 0.14,
        spectrum: SpectrumKind::Jonswap,
        k_min: 0.0,
        k_max: f64::INFINITY,
    };
    OceanCascades4F32::new(params, DEFAULT_CASCADE_SIZES_4)
}

/// GPU texture handles and CPU pixel buffers attached to `scene.ocean`.
pub(crate) struct OceanTextures {
    pub atlas_tex_id: TextureId,
    pub normal_tex_id: TextureId,
    pub mr_tex_id: TextureId,
    pub foam_tex_id: TextureId,
    pub atlas_f16: Vec<u16>,
    pub normal_pixels: Vec<u8>,
    pub mr_pixels: Vec<u8>,
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn build_ocean_clipmap(
    scene: &mut Scene,
    grid_size: usize,
    levels: usize,
    base_spacing: f64,
) -> (
    Clipmap,
    simbiguity_render::MeshId,
    simbiguity_render::MeshId,
) {
    let cfg = ClipmapConfig {
        grid_size,
        levels,
        base_spacing,
        min_height: -24.0,
        max_height: 24.0,
    };
    let mut clipmap = Clipmap::new(cfg);
    clipmap.update(0.0, 0.0, &FlatHeightfield::default());
    let center_mesh = scene.add_mesh(build_center_mesh(cfg.validated_grid_size()));
    let (ring_m, _) = build_ring_mesh(cfg.validated_grid_size());
    let ring_mesh = scene.add_mesh(ring_m);
    (clipmap, center_mesh, ring_mesh)
}

/// Attaches clipmap meshes, textures, cellular foam map and [`OceanLayer`] to `scene`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn attach_ocean_layer(
    scene: &mut Scene,
    res: usize,
    depth: f64,
    wind_speed: f64,
    wind_dir: f64,
) -> OceanTextures {
    let (clipmap, center_mesh, ring_mesh) = build_ocean_clipmap(scene, 48, 8, 0.45);

    let atlas_w = (res * 4) as u32;
    let atlas_h = (res * 2) as u32;
    let atlas_f16 = vec![0u16; (atlas_w * atlas_h * 4) as usize];
    let normal_pixels = vec![128u8; res * res * 4];
    let mr_pixels = vec![255u8; res * res * 4];
    let foam_tex = generate_foam_texture(FOAM_TEX_SIZE);

    let atlas_tex_id = scene.add_texture(Texture {
        width: atlas_w,
        height: atlas_h,
        pixels: Vec::new(),
        srgb: false,
    });
    let normal_tex_id = scene.add_texture(Texture {
        width: res as u32,
        height: res as u32,
        pixels: Vec::new(),
        srgb: false,
    });
    let mr_tex_id = scene.add_texture(Texture {
        width: res as u32,
        height: res as u32,
        pixels: Vec::new(),
        srgb: false,
    });
    let foam_tex_id = scene.add_texture(foam_tex);

    let water_mat = Material::textured(
        Maps {
            albedo: Some(foam_tex_id),
            metal_rough: Some(mr_tex_id),
            normal: Some(normal_tex_id),
            height: None,
            uv_scale: [1.0, 1.0],
            normal_strength: 0.80,
            parallax_scale: 0.0,
            ..Maps::NONE
        },
        0.055,
        0.0,
    )
    .with_ior(WATER_IOR);

    scene.ocean = Some(OceanLayer {
        clipmap,
        center_mesh,
        ring_mesh,
        material: water_mat,
        atlas_texture: atlas_tex_id,
        cascade_sizes: [
            DEFAULT_CASCADE_SIZES_4[0] as f32,
            DEFAULT_CASCADE_SIZES_4[1] as f32,
            DEFAULT_CASCADE_SIZES_4[2] as f32,
        ],
        atlas_res: res as u32,
        max_disp_xz: 4.5,
        max_height: 4.5,
        choppiness: 1.15,
        foam_strength: 1.2,
        water_color: water_body_color(depth),
        depth: depth as f32,
        visible: true,
        detail: OceanDetail {
            cascade4_size: DEFAULT_CASCADE_SIZES_4[3] as f32,
            float_atlas: true,
            has_foam_texture: true,
            wind_speed: wind_speed as f32,
            wind_dir: wind_dir as f32,
            sim_time: 0.0,
            slope_variance: [0.0; 4],
            crest_sss: 0.90,
            shore_slope: 0.0,
            shore_z: 0.0,
        },
    });

    OceanTextures {
        atlas_tex_id,
        normal_tex_id,
        mr_tex_id,
        foam_tex_id,
        atlas_f16,
        normal_pixels,
        mr_pixels,
    }
}

/// Advances persistent foam and packs one cascade column into the `4N × 2N`
/// half-float (`RGBA16F`) atlas, returning its mean squared slope variance.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
fn pack_one_cascade_f16(
    cascade: &OceanF32,
    foam_field: &mut OceanFoamField,
    ci: usize,
    res: usize,
    wind_speed: f64,
    wind_dir: f64,
    dt: f64,
    atlas_f16: &mut [u16],
) -> f32 {
    foam_field.step(
        cascade.foam(),
        DEFAULT_CASCADE_SIZES_4[ci],
        wind_speed,
        wind_dir,
        dt,
    );
    let dx = cascade.dx();
    let h = cascade.height();
    let dz = cascade.dz();
    let nx = cascade.norm_x();
    let ny = cascade.norm_y();
    let nz = cascade.norm_z();
    let inst_foam = cascade.foam();
    let pers_foam = foam_field.values();
    let atlas_w = res * 4;
    let x_off = ci * res;
    let mut s2_sum = 0.0_f64;

    for iz in 0..res {
        let row_src = iz * res;
        let row_top = iz * atlas_w + x_off;
        let row_bot = (res + iz) * atlas_w + x_off;
        for ix in 0..res {
            let si = row_src + ix;
            let top_p = (row_top + ix) * 4;
            atlas_f16[top_p] = f32_to_f16(dx[si]);
            atlas_f16[top_p + 1] = f32_to_f16(h[si]);
            atlas_f16[top_p + 2] = f32_to_f16(dz[si]);
            atlas_f16[top_p + 3] = f32_to_f16(pers_foam[si]);

            let inv_ny = 1.0_f32 / ny[si].max(0.14_f32);
            let sx = (nx[si] * inv_ny).clamp(-4.0_f32, 4.0_f32);
            let sz = (nz[si] * inv_ny).clamp(-4.0_f32, 4.0_f32);
            let s2 = sx * sx + sz * sz;
            s2_sum += f64::from(s2);

            let bot_p = (row_bot + ix) * 4;
            atlas_f16[bot_p] = f32_to_f16(sx);
            atlas_f16[bot_p + 1] = f32_to_f16(sz);
            atlas_f16[bot_p + 2] = f32_to_f16(s2);
            atlas_f16[bot_p + 3] = f32_to_f16(inst_foam[si]);
        }
    }
    (s2_sum / ((res * res) as f64)) as f32
}

/// Advances persistent foam fields and packs all four cascades into the
/// `4N × 2N` half-float (`RGBA16F`) atlas plus detail normal/roughness maps,
/// updating per-cascade LEAN slope variances and scales on `scene.ocean`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn pack_ocean_textures(
    ocean: &OceanCascades4F32,
    foam_fields: &mut [OceanFoamField],
    res: usize,
    wind_speed: f64,
    wind_dir: f64,
    sim_time: f64,
    dt: f64,
    scene: &mut Scene,
    atlas_f16: &mut [u16],
    normal_pixels: &mut [u8],
    mr_pixels: &mut [u8],
) {
    let cascades = ocean.cascades();
    let (max_xz, max_y) = compute_displacement_bounds(cascades);
    let mut slope_var = [0.0_f32; 4];

    for ci in 0..4 {
        slope_var[ci] = pack_one_cascade_f16(
            &cascades[ci],
            &mut foam_fields[ci],
            ci,
            res,
            wind_speed,
            wind_dir,
            dt,
            atlas_f16,
        );
    }

    if let Some(ol) = scene.ocean.as_mut() {
        ol.max_disp_xz = max_xz as f32;
        ol.max_height = max_y as f32;
        ol.foam_strength = (1.15 + 0.09 * (wind_speed - 6.5).max(0.0)).clamp(1.0, 2.4) as f32;
        ol.detail.wind_speed = wind_speed as f32;
        ol.detail.wind_dir = wind_dir as f32;
        ol.detail.sim_time = sim_time as f32;
        ol.detail.slope_variance = slope_var;
    }

    // Mirror raw LE half-float atlas into Scene::textures on native targets so
    // `TraceScene` / realism reference rendering traces the exact live surface.
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(ol) = scene.ocean.as_ref() {
        if let Some(tex) = scene.textures.get_mut(ol.atlas_texture.0 as usize) {
            tex.pixels.clear();
            tex.pixels.reserve(atlas_f16.len() * 2);
            for &half in atlas_f16.iter() {
                tex.pixels.extend_from_slice(&half.to_le_bytes());
            }
        }
    }

    let detail = &cascades[3];
    write_detail_maps(
        detail.norm_x(),
        detail.norm_y(),
        detail.norm_z(),
        foam_fields[3].values(),
        normal_pixels,
        mr_pixels,
    );
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn write_detail_maps(
    d_nx: &[f32],
    d_ny: &[f32],
    d_nz: &[f32],
    d_foam: &[f32],
    normal_pixels: &mut [u8],
    mr_pixels: &mut [u8],
) {
    let len = d_nx.len().min(d_foam.len());
    for i in 0..len {
        let fm = f64::from(d_foam[i]);
        let p = i * 4;
        normal_pixels[p] = encode_normal_byte(f64::from(d_nx[i]));
        normal_pixels[p + 1] = encode_normal_byte(f64::from(d_nz[i]));
        normal_pixels[p + 2] = encode_normal_byte(f64::from(d_ny[i]).max(0.1));
        normal_pixels[p + 3] = 255;

        let rough_mult = 0.08 + 0.88 * fm.clamp(0.0, 1.0);
        mr_pixels[p] = 255;
        mr_pixels[p + 1] = encode_unit(rough_mult);
        mr_pixels[p + 2] = 0;
        mr_pixels[p + 3] = 255;
    }
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn max_abs_slice(xs: &[f32], mut acc: f32) -> f32 {
    for &v in xs {
        let a = v.abs();
        if a > acc {
            acc = a;
        }
    }
    acc
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn compute_displacement_bounds(cascades: &[OceanF32; 4]) -> (f64, f64) {
    let mut max_xz = 0.5_f32;
    let mut max_y = 0.5_f32;
    for c in cascades.as_slice() {
        max_xz = max_abs_slice(c.dx(), max_xz);
        max_xz = max_abs_slice(c.dz(), max_xz);
        max_y = max_abs_slice(c.height(), max_y);
    }
    (f64::from(max_xz) * 1.05, f64::from(max_y) * 1.05)
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn encode_unit(v: f64) -> u8 {
    let clamped = v.clamp(0.0, 1.0);
    (clamped * 255.0 + 0.5) as u8
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn encode_normal_byte(v: f64) -> u8 {
    let clamped = v.clamp(-1.0, 1.0);
    (clamped * 127.0 + 128.5).clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies unit and tangent-normal byte encoders map endpoints and zero
    /// accurately without overflowing `u8`.
    #[test]
    fn byte_encoders_map_extremes_and_midpoint() {
        assert_eq!(encode_unit(0.0), 0);
        assert_eq!(encode_unit(1.0), 255);
        assert_eq!(encode_normal_byte(0.0), 128);
        assert_eq!(encode_normal_byte(1.0), 255);
    }
}
