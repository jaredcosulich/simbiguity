//! Isolated live and reference light-path renderers for FLIP error attribution
//! (`xtask realism-breakdown`). Separates shadowed/unshadowed direct light,
//! indirect bounce, and emissive-free radiance.

use simbiguity_geometry::Ray;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_reference::{srgb_to_linear, RgbImage};
use simbiguity_render::brdf::{
    ambient, brdf_in_frame, directional_albedo, exposure, illuminance, illuminance_with_ies,
    multiscatter_scale, sample_multiscatter_lut, schlick_f, sheen_albedo_approx, spectral_fresnel,
    DIELECTRIC_F0, MIN_ROUGHNESS, PI,
};
use simbiguity_render::camera::Camera;
use simbiguity_render::pathtrace::{trace_radiance, TraceHit};
use simbiguity_render::probes::EPSILON;
use simbiguity_render::scene::{LightSource, Material, Scene, Shading};
use simbiguity_render::screen_gi::{env_brdf, env_brdf_spectral};
use simbiguity_render::tonemap::{srgb_encode, tonemap};
use simbiguity_render::TraceScene;

/// Which isolated lighting component to render for live-path attribution.
#[derive(Clone, Copy)]
pub(crate) enum LiveMode {
    DirectShadowed,
    DirectUnshadowed,
    IndirectOnly,
    NoEmissive,
}

pub(crate) fn tone_and_encode(radiance: [f64; 3], exp: f64) -> [f64; 3] {
    let exposed = [radiance[0] * exp, radiance[1] * exp, radiance[2] * exp];
    let mapped = tonemap(exposed);
    [
        srgb_encode(mapped[0]),
        srgb_encode(mapped[1]),
        srgb_encode(mapped[2]),
    ]
}

fn compute_tex_means(scene: &Scene) -> Vec<[f32; 3]> {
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

fn resolve_mat(mut mat: Material, tex_means: &[[f32; 3]]) -> Material {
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
            mat.roughness = (mat.roughness * mean[1]).clamp(0.0, 1.0);
            mat.metallic = (mat.metallic * mean[2]).clamp(0.0, 1.0);
        }
    }
    mat
}

/// Exact mirror of `TraceScene::from_scene` node-to-material mapping (used to
/// detect misalignment against `render_live`'s G-buffer mapping and to label
/// hit geometry accurately).
pub(crate) fn true_trace_mat_to_node(scene: &Scene) -> Vec<usize> {
    let mut promoted = vec![false; scene.nodes.len()];
    for &light in &scene.lights {
        let pos = match light {
            LightSource::Point { position, .. } | LightSource::Spot { position, .. } => {
                Some(position)
            }
            LightSource::Area {
                position,
                shape: simbiguity_render::scene::LightShape::Sphere { .. },
                ies: None,
                ..
            } => Some(position),
            _ => None,
        };
        if let Some(position) = pos {
            for (i, node) in scene.nodes.iter().enumerate() {
                if promoted[i] || !node.visible || node.material.shading != Shading::Unlit {
                    continue;
                }
                let Some(mesh) = scene.meshes.get(node.mesh.0 as usize) else {
                    continue;
                };
                let bounds = mesh.bounds().transformed(&node.transform);
                let ext = (bounds.max - bounds.min) * 0.5;
                let radius = (ext.x + ext.y + ext.z) / 3.0;
                if (bounds.centre() - position).length() <= 0.01 && radius > 1e-4 && radius < 0.5 {
                    promoted[i] = true;
                    break;
                }
            }
        }
    }
    let mut out = Vec::new();
    for (idx, node) in scene.nodes.iter().enumerate() {
        if !node.visible || promoted[idx] || node.material.shading == Shading::Glow {
            continue;
        }
        if scene.meshes.get(node.mesh.0 as usize).is_some() {
            out.push(idx);
        }
    }
    out
}

pub(crate) fn camera_ray(
    inv_vp: Mat4,
    eye: Vec3,
    fallback: Vec3,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Ray {
    let ndc_x = 2.0 * x / w - 1.0;
    let ndc_y = 1.0 - 2.0 * y / h;
    let near = inv_vp.transform_point(Vec3::new(ndc_x, ndc_y, -1.0));
    let far = inv_vp.transform_point(Vec3::new(ndc_x, ndc_y, 1.0));
    Ray::new(eye, (far - near).normalize().unwrap_or(fallback))
}

fn shade_direct(
    scene: &Scene,
    trace_scene: &TraceScene,
    shadowed: &[bool],
    hit: &TraceHit,
    v: Vec3,
    material: &Material,
    use_shadows: bool,
) -> [f64; 3] {
    let mut total = [0.0; 3];
    let n = hit.normal;
    let shadow_origin = hit.point + hit.geo_normal * EPSILON;
    for (idx, light) in scene.lights.iter().enumerate() {
        let (l_dir, max_dist, color) = match light.without_spectrum() {
            LightSource::Sun {
                direction, color, ..
            } => (direction.normalize().unwrap_or(Vec3::Y), 1.0e4, color),
            LightSource::Point {
                position, color, ..
            }
            | LightSource::Spot {
                position, color, ..
            }
            | LightSource::Area {
                position, color, ..
            }
            | LightSource::Projector {
                position, color, ..
            } => {
                let to_l = position - hit.point;
                let dist = to_l.length();
                if dist <= EPSILON {
                    continue;
                }
                (to_l * (1.0 / dist), (dist - EPSILON).max(0.0), color)
            }
            LightSource::Spectral { .. } => continue,
        };
        if n.dot(l_dir) <= 0.0 {
            continue;
        }
        if use_shadows
            && shadowed.get(idx).copied().unwrap_or(false)
            && trace_scene.occluded(shadow_origin, l_dir, max_dist)
        {
            continue;
        }
        let e = match *light {
            LightSource::Area { ies: Some(_), .. } => {
                illuminance_with_ies(light, hit.point, n, &scene.ies_profiles)
            }
            _ => illuminance(light, hit.point, n),
        };
        if e <= 0.0 {
            continue;
        }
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
            total[c] += f[c] * e * f64::from(color[c]);
        }
    }
    total
}

fn shade_indirect(
    scene: &Scene,
    trace_scene: &TraceScene,
    hit: &TraceHit,
    v: Vec3,
    material: &Material,
) -> [f64; 3] {
    let n = hit.normal;
    let nv = n.dot(v).clamp(0.0, 1.0);
    let probe_covers = scene
        .probes
        .as_ref()
        .is_some_and(|p| p.grid.coverage().contains(hit.point));
    let use_sky_ibl = scene
        .sky_ibl
        .as_ref()
        .is_some_and(|ibl| ibl.outdoor || !probe_covers);
    let irrad = if use_sky_ibl {
        scene
            .sky_ibl
            .as_ref()
            .expect("use_sky_ibl implies sky_ibl")
            .sh
            .irradiance(n)
    } else if let Some(probes) = &scene.probes {
        probes.irradiance_or(scene.ambient_lux, hit.point, n)
    } else if scene.ambient_lux > 0.0 {
        return ambient(material, nv, scene.ambient_lux);
    } else {
        return [0.0; 3];
    };
    let metallic = f64::from(material.metallic).clamp(0.0, 1.0);
    let roughness = f64::from(material.roughness).clamp(MIN_ROUGHNESS, 1.0);
    let transmission = f64::from(material.transmission).clamp(0.0, 1.0);
    let color = material.color.map(f64::from);
    let ior = f64::from(material.ior).max(1.0);
    let r0 = (ior - 1.0) / (ior + 1.0);
    let df0 = r0 * r0;
    let f0 = color.map(|c| df0 * (1.0 - metallic) + c * metallic);
    let spectral_fv = spectral_fresnel(material, nv);
    let base_spec = match spectral_fv {
        Some(sf) => env_brdf_spectral(sf, roughness, nv),
        None => env_brdf(f0, roughness, nv),
    };
    let coat = f64::from(material.clearcoat).clamp(0.0, 1.0);
    let (mut spec, coat_fc) = if coat > 0.0 {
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
    if material.multiscatter {
        let e_ss = match trace_scene.ess_lut.as_ref() {
            Some(tex) => sample_multiscatter_lut(tex, nv, roughness),
            None => directional_albedo(nv, roughness),
        };
        let ms = multiscatter_scale(f0, e_ss);
        for c in 0..3 {
            spec[c] = (spec[c] * ms[c]).clamp(0.0, 1.0);
        }
    }
    let mut diff = [0.0; 3];
    for c in 0..3 {
        diff[c] =
            (1.0 - base_spec[c]) * color[c] * (1.0 - metallic) * (1.0 - transmission) * irrad[c]
                / PI;
    }
    let sheen = material.sheen_color.map(|c| f64::from(c).clamp(0.0, 1.0));
    let sheen_max = sheen[0].max(sheen[1]).max(sheen[2]);
    if sheen_max > 0.0 {
        let sr = f64::from(material.sheen_roughness).clamp(MIN_ROUGHNESS, 1.0);
        let e_s = sheen_albedo_approx(nv, sr);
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
    let reflected = if let Some(ibl) = &scene.sky_ibl {
        if use_sky_ibl {
            ibl.sample_prefiltered(refl_dir, roughness)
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
    let mut out = [0.0; 3];
    for c in 0..3 {
        out[c] = diff[c] + spec[c] * reflected[c];
    }
    out
}

pub(crate) fn render_live_pass(
    scene: &Scene,
    trace_scene: &TraceScene,
    camera: &impl Camera,
    width: u32,
    height: u32,
    mode: LiveMode,
) -> RgbImage {
    let w = width.max(1);
    let h = height.max(1);
    let wf = f64::from(w);
    let hf = f64::from(h);
    let eye = camera.eye();
    let inv_vp = camera
        .view_projection(wf / hf)
        .inverse()
        .unwrap_or(Mat4::IDENTITY);
    let near_c = inv_vp.transform_point(Vec3::new(0.0, 0.0, -1.0));
    let far_c = inv_vp.transform_point(Vec3::new(0.0, 0.0, 1.0));
    let fallback = (far_c - near_c).normalize().unwrap_or(-Vec3::Z);

    let mat_to_node = true_trace_mat_to_node(scene);
    let tex_means = compute_tex_means(scene);
    let mut shadowed = vec![false; scene.lights.len()];
    for s in &scene.shadows {
        if let Some(slot) = shadowed.get_mut(s.light) {
            *slot = true;
        }
    }
    let exp = exposure(scene.ev100);
    let mut pixels = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let ray = camera_ray(
                inv_vp,
                eye,
                fallback,
                f64::from(x) + 0.5,
                f64::from(y) + 0.5,
                wf,
                hf,
            );
            let rad = if let Some(hit) = trace_scene.intersect(&ray, 1.0e4) {
                let mat = mat_to_node
                    .get(hit.material)
                    .and_then(|&ni| scene.nodes.get(ni))
                    .map(|n| resolve_mat(n.material, &tex_means))
                    .unwrap_or_else(|| Material::pbr([0.5; 3], 0.5, 0.0));
                if mat.shading == Shading::Unlit {
                    [0.0; 3]
                } else {
                    let v = -ray.dir;
                    match mode {
                        LiveMode::DirectShadowed => {
                            shade_direct(scene, trace_scene, &shadowed, &hit, v, &mat, true)
                        }
                        LiveMode::DirectUnshadowed => {
                            shade_direct(scene, trace_scene, &shadowed, &hit, v, &mat, false)
                        }
                        LiveMode::IndirectOnly => shade_indirect(scene, trace_scene, &hit, v, &mat),
                        LiveMode::NoEmissive => {
                            let d =
                                shade_direct(scene, trace_scene, &shadowed, &hit, v, &mat, true);
                            let ind = shade_indirect(scene, trace_scene, &hit, v, &mat);
                            [d[0] + ind[0], d[1] + ind[1], d[2] + ind[2]]
                        }
                    }
                }
            } else {
                [0.0; 3]
            };
            pixels.push(tone_and_encode(rad, exp));
        }
    }
    RgbImage {
        width: w,
        height: h,
        pixels,
    }
}

/// Renders reference direct-only (`max_bounces = 1`, zero emission),
/// indirect-only (`full_no_emissive - direct_only`), and no-emissive passes.
pub(crate) fn render_ref_passes(
    scene: &Scene,
    camera: &impl Camera,
    width: u32,
    height: u32,
    samples: u32,
) -> (RgbImage, RgbImage, RgbImage) {
    let w = width.max(1);
    let h = height.max(1);
    let wf = f64::from(w);
    let hf = f64::from(h);
    let spp = samples.max(1);
    let inv_spp = 1.0 / f64::from(spp);
    let exp = exposure(scene.ev100);

    let eye = camera.eye();
    let inv_vp = camera
        .view_projection(wf / hf)
        .inverse()
        .unwrap_or(Mat4::IDENTITY);
    let near_c = inv_vp.transform_point(Vec3::new(0.0, 0.0, -1.0));
    let far_c = inv_vp.transform_point(Vec3::new(0.0, 0.0, 1.0));
    let fallback = (far_c - near_c).normalize().unwrap_or(-Vec3::Z);

    let mut ts_no_emit = TraceScene::from_scene(scene);
    for m in &mut ts_no_emit.materials {
        m.emission = [0.0; 3];
    }

    let threads = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1)
        .min(h as usize)
        .max(1);
    let mut direct_rows: Vec<Vec<[f64; 3]>> = (0..h as usize)
        .map(|_| vec![[0.0; 3]; w as usize])
        .collect();
    let mut indirect_rows: Vec<Vec<[f64; 3]>> = (0..h as usize)
        .map(|_| vec![[0.0; 3]; w as usize])
        .collect();
    let mut no_emit_rows: Vec<Vec<[f64; 3]>> = (0..h as usize)
        .map(|_| vec![[0.0; 3]; w as usize])
        .collect();

    let rows_per_chunk = (h as usize).div_ceil(threads);
    let ts_ref = &ts_no_emit;
    std::thread::scope(|scope| {
        for (chunk_idx, ((d_chunk, i_chunk), n_chunk)) in direct_rows
            .chunks_mut(rows_per_chunk)
            .zip(indirect_rows.chunks_mut(rows_per_chunk))
            .zip(no_emit_rows.chunks_mut(rows_per_chunk))
            .enumerate()
        {
            let y_start = chunk_idx * rows_per_chunk;
            scope.spawn(move || {
                for dy in 0..d_chunk.len() {
                    let y = (y_start + dy) as u32;
                    for x in 0..w {
                        let ray = camera_ray(
                            inv_vp,
                            eye,
                            fallback,
                            f64::from(x) + 0.5,
                            f64::from(y) + 0.5,
                            wf,
                            hf,
                        );
                        let mut d_sum = [0.0; 3];
                        let mut n_sum = [0.0; 3];
                        for pass in 0..spp {
                            let seed = ((y as u64) * u64::from(w) + (x as u64))
                                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                                .wrapping_add(
                                    u64::from(pass + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9),
                                )
                                | 1;
                            let mut rng_d = simbiguity_core::Rng::new(seed);
                            let mut rng_n = simbiguity_core::Rng::new(seed);
                            let d = trace_radiance(ts_ref, ray, 1, &mut rng_d);
                            let n = trace_radiance(ts_ref, ray, 12, &mut rng_n);
                            for c in 0..3 {
                                d_sum[c] += d[c];
                                n_sum[c] += n[c];
                            }
                        }
                        let d_rad = [d_sum[0] * inv_spp, d_sum[1] * inv_spp, d_sum[2] * inv_spp];
                        let n_rad = [n_sum[0] * inv_spp, n_sum[1] * inv_spp, n_sum[2] * inv_spp];
                        let i_rad = [
                            (n_rad[0] - d_rad[0]).max(0.0),
                            (n_rad[1] - d_rad[1]).max(0.0),
                            (n_rad[2] - d_rad[2]).max(0.0),
                        ];
                        d_chunk[dy][x as usize] = tone_and_encode(d_rad, exp);
                        i_chunk[dy][x as usize] = tone_and_encode(i_rad, exp);
                        n_chunk[dy][x as usize] = tone_and_encode(n_rad, exp);
                    }
                }
            });
        }
    });

    let flatten = |rows: Vec<Vec<[f64; 3]>>| {
        let mut pixels = Vec::with_capacity((w * h) as usize);
        for row in rows {
            pixels.extend(row);
        }
        RgbImage {
            width: w,
            height: h,
            pixels,
        }
    };
    (
        flatten(direct_rows),
        flatten(indirect_rows),
        flatten(no_emit_rows),
    )
}
