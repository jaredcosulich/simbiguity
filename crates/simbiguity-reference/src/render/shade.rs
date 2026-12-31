//! Direct lighting, backlit subsurface scattering, and top-level live hit
//! shading for the CPU live renderer.

use simbiguity_geometry::Ray;
use simbiguity_math::Vec3;
use simbiguity_render::brdf::{
    brdf_in_frame, illuminance, illuminance_with_ies, point_candela, range_window, spot_candela,
    spot_cone, PI,
};
use simbiguity_render::pathtrace::TraceHit;
use simbiguity_render::probes::EPSILON;
use simbiguity_render::scene::{LightSource, Material, Scene, Shading};
use simbiguity_render::subsurface::{burley_d, thin_transmittance};
use simbiguity_render::TraceScene;

use alloc::vec::Vec;

use crate::flip::srgb_to_linear;

use super::indirect::shade_indirect_ambient;
use super::shade_spectral::{
    accumulate_spectral_light, direct_light_geometry, finalize_spectral_radiance,
};

pub(super) fn compute_texture_means(scene: &Scene) -> Vec<[f32; 3]> {
    scene
        .textures
        .iter()
        .map(|tex| {
            let px_count = tex.pixels.len() / 4;
            if px_count == 0 {
                return [1.0, 1.0, 1.0];
            }
            let step = (px_count / 4096).max(1);
            let mut sum = [0.0_f64; 3];
            let mut n = 0usize;
            let mut i = 0usize;
            while i < px_count {
                let base = i * 4;
                for (c, dst) in sum.iter_mut().enumerate() {
                    let s = f64::from(tex.pixels[base + c]) / 255.0;
                    *dst += if tex.srgb { srgb_to_linear(s) } else { s };
                }
                n += 1;
                i += step;
            }
            let inv = 1.0 / (n.max(1) as f64);
            [
                (sum[0] * inv) as f32,
                (sum[1] * inv) as f32,
                (sum[2] * inv) as f32,
            ]
        })
        .collect()
}

pub(super) fn resolve_material_maps(mut mat: Material, tex_means: &[[f32; 3]]) -> Material {
    if let Some(id) = mat.maps.albedo {
        if let Some(&mean) = tex_means.get(id.0 as usize) {
            mat.color = [
                (mat.color[0] * mean[0]).clamp(0.0, 1.0),
                (mat.color[1] * mean[1]).clamp(0.0, 1.0),
                (mat.color[2] * mean[2]).clamp(0.0, 1.0),
            ];
        }
    }
    if let Some(id) = mat.maps.metal_rough {
        if let Some(&mean) = tex_means.get(id.0 as usize) {
            if mat.maps.packed_surface {
                mat.roughness = (mat.roughness * mean[2]).clamp(0.0, 1.0);
            } else {
                mat.roughness = (mat.roughness * mean[1]).clamp(0.0, 1.0);
                mat.metallic = (mat.metallic * mean[2]).clamp(0.0, 1.0);
            }
        }
    }
    mat
}

fn bsdf_to_material(bsdf: simbiguity_render::trace::Bsdf) -> Material {
    use simbiguity_render::trace::Bsdf;
    match bsdf {
        Bsdf::Lambert { albedo } => Material::pbr(albedo.map(|c| c as f32), 1.0, 0.0),
        Bsdf::Ggx {
            color,
            roughness,
            metallic,
        } => Material::pbr(color.map(|c| c as f32), roughness as f32, metallic as f32),
        Bsdf::Dielectric { ior, roughness, .. } => {
            let mut m = Material::pbr([1.0; 3], roughness as f32, 0.0);
            m.transmission = 1.0;
            m.ior = ior as f32;
            m
        }
        Bsdf::Clearcoat {
            color,
            roughness,
            metallic,
            clearcoat,
            clearcoat_roughness,
            multiscatter,
        } => {
            let mut m = Material::pbr(color.map(|c| c as f32), roughness as f32, metallic as f32)
                .with_multiscatter(multiscatter);
            m.clearcoat = clearcoat as f32;
            m.clearcoat_roughness = clearcoat_roughness as f32;
            m
        }
        Bsdf::Sheen {
            color,
            roughness,
            metallic,
            sheen_color,
            sheen_roughness,
        } => {
            let mut m = Material::pbr(color.map(|c| c as f32), roughness as f32, metallic as f32);
            m.sheen_color = sheen_color.map(|c| c as f32);
            m.sheen_roughness = sheen_roughness as f32;
            m
        }
        Bsdf::AnisoGgx {
            color,
            roughness,
            metallic,
            anisotropy,
            anisotropy_rotation,
            multiscatter,
        } => Material::pbr(color.map(|c| c as f32), roughness as f32, metallic as f32)
            .with_anisotropy(anisotropy as f32, anisotropy_rotation as f32)
            .with_multiscatter(multiscatter),
        Bsdf::Layered {
            color,
            roughness,
            metallic,
            clearcoat,
            clearcoat_roughness,
            sheen_color,
            sheen_roughness,
            anisotropy,
            anisotropy_rotation,
            multiscatter,
        } => {
            let mut m = Material::pbr(color.map(|c| c as f32), roughness as f32, metallic as f32)
                .with_anisotropy(anisotropy as f32, anisotropy_rotation as f32)
                .with_multiscatter(multiscatter);
            m.clearcoat = clearcoat as f32;
            m.clearcoat_roughness = clearcoat_roughness as f32;
            m.sheen_color = sheen_color.map(|c| c as f32);
            m.sheen_roughness = sheen_roughness as f32;
            m
        }
        Bsdf::Spectral {
            color,
            roughness,
            metallic,
            substrate_ior,
            multiscatter,
            ..
        } => Material::pbr(color.map(|c| c as f32), roughness as f32, metallic as f32)
            .with_ior(substrate_ior as f32)
            .with_multiscatter(multiscatter),
        Bsdf::Subsurface { roughness, ior, .. } => {
            Material::pbr([0.8; 3], roughness as f32, 0.0).with_ior(ior as f32)
        }
    }
}

pub(super) fn resolve_hit_material(
    scene: &Scene,
    trace_scene: &TraceScene,
    mat_to_node: &[usize],
    tex_means: &[[f32; 3]],
    material_idx: usize,
    exp: f64,
) -> Material {
    if let Some(node_idx) = mat_to_node.get(material_idx).copied() {
        if let Some(node) = scene.nodes.get(node_idx) {
            return resolve_material_maps(node.material, tex_means);
        }
    }
    let base_idx = trace_scene.base_material_index(material_idx);
    if base_idx != material_idx {
        if let (Some(node_idx), Some(tm)) = (
            mat_to_node.get(base_idx).copied(),
            trace_scene.materials.get(material_idx),
        ) {
            if let Some(node) = scene.nodes.get(node_idx) {
                let mut mat = resolve_material_maps(node.material, tex_means);
                let worn = bsdf_to_material(tm.bsdf);
                if !matches!(tm.bsdf, simbiguity_render::trace::Bsdf::Subsurface { .. }) {
                    mat.color = worn.color;
                }
                mat.roughness = worn.roughness;
                mat.metallic = worn.metallic;
                mat.clearcoat = worn.clearcoat;
                mat.clearcoat_roughness = worn.clearcoat_roughness;
                return mat;
            }
        }
    }
    if let Some(tm) = trace_scene.materials.get(material_idx) {
        let mut mat = bsdf_to_material(tm.bsdf);
        let peak = tm.emission[0].max(tm.emission[1]).max(tm.emission[2]);
        if peak > 0.0 {
            let albedo_peak = mat.color[0].max(mat.color[1]).max(mat.color[2]);
            if albedo_peak <= 1e-6 {
                // Pure emitter (Shading::Unlit): Bsdf::from_material zeroes albedo
                // and carries `color / exp` in `tm.emission`.
                mat.shading = Shading::Unlit;
                mat.color = tm.emission.map(|c| (c * exp) as f32);
            } else {
                mat.emissive = (peak * exp / f64::from(albedo_peak)) as f32;
            }
        } else {
            let td = trace_scene
                .transmission_diffuse()
                .get(material_idx)
                .copied()
                .unwrap_or(0.0);
            if td > 0.0 {
                mat.transmission_diffuse = td;
                mat.double_sided = true;
            } else if !trace_scene
                .casts_shadow()
                .get(material_idx)
                .copied()
                .unwrap_or(true)
            {
                if let Some(grass) = &scene.grass {
                    if grass.material.transmission_diffuse > 0.0 {
                        mat.transmission_diffuse = grass.material.transmission_diffuse;
                    }
                    mat.double_sided = true;
                }
            }
            if trace_scene
                .alpha_cutoffs()
                .get(material_idx)
                .copied()
                .unwrap_or(0.0)
                > 0.0
            {
                mat.alpha_cutoff = trace_scene.alpha_cutoffs()[material_idx];
                mat.double_sided = true;
            }
        }
        return mat;
    }
    Material::pbr([0.5; 3], 0.5, 0.0)
}

/// Computes backlit thin-slab subsurface transmittance for one direct light
/// source, matching `site/js/shaders/pbr.frag` (`burley_d` + `thin_transmittance`).
pub(super) fn shade_direct_backlit_sss(
    light: &LightSource,
    hit: &TraceHit,
    v: Vec3,
    l_dir: Vec3,
    color: [f32; 3],
    material: &Material,
) -> [f64; 3] {
    let has_sss = material.has_subsurface() && material.thickness > 0.0;
    let td = f64::from(material.transmission_diffuse).clamp(0.0, 1.0);
    if !has_sss && td <= 0.0 {
        return [0.0; 3];
    }
    let e_back = match light.without_spectrum() {
        LightSource::Sun { lux, .. } => lux,
        LightSource::Point {
            position,
            lumens,
            range,
            ..
        } => {
            let d = (position - hit.point).length();
            if d > EPSILON {
                point_candela(lumens) / (d * d) * range_window(d, range)
            } else {
                0.0
            }
        }
        LightSource::Spot {
            position,
            direction,
            lumens,
            inner,
            outer,
            range,
            ..
        } => {
            let to_l = position - hit.point;
            let d = to_l.length();
            if d > EPSILON {
                let cos_a = (-to_l * (1.0 / d)).dot(direction.normalize().unwrap_or(-Vec3::Y));
                spot_candela(lumens, outer) / (d * d)
                    * range_window(d, range)
                    * spot_cone(cos_a, inner, outer)
            } else {
                0.0
            }
        }
        _ => 0.0,
    };
    if e_back <= 0.0 {
        return [0.0; 3];
    }
    let n = hit.normal;
    let non_metal = 1.0 - f64::from(material.metallic).clamp(0.0, 1.0);
    if !has_sss {
        let back_nl = (-n.dot(l_dir)).max(0.0);
        if back_nl <= 0.0 {
            return [0.0; 3];
        }
        return core::array::from_fn(|c| {
            f64::from(material.color[c]) * non_metal * td * back_nl * e_back * f64::from(color[c])
                / PI
        });
    }
    let sss = &material.subsurface;
    let d_vec = core::array::from_fn(|c| {
        burley_d(
            f64::from(material.color[c]),
            f64::from(sss.mfp[c]) * f64::from(sss.scale),
        )
    });
    let thin_t = thin_transmittance(f64::from(material.thickness), d_vec);
    let back_h = (l_dir + n * 0.35).normalize().unwrap_or(l_dir);
    let vb = v.dot(-back_h).clamp(0.0, 1.0);
    let view_back = vb * vb * vb;
    let wrap_back = ((-n).dot(l_dir) * 0.5 + 0.5).clamp(0.0, 1.0);
    let trans_term = 0.55 * view_back + 0.35 * wrap_back;
    core::array::from_fn(|c| {
        f64::from(material.color[c])
            * non_metal
            * thin_t[c]
            * trans_term
            * e_back
            * f64::from(color[c])
            / PI
    })
}

pub(super) fn shade_direct_lights(
    scene: &Scene,
    trace_scene: &TraceScene,
    shadowed_lights: &[bool],
    hit: &TraceHit,
    v: Vec3,
    material: &Material,
) -> [f64; 3] {
    let mut total = [0.0; 3];
    let mut band_acc = [0.0; 8];
    let mut has_band_acc = false;
    let n = hit.normal;
    let shadow_origin = hit.point + hit.geo_normal * EPSILON;

    for (light_idx, light) in scene.lights.iter().enumerate() {
        let base = light.without_spectrum();
        let Some((l_dir, max_dist, color)) = direct_light_geometry(&base, hit.point) else {
            continue;
        };

        let proj = simbiguity_render::projector::projected_color(&base, &scene.textures, hit.point);
        if proj[0] <= 0.0 && proj[1] <= 0.0 && proj[2] <= 0.0 {
            continue;
        }
        let eff_color = [
            color[0] * proj[0] as f32,
            color[1] * proj[1] as f32,
            color[2] * proj[2] as f32,
        ];

        let back_occluded = !material.has_subsurface()
            && material.transmission_diffuse > 0.0
            && shadowed_lights.get(light_idx).copied().unwrap_or(false)
            && trace_scene.occluded(hit.point - hit.geo_normal * EPSILON, l_dir, max_dist);
        if !back_occluded {
            let sss_back = shade_direct_backlit_sss(&base, hit, v, l_dir, eff_color, material);
            for c in 0..3 {
                total[c] += sss_back[c];
            }
        }

        if n.dot(l_dir) <= 0.0 {
            continue;
        }
        if shadowed_lights.get(light_idx).copied().unwrap_or(false)
            && trace_scene.occluded(shadow_origin, l_dir, max_dist)
        {
            continue;
        }

        let e = match base {
            LightSource::Area { ies: Some(_), .. } => {
                illuminance_with_ies(&base, hit.point, n, &scene.ies_profiles)
            }
            _ => illuminance(&base, hit.point, n),
        };
        if e <= 0.0 {
            continue;
        }

        if let (Some(surface), Some(l_bands)) = (material.spectrum, scene.light_spectrum(light_idx))
        {
            accumulate_spectral_light(
                &mut band_acc,
                hit,
                v,
                l_dir,
                material,
                &surface,
                &l_bands,
                e,
                proj,
                trace_scene.ess_lut.as_ref(),
            );
            has_band_acc = true;
        } else {
            let f = brdf_in_frame(
                n,
                hit.tangent,
                hit.bitangent,
                v,
                l_dir,
                material,
                trace_scene.ess_lut.as_ref(),
            );
            for c in 0..3 {
                total[c] += f[c] * e * f64::from(color[c]) * proj[c];
            }
        }
    }

    if has_band_acc {
        finalize_spectral_radiance(&mut total, &band_acc);
    }

    total
}

#[allow(clippy::too_many_arguments)]
pub(super) fn shade_live_hit(
    scene: &Scene,
    trace_scene: &TraceScene,
    mat_to_node: &[usize],
    tex_means: &[[f32; 3]],
    shadowed_lights: &[bool],
    hit: &TraceHit,
    hit_lm_uv: Option<[f64; 2]>,
    ray: &Ray,
    material: &Material,
    exp: f64,
    allow_screen_gi: bool,
) -> [f64; 3] {
    let safe_exp = exp.max(1e-12);
    if material.shading == Shading::Unlit {
        return material.color.map(|c| f64::from(c) / safe_exp);
    }

    let mut total = if material.emissive > 0.0 {
        material
            .color
            .map(|c| f64::from(c) * f64::from(material.emissive) / safe_exp)
    } else {
        [0.0; 3]
    };

    let weathered_mat;
    let material = if scene.surface_weather.is_active() && material.weather.is_active() {
        let h =
            simbiguity_render::surface_weather::puddle_hollow_height([hit.point.x, hit.point.z]);
        weathered_mat = simbiguity_render::surface_weather::apply_surface_weather_to_material(
            *material,
            &scene.surface_weather,
            hit.geo_normal,
            hit.point,
            h,
            1.0,
        );
        &weathered_mat
    } else {
        material
    };

    let v = -ray.dir;
    let direct = shade_direct_lights(scene, trace_scene, shadowed_lights, hit, v, material);
    let indirect = shade_indirect_ambient(
        scene,
        trace_scene,
        mat_to_node,
        tex_means,
        shadowed_lights,
        hit,
        hit_lm_uv,
        v,
        material,
        exp,
        allow_screen_gi,
    );
    for c in 0..3 {
        total[c] += direct[c] + indirect[c];
    }
    total
}
