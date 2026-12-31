//! Native CPU live renderer (exact CPU match to `simbiguity_render::brdf` +
//! probes) and deterministic reference path tracer (`PhotoRenderer`).

mod ao;
mod cache;
#[cfg(test)]
mod ibl_tests;
mod indirect;
mod shade;
mod shade_spectral;
#[cfg(test)]
mod surface_weather_tests;

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_geometry::Ray;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::brdf::exposure;
use simbiguity_render::camera::Camera;
use simbiguity_render::pathtrace::TraceHit;
use simbiguity_render::scene::{LightSource, Scene, Shading};
use simbiguity_render::tonemap::{srgb_encode, tonemap};
use simbiguity_render::TraceScene;

use crate::image::RgbImage;

#[cfg(feature = "std")]
pub use self::cache::render_reference_cached;
pub use self::cache::{
    render_reference_trace_with_seed, render_reference_with_seed, scene_cache_hash,
};
use self::shade::{compute_texture_means, resolve_hit_material, shade_live_hit};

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
    tri_lm_uvs: Vec<Option<[[f64; 2]; 3]>>,
    tex_means: Vec<[f32; 3]>,
    shadowed_lights: Vec<bool>,
    exp: f64,
}

fn build_triangle_lightmap_uvs(scene: &Scene, mat_to_node: &[usize]) -> Vec<Option<[[f64; 2]; 3]>> {
    let mut out = Vec::new();
    for &node_idx in mat_to_node {
        let Some(node) = scene.nodes.get(node_idx) else {
            continue;
        };
        let Some(mesh) = scene.meshes.get(node.mesh.0 as usize) else {
            continue;
        };
        let lm = scene.mesh_lightmap_uvs(node.mesh);
        let has_lm = node.baked_lightmap && lm.len() == mesh.vertex_count() * 2;
        for tri in mesh.indices.chunks_exact(3) {
            let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
            if a >= mesh.vertex_count() || b >= mesh.vertex_count() || c >= mesh.vertex_count() {
                continue;
            }
            let p0 = node.transform.transform_point(mesh.position(a));
            let p1 = node.transform.transform_point(mesh.position(b));
            let p2 = node.transform.transform_point(mesh.position(c));
            if (p1 - p0).cross(p2 - p0).normalize().is_none() {
                continue;
            }
            if has_lm {
                out.push(Some([
                    [f64::from(lm[a * 2]), f64::from(lm[a * 2 + 1])],
                    [f64::from(lm[b * 2]), f64::from(lm[b * 2 + 1])],
                    [f64::from(lm[c * 2]), f64::from(lm[c * 2 + 1])],
                ]));
            } else {
                out.push(None);
            }
        }
    }
    out
}

fn interpolate_hit_lm_uv(
    trace_scene: &TraceScene,
    tri_lm_uvs: &[Option<[[f64; 2]; 3]>],
    hit: &TraceHit,
) -> Option<[f64; 2]> {
    let uvs = (*tri_lm_uvs.get(hit.triangle)?)?;
    let tri = trace_scene.triangles.get(hit.triangle)?;
    let v0 = tri.p[1] - tri.p[0];
    let v1 = tri.p[2] - tri.p[0];
    let v2 = hit.point - tri.p[0];
    let d00 = v0.dot(v0);
    let d01 = v0.dot(v1);
    let d11 = v1.dot(v1);
    let d20 = v2.dot(v0);
    let d21 = v2.dot(v1);
    let denom = d00 * d11 - d01 * d01;
    if denom.abs() <= 1e-18 {
        return Some(uvs[0]);
    }
    let inv = 1.0 / denom;
    let w1 = ((d11 * d20 - d01 * d21) * inv).clamp(0.0, 1.0);
    let w2 = ((d00 * d21 - d01 * d20) * inv).clamp(0.0, 1.0);
    let w0 = (1.0 - w1 - w2).max(0.0);
    let s = (w0 + w1 + w2).max(1e-12);
    let (a, b, c) = (w0 / s, w1 / s, w2 / s);
    Some([
        uvs[0][0] * a + uvs[1][0] * b + uvs[2][0] * c,
        uvs[0][1] * a + uvs[1][1] * b + uvs[2][1] * c,
    ])
}

impl LiveRenderContext {
    fn new(scene: &Scene) -> Self {
        let mat_to_node = build_material_to_node_map(scene);
        let tri_lm_uvs = build_triangle_lightmap_uvs(scene, &mat_to_node);
        Self {
            trace_scene: TraceScene::from_scene(scene),
            mat_to_node,
            tri_lm_uvs,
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
            let material = resolve_hit_material(
                scene,
                &self.trace_scene,
                &self.mat_to_node,
                &self.tex_means,
                hit.material,
                self.exp,
            );
            let hit_lm_uv = if scene.baked_light.is_some() {
                interpolate_hit_lm_uv(&self.trace_scene, &self.tri_lm_uvs, &hit)
            } else {
                None
            };
            shade_live_hit(
                scene,
                &self.trace_scene,
                &self.mat_to_node,
                &self.tex_means,
                &self.shadowed_lights,
                &hit,
                hit_lm_uv,
                ray,
                &material,
                self.exp,
                true,
            )
        } else {
            self.trace_scene.sky_radiance(ray.dir)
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
            let base_mat = self.trace_scene.base_material_index(hit.material);
            GBufferPixel {
                depth: hit.distance,
                normal: hit.normal,
                node: self.mat_to_node.get(base_mat).copied(),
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

pub(super) fn tone_and_encode(radiance: [f64; 3], exp: f64) -> [f64; 3] {
    let exposed = [radiance[0] * exp, radiance[1] * exp, radiance[2] * exp];
    let mapped = tonemap(exposed);
    [
        srgb_encode(mapped[0]),
        srgb_encode(mapped[1]),
        srgb_encode(mapped[2]),
    ]
}

#[cfg(test)]
mod tests {
    use super::indirect::indirect_spec_and_coat;
    use super::shade::{shade_direct_backlit_sss, shade_direct_lights};
    use super::*;
    use simbiguity_render::brdf::{
        attenuation_to_sigma_a, beer_lambert, brdf_in_frame, fresnel_dielectric_exact, illuminance,
        spectral_fresnel, DIELECTRIC_F0, PI,
    };
    use simbiguity_render::probes::EPSILON;
    use simbiguity_render::scene::Material;
    use simbiguity_render::screen_gi::{env_brdf, env_brdf_multiscatter, env_brdf_spectral};
    use simbiguity_render::subsurface::{burley_d, thin_transmittance};
    use simbiguity_render::{Look, Mesh, OrbitCamera};
    #[cfg(feature = "std")]
    use std::{format, fs};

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

    /// `scene_cache_hash` invalidates cached reference renders when any node's
    /// subsurface scattering parameters (`mfp`, `single_scatter_albedo`, `g`,
    /// or `scale`) change.
    #[test]
    fn scene_cache_hash_invalidates_on_subsurface_changes() {
        let (mut scene, cam) = test_scene();
        let h_opaque = scene_cache_hash(&scene, &cam, 16, 12, 4);

        scene.nodes[0].material = scene.nodes[0].material.with_subsurface_params(
            [0.005, 0.004, 0.002],
            [0.97, 0.96, 0.93],
            0.967,
            1.0,
        );
        let h_sss = scene_cache_hash(&scene, &cam, 16, 12, 4);
        assert_ne!(h_opaque, h_sss);

        scene.nodes[0].material.subsurface.g = 0.0;
        let h_iso = scene_cache_hash(&scene, &cam, 16, 12, 4);
        assert_ne!(h_sss, h_iso);

        scene.nodes[0].material.subsurface.single_scatter_albedo[0] = 0.99;
        let h_albedo = scene_cache_hash(&scene, &cam, 16, 12, 4);
        assert_ne!(h_iso, h_albedo);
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

    /// `shade_direct_backlit_sss` evaluates thin-slab backlit transmittance
    /// identically to `burley_d` + `thin_transmittance` for Sun, Point, and Spot
    /// lights, and returns zero when `thickness == 0` or subsurface is inactive.
    #[test]
    fn backlit_thin_sss_matches_burley_thin_transmittance_formula() {
        let mat = Material::pbr([0.85, 0.55, 0.45], 0.5, 0.0)
            .with_subsurface([0.012, 0.004, 0.002], 1.0)
            .with_thickness(0.015);
        let hit = TraceHit {
            distance: 1.0,
            point: Vec3::ZERO,
            normal: Vec3::Z,
            geo_normal: Vec3::Z,
            tangent: Vec3::X,
            bitangent: Vec3::Y,
            triangle: 0,
            material: 0,
            front_face: true,
        };
        let v = Vec3::Z;
        let l_dir = -Vec3::Z; // directly behind the thin slab
        let sun = LightSource::Sun {
            direction: l_dir,
            lux: 1000.0,
            color: [1.0, 0.9, 0.8],
        };
        let got = shade_direct_backlit_sss(&sun, &hit, v, l_dir, [1.0, 0.9, 0.8], &mat);
        let d_vec = core::array::from_fn(|c| {
            burley_d(
                f64::from(mat.color[c]),
                f64::from(mat.subsurface.mfp[c]) * f64::from(mat.subsurface.scale),
            )
        });
        let thin_t = thin_transmittance(f64::from(mat.thickness), d_vec);
        // Directly backlit: view_back = 1, wrap_back = 1 => trans_term = 0.90.
        for c in 0..3 {
            let expected = f64::from(mat.color[c])
                * thin_t[c]
                * 0.90
                * 1000.0
                * f64::from([1.0_f32, 0.9, 0.8][c])
                / PI;
            assert!(
                (got[c] - expected).abs() <= 1e-9,
                "channel {c}: got {} expected {}",
                got[c],
                expected
            );
        }
        // Red mfp is longest so red transmits far more strongly than blue.
        assert!(got[0] > got[1] && got[1] > got[2] && got[2] > 0.0);

        let pt = LightSource::Point {
            position: Vec3::new(0.0, 0.0, -2.0),
            lumens: 1200.0,
            range: 0.0,
            color: [1.0; 3],
        };
        let got_pt = shade_direct_backlit_sss(&pt, &hit, v, l_dir, [1.0; 3], &mat);
        assert!(got_pt[0] > 0.0);

        let mut no_thick = mat;
        no_thick.thickness = 0.0;
        assert_eq!(
            shade_direct_backlit_sss(&sun, &hit, v, l_dir, [1.0; 3], &no_thick),
            [0.0; 3]
        );
    }

    /// `indirect_spec_and_coat` computes spectral conductor Fresnel via
    /// `env_brdf_spectral`, attenuates base specular by `1 - F_c` under a
    /// clearcoat, and boosts rough conductor specular via Fdez-Agüera
    /// `env_brdf_multiscatter`.
    #[test]
    fn indirect_spec_and_coat_applies_spectral_fresnel_clearcoat_and_multiscatter() {
        let scene = Scene::new();
        let trace_scene = TraceScene::from_scene(&scene);
        let nv = 0.7;
        let roughness = 0.85;

        // 1. Spectral conductor (gold) matches `env_brdf_spectral(spectral_fresnel, r, nv)`.
        let gold = Material::pbr([1.0, 0.76, 0.33], roughness as f32, 1.0)
            .with_optical_metal("gold", simbiguity_render::TextureId(0));
        let sf = spectral_fresnel(&gold, nv).expect("gold spectral Fresnel");
        let (base_spec, spec_single, coat_fc) =
            indirect_spec_and_coat(&gold, &trace_scene, [1.0, 0.76, 0.33], roughness, nv);
        let expected_base = env_brdf_spectral(sf, roughness, nv);
        assert_eq!(coat_fc, 0.0);
        for c in 0..3 {
            assert!((base_spec[c] - expected_base[c]).abs() <= 1e-12);
            assert!((spec_single[c] - expected_base[c]).abs() <= 1e-12);
        }

        // 2. Enabling multiscatter uses Fdez-Agüera `env_brdf_multiscatter` to recover energy on rough gold.
        let mut gold_ms = gold;
        gold_ms.multiscatter = true;
        let (_, spec_ms, _) =
            indirect_spec_and_coat(&gold_ms, &trace_scene, [1.0, 0.76, 0.33], roughness, nv);
        let expected_ms = env_brdf_multiscatter(sf, roughness, nv);
        for c in 0..3 {
            assert!(
                (spec_ms[c] - expected_ms[c]).abs() <= 1e-12,
                "multiscatter mismatch ch {c}: got {} expected {}",
                spec_ms[c],
                expected_ms[c]
            );
            assert!(spec_ms[c] > spec_single[c]);
        }

        // 3. Clearcoat attenuates base by (1 - F_c) and adds dielectric coat specular.
        let mut coated = Material::pbr([0.5; 3], 0.7, 0.0);
        coated.clearcoat = 1.0;
        coated.clearcoat_roughness = 0.08;
        let (c_base, c_spec, c_fc) =
            indirect_spec_and_coat(&coated, &trace_scene, [DIELECTRIC_F0; 3], 0.7, nv);
        assert!(c_fc > 0.03 && c_fc < 0.1);
        assert!(c_spec[0] > c_base[0]);
    }

    /// `trace_live_ray_linear` through a transmissive tinted glass slab matches
    /// exact dielectric Fresnel `(1 - F_exact)` times Beer–Lambert absorption
    /// `exp(-sigma_a * thickness)` times backdrop radiance, and darkens
    /// monotonically as `attenuation_distance` decreases.
    #[test]
    fn render_live_transmission_applies_snell_refraction_and_beer_lambert() {
        let build = |atten_dist: f32| {
            let mut scene = Scene::new();
            let slab = scene.add_mesh(Mesh::cuboid(Vec3::new(2.0, 2.0, 0.4)));
            let mut glass = Material::pbr([1.0, 1.0, 1.0], 0.02, 0.0);
            glass.transmission = 1.0;
            glass.ior = 1.5;
            glass.attenuation_color = [0.2, 0.8, 0.4];
            glass.attenuation_distance = atten_dist;
            scene.add_node(slab, Mat4::translation(Vec3::new(0.0, 0.0, 0.0)), glass);

            let wall = scene.add_mesh(Mesh::cuboid(Vec3::new(4.0, 4.0, 0.1)));
            scene.add_node(
                wall,
                Mat4::translation(Vec3::new(0.0, 0.0, -2.0)),
                Material::unlit([1.0, 1.0, 1.0]),
            );
            scene.ev100 = 0.0;
            scene.ambient_lux = 0.0;
            scene.screen_gi.reflections = true;
            scene
        };

        let ray = Ray::new(Vec3::new(0.0, 0.0, 2.0), -Vec3::Z);
        let scene_clear = build(0.8);
        let rad_clear = trace_live_ray_linear(&scene_clear, &ray);
        let exp = exposure(scene_clear.ev100).max(1e-12);
        let bg_rad = 1.0 / exp;
        let f_exact = fresnel_dielectric_exact(1.0, 1.0, 1.5);
        let sigma_a = attenuation_to_sigma_a([0.2, 0.8, 0.4], 0.8);
        let trans = beer_lambert(sigma_a, 0.4 - 2.0 * EPSILON);
        for c in 0..3 {
            let expected = bg_rad * trans[c] * (1.0 - f_exact);
            assert!(
                (rad_clear[c] - expected).abs() <= expected * 1e-5 + 1e-6,
                "channel {c}: got {:.6} expected {:.6}",
                rad_clear[c],
                expected
            );
        }
        // Green absorbs least (0.8), red absorbs most (0.2).
        assert!(rad_clear[1] > rad_clear[2] && rad_clear[2] > rad_clear[0]);

        let scene_dense = build(0.2);
        let rad_dense = trace_live_ray_linear(&scene_dense, &ray);
        for c in 0..3 {
            assert!(rad_dense[c] < rad_clear[c]);
        }
    }

    /// `shade_direct_lights` evaluates `brdf_in_frame` with the hit tangent and
    /// bitangent, matching `brdf_in_frame` to floating-point precision and
    /// producing distinct specular highlights for orthogonal brushed-metal
    /// orientations (`rotation = 0` vs `π/2`).
    #[test]
    fn shade_direct_lights_uses_brdf_in_frame_for_anisotropic_surfaces() {
        let mut scene = Scene::new();
        let l_dir = Vec3::new(0.55, 0.72, 0.42).normalize().expect("unit");
        let lux = 2400.0;
        let light_color = [1.0_f32, 0.95, 0.88];
        scene.lights.push(LightSource::Sun {
            direction: l_dir,
            lux,
            color: light_color,
        });
        let trace_scene = TraceScene::from_scene(&scene);
        let shadowed = [false];
        let hit = TraceHit {
            distance: 1.0,
            point: Vec3::ZERO,
            normal: Vec3::Y,
            geo_normal: Vec3::Y,
            tangent: Vec3::X,
            bitangent: Vec3::Z,
            triangle: 0,
            material: 0,
            front_face: true,
        };
        let v = Vec3::new(-0.55, 0.72, 0.42).normalize().expect("unit");

        let mat_x = Material::pbr([0.82, 0.84, 0.87], 0.35, 1.0).with_anisotropy(0.85, 0.0);
        let mat_z = Material::pbr([0.82, 0.84, 0.87], 0.35, 1.0)
            .with_anisotropy(0.85, core::f32::consts::FRAC_PI_2);

        let rad_x = shade_direct_lights(&scene, &trace_scene, &shadowed, &hit, v, &mat_x);
        let rad_z = shade_direct_lights(&scene, &trace_scene, &shadowed, &hit, v, &mat_z);

        let e = illuminance(&scene.lights[0], hit.point, hit.normal);
        let expected_x = brdf_in_frame(
            hit.normal,
            hit.tangent,
            hit.bitangent,
            v,
            l_dir,
            &mat_x,
            trace_scene.ess_lut.as_ref(),
        );
        let expected_z = brdf_in_frame(
            hit.normal,
            hit.tangent,
            hit.bitangent,
            v,
            l_dir,
            &mat_z,
            trace_scene.ess_lut.as_ref(),
        );
        for c in 0..3 {
            let ex = expected_x[c] * e * f64::from(light_color[c]);
            let ez = expected_z[c] * e * f64::from(light_color[c]);
            assert!((rad_x[c] - ex).abs() <= 1e-9);
            assert!((rad_z[c] - ez).abs() <= 1e-9);
        }
        assert!(
            (rad_x[0] - rad_z[0]).abs() > 0.05 * rad_x[0].max(rad_z[0]),
            "orthogonal anisotropic brushed directions must differ: rad_x={rad_x:?}, rad_z={rad_z:?}"
        );
    }

    /// Outdoors (`sky_ibl.outdoor == true`), `shade_indirect_ambient` samples
    /// `SkyIbl::sample_prefiltered(refl_dir, roughness)` for specular reflection
    /// rather than diffuse `irrad / PI`, matching `spec * sample_prefiltered`
    /// and reflecting directional sky peaks asymmetrically.
    #[test]
    fn shade_indirect_ambient_samples_prefiltered_sky_ibl_outdoors() {
        let mut scene = Scene::new();
        let metal = Material::pbr([0.9, 0.85, 0.7], 0.08, 1.0);
        let floor = scene.add_mesh(Mesh::cuboid(Vec3::new(4.0, 0.2, 4.0)));
        scene.add_node(floor, Mat4::translation(Vec3::new(0.0, -0.1, 0.0)), metal);
        let ibl = simbiguity_render::SkyIbl::from_radiance(
            16,
            |d| {
                let lobe = d.dot(Vec3::new(0.0, 0.707, 0.707)).max(0.0).powi(8);
                [0.2 + 40.0 * lobe, 0.2 + 20.0 * lobe, 0.2 + 5.0 * lobe]
            },
            1,
        )
        .with_outdoor(true);
        scene.sky_ibl = Some(ibl.clone());
        scene.screen_gi.reflections = false;

        // Ray arriving from (0, 1, -1) toward origin reflects toward (0, +1, +1) (bright lobe).
        let ray_toward_lobe = Ray::new(
            Vec3::new(0.0, 1.0, -1.0),
            Vec3::new(0.0, -1.0, 1.0).normalize().expect("unit"),
        );
        // Opposite ray arriving from (0, 1, +1) reflects toward (0, +1, -1) (dark hemisphere).
        let ray_away_lobe = Ray::new(
            Vec3::new(0.0, 1.0, 1.0),
            Vec3::new(0.0, -1.0, -1.0).normalize().expect("unit"),
        );

        let rad_bright = trace_live_ray_linear(&scene, &ray_toward_lobe);
        let rad_dark = trace_live_ray_linear(&scene, &ray_away_lobe);

        let v = -ray_toward_lobe.dir;
        let n = Vec3::Y;
        let nv = n.dot(v).clamp(0.0, 1.0);
        let refl_bright = (n * (2.0 * n.dot(v)) - v).normalize().expect("unit");
        let spec = env_brdf([0.9, 0.85, 0.7], 0.08, nv);
        let pref_bright = ibl.sample_prefiltered(refl_bright, 0.08);
        for c in 0..3 {
            let expected = spec[c] * pref_bright[c];
            assert!(
                (rad_bright[c] - expected).abs() <= 1e-6,
                "channel {c}: got {:.6} expected {:.6}",
                rad_bright[c],
                expected
            );
        }
        assert!(
            rad_bright[0] > rad_dark[0] * 5.0,
            "prefiltered specular reflection must resolve directional sky peak: bright={rad_bright:?} vs dark={rad_dark:?}"
        );
    }

    /// `resolve_hit_material` falls back to `TraceScene::materials` when a hit
    /// originates from non-node geometry (instances, grass, terrain, ocean),
    /// preserving both PBR colors and pure-emitter `Shading::Unlit` radiance.
    #[test]
    fn resolve_hit_material_falls_back_to_trace_scene_materials() {
        let scene = Scene::new();
        let trace_scene = TraceScene::from_parts(
            Vec::new(),
            vec![
                simbiguity_render::trace::TraceMaterial {
                    bsdf: simbiguity_render::trace::Bsdf::Ggx {
                        color: [0.2, 0.75, 0.3],
                        roughness: 0.4,
                        metallic: 0.1,
                    },
                    emission: [0.0; 3],
                    measured: None,
                },
                simbiguity_render::trace::TraceMaterial {
                    bsdf: simbiguity_render::trace::Bsdf::Lambert { albedo: [0.0; 3] },
                    emission: [0.45, 0.35, 0.1],
                    measured: None,
                },
            ],
            Vec::new(),
            Vec::new(),
            [0.0; 3],
        );
        let mat = resolve_hit_material(&scene, &trace_scene, &[], &[], 0, 1.0);
        assert!((mat.color[1] - 0.75).abs() < 1e-6);
        assert!((mat.roughness - 0.4).abs() < 1e-6);
        let unlit = resolve_hit_material(&scene, &trace_scene, &[], &[], 1, 2.0);
        assert_eq!(unlit.shading, simbiguity_render::Shading::Unlit);
        assert!((unlit.color[0] - 0.9).abs() < 1e-6);
        assert!((unlit.color[1] - 0.7).abs() < 1e-6);
        let fallback = resolve_hit_material(&scene, &trace_scene, &[], &[], 99, 1.0);
        assert!((fallback.color[0] - 0.5).abs() < 1e-6);
    }

    /// `shade_direct_lights` multiplies projector radiance by the projected
    /// image texel inside the frustum, zeroes outside-frustum points, and
    /// shadows occluded points when scene shadows are enabled.
    #[test]
    fn shade_direct_lights_modulates_projector_image_and_respects_occlusion() {
        let mut scene = Scene::new();
        scene.shadows.push(simbiguity_render::Shadow {
            light: 0,
            size: 4.0,
        });
        let slide = scene.add_texture(simbiguity_render::Texture {
            width: 2,
            height: 1,
            pixels: vec![255, 0, 0, 255, 0, 0, 255, 255],
            srgb: false,
        });
        // White diffuse wall at z = -2 facing +Z.
        let wall = scene.add_mesh(Mesh::cuboid(Vec3::new(10.0, 6.0, 0.2)));
        scene.add_node(
            wall,
            Mat4::translation(Vec3::new(0.0, 0.0, -2.1)),
            Material::pbr([1.0, 1.0, 1.0], 1.0, 0.0),
        );
        // Blocker shadowing the left side at (-0.6, 0, -2).
        let blocker = scene.add_mesh(Mesh::cuboid(Vec3::new(0.3, 0.3, 0.2)));
        scene.add_node(
            blocker,
            Mat4::translation(Vec3::new(-0.3, 0.0, -1.0)),
            Material::pbr([0.2; 3], 0.8, 0.0),
        );
        scene.lights.push(LightSource::Projector {
            position: Vec3::ZERO,
            direction: -Vec3::Z,
            lux: 20.0,
            throw: 2.0,
            half_width: 0.5,
            half_height: 0.5,
            image: slide,
            blur: 0.0,
            range: f64::INFINITY,
            color: [1.0; 3],
        });

        let trace_at = |x: f64, y: f64| {
            let ray = Ray::new(Vec3::new(x, y, -1.5), -Vec3::Z);
            trace_live_ray_linear(&scene, &ray)
        };
        let red_unblocked = trace_at(-0.6, 0.6);
        let red_shadowed = trace_at(-0.6, 0.0);
        let blue_lit = trace_at(0.6, 0.0);
        let outside = trace_at(3.0, 0.0);

        assert!(
            red_unblocked[0] > 1.0 && red_unblocked[2] < 0.05,
            "left unblocked must be red: {red_unblocked:?}"
        );
        assert!(
            blue_lit[2] > 1.0 && blue_lit[0] < 0.05,
            "right must be blue: {blue_lit:?}"
        );
        assert!(
            red_shadowed[0] < 1e-6 && red_shadowed[2] < 1e-6,
            "blocked left point must be shadowed: {red_shadowed:?}"
        );
        assert!(
            outside[0] < 1e-6 && outside[1] < 1e-6 && outside[2] < 1e-6,
            "outside frustum must be dark: {outside:?}"
        );
    }
}
