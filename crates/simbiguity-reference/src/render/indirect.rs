//! Indirect diffuse/specular shading, screen-space reflection, and refractive
//! transmission matching `site/js/shaders/{pbr,ssr,transmission}.frag`.

use simbiguity_geometry::Ray;
use simbiguity_math::Vec3;
use simbiguity_render::brdf::{
    ambient, attenuation_to_sigma_a, beer_lambert, fresnel_dielectric_exact, refract, schlick_f,
    sheen_albedo_approx, spectral_fresnel, DIELECTRIC_F0, MIN_ROUGHNESS, PI,
};
use simbiguity_render::pathtrace::TraceHit;
use simbiguity_render::probes::EPSILON;
use simbiguity_render::scene::{Material, Scene};
use simbiguity_render::screen_gi::{
    env_brdf, env_brdf_multiscatter, env_brdf_spectral, ssr_roughness_fade,
};
use simbiguity_render::TraceScene;

use super::ao::{sample_back_irradiance, sample_screen_ao, specular_occlusion};
use super::shade::{resolve_hit_material, shade_live_hit};

/// Computes split-sum indirect specular albedo `(base_spec, spec, coat_fc)` for
/// a PBR material, incorporating spectral/thin-film Fresnel (`env_brdf_spectral`),
/// dielectric clearcoat attenuation, and Kulla–Conty multiple-scattering boost.
pub(super) fn indirect_spec_and_coat(
    material: &Material,
    _trace_scene: &TraceScene,
    f0: [f64; 3],
    roughness: f64,
    nv: f64,
) -> ([f64; 3], [f64; 3], f64) {
    let base_spec = match spectral_fresnel(material, nv) {
        Some(sf) => {
            if material.multiscatter {
                env_brdf_multiscatter(sf, roughness, nv)
            } else {
                env_brdf_spectral(sf, roughness, nv)
            }
        }
        None => {
            if material.multiscatter {
                env_brdf_multiscatter(f0, roughness, nv)
            } else {
                env_brdf(f0, roughness, nv)
            }
        }
    };
    let coat = f64::from(material.clearcoat).clamp(0.0, 1.0);
    let (spec, coat_fc) = if coat > 0.0 {
        let coat_spec = env_brdf(
            [DIELECTRIC_F0; 3],
            f64::from(material.clearcoat_roughness),
            nv,
        )[0] * coat;
        let fc = schlick_f([DIELECTRIC_F0; 3], nv)[0] * coat;
        (
            base_spec.map(|b| (b * (1.0 - fc) + coat_spec).clamp(0.0, 1.0)),
            fc,
        )
    } else {
        (base_spec, 0.0)
    };
    (base_spec, spec, coat_fc)
}

/// Evaluates refracted transmission for glass/water surfaces (`transmission.frag`
/// parity): Snell refraction through entry/exit interfaces, exact dielectric
/// Fresnel split, Beer–Lambert volume absorption, and total internal reflection.
#[allow(clippy::too_many_arguments)]
pub(super) fn shade_indirect_transmission(
    scene: &Scene,
    trace_scene: &TraceScene,
    mat_to_node: &[usize],
    tex_means: &[[f32; 3]],
    shadowed_lights: &[bool],
    hit: &TraceHit,
    v: Vec3,
    material: &Material,
    exp: f64,
    allow_screen_gi: bool,
    irrad: [f64; 3],
    fv: [f64; 3],
    reflected: [f64; 3],
    base_out: [f64; 3],
) -> [f64; 3] {
    let transmission = f64::from(material.transmission).clamp(0.0, 1.0);
    if transmission <= 0.0 {
        return base_out;
    }
    let n = hit.normal;
    let nv = n.dot(v).clamp(0.0, 1.0);
    let ior = f64::from(material.ior).max(1.0);
    let color = material.color.map(f64::from);
    let mut out = base_out;
    let eta_i = if hit.front_face { 1.0 } else { ior };
    let eta_t = if hit.front_face { ior } else { 1.0 };
    let f_exact = fresnel_dielectric_exact(nv, eta_i, eta_t);
    let sigma_a = attenuation_to_sigma_a(
        material.attenuation_color.map(f64::from),
        f64::from(material.attenuation_distance),
    );
    if allow_screen_gi {
        if let Some(t_dir) = refract(v, n, eta_i / eta_t) {
            let in_ray = Ray::new(hit.point - hit.geo_normal * (EPSILON * 2.0), t_dir);
            let (bg_rad, thickness) = if let Some(h2) = trace_scene.intersect(&in_ray, 1.0e4) {
                if h2.material == hit.material && !h2.front_face {
                    let out_dir = refract(-t_dir, h2.normal, ior).unwrap_or(t_dir);
                    let out_ray = Ray::new(h2.point - h2.geo_normal * (EPSILON * 2.0), out_dir);
                    let rad = if let Some(bg_hit) = trace_scene.intersect(&out_ray, 1.0e4) {
                        let bg_mat = resolve_hit_material(
                            scene,
                            trace_scene,
                            mat_to_node,
                            tex_means,
                            bg_hit.material,
                            exp,
                        );
                        shade_live_hit(
                            scene,
                            trace_scene,
                            mat_to_node,
                            tex_means,
                            shadowed_lights,
                            &bg_hit,
                            None,
                            &out_ray,
                            &bg_mat,
                            exp,
                            false,
                        )
                    } else {
                        trace_scene.sky_radiance(out_ray.dir)
                    };
                    (rad, h2.distance)
                } else {
                    let bg_mat = resolve_hit_material(
                        scene,
                        trace_scene,
                        mat_to_node,
                        tex_means,
                        h2.material,
                        exp,
                    );
                    let rad = shade_live_hit(
                        scene,
                        trace_scene,
                        mat_to_node,
                        tex_means,
                        shadowed_lights,
                        &h2,
                        None,
                        &in_ray,
                        &bg_mat,
                        exp,
                        false,
                    );
                    let thick = if hit.front_face { h2.distance } else { 0.0 };
                    (rad, thick)
                }
            } else {
                let thick = if hit.front_face { 0.0 } else { hit.distance };
                (trace_scene.sky_radiance(in_ray.dir), thick)
            };
            let trans = beer_lambert(sigma_a, thickness);
            for c in 0..3 {
                let refr = bg_rad[c] * trans[c] * color[c] * (1.0 - f_exact);
                let refl = reflected[c] * f_exact;
                out[c] = out[c] * (1.0 - transmission) + (refr + refl) * transmission;
            }
        } else {
            for c in 0..3 {
                out[c] = out[c] * (1.0 - transmission) + reflected[c] * transmission;
            }
        }
    } else {
        let back_irrad = if let Some(baked) = &scene.baked_light {
            baked.sample_volume(hit.point, -n)
        } else if let Some(probes) = &scene.probes {
            probes.irradiance_or(scene.ambient_lux, hit.point, -n)
        } else {
            irrad
        };
        let atten = material
            .attenuation_color
            .map(|c| f64::from(c).clamp(0.0, 1.0));
        for c in 0..3 {
            out[c] += transmission * (1.0 - fv[c]) * atten[c] * back_irrad[c] / PI;
        }
    }
    out
}

pub(super) fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let span = edge1 - edge0;
    if span <= 0.0 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / span).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

enum IndirectSource {
    Sampled([f64; 3], Option<[f64; 3]>),
    Flat([f64; 3]),
}

fn sample_indirect_irradiance(
    scene: &Scene,
    hit: &TraceHit,
    hit_lm_uv: Option<[f64; 2]>,
    v: Vec3,
    material: &Material,
    roughness: f64,
    nv: f64,
) -> IndirectSource {
    let n = hit.normal;
    let outdoor_ibl = scene.sky_ibl.as_ref().is_some_and(|ibl| ibl.outdoor);
    if let Some(baked) = &scene.baked_light {
        let diff_e = match hit_lm_uv {
            Some(uv) => baked.sample_lightmap(uv),
            None => baked.sample_volume(hit.point, n),
        };
        let refl_dir = (n * (2.0 * n.dot(v)) - v).normalize().unwrap_or(n);
        let refl_rad = baked.sample_reflection(hit.point, refl_dir, roughness);
        IndirectSource::Sampled(diff_e, Some(refl_rad))
    } else if !outdoor_ibl {
        if let Some(probes) = &scene.probes {
            IndirectSource::Sampled(probes.irradiance_or(scene.ambient_lux, hit.point, n), None)
        } else if let Some(ibl) = &scene.sky_ibl {
            IndirectSource::Sampled(ibl.sh.irradiance(n), None)
        } else if material.transmission > 0.0
            || (scene.ambient_lux > 0.0 && material.transmission_diffuse > 0.0)
        {
            IndirectSource::Sampled([scene.ambient_lux.max(0.0); 3], None)
        } else if scene.ambient_lux > 0.0 {
            IndirectSource::Flat(ambient(material, nv, scene.ambient_lux))
        } else {
            IndirectSource::Flat([0.0; 3])
        }
    } else if let Some(ibl) = &scene.sky_ibl {
        IndirectSource::Sampled(ibl.sh.irradiance(n), None)
    } else if material.transmission > 0.0 {
        IndirectSource::Sampled([scene.ambient_lux.max(0.0); 3], None)
    } else {
        IndirectSource::Flat([0.0; 3])
    }
}

#[allow(clippy::too_many_arguments)]
fn sample_indirect_reflection(
    scene: &Scene,
    trace_scene: &TraceScene,
    mat_to_node: &[usize],
    tex_means: &[[f32; 3]],
    shadowed_lights: &[bool],
    hit: &TraceHit,
    v: Vec3,
    refl_dir: Vec3,
    roughness: f64,
    metallic: f64,
    irrad: [f64; 3],
    baked_spec_rad: Option<[f64; 3]>,
    spec: [f64; 3],
    exp: f64,
    allow_screen_gi: bool,
) -> [f64; 3] {
    let rough_occ = roughness * roughness * (1.0 - metallic);
    let distant = if let Some(ibl) = &scene.sky_ibl {
        if (ibl.outdoor || scene.probes.is_none()) && ibl.mip_count > 0 && !ibl.texels.is_empty() {
            ibl.sample_prefiltered(refl_dir, roughness)
        } else if ibl.outdoor || scene.probes.is_none() {
            [irrad[0] / PI, irrad[1] / PI, irrad[2] / PI]
        } else {
            let env_irrad = scene.probes.as_ref().map_or(irrad, |p| {
                p.irradiance_or(scene.ambient_lux, hit.point, refl_dir)
            });
            [env_irrad[0] / PI, env_irrad[1] / PI, env_irrad[2] / PI]
        }
    } else if let Some(probes) = &scene.probes {
        let env_irrad = probes.irradiance_or(scene.ambient_lux, hit.point, refl_dir);
        [env_irrad[0] / PI, env_irrad[1] / PI, env_irrad[2] / PI]
    } else {
        [irrad[0] / PI, irrad[1] / PI, irrad[2] / PI]
    };
    let mut reflected = if let Some(rad) = baked_spec_rad {
        core::array::from_fn(|c| rad[c] * (1.0 - rough_occ) + (irrad[c] / PI) * rough_occ)
    } else if let Some(rp) = &scene.reflection_probes {
        let (local, cov) = rp.sample(hit.point, refl_dir, roughness);
        let w = cov * (1.0 - rough_occ);
        core::array::from_fn(|c| distant[c] * (1.0 - w) + local[c] * w)
    } else {
        distant
    };

    let ssr_fade = ssr_roughness_fade(roughness, refl_dir.dot(v));
    if allow_screen_gi
        && scene.screen_gi.reflections
        && ssr_fade > 1e-3
        && (spec[0] > 1e-4 || spec[1] > 1e-4 || spec[2] > 1e-4)
    {
        let far = scene.screen_gi.reflection_distance.max(0.1);
        let refl_ray = Ray::new(hit.point + hit.geo_normal * (EPSILON * 2.0), refl_dir);
        let tri_hit = trace_scene.intersect(&refl_ray, far);
        let max_t = tri_hit.map_or(far, |h| h.distance);
        let hit_sample = if let Some((li, dist)) =
            trace_scene.intersect_area_light(&refl_ray, max_t)
        {
            Some((
                dist,
                trace_scene.area_lights[li].radiance_toward(-refl_ray.dir),
            ))
        } else if let Some(rh) = tri_hit {
            let r_mat =
                resolve_hit_material(scene, trace_scene, mat_to_node, tex_means, rh.material, exp);
            let rad = shade_live_hit(
                scene,
                trace_scene,
                mat_to_node,
                tex_means,
                shadowed_lights,
                &rh,
                None,
                &refl_ray,
                &r_mat,
                exp,
                false,
            );
            Some((rh.distance, rad))
        } else {
            None
        };
        if let Some((hit_t, seen)) = hit_sample {
            let trust = (1.0 - smoothstep(0.7 * far, far, hit_t)) * ssr_fade;
            for c in 0..3 {
                reflected[c] = reflected[c] * (1.0 - trust) + seen[c] * trust;
            }
        }
    }
    reflected
}

#[allow(clippy::too_many_arguments)]
pub(super) fn shade_indirect_ambient(
    scene: &Scene,
    trace_scene: &TraceScene,
    mat_to_node: &[usize],
    tex_means: &[[f32; 3]],
    shadowed_lights: &[bool],
    hit: &TraceHit,
    hit_lm_uv: Option<[f64; 2]>,
    v: Vec3,
    material: &Material,
    exp: f64,
    allow_screen_gi: bool,
) -> [f64; 3] {
    let n = hit.normal;
    let nv = n.dot(v).clamp(0.0, 1.0);
    let roughness = f64::from(material.roughness).clamp(MIN_ROUGHNESS, 1.0);
    let (irrad, baked_spec_rad) =
        match sample_indirect_irradiance(scene, hit, hit_lm_uv, v, material, roughness, nv) {
            IndirectSource::Sampled(e, rad) => (e, rad),
            IndirectSource::Flat(rgb) => return rgb,
        };

    let metallic = f64::from(material.metallic).clamp(0.0, 1.0);
    let transmission = f64::from(material.transmission).clamp(0.0, 1.0);
    let color = material.color.map(f64::from);
    let ior = f64::from(material.ior).max(1.0);
    let r0 = (ior - 1.0) / (ior + 1.0);
    let df0 = r0 * r0;
    let f0 = color.map(|c| df0 * (1.0 - metallic) + c * metallic);
    let fv = spectral_fresnel(material, nv).unwrap_or_else(|| schlick_f(f0, nv));
    let (base_spec, mut spec, coat_fc) =
        indirect_spec_and_coat(material, trace_scene, f0, roughness, nv);
    let is_baked = scene.baked_light.is_some();

    let td = f64::from(material.transmission_diffuse).clamp(0.0, 1.0);
    let ao_enabled = allow_screen_gi
        && scene.screen_gi.ao
        && scene.screen_gi.ao_radius > 0.0
        && (scene.probes.is_none() || scene.sky_ibl.as_ref().is_some_and(|i| i.outdoor))
        && scene.baked_light.is_none();
    let raw_ao = if ao_enabled {
        sample_screen_ao(
            trace_scene,
            hit.point + hit.geo_normal * (EPSILON * 2.0),
            n,
            scene.screen_gi.ao_radius,
        )
    } else {
        1.0
    };
    // Grass blades (`Program::Grass` — non-shadow-casting, no alpha cutout,
    // `td > 0`) use `bladeAo = mix(0.45, 1.0, bladeT)` in `grass.frag` rather
    // than opaque-hemisphere GTAO, whereas alpha-cutout tree crowns keep full AO.
    let is_grass_blade = td > 0.0
        && material.alpha_cutoff <= 0.0
        && scene.grass.is_some()
        && !trace_scene
            .casts_shadow()
            .get(hit.material)
            .copied()
            .unwrap_or(true);
    let ao = if is_grass_blade {
        0.45 + 0.55 * raw_ao
    } else {
        raw_ao
    };
    let mut diff = [0.0; 3];
    for c in 0..3 {
        diff[c] = (1.0 - base_spec[c])
            * color[c]
            * (1.0 - metallic)
            * (1.0 - transmission)
            * (1.0 - td)
            * irrad[c]
            * ao
            / PI;
    }
    if td > 0.0 {
        let (back_irrad, raw_back_ao) =
            sample_back_irradiance(scene, trace_scene, hit, irrad, ao_enabled, raw_ao);
        let back_ao = if is_grass_blade {
            0.45 + 0.55 * raw_back_ao
        } else {
            raw_back_ao
        };
        for c in 0..3 {
            diff[c] +=
                color[c] * (1.0 - metallic) * (1.0 - transmission) * td * back_irrad[c] * back_ao
                    / PI;
        }
    }
    let sheen = material.sheen_color.map(|c| f64::from(c).clamp(0.0, 1.0));
    let sheen_max = sheen[0].max(sheen[1]).max(sheen[2]);
    if sheen_max > 0.0 {
        let sr = f64::from(material.sheen_roughness).clamp(MIN_ROUGHNESS, 1.0);
        let e_s = if is_baked {
            simbiguity_render::charlie_directional_albedo(nv, sr)
        } else {
            sheen_albedo_approx(nv, sr)
        };
        let atten = (1.0 - sheen_max * e_s).clamp(0.0, 1.0);
        for c in 0..3 {
            diff[c] = diff[c] * atten + sheen[c] * e_s * irrad[c] / PI;
            spec[c] *= atten;
        }
    }
    if coat_fc > 0.0 {
        for d in &mut diff {
            *d *= 1.0 - coat_fc;
        }
    }

    let refl_dir = (n * (2.0 * n.dot(v)) - v).normalize().unwrap_or(n);
    let reflected = sample_indirect_reflection(
        scene,
        trace_scene,
        mat_to_node,
        tex_means,
        shadowed_lights,
        hit,
        v,
        refl_dir,
        roughness,
        metallic,
        irrad,
        baked_spec_rad,
        spec,
        exp,
        allow_screen_gi,
    );

    let spec_occ = if ao_enabled {
        specular_occlusion(nv, ao, roughness)
    } else {
        1.0
    };
    let foliage_spec_scale = if material.alpha_cutoff > 0.0 || td > 0.0 {
        0.08 + 0.18 * nv
    } else {
        1.0
    };
    let mut out = [0.0; 3];
    for c in 0..3 {
        out[c] = diff[c] + spec[c] * foliage_spec_scale * spec_occ * reflected[c];
    }
    shade_indirect_transmission(
        scene,
        trace_scene,
        mat_to_node,
        tex_means,
        shadowed_lights,
        hit,
        v,
        material,
        exp,
        allow_screen_gi,
        irrad,
        fv,
        reflected,
        out,
    )
}
