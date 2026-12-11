//! Native live renderer (exact CPU match to `simbiguity_render::brdf` + probes)
//! and deterministic hash-cached reference path tracer (`PhotoRenderer`).

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use simbiguity_geometry::Ray;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::brdf::{
    ambient, brdf, exposure, illuminance, illuminance_with_ies, schlick_f, sheen_albedo_approx,
    MIN_ROUGHNESS, PI,
};
use simbiguity_render::camera::Camera;
use simbiguity_render::pathtrace::TraceHit;
use simbiguity_render::probes::EPSILON;
use simbiguity_render::scene::{LightSource, Material, Scene, Shading};
use simbiguity_render::screen_gi::env_brdf_clearcoat;
use simbiguity_render::tonemap::{srgb_encode, tonemap};
use simbiguity_render::{PhotoRenderer, TraceScene};

use crate::realism_checks::{GBuffer, GBufferPixel};
use crate::realism_image::RgbImage;

/// Maps each `TraceScene` material index back to the originating `Scene::nodes`
/// index so live shading and G-buffer checks see exact material and node ids.
fn build_material_to_node_map(scene: &Scene) -> Vec<usize> {
    let mut promoted_nodes = vec![false; scene.nodes.len()];
    for &light in &scene.lights {
        let pos = match light {
            LightSource::Point { position, .. }
            | LightSource::Spot { position, .. }
            | LightSource::Area { position, .. } => Some(position),
            _ => None,
        };
        if let Some(position) = pos {
            for (i, node) in scene.nodes.iter().enumerate() {
                if promoted_nodes[i] || !node.visible || node.material.shading != Shading::Unlit {
                    continue;
                }
                let Some(mesh) = scene.meshes.get(node.mesh.0 as usize) else {
                    continue;
                };
                let bounds = mesh.bounds().transformed(&node.transform);
                let ext = (bounds.max - bounds.min) * 0.5;
                let radius = (ext.x + ext.y + ext.z) / 3.0;
                if (bounds.centre() - position).length() <= 0.01 && radius > 1e-4 && radius < 0.5 {
                    promoted_nodes[i] = true;
                    break;
                }
            }
        }
    }

    let mut mat_to_node = Vec::new();
    for (node_idx, node) in scene.nodes.iter().enumerate() {
        if !node.visible || promoted_nodes[node_idx] || node.material.shading == Shading::Glow {
            continue;
        }
        if scene.meshes.get(node.mesh.0 as usize).is_some() {
            mat_to_node.push(node_idx);
        }
    }
    mat_to_node
}

/// Renders `scene` from `camera` using the live renderer's shading model
/// (`brdf`, `scene.shadows`, `scene.probes` / `scene.sky_ibl` / `ambient_lux`,
/// AgX filmic tonemap and sRGB encode), returning the sRGB image and G-buffer.
pub fn render_live(
    scene: &Scene,
    camera: &impl Camera,
    width: u32,
    height: u32,
) -> (RgbImage, GBuffer) {
    let w = width.max(1);
    let h = height.max(1);
    let trace_scene = TraceScene::from_scene(scene);
    let mat_to_node = build_material_to_node_map(scene);
    let tex_means = compute_texture_means(scene);

    let shadowed_lights: HashSet<usize> = scene.shadows.iter().map(|s| s.light).collect();
    let aspect = f64::from(w) / f64::from(h);
    let eye = camera.eye();
    let inv_vp = camera
        .view_projection(aspect)
        .inverse()
        .unwrap_or(Mat4::IDENTITY);
    let near_c = inv_vp.transform_point(Vec3::new(0.0, 0.0, -1.0));
    let far_c = inv_vp.transform_point(Vec3::new(0.0, 0.0, 1.0));
    let fallback_dir = (far_c - near_c).normalize().unwrap_or(-Vec3::Z);

    let exp = exposure(scene.ev100);
    let sky_nits = trace_scene.sky;
    let n_pixels = (w as usize) * (h as usize);
    let mut pixels = Vec::with_capacity(n_pixels);
    let mut gbuf = Vec::with_capacity(n_pixels);

    let wf = f64::from(w);
    let hf = f64::from(h);
    // When TAA is active on the scene, integrate a 2×2 rotated-grid subpixel
    // pattern matching the live WebGL2 temporal anti-aliasing kernel.
    let offsets: &[(f64, f64)] = if scene.post.taa {
        &[(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)]
    } else {
        &[(0.5, 0.5)]
    };
    let inv_samples = 1.0 / (offsets.len() as f64);

    for y in 0..h {
        for x in 0..w {
            let mut rad_sum = [0.0; 3];
            for &(ox, oy) in offsets {
                let ndc_x = 2.0 * (f64::from(x) + ox) / wf - 1.0;
                let ndc_y = 1.0 - 2.0 * (f64::from(y) + oy) / hf;
                let near = inv_vp.transform_point(Vec3::new(ndc_x, ndc_y, -1.0));
                let far = inv_vp.transform_point(Vec3::new(ndc_x, ndc_y, 1.0));
                let ray = Ray::new(eye, (far - near).normalize().unwrap_or(fallback_dir));

                let tri_hit = trace_scene.intersect(&ray, 1.0e4);
                let max_t = tri_hit.map_or(1.0e4, |h| h.distance);
                let light_hit = trace_scene.intersect_area_light(&ray, max_t);

                let sample_rad = if let Some((li, _)) = light_hit {
                    trace_scene.area_lights[li].radiance_toward(-ray.dir)
                } else if let Some(hit) = tri_hit {
                    let node_idx = mat_to_node.get(hit.material).copied();
                    let material = node_idx
                        .and_then(|ni| scene.nodes.get(ni))
                        .map(|n| resolve_material_maps(n.material, &tex_means))
                        .unwrap_or_else(|| Material::pbr([0.5; 3], 0.5, 0.0));
                    shade_live_hit(
                        scene,
                        &trace_scene,
                        &shadowed_lights,
                        &hit,
                        &ray,
                        &material,
                        exp,
                    )
                } else {
                    sky_nits
                };
                rad_sum[0] += sample_rad[0];
                rad_sum[1] += sample_rad[1];
                rad_sum[2] += sample_rad[2];
            }
            pixels.push(tone_and_encode(
                [
                    rad_sum[0] * inv_samples,
                    rad_sum[1] * inv_samples,
                    rad_sum[2] * inv_samples,
                ],
                exp,
            ));

            // Center-pixel G-buffer for untextured/depth/normal plausibility checks.
            let ndc_x = 2.0 * (f64::from(x) + 0.5) / wf - 1.0;
            let ndc_y = 1.0 - 2.0 * (f64::from(y) + 0.5) / hf;
            let near = inv_vp.transform_point(Vec3::new(ndc_x, ndc_y, -1.0));
            let far = inv_vp.transform_point(Vec3::new(ndc_x, ndc_y, 1.0));
            let ray = Ray::new(eye, (far - near).normalize().unwrap_or(fallback_dir));
            let tri_hit = trace_scene.intersect(&ray, 1.0e4);
            let max_t = tri_hit.map_or(1.0e4, |h| h.distance);
            if trace_scene.intersect_area_light(&ray, max_t).is_some() {
                gbuf.push(GBufferPixel {
                    depth: max_t,
                    normal: -ray.dir,
                    node: None,
                });
            } else if let Some(hit) = tri_hit {
                let node_idx = mat_to_node.get(hit.material).copied();
                gbuf.push(GBufferPixel {
                    depth: hit.distance,
                    normal: hit.normal,
                    node: node_idx,
                });
            } else {
                gbuf.push(GBufferPixel {
                    depth: f64::INFINITY,
                    normal: Vec3::ZERO,
                    node: None,
                });
            }
        }
    }

    (
        RgbImage {
            width: w,
            height: h,
            pixels,
        },
        GBuffer {
            width: w,
            height: h,
            pixels: gbuf,
        },
    )
}

fn compute_texture_means(scene: &Scene) -> Vec<[f32; 3]> {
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
                    *dst += if tex.srgb {
                        crate::realism::srgb_to_linear(s)
                    } else {
                        s
                    };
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

fn resolve_material_maps(mut mat: Material, tex_means: &[[f32; 3]]) -> Material {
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

fn tone_and_encode(radiance: [f64; 3], exp: f64) -> [f64; 3] {
    let exposed = [radiance[0] * exp, radiance[1] * exp, radiance[2] * exp];
    let mapped = tonemap(exposed);
    [
        srgb_encode(mapped[0]),
        srgb_encode(mapped[1]),
        srgb_encode(mapped[2]),
    ]
}

fn shade_direct_lights(
    scene: &Scene,
    trace_scene: &TraceScene,
    shadowed_lights: &HashSet<usize>,
    hit: &TraceHit,
    v: Vec3,
    material: &Material,
) -> [f64; 3] {
    let mut total = [0.0; 3];
    let n = hit.normal;
    let shadow_origin = hit.point + hit.geo_normal * EPSILON;

    for (light_idx, light) in scene.lights.iter().enumerate() {
        let (l_dir, max_dist, color) = match *light {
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
        };

        if n.dot(l_dir) <= 0.0 {
            continue;
        }
        if shadowed_lights.contains(&light_idx)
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

        let f = brdf(n, v, l_dir, material);
        for c in 0..3 {
            total[c] += f[c] * e * f64::from(color[c]);
        }
    }

    total
}

fn shade_indirect_ambient(scene: &Scene, hit: &TraceHit, v: Vec3, material: &Material) -> [f64; 3] {
    let n = hit.normal;
    let nv = n.dot(v).clamp(0.0, 1.0);
    let irrad = if let Some(probes) = &scene.probes {
        probes.irradiance_or(scene.ambient_lux, hit.point, n)
    } else if let Some(ibl) = &scene.sky_ibl {
        ibl.sh.irradiance(n)
    } else if scene.ambient_lux > 0.0 {
        return ambient(material, nv, scene.ambient_lux);
    } else {
        return [0.0; 3];
    };

    // Match `site/js/shaders/pbr.frag` indirect shading: diffuse + split-sum
    // specular (`env_brdf_clearcoat`), sheen and clearcoat layers.
    let metallic = f64::from(material.metallic).clamp(0.0, 1.0);
    let roughness = f64::from(material.roughness).clamp(MIN_ROUGHNESS, 1.0);
    let transmission = f64::from(material.transmission).clamp(0.0, 1.0);
    let color = material.color.map(f64::from);
    let ior = f64::from(material.ior).max(1.0);
    let r0 = (ior - 1.0) / (ior + 1.0);
    let df0 = r0 * r0;
    let f0 = color.map(|c| df0 * (1.0 - metallic) + c * metallic);
    let fv = schlick_f(f0, nv);
    let (mut spec, coat_fc) = env_brdf_clearcoat(
        f0,
        roughness,
        nv,
        f64::from(material.clearcoat),
        f64::from(material.clearcoat_roughness),
    );
    let mut diff = [0.0; 3];
    for c in 0..3 {
        diff[c] =
            (1.0 - fv[c]) * color[c] * (1.0 - metallic) * (1.0 - transmission) * irrad[c] / PI;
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
    let mut out = [0.0; 3];
    for c in 0..3 {
        out[c] = diff[c] + spec[c] * irrad[c] / PI;
    }
    // For transmissive glass, include Beer–Lambert attenuated background estimate
    // from the opposite-hemisphere probe irradiance so glass reads tinted rather
    // than opaque grey.
    if transmission > 0.0 {
        let back_irrad = if let Some(probes) = &scene.probes {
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

fn shade_live_hit(
    scene: &Scene,
    trace_scene: &TraceScene,
    shadowed_lights: &HashSet<usize>,
    hit: &TraceHit,
    ray: &Ray,
    material: &Material,
    exp: f64,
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

    let v = -ray.dir;
    let direct = shade_direct_lights(scene, trace_scene, shadowed_lights, hit, v, material);
    let indirect = shade_indirect_ambient(scene, hit, v, material);
    for c in 0..3 {
        total[c] += direct[c] + indirect[c];
    }
    total
}

fn hash_light(mix: &mut impl FnMut(&[u8]), light: &LightSource) {
    match *light {
        LightSource::Sun {
            direction,
            lux,
            color,
        } => {
            mix(&[1]);
            for v in [direction.x, direction.y, direction.z, lux] {
                mix(&v.to_bits().to_le_bytes());
            }
            for c in color {
                mix(&c.to_bits().to_le_bytes());
            }
        }
        LightSource::Point {
            position,
            lumens,
            range,
            color,
        } => {
            mix(&[2]);
            for v in [position.x, position.y, position.z, lumens, range] {
                mix(&v.to_bits().to_le_bytes());
            }
            for c in color {
                mix(&c.to_bits().to_le_bytes());
            }
        }
        LightSource::Spot {
            position,
            direction,
            lumens,
            inner,
            outer,
            range,
            color,
        } => {
            mix(&[3]);
            for v in [
                position.x,
                position.y,
                position.z,
                direction.x,
                direction.y,
                direction.z,
                lumens,
                inner,
                outer,
                range,
            ] {
                mix(&v.to_bits().to_le_bytes());
            }
            for c in color {
                mix(&c.to_bits().to_le_bytes());
            }
        }
        LightSource::Area {
            position,
            lumens,
            range,
            color,
            ..
        } => {
            mix(&[4]);
            for v in [position.x, position.y, position.z, lumens, range] {
                mix(&v.to_bits().to_le_bytes());
            }
            for c in color {
                mix(&c.to_bits().to_le_bytes());
            }
        }
        LightSource::Projector {
            position,
            lux,
            range,
            ..
        } => {
            mix(&[5]);
            for v in [position.x, position.y, position.z, lux, range] {
                mix(&v.to_bits().to_le_bytes());
            }
        }
    }
}

/// Deterministic 64-bit FNV-1a hash of a scene, camera, resolution and sample
/// count so cached reference path-traced renders stay valid until geometry,
/// materials, lights, or camera change.
pub fn scene_cache_hash(
    scene: &Scene,
    camera: &impl Camera,
    width: u32,
    height: u32,
    samples: u32,
) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    mix(b"realism-ref-v6");
    mix(&width.to_le_bytes());
    mix(&height.to_le_bytes());
    mix(&samples.to_le_bytes());
    mix(&scene.ev100.to_bits().to_le_bytes());
    mix(&scene.ambient_lux.to_bits().to_le_bytes());

    let eye = camera.eye();
    for c in [eye.x, eye.y, eye.z] {
        mix(&c.to_bits().to_le_bytes());
    }
    let vp = camera.view_projection(f64::from(width.max(1)) / f64::from(height.max(1)));
    for c in vp.m {
        mix(&c.to_bits().to_le_bytes());
    }
    for l in &scene.lights {
        hash_light(&mut mix, l);
    }
    mix(&(scene.nodes.len() as u64).to_le_bytes());
    for node in &scene.nodes {
        mix(&[u8::from(node.visible)]);
        mix(&node.mesh.0.to_le_bytes());
        for c in node.transform.m {
            mix(&c.to_bits().to_le_bytes());
        }
        for c in node.material.color {
            mix(&c.to_bits().to_le_bytes());
        }
        mix(&node.material.roughness.to_bits().to_le_bytes());
        mix(&node.material.metallic.to_bits().to_le_bytes());
        mix(&node.material.emissive.to_bits().to_le_bytes());
        mix(&node
            .material
            .maps
            .albedo
            .map_or(u32::MAX, |t| t.0)
            .to_le_bytes());
        mix(&node
            .material
            .maps
            .metal_rough
            .map_or(u32::MAX, |t| t.0)
            .to_le_bytes());
    }
    mix(&(scene.textures.len() as u64).to_le_bytes());
    mix(&(scene.meshes.len() as u64).to_le_bytes());
    for m in &scene.meshes {
        mix(&(m.vertices.len() as u64).to_le_bytes());
        mix(&(m.indices.len() as u64).to_le_bytes());
        let b = m.bounds();
        for c in [b.min.x, b.min.y, b.min.z, b.max.x, b.max.y, b.max.z] {
            mix(&c.to_bits().to_le_bytes());
        }
    }
    h
}

/// Renders the path-traced reference image (`PhotoRenderer`) to `samples`
/// passes with an explicit RNG `seed`, parallelising pixel rows across CPU
/// cores while producing bit-identical output to single-threaded `PhotoRenderer`.
pub fn render_reference_with_seed(
    scene: &Scene,
    camera: &impl Camera,
    width: u32,
    height: u32,
    samples: u32,
    seed: u64,
) -> RgbImage {
    let w = width.max(1);
    let h = height.max(1);
    let spp = samples.max(1);
    let trace_scene = TraceScene::from_scene(scene);
    let photo = PhotoRenderer::with_seed(trace_scene, camera, w, h, seed);
    let exp = photo.exposure_scale();
    let inv_spp = 1.0 / f64::from(spp);

    let threads = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1)
        .min(h as usize)
        .max(1);
    let mut rows: Vec<Vec<[f64; 3]>> = (0..h as usize)
        .map(|_| vec![[0.0; 3]; w as usize])
        .collect();

    let rows_per_chunk = (h as usize).div_ceil(threads);
    std::thread::scope(|scope| {
        for (chunk_idx, chunk) in rows.chunks_mut(rows_per_chunk).enumerate() {
            let y_start = chunk_idx * rows_per_chunk;
            let photo_ref = &photo;
            scope.spawn(move || {
                for (dy, row) in chunk.iter_mut().enumerate() {
                    let y = (y_start + dy) as u32;
                    for (x, pixel) in row.iter_mut().enumerate() {
                        let mut sum = [0.0; 3];
                        for pass in 0..spp {
                            let rad = photo_ref.trace_pixel_sample(x as u32, y, pass);
                            sum[0] += rad[0];
                            sum[1] += rad[1];
                            sum[2] += rad[2];
                        }
                        let exposed = [
                            sum[0] * inv_spp * exp,
                            sum[1] * inv_spp * exp,
                            sum[2] * inv_spp * exp,
                        ];
                        let mapped = tonemap(exposed);
                        *pixel = [
                            srgb_encode(mapped[0]),
                            srgb_encode(mapped[1]),
                            srgb_encode(mapped[2]),
                        ];
                    }
                }
            });
        }
    });

    let mut pixels = Vec::with_capacity((w as usize) * (h as usize));
    for row in rows {
        pixels.extend(row);
    }
    RgbImage {
        width: w,
        height: h,
        pixels,
    }
}

/// Renders the path-traced reference image (`PhotoRenderer`) to `samples`
/// passes, reading/writing a deterministic cache keyed by [`scene_cache_hash`].
pub fn render_reference_cached(
    scene: &Scene,
    camera: &impl Camera,
    width: u32,
    height: u32,
    samples: u32,
    cache_dir: Option<&Path>,
) -> RgbImage {
    let w = width.max(1);
    let h = height.max(1);
    let spp = samples.max(1);
    let expected_bytes = (w as usize) * (h as usize) * 4;

    let cache_path = cache_dir.map(|dir| {
        let hash = scene_cache_hash(scene, camera, w, h, spp);
        dir.join(format!("{hash:016x}.rgba"))
    });

    if let Some(path) = &cache_path {
        if let Ok(bytes) = fs::read(path) {
            if bytes.len() == expected_bytes {
                return RgbImage::from_rgba8(w, h, &bytes);
            }
        }
    }

    let img = render_reference_with_seed(scene, camera, w, h, spp, 0);
    let rgba = img.to_rgba8();

    if let Some(path) = &cache_path {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, &rgba);
    }

    RgbImage::from_rgba8(w, h, &rgba)
}
