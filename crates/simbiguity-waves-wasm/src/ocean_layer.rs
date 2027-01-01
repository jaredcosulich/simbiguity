//! Spectral 4-cascade ocean builder and `simbiguity-render` [`OceanLayer`]
//! scene attachment (clipmap meshes, half-float atlas, detail maps, and
//! seamless tileable cellular foam texture).

use std::vec;
use std::vec::Vec;

use simbiguity_render::clipmap::{build_center_mesh, build_ring_mesh, Clipmap, ClipmapConfig};
use simbiguity_render::{
    generate_foam_texture, FlatHeightfield, Maps, Material, OceanDetail, OceanLayer, Scene,
    Texture, TextureId,
};
use simbiguity_waves::{
    OceanCascades4F32, OceanParams, SpectrumKind, WaveError, DEFAULT_CASCADE_SIZES_4,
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `build_ocean_cascades` validates parameters and `attach_ocean_layer`
    /// populates clipmap meshes, four distinct texture IDs, and correctly sized buffers.
    #[test]
    fn attach_ocean_layer_initializes_textures_and_clipmap() {
        assert!(build_ocean_cascades(-1.0, 0.32, 250_000.0, 80.0, 42).is_err());
        let cascades = build_ocean_cascades(9.0, 0.32, 250_000.0, 80.0, 42).expect("valid ocean");
        assert_eq!(cascades.cascades().len(), 4);

        let mut scene = Scene::new();
        let tex = attach_ocean_layer(&mut scene, 32, 80.0, 9.0, 0.32);
        assert_eq!(tex.atlas_f16.len(), (32 * 4) * (32 * 2) * 4);
        assert_eq!(tex.normal_pixels.len(), 32 * 32 * 4);
        assert_eq!(tex.mr_pixels.len(), 32 * 32 * 4);
        assert_ne!(tex.atlas_tex_id, tex.normal_tex_id);
        assert_ne!(tex.normal_tex_id, tex.mr_tex_id);
        assert_ne!(tex.mr_tex_id, tex.foam_tex_id);
        assert!(scene.ocean.is_some());
        assert_eq!(scene.meshes.len(), 2);
    }
}
