//! Native CPU live renderer (exact CPU match to `simbiguity_render::brdf` +
//! probes) and deterministic reference path tracer (`PhotoRenderer`).

use alloc::vec;
use alloc::vec::Vec;
#[cfg(feature = "std")]
use std::{format, fs, path::Path};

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

use crate::flip::srgb_to_linear;
use crate::image::RgbImage;

/// Per-pixel geometric data captured during native live rendering.
#[derive(Debug, Clone, Copy)]
pub struct GBufferPixel {
    /// Hit distance along the camera ray (`f64::INFINITY` on sky miss).
    pub depth: f64,
    /// World-space shading normal (zero on miss).
    pub normal: Vec3,
    /// Index into `Scene::nodes` (`None` on sky miss).
    pub node: Option<usize>,
}

/// Native G-buffer for a rendered view.
#[derive(Debug, Clone)]
pub struct GBuffer {
    /// Buffer width in pixels.
    pub width: u32,
    /// Buffer height in pixels.
    pub height: u32,
    /// Row-major per-pixel geometric records (`width * height` entries).
    pub pixels: Vec<GBufferPixel>,
}

/// Maps each `TraceScene` material index back to the originating `Scene::nodes`
/// index so live shading and G-buffer checks see exact material and node ids.
fn build_material_to_node_map(scene: &Scene) -> Vec<usize> {
    let mut promoted_nodes = vec![false; scene.nodes.len()];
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

/// Builds a boolean lookup mask identifying which `scene.lights` indices have a
/// shadow configuration in `scene.shadows`.
fn build_shadowed_light_mask(scene: &Scene) -> Vec<bool> {
    let mut shadowed_lights = vec![false; scene.lights.len()];
    for s in &scene.shadows {
        if let Some(slot) = shadowed_lights.get_mut(s.light) {
            *slot = true;
        }
    }
    shadowed_lights
}

/// Precomputed camera inverse view-projection data for generating world-space
/// primary rays at arbitrary pixel coordinates and subpixel offsets.
struct CameraRayGen {
    eye: Vec3,
    inv_vp: Mat4,
    fallback_dir: Vec3,
    wf: f64,
    hf: f64,
}

impl CameraRayGen {
    fn new(camera: &impl Camera, w: u32, h: u32) -> Self {
        let wf = f64::from(w);
        let hf = f64::from(h);
        let aspect = wf / hf;
        let eye = camera.eye();
        let inv_vp = camera
            .view_projection(aspect)
            .inverse()
            .unwrap_or(Mat4::IDENTITY);
        let near_c = inv_vp.transform_point(Vec3::new(0.0, 0.0, -1.0));
        let far_c = inv_vp.transform_point(Vec3::new(0.0, 0.0, 1.0));
        let fallback_dir = (far_c - near_c).normalize().unwrap_or(-Vec3::Z);
        Self {
            eye,
            inv_vp,
            fallback_dir,
            wf,
            hf,
        }
    }

    fn ray(&self, x: u32, y: u32, ox: f64, oy: f64) -> Ray {
        let ndc_x = 2.0 * (f64::from(x) + ox) / self.wf - 1.0;
        let ndc_y = 1.0 - 2.0 * (f64::from(y) + oy) / self.hf;
        let near = self.inv_vp.transform_point(Vec3::new(ndc_x, ndc_y, -1.0));
        let far = self.inv_vp.transform_point(Vec3::new(ndc_x, ndc_y, 1.0));
        Ray::new(
            self.eye,
            (far - near).normalize().unwrap_or(self.fallback_dir),
        )
    }
}

/// Precomputed BVH, material lookup, texture means, shadow mask, and exposure
/// shared across live CPU rendering entry points (`render_live`,
/// `render_live_linear`, and `trace_live_ray_linear`).
struct LiveRenderContext {
    trace_scene: TraceScene,
    mat_to_node: Vec<usize>,
    tex_means: Vec<[f32; 3]>,
    shadowed_lights: Vec<bool>,
    exp: f64,
}

impl LiveRenderContext {
    fn new(scene: &Scene) -> Self {
        Self {
            trace_scene: TraceScene::from_scene(scene),
            mat_to_node: build_material_to_node_map(scene),
            tex_means: compute_texture_means(scene),
            shadowed_lights: build_shadowed_light_mask(scene),
            exp: exposure(scene.ev100),
        }
    }

    /// Evaluates one primary camera ray for the CPU live renderer, returning
    /// linear scene radiance (area light emission, shaded surface hit, or sky).
    fn trace_sample(&self, scene: &Scene, ray: &Ray) -> [f64; 3] {
        let tri_hit = self.trace_scene.intersect(ray, 1.0e4);
        let max_t = tri_hit.map_or(1.0e4, |h| h.distance);
        let light_hit = self.trace_scene.intersect_area_light(ray, max_t);

        if let Some((li, _)) = light_hit {
            self.trace_scene.area_lights[li].radiance_toward(-ray.dir)
        } else if let Some(hit) = tri_hit {
            let node_idx = self.mat_to_node.get(hit.material).copied();
            let material = node_idx
                .and_then(|ni| scene.nodes.get(ni))
                .map(|n| resolve_material_maps(n.material, &self.tex_means))
                .unwrap_or_else(|| Material::pbr([0.5; 3], 0.5, 0.0));
            shade_live_hit(
                scene,
                &self.trace_scene,
                &self.mat_to_node,
                &self.tex_means,
                &self.shadowed_lights,
                &hit,
                ray,
                &material,
                self.exp,
                true,
            )
        } else {
            self.trace_scene.sky
        }
    }

    /// Traces one centre-pixel primary ray and records its geometric G-buffer entry.
    fn trace_gbuffer(&self, ray: &Ray) -> GBufferPixel {
        let tri_hit = self.trace_scene.intersect(ray, 1.0e4);
        let max_t = tri_hit.map_or(1.0e4, |h| h.distance);
        if self.trace_scene.intersect_area_light(ray, max_t).is_some() {
            GBufferPixel {
                depth: max_t,
                normal: -ray.dir,
                node: None,
            }
        } else if let Some(hit) = tri_hit {
            GBufferPixel {
                depth: hit.distance,
                normal: hit.normal,
                node: self.mat_to_node.get(hit.material).copied(),
            }
        } else {
            GBufferPixel {
                depth: f64::INFINITY,
                normal: Vec3::ZERO,
                node: None,
            }
        }
    }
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
    let ctx = LiveRenderContext::new(scene);
    let rays = CameraRayGen::new(camera, w, h);

    let n_pixels = (w as usize) * (h as usize);
    let mut pixels = Vec::with_capacity(n_pixels);
    let mut gbuf = Vec::with_capacity(n_pixels);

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
                let ray = rays.ray(x, y, ox, oy);
                let sample_rad = ctx.trace_sample(scene, &ray);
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
                ctx.exp,
            ));

            let center_ray = rays.ray(x, y, 0.5, 0.5);
            gbuf.push(ctx.trace_gbuffer(&center_ray));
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

/// Renders `scene` from `camera` using the exact live renderer shading model
/// (`brdf`, `scene.shadows`, `scene.probes` / `scene.sky_ibl` / `ambient_lux`)
/// and returns linear scene radiance (`cd/m²` per linear sRGB channel) before
/// exposure, AgX filmic tonemapping, and sRGB encoding.
///
/// Used by colorimetric ground-truth checks (such as Macbeth ColorChecker
/// ΔE₀₀ evaluation) so surface colour accuracy is measured directly in linear
/// radiometric units without the filmic tone curve's highlight compression.
pub fn render_live_linear(
    scene: &Scene,
    camera: &impl Camera,
    width: u32,
    height: u32,
) -> Vec<[f64; 3]> {
    let w = width.max(1);
    let h = height.max(1);
    let ctx = LiveRenderContext::new(scene);
    let rays = CameraRayGen::new(camera, w, h);
    let mut pixels = Vec::with_capacity((w as usize) * (h as usize));
    for y in 0..h {
        for x in 0..w {
            let ray = rays.ray(x, y, 0.5, 0.5);
            pixels.push(ctx.trace_sample(scene, &ray));
        }
    }
    pixels
}

/// Evaluates the live renderer's linear scene radiance (`cd/m²` per linear
/// sRGB channel) along a single world-space primary ray.
pub fn trace_live_ray_linear(scene: &Scene, ray: &Ray) -> [f64; 3] {
    let ctx = LiveRenderContext::new(scene);
    ctx.trace_sample(scene, ray)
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
    shadowed_lights: &[bool],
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
        if shadowed_lights.get(light_idx).copied().unwrap_or(false)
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

fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let span = edge1 - edge0;
    if span <= 0.0 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / span).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[allow(clippy::too_many_arguments)]
fn shade_indirect_ambient(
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
) -> [f64; 3] {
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

    // Match `site/js/shaders/pbr.frag` + `ssr.frag` indirect shading: diffuse
    // + split-sum specular (`env_brdf_clearcoat`) in the mirror direction with
    // smooth-surface screen-space reflection, sheen, and clearcoat layers.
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

    // Specular environment reflection (`ssr.frag` lines 242–313): probe lookup in
    // mirror direction `r = reflect(-v, n)`, blended with 1-bounce reflection
    // for smooth surfaces (`roughness < 0.35`) when `screen_gi.reflections` is
    // active (rougher surfaces rely on the directional probe irradiance rather
    // than an unblurred single mirror ray).
    let refl_dir = (n * (2.0 * n.dot(v)) - v).normalize().unwrap_or(n);
    let env_irrad = if let Some(probes) = &scene.probes {
        probes.irradiance_or(scene.ambient_lux, hit.point, refl_dir)
    } else if let Some(ibl) = &scene.sky_ibl {
        ibl.sh.irradiance(refl_dir)
    } else {
        irrad
    };
    let mut reflected = [env_irrad[0] / PI, env_irrad[1] / PI, env_irrad[2] / PI];
    if allow_screen_gi
        && scene.screen_gi.reflections
        && roughness < 0.35
        && (spec[0] > 1e-4 || spec[1] > 1e-4 || spec[2] > 1e-4)
    {
        let far = scene.screen_gi.reflection_distance.max(0.1);
        let refl_ray = Ray::new(hit.point + hit.geo_normal * (EPSILON * 2.0), refl_dir);
        let tri_hit = trace_scene.intersect(&refl_ray, far);
        let max_t = tri_hit.map_or(far, |h| h.distance);
        let hit_sample =
            if let Some((li, dist)) = trace_scene.intersect_area_light(&refl_ray, max_t) {
                Some((
                    dist,
                    trace_scene.area_lights[li].radiance_toward(-refl_ray.dir),
                ))
            } else if let Some(rh) = tri_hit {
                let r_mat = mat_to_node
                    .get(rh.material)
                    .copied()
                    .and_then(|ni| scene.nodes.get(ni))
                    .map(|nd| resolve_material_maps(nd.material, tex_means))
                    .unwrap_or_else(|| Material::pbr([0.5; 3], 0.5, 0.0));
                let rad = shade_live_hit(
                    scene,
                    trace_scene,
                    mat_to_node,
                    tex_means,
                    shadowed_lights,
                    &rh,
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
            let trust = (1.0 - smoothstep(0.7 * far, far, hit_t))
                * (1.0 - smoothstep(0.15, 0.35, roughness));
            for c in 0..3 {
                reflected[c] = reflected[c] * (1.0 - trust) + seen[c] * trust;
            }
        }
    }

    let mut out = [0.0; 3];
    for c in 0..3 {
        out[c] = diff[c] + spec[c] * reflected[c];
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

#[allow(clippy::too_many_arguments)]
fn shade_live_hit(
    scene: &Scene,
    trace_scene: &TraceScene,
    mat_to_node: &[usize],
    tex_means: &[[f32; 3]],
    shadowed_lights: &[bool],
    hit: &TraceHit,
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

    let v = -ray.dir;
    let direct = shade_direct_lights(scene, trace_scene, shadowed_lights, hit, v, material);
    let indirect = shade_indirect_ambient(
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
    );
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
    mix(b"realism-ref-v8");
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

/// Renders one row of path-traced reference pixels from `photo` into `row`.
fn trace_reference_row(
    photo: &PhotoRenderer,
    y: u32,
    spp: u32,
    inv_spp: f64,
    exp: f64,
    row: &mut [[f64; 3]],
) {
    for (x, pixel) in row.iter_mut().enumerate() {
        let mut sum = [0.0; 3];
        for pass in 0..spp {
            let rad = photo.trace_pixel_sample(x as u32, y, pass);
            sum[0] += rad[0];
            sum[1] += rad[1];
            sum[2] += rad[2];
        }
        *pixel = tone_and_encode([sum[0] * inv_spp, sum[1] * inv_spp, sum[2] * inv_spp], exp);
    }
}

/// Renders the path-traced reference image (`PhotoRenderer`) to `samples`
/// passes with an explicit RNG `seed`.
///
/// Under the `std` feature this parallelises pixel rows across available CPU
/// cores while producing bit-identical output to single-threaded
/// `PhotoRenderer` (and to `no_std` builds).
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

    #[cfg(feature = "std")]
    let pixels = {
        use core::sync::atomic::{AtomicUsize, Ordering};
        let threads = std::thread::available_parallelism()
            .map(core::num::NonZeroUsize::get)
            .unwrap_or(1)
            .min(h as usize)
            .max(1);
        let next_row = AtomicUsize::new(0);
        let next_ref = &next_row;
        let photo_ref = &photo;
        let parts: Vec<Vec<(usize, Vec<[f64; 3]>)>> = std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(threads);
            for _ in 0..threads {
                handles.push(scope.spawn(move || {
                    let mut done = Vec::new();
                    loop {
                        let y = next_ref.fetch_add(1, Ordering::Relaxed);
                        if y >= h as usize {
                            break;
                        }
                        let mut row = vec![[0.0; 3]; w as usize];
                        trace_reference_row(photo_ref, y as u32, spp, inv_spp, exp, &mut row);
                        done.push((y, row));
                    }
                    done
                }));
            }
            handles
                .into_iter()
                .map(|handle| handle.join().unwrap_or_default())
                .collect()
        });

        let mut rows: Vec<Vec<[f64; 3]>> = vec![Vec::new(); h as usize];
        for part in parts {
            for (y, row) in part {
                rows[y] = row;
            }
        }
        let mut pixels = Vec::with_capacity((w as usize) * (h as usize));
        for row in rows {
            pixels.extend(row);
        }
        pixels
    };

    #[cfg(not(feature = "std"))]
    let pixels = {
        let mut pixels = vec![[0.0; 3]; (w as usize) * (h as usize)];
        for y in 0..h {
            let start = (y as usize) * (w as usize);
            let row = &mut pixels[start..start + (w as usize)];
            trace_reference_row(&photo, y, spp, inv_spp, exp, row);
        }
        pixels
    };

    RgbImage {
        width: w,
        height: h,
        pixels,
    }
}

/// Renders the path-traced reference image (`PhotoRenderer`) to `samples`
/// passes, reading/writing a deterministic cache keyed by [`scene_cache_hash`].
#[cfg(feature = "std")]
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

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_render::{Look, Mesh, OrbitCamera};

    fn test_scene() -> (Scene, OrbitCamera) {
        let mut scene = Scene::new();
        let floor = scene.add_mesh(Mesh::cuboid(Vec3::new(6.0, 0.2, 6.0)));
        scene.add_node(
            floor,
            Mat4::translation(Vec3::new(0.0, -0.1, 0.0)),
            Material::pbr([0.5, 0.5, 0.5], 0.8, 0.0),
        );
        let box_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(0.6, 0.6, 0.6)));
        scene.add_node(
            box_mesh,
            Mat4::translation(Vec3::new(0.0, 0.3, 0.0)),
            Material::pbr([0.7, 0.4, 0.2], 0.5, 0.0),
        );
        scene.lights.push(LightSource::Sun {
            direction: Vec3::new(0.4, 0.8, 0.4).normalize().unwrap_or(Vec3::Y),
            lux: 5_000.0,
            color: [1.0, 0.98, 0.94],
        });
        scene.ev100 = 9.0;
        scene.ambient_lux = 300.0;
        Look::realistic().apply_to_scene(&mut scene);

        let cam = OrbitCamera {
            target: Vec3::new(0.0, 0.3, 0.0),
            distance: 3.0,
            yaw: 0.5,
            pitch: 0.35,
            ..OrbitCamera::default()
        };
        (scene, cam)
    }

    /// `render_live` produces non-black shaded pixels in `[0, 1]` and populates
    /// G-buffer depth, normals, and node ids for hit surfaces.
    #[test]
    fn render_live_produces_lit_image_and_gbuffer() {
        let (scene, cam) = test_scene();
        let (img, gbuf) = render_live(&scene, &cam, 16, 12);
        assert_eq!(img.width, 16);
        assert_eq!(img.height, 12);
        assert_eq!(img.pixels.len(), 192);
        assert_eq!(gbuf.pixels.len(), 192);
        assert!(img
            .pixels
            .iter()
            .any(|p| p[0] > 0.05 || p[1] > 0.05 || p[2] > 0.05));
        assert!(gbuf
            .pixels
            .iter()
            .any(|p| p.node.is_some() && p.depth.is_finite()));
    }

    /// `render_reference_with_seed` is bit-deterministic for the same seed and
    /// produces bounded sRGB output matching the requested resolution.
    #[test]
    fn render_reference_with_seed_is_deterministic() {
        let (scene, cam) = test_scene();
        let a = render_reference_with_seed(&scene, &cam, 12, 8, 2, 42);
        let b = render_reference_with_seed(&scene, &cam, 12, 8, 2, 42);
        assert_eq!(a, b);
        assert_eq!(a.pixels.len(), 96);
        assert!(a
            .pixels
            .iter()
            .all(|p| p.iter().all(|c| (0.0..=1.0).contains(c))));
    }

    /// `scene_cache_hash` stays stable across identical calls and changes when
    /// exposure, geometry, or sample count changes.
    #[test]
    fn scene_cache_hash_invalidates_on_scene_changes() {
        let (mut scene, cam) = test_scene();
        let h0 = scene_cache_hash(&scene, &cam, 16, 12, 4);
        assert_eq!(h0, scene_cache_hash(&scene, &cam, 16, 12, 4));
        assert_ne!(h0, scene_cache_hash(&scene, &cam, 16, 12, 8));

        scene.ev100 += 1.0;
        let h1 = scene_cache_hash(&scene, &cam, 16, 12, 4);
        assert_ne!(h0, h1);

        for v in scene.meshes[1].vertices.chunks_exact_mut(6) {
            v[0] += 0.25;
        }
        let h2 = scene_cache_hash(&scene, &cam, 16, 12, 4);
        assert_ne!(h1, h2);
    }

    /// `build_shadowed_light_mask` marks configured shadow lights and ignores
    /// out-of-range indices, while `CameraRayGen` emits unit-length rays.
    #[test]
    fn camera_ray_gen_and_shadow_mask_handle_edges() {
        let (scene, cam) = test_scene();
        let mask = build_shadowed_light_mask(&scene);
        assert_eq!(mask.len(), scene.lights.len());
        assert!(mask[0]);

        let rays = CameraRayGen::new(&cam, 16, 12);
        let r_center = rays.ray(8, 6, 0.5, 0.5);
        assert!((r_center.dir.length() - 1.0).abs() <= 1e-12);
    }

    /// Under `std`, `render_reference_cached` writes a hash-keyed `.rgba` cache
    /// file and reloads the exact same image on subsequent calls.
    #[cfg(feature = "std")]
    #[test]
    fn render_reference_cached_writes_and_reloads_cache() {
        let (scene, cam) = test_scene();
        let cache_dir = std::env::temp_dir().join(format!(
            "simbiguity-reference-cache-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&cache_dir);

        let first = render_reference_cached(&scene, &cam, 12, 8, 2, Some(&cache_dir));
        let hash = scene_cache_hash(&scene, &cam, 12, 8, 2);
        assert!(cache_dir.join(format!("{hash:016x}.rgba")).exists());

        let second = render_reference_cached(&scene, &cam, 12, 8, 2, Some(&cache_dir));
        assert_eq!(first, second);

        let _ = fs::remove_dir_all(&cache_dir);
    }

    /// `render_live_linear` and `trace_live_ray_linear` return pre-tonemap
    /// linear radiance that matches `render_live` after exposure/tonemap/sRGB
    /// encoding and scales strictly linearly with light illuminance.
    #[test]
    fn render_live_linear_and_trace_ray_scale_linearly_pre_tonemap() {
        let (mut scene, cam) = test_scene();
        scene.post.taa = false;
        let linear = render_live_linear(&scene, &cam, 8, 6);
        let (encoded, _) = render_live(&scene, &cam, 8, 6);
        assert_eq!(linear.len(), 48);
        let exp = exposure(scene.ev100);
        for (lin, srgb) in linear.iter().zip(&encoded.pixels) {
            let expected = tone_and_encode(*lin, exp);
            for c in 0..3 {
                assert!((expected[c] - srgb[c]).abs() <= 1e-12);
            }
        }

        let rays = CameraRayGen::new(&cam, 8, 6);
        let center_ray = rays.ray(4, 3, 0.5, 0.5);
        let r1 = trace_live_ray_linear(&scene, &center_ray);
        assert_eq!(r1, linear[3 * 8 + 4]);

        // Without baked probes/sky IBL, doubling sun lux and ambient_lux must
        // double linear radiance exactly (proving pre-tonemap linearity).
        scene.probes = None;
        scene.sky_ibl = None;
        let r_base = trace_live_ray_linear(&scene, &center_ray);
        assert!(r_base.iter().any(|&c| c > 0.0));
        if let LightSource::Sun { lux, .. } = &mut scene.lights[0] {
            *lux *= 2.0;
        }
        scene.ambient_lux *= 2.0;
        let r_double = trace_live_ray_linear(&scene, &center_ray);
        for c in 0..3 {
            assert!(
                (r_double[c] - 2.0 * r_base[c]).abs() <= 1e-9,
                "linear radiance should double: {} vs {}",
                r_double[c],
                r_base[c]
            );
        }
    }

    /// `build_material_to_node_map` matches `TraceScene::from_scene` promotion
    /// rules: plain spherical area lights promote their coincident unlit bulb,
    /// whereas IES-profiled spherical area lights keep the bulb in the triangle
    /// BVH so material indices stay aligned.
    #[test]
    fn build_material_to_node_map_matches_trace_scene_for_ies_and_plain_spheres() {
        let mut scene = Scene::new();
        let ies_id = scene.add_ies_profile(simbiguity_render::IesProfile::drum_shade());
        let sphere = scene.add_mesh(Mesh::sphere(0.04, 8, 6));
        let floor = scene.add_mesh(Mesh::cuboid(Vec3::new(4.0, 0.2, 4.0)));

        // Node 0: bulb for an IES sphere light (must NOT be promoted).
        scene.add_node(
            sphere,
            Mat4::translation(Vec3::new(-1.0, 2.0, 0.0)),
            Material::unlit([1.0, 0.9, 0.7]).with_emissive(1.0),
        );
        scene.lights.push(
            LightSource::sphere(Vec3::new(-1.0, 2.0, 0.0), 0.04, 800.0, 8.0, [1.0; 3])
                .with_ies(ies_id, -Vec3::Y),
        );

        // Node 1: bulb for a plain non-IES sphere light (MUST be promoted).
        scene.add_node(
            sphere,
            Mat4::translation(Vec3::new(1.0, 2.0, 0.0)),
            Material::unlit([1.0, 0.9, 0.7]).with_emissive(1.0),
        );
        scene.lights.push(LightSource::sphere(
            Vec3::new(1.0, 2.0, 0.0),
            0.04,
            800.0,
            8.0,
            [1.0; 3],
        ));

        // Node 2: regular PBR floor.
        scene.add_node(floor, Mat4::IDENTITY, Material::pbr([0.5; 3], 0.8, 0.0));

        let trace_scene = TraceScene::from_scene(&scene);
        let map = build_material_to_node_map(&scene);
        assert_eq!(map.len(), trace_scene.materials.len());
        assert_eq!(map, vec![0, 2]);
    }
}
