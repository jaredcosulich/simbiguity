//! Sea-spray particle stepping and 3-cascade ocean texture packing
//! (`3N × 2N` displacement/normal/foam atlas + `N × N` detail normal & ORM).

use std::vec;
use std::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float::sin_cos;
use simbiguity_math::Vec3;
use simbiguity_render::clipmap::{build_center_mesh, build_ring_mesh, Clipmap, ClipmapConfig};
use simbiguity_render::{FlatHeightfield, Maps, Material, OceanLayer, Scene, Texture, TextureId};
use simbiguity_waves::{OceanCascadesF32, DEFAULT_CASCADE_SIZES, GRAVITY};

use crate::ocean_lighting::water_body_color;

/// Water index of refraction (matching `simbiguity-materials` `"water"`).
const WATER_IOR: f32 = 1.333;

/// Number of breaking-crest sea-spray droplets drawn in gale conditions.
pub(crate) const SPRAY_COUNT: usize = 160;

/// GPU texture handles and CPU pixel buffers attached to `scene.ocean`.
pub(crate) struct OceanTextures {
    pub atlas_tex_id: TextureId,
    pub normal_tex_id: TextureId,
    pub mr_tex_id: TextureId,
    pub atlas_pixels: Vec<u8>,
    pub normal_pixels: Vec<u8>,
    pub mr_pixels: Vec<u8>,
}

/// Attaches clipmap meshes, textures and [`OceanLayer`] to `scene`.
pub(crate) fn attach_ocean_layer(scene: &mut Scene, res: usize, depth: f64) -> OceanTextures {
    let cfg = ClipmapConfig {
        grid_size: 32,
        levels: 8,
        base_spacing: 0.55,
        min_height: -20.0,
        max_height: 20.0,
    };
    let mut clipmap = Clipmap::new(cfg);
    clipmap.update(0.0, 0.0, &FlatHeightfield::default());
    let center_mesh = scene.add_mesh(build_center_mesh(cfg.validated_grid_size()));
    let (ring_m, _) = build_ring_mesh(cfg.validated_grid_size());
    let ring_mesh = scene.add_mesh(ring_m);

    let atlas_w = (res * 3) as u32;
    let atlas_h = (res * 2) as u32;
    let atlas_pixels = vec![128u8; (atlas_w * atlas_h * 4) as usize];
    let normal_pixels = vec![128u8; res * res * 4];
    let mr_pixels = vec![255u8; res * res * 4];

    let atlas_tex_id = scene.add_texture(Texture {
        width: atlas_w,
        height: atlas_h,
        pixels: atlas_pixels.clone(),
        srgb: false,
    });
    let normal_tex_id = scene.add_texture(Texture {
        width: res as u32,
        height: res as u32,
        pixels: normal_pixels.clone(),
        srgb: false,
    });
    let mr_tex_id = scene.add_texture(Texture {
        width: res as u32,
        height: res as u32,
        pixels: mr_pixels.clone(),
        srgb: false,
    });

    let water_mat = Material::textured(
        Maps {
            albedo: None,
            metal_rough: Some(mr_tex_id),
            normal: Some(normal_tex_id),
            height: None,
            uv_scale: [1.0, 1.0],
            normal_strength: 0.75,
            parallax_scale: 0.0,
            ..Maps::NONE
        },
        0.72,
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
            DEFAULT_CASCADE_SIZES[0] as f32,
            DEFAULT_CASCADE_SIZES[1] as f32,
            DEFAULT_CASCADE_SIZES[2] as f32,
        ],
        atlas_res: res as u32,
        max_disp_xz: 4.5,
        max_height: 4.5,
        choppiness: 1.15,
        foam_strength: 1.2,
        water_color: water_body_color(depth),
        depth: depth as f32,
        visible: true,
    });

    OceanTextures {
        atlas_tex_id,
        normal_tex_id,
        mr_tex_id,
        atlas_pixels,
        normal_pixels,
        mr_pixels,
    }
}

/// Deterministic wind-blown sea-spray droplet emitted off breaking whitecaps.
#[derive(Debug, Clone)]
pub(crate) struct SprayParticle {
    pub pos: Vec3,
    pub vel: Vec3,
    pub age: f64,
    pub life: f64,
}

/// Advances living spray droplets, emits new droplets off foamy crests in gale
/// winds (`≥ 10 m/s`), and writes instance offsets into `scene`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_spray(
    spray: &mut Vec<SprayParticle>,
    spray_rng: &mut Rng,
    ocean: &OceanCascadesF32,
    buoy_pos: Vec3,
    wind_dir: f64,
    wind_speed: f64,
    dt: f64,
    scene: &mut Scene,
    spray_instance_idx: usize,
) {
    let (ws, wc) = sin_cos(wind_dir);
    let wind_vec = Vec3::new(wc * wind_speed, 0.0, ws * wind_speed);

    let mut i = 0;
    while i < spray.len() {
        spray[i].age += dt;
        if spray[i].age >= spray[i].life || spray[i].pos.y < -1.0 {
            spray.swap_remove(i);
        } else {
            let p = &mut spray[i];
            p.vel.x += (wind_vec.x * 0.65 - p.vel.x) * 1.4 * dt;
            p.vel.z += (wind_vec.z * 0.65 - p.vel.z) * 1.4 * dt;
            p.vel.y -= GRAVITY * 0.45 * dt;
            p.pos.x += p.vel.x * dt;
            p.pos.y += p.vel.y * dt;
            p.pos.z += p.vel.z * dt;
            i += 1;
        }
    }

    if wind_speed >= 10.0 {
        let target = (((wind_speed - 10.0) / 7.0).clamp(0.0, 1.0) * (SPRAY_COUNT as f64)) as usize;
        let mut attempts = 0;
        while spray.len() < target && attempts < 36 {
            attempts += 1;
            let rx = buoy_pos.x + spray_rng.range(-24.0, 24.0);
            let rz = buoy_pos.z + spray_rng.range(-24.0, 24.0);
            let f = ocean.cascades()[0].foam_at(rx, rz)
                + ocean.cascades()[1].foam_at(rx, rz)
                + ocean.cascades()[2].foam_at(rx, rz);
            if f > 0.08 {
                let h = ocean.height_at(rx, rz);
                spray.push(SprayParticle {
                    pos: Vec3::new(rx, h + 0.22, rz),
                    vel: Vec3::new(
                        wind_vec.x * 0.45 + spray_rng.range(-1.4, 1.4),
                        spray_rng.range(1.6, 3.8),
                        wind_vec.z * 0.45 + spray_rng.range(-1.4, 1.4),
                    ),
                    age: 0.0,
                    life: spray_rng.range(0.65, 1.45),
                });
            }
        }
    }

    if let Some(inst) = scene.instances.get_mut(spray_instance_idx) {
        inst.offsets.clear();
        for p in spray.iter() {
            inst.offsets.push(p.pos);
        }
    }
}

/// Packs all three cascades into `atlas_pixels` (`3N × 2N` RGBA8) and cascade 2
/// into `normal_pixels` + `mr_pixels` (`N × N` RGBA8), updating quantization
/// scales on `scene.ocean`.
pub(crate) fn pack_ocean_textures(
    ocean: &OceanCascadesF32,
    res: usize,
    wind_speed: f64,
    scene: &mut Scene,
    atlas_pixels: &mut [u8],
    normal_pixels: &mut [u8],
    mr_pixels: &mut [u8],
) {
    let cascades = ocean.cascades();
    let atlas_w = res * 3;

    let (max_xz, max_y) = compute_displacement_bounds(cascades);
    let inv_xz = 1.0 / max_xz;
    let inv_y = 1.0 / max_y;

    if let Some(ol) = scene.ocean.as_mut() {
        ol.max_disp_xz = max_xz as f32;
        ol.max_height = max_y as f32;
        ol.foam_strength = (1.1 + 0.08 * (wind_speed - 7.0).max(0.0)).clamp(1.0, 2.2) as f32;
    }

    for (ci, cascade) in cascades.iter().enumerate() {
        let dx = cascade.dx();
        let h = cascade.height();
        let dz = cascade.dz();
        let nx = cascade.norm_x();
        let ny = cascade.norm_y();
        let nz = cascade.norm_z();
        let foam = cascade.foam();
        let x_off = ci * res;
        for iz in 0..res {
            for ix in 0..res {
                let si = iz * res + ix;
                let top_p = (iz * atlas_w + x_off + ix) * 4;
                atlas_pixels[top_p] = encode_signed(f64::from(dx[si]) * inv_xz);
                atlas_pixels[top_p + 1] = encode_signed(f64::from(h[si]) * inv_y);
                atlas_pixels[top_p + 2] = encode_signed(f64::from(dz[si]) * inv_xz);
                atlas_pixels[top_p + 3] = encode_unit(f64::from(foam[si]));

                let bot_p = ((res + iz) * atlas_w + x_off + ix) * 4;
                atlas_pixels[bot_p] = encode_signed(f64::from(nx[si]));
                atlas_pixels[bot_p + 1] = encode_unit(f64::from(ny[si]));
                atlas_pixels[bot_p + 2] = encode_signed(f64::from(nz[si]));
                atlas_pixels[bot_p + 3] = 255;
            }
        }
    }

    let detail = &cascades[2];
    let d_nx = detail.norm_x();
    let d_ny = detail.norm_y();
    let d_nz = detail.norm_z();
    let d_foam = detail.foam();
    for i in 0..(res * res) {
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

#[cfg_attr(
    all(target_arch = "wasm32", not(target_feature = "simd128")),
    inline(never)
)]
fn compute_displacement_bounds(cascades: &[simbiguity_waves::OceanF32; 3]) -> (f64, f64) {
    let mut max_xz = 0.5_f32;
    let mut max_y = 0.5_f32;
    for c in cascades {
        for &v in c.dx() {
            max_xz = max_xz.max(v.abs());
        }
        for &v in c.dz() {
            max_xz = max_xz.max(v.abs());
        }
        for &v in c.height() {
            max_y = max_y.max(v.abs());
        }
    }
    (f64::from(max_xz) * 1.05, f64::from(max_y) * 1.05)
}

#[cfg_attr(
    all(target_arch = "wasm32", not(target_feature = "simd128")),
    inline(never)
)]
pub(crate) fn encode_signed(v: f64) -> u8 {
    let clamped = v.clamp(-1.0, 1.0);
    ((clamped * 0.5 + 0.5) * 255.0 + 0.5) as u8
}

#[cfg_attr(
    all(target_arch = "wasm32", not(target_feature = "simd128")),
    inline(never)
)]
pub(crate) fn encode_unit(v: f64) -> u8 {
    let clamped = v.clamp(0.0, 1.0);
    (clamped * 255.0 + 0.5) as u8
}

#[cfg_attr(
    all(target_arch = "wasm32", not(target_feature = "simd128")),
    inline(never)
)]
pub(crate) fn encode_normal_byte(v: f64) -> u8 {
    let clamped = v.clamp(-1.0, 1.0);
    (clamped * 127.0 + 128.5).clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies signed, unit and tangent-normal byte encoders map endpoints
    /// and zero accurately without overflowing `u8`.
    #[test]
    fn byte_encoders_map_extremes_and_midpoint() {
        assert_eq!(encode_signed(-1.0), 0);
        assert_eq!(encode_signed(0.0), 128);
        assert_eq!(encode_signed(1.0), 255);
        assert_eq!(encode_unit(0.0), 0);
        assert_eq!(encode_unit(1.0), 255);
        assert_eq!(encode_normal_byte(0.0), 128);
        assert_eq!(encode_normal_byte(1.0), 255);
    }
}
