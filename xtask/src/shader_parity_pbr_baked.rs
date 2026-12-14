//! Baked-light PBR reference fixture builder for `site/js/shaders/pbr.frag`
//! P0 shader-vs-Rust parity checks.
//!
//! Covers per-light weighted lightmaps (`BakedLight::sample_lightmap`),
//! parallax-corrected reflections (`BakedLight::sample_reflection`), and
//! movable-object irradiance volumes (`BakedLight::sample_volume`).

use std::fmt::Write as _;

use simbiguity_math::Vec3;
use simbiguity_render::bake::BakedLight;
use simbiguity_render::brdf::{DIELECTRIC_F0, PI};
use simbiguity_render::probes::{ProbeGrid, TILE};
use simbiguity_render::screen_gi::env_brdf;

use crate::shader_parity_json::{write_arr3, write_arr4_f32, write_f32_slice, write_vec3};

/// Builds a compact two-channel synthetic [`BakedLight`] fixture exercising
/// lightmap, reflection probe, and irradiance volume sampling in `pbr.frag`.
fn build_baked_parity_fixture() -> BakedLight {
    let lm_w = 4u32;
    let lm_h = 4u32;
    let mut lightmap_texels = vec![0.0f32; 2 * (lm_w as usize) * (lm_h as usize) * 4];
    for y in 0..(lm_h as usize) {
        for x in 0..(lm_w as usize) {
            let idx = (y * (lm_w as usize) + x) * 4;
            let fx = (x as f32 + 0.5) / (lm_w as f32);
            let fy = (y as f32 + 0.5) / (lm_h as f32);
            lightmap_texels[idx] = 2.0 + 6.0 * fx;
            lightmap_texels[idx + 1] = 1.0 + 3.0 * fy;
            lightmap_texels[idx + 2] = 0.5 + 1.0 * fx;
            lightmap_texels[idx + 3] = 1.0;
            let o1 = (lm_w as usize) * (lm_h as usize) * 4 + idx;
            lightmap_texels[o1] = 0.4 + 1.2 * fy;
            lightmap_texels[o1 + 1] = 1.5 + 2.5 * fx;
            lightmap_texels[o1 + 2] = 3.0 + 5.0 * fy;
            lightmap_texels[o1 + 3] = 1.0;
        }
    }

    let refl_inner = 4u32;
    let refl_mips = 2u32;
    let refl_tile = refl_inner + 2;
    let refl_width = refl_mips * refl_tile;
    let refl_height = refl_tile;
    let refl_layer = (refl_width as usize) * (refl_height as usize) * 4;
    let mut refl_texels = vec![0.0f32; 2 * refl_layer];
    for y in 0..(refl_height as usize) {
        for x in 0..(refl_width as usize) {
            let mip = x / (refl_tile as usize);
            let base0 = (y * (refl_width as usize) + x) * 4;
            let base1 = refl_layer + base0;
            let m = if mip == 0 { 1.0f32 } else { 0.45f32 };
            refl_texels[base0] = 4.0 * m;
            refl_texels[base0 + 1] = 2.2 * m;
            refl_texels[base0 + 2] = 1.1 * m;
            refl_texels[base0 + 3] = 1.0;
            refl_texels[base1] = 0.8 * m;
            refl_texels[base1 + 1] = 1.6 * m;
            refl_texels[base1 + 2] = 3.2 * m;
            refl_texels[base1 + 3] = 1.0;
        }
    }

    let vol_grid = ProbeGrid {
        origin: Vec3::new(-1.0, 0.0, -1.0),
        spacing: Vec3::new(2.0, 2.0, 2.0),
        counts: [2, 2, 2],
    };
    let vol_w = (4 * TILE) as u32;
    let vol_h = (2 * TILE * 2) as u32;
    let vol_layer = (vol_w as usize) * (vol_h as usize) * 4;
    let half_texels = (vol_w as usize) * (vol_h as usize / 2);
    let mut vol_texels = vec![0.0f32; 2 * vol_layer];
    for i in 0..half_texels {
        vol_texels[i * 4] = 3.6;
        vol_texels[i * 4 + 1] = 2.4;
        vol_texels[i * 4 + 2] = 1.2;
        vol_texels[i * 4 + 3] = 1.0;
        let o1 = vol_layer + i * 4;
        vol_texels[o1] = 1.0;
        vol_texels[o1 + 1] = 2.0;
        vol_texels[o1 + 2] = 4.0;
        vol_texels[o1 + 3] = 1.0;
        let od = (half_texels + i) * 4;
        vol_texels[od] = 10.0;
        vol_texels[od + 1] = 100.0;
        vol_texels[od + 3] = 1.0;
    }

    BakedLight {
        seed: 42,
        geometry_hash: 0x1234,
        atlas_resolution: lm_w,
        atlas_padding: 1,
        light_count: 2,
        lm_width: lm_w,
        lm_height: lm_h,
        lightmap_texels,
        refl_pos: Vec3::new(0.0, 1.0, 0.0),
        refl_box_min: Vec3::new(-2.0, 0.0, -2.0),
        refl_box_max: Vec3::new(2.0, 3.0, 2.0),
        refl_inner,
        refl_mips,
        refl_width,
        refl_height,
        refl_texels,
        vol_grid,
        vol_normal_bias: 0.05,
        vol_width: vol_w,
        vol_height: vol_h,
        vol_texels,
        weights: vec![[0.65, 0.55, 0.45], [0.25, 0.35, 0.50]],
        default_weights: vec![[1.0, 1.0, 1.0], [1.0, 1.0, 1.0]],
        ref_intensities: vec![100.0, 100.0],
        is_sky_channel: vec![false, false],
        version: 1,
    }
}

/// Appends `"baked":{...}` covering per-light weighted lightmaps,
/// parallax-corrected reflections, and movable-object irradiance volumes.
pub fn write_baked_cases(out: &mut String) {
    let baked = build_baked_parity_fixture();
    let (atlas_w, atlas_h, atlas_texels) = baked.pack_gpu_atlas();
    let u_lm = baked.scene_uniforms(true);
    let u_vol = baked.scene_uniforms(false);
    let weights = baked.weight_uniforms();

    out.push_str(",\"baked\":{\"atlasWidth\":");
    let _ = write!(
        out,
        "{atlas_w},\"atlasHeight\":{atlas_h},\"layers\":{},\"texels\":",
        baked.light_count
    );
    write_f32_slice(out, &atlas_texels);
    out.push_str(",\"sceneUniformsLm\":[");
    for (i, u) in u_lm.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_arr4_f32(out, *u);
    }
    out.push_str("],\"sceneUniformsVol\":[");
    for (i, u) in u_vol.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_arr4_f32(out, *u);
    }
    out.push_str("],\"weightUniforms\":[");
    for (i, w) in weights.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_arr4_f32(out, *w);
    }
    out.push_str("],\"cases\":[");

    let mut first = true;
    let spec_diel = env_brdf([DIELECTRIC_F0; 3], 0.8, 1.0);
    for (name, uv2) in [
        ("baked_lightmap_a", [0.25f64, 0.25]),
        ("baked_lightmap_b", [0.75, 0.625]),
    ] {
        if !first {
            out.push(',');
        }
        first = false;
        let irrad = baked.sample_lightmap(uv2);
        let exp: [f64; 3] = core::array::from_fn(|c| (1.0 - spec_diel[c]) * irrad[c] / PI);
        let _ = write!(
            out,
            "{{\"name\":\"{name}\",\"kind\":\"lightmap\",\"uv2\":[{:.6},{:.6}],\"point\":[0,0,0],\"normal\":[0,1,0],\"v\":[0,1,0],\"expected\":",
            uv2[0], uv2[1]
        );
        write_arr3(out, exp);
        out.push('}');
    }

    {
        let pt = Vec3::new(0.15, 0.85, -0.25);
        let n = Vec3::Y;
        let irrad = baked.sample_volume(pt, n);
        let exp: [f64; 3] = core::array::from_fn(|c| (1.0 - spec_diel[c]) * irrad[c] / PI);
        out.push_str(
            ",{\"name\":\"baked_volume_movable\",\"kind\":\"volume\",\"uv2\":[-1,-1],\"point\":",
        );
        write_vec3(out, pt);
        out.push_str(",\"normal\":");
        write_vec3(out, n);
        out.push_str(",\"v\":");
        write_vec3(out, n);
        out.push_str(",\"expected\":");
        write_arr3(out, exp);
        out.push('}');
    }

    {
        let pt = Vec3::new(0.25, 0.8, -0.15);
        let n = Vec3::Y;
        let v = Vec3::new(0.0, 0.8, 0.6).normalize().expect("unit");
        let r_dir = (n * (2.0 * n.dot(v)) - v).normalize().expect("unit");
        let rough = 0.25;
        let refl = baked.sample_reflection(pt, r_dir, rough);
        let spec_m = env_brdf([1.0, 1.0, 1.0], rough, n.dot(v));
        let exp: [f64; 3] = core::array::from_fn(|c| spec_m[c] * refl[c]);
        out.push_str(",{\"name\":\"baked_reflection_metal\",\"kind\":\"reflection\",\"uv2\":[0.5,0.5],\"point\":");
        write_vec3(out, pt);
        out.push_str(",\"normal\":");
        write_vec3(out, n);
        out.push_str(",\"v\":");
        write_vec3(out, v);
        let _ = write!(out, ",\"roughness\":{rough},\"expected\":");
        write_arr3(out, exp);
        out.push('}');
    }

    out.push_str("]}");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `write_baked_cases` serializes the baked parity atlas, uniforms, and all four lightmap/volume/reflection cases.
    #[test]
    fn write_baked_cases_emits_valid_json_fragment() {
        let mut out = String::from("{");
        write_baked_cases(&mut out);
        out.push('}');
        assert!(out.contains("\"baked\":{\"atlasWidth\":"));
        assert!(out.contains("\"sceneUniformsLm\":"));
        assert!(out.contains("\"sceneUniformsVol\":"));
        assert!(out.contains("\"baked_lightmap_a\""));
        assert!(out.contains("\"baked_volume_movable\""));
        assert!(out.contains("\"baked_reflection_metal\""));
    }
}
