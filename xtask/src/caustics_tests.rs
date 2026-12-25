//! Acceptance tests for room caustics combining `simbiguity-render`,
//! `simbiguity-render-wasm` (`glass_of_water_scene`, `FlagshipView`), and
//! `simbiguity-reference` FLIP scoring.

use std::collections::HashMap;
use std::fs;

use simbiguity_geometry::Ray;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_reference::flip::flip;
use simbiguity_reference::image::RgbImage;
use simbiguity_reference::render_live;
use simbiguity_render::brdf::{beer_lambert, exposure, fresnel_dielectric_exact, refract};
use simbiguity_render::camera::OrbitCamera;
use simbiguity_render::pathtrace::MAX_DISTANCE;
use simbiguity_render::probes::EPSILON;
use simbiguity_render::scene::LightSource;
use simbiguity_render::tonemap::{srgb_encode, tonemap};
use simbiguity_render::trace::bsdf::Bsdf;
use simbiguity_render::trace::caustic_map::{
    find_sun_direction, CausticFrame, CausticMap, CAUSTIC_MAX_INTERFACES,
};
use simbiguity_render::trace::photo::PhotoRenderer;
use simbiguity_render::trace::scene::TraceScene;
use simbiguity_render::{prepare_scene_for_bake, BakedLight};
use simbiguity_render_wasm::flagship::FlagshipView;
use simbiguity_render_wasm::flagship_scene::{FlagshipPreset, FlagshipViewMode, DEFAULT_SEED};
use simbiguity_render_wasm::glass_scenes::glass_of_water_scene;

use crate::paths::repo_root;

fn render_photo_passes(photo: &mut PhotoRenderer, spp: u32) {
    while photo.completed_passes() < spp {
        photo.step_tiles(64);
    }
}

fn receiver_plane_coords(p: Vec3, n: Vec3, cell: f64) -> (u8, i32, f64, f64) {
    let (ax, ay, az) = (n.x.abs(), n.y.abs(), n.z.abs());
    if ay >= ax && ay >= az {
        (
            1,
            (p.y / cell).round() as i32,
            p.x / cell - 0.5,
            p.z / cell - 0.5,
        )
    } else if az >= ax {
        (
            2,
            (p.z / cell).round() as i32,
            p.x / cell - 0.5,
            p.y / cell - 0.5,
        )
    } else {
        (
            0,
            (p.x / cell).round() as i32,
            p.y / cell - 0.5,
            p.z / cell - 0.5,
        )
    }
}

fn plane_bilinear_taps(p: Vec3, n: Vec3, cell: f64) -> [((u8, i32, i32, i32), f64); 4] {
    let (axis, plane_i, gu, gv) = receiver_plane_coords(p, n, cell);
    let (u0, v0) = (gu.floor() as i32, gv.floor() as i32);
    let (fu, fv) = (gu - f64::from(u0), gv - f64::from(v0));
    [
        ((axis, plane_i, u0, v0), (1.0 - fu) * (1.0 - fv)),
        ((axis, plane_i, u0 + 1, v0), fu * (1.0 - fv)),
        ((axis, plane_i, u0, v0 + 1), (1.0 - fu) * fv),
        ((axis, plane_i, u0 + 1, v0 + 1), fu * fv),
    ]
}

/// Independent world-space spatial hash grid storing refracted sun photon
/// flux-area (`w * dA`) deposited onto opaque receivers, completely separate
/// from `CausticFrame` / `CausticMap`.
struct WorldCausticHashGrid {
    cell: f64,
    cells: HashMap<(u8, i32, i32, i32), [f64; 3]>,
    focused_hits: usize,
}

impl WorldCausticHashGrid {
    /// Emits a dense `grid_n x grid_n` grid of directional sun photons covering
    /// the world-space AABB of all dielectric triangles, refracts them through
    /// glass/water interfaces, and bilinearly splats their flux into 3D world
    /// voxels on the first opaque receiver they strike.
    fn build(trace: &TraceScene, sun_dir: Vec3, grid_n: u32, cell: f64) -> Self {
        let (mut min_p, mut max_p) = (
            Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY),
            Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
        );
        for tri in &trace.triangles {
            if !matches!(
                trace.materials.get(tri.material).map(|m| m.bsdf),
                Some(Bsdf::Dielectric { .. })
            ) {
                continue;
            }
            for p in tri.p {
                min_p = Vec3::new(min_p.x.min(p.x), min_p.y.min(p.y), min_p.z.min(p.z));
                max_p = Vec3::new(max_p.x.max(p.x), max_p.y.max(p.y), max_p.z.max(p.z));
            }
        }
        let ref_up = if sun_dir.y.abs() > 0.9 {
            Vec3::X
        } else {
            Vec3::Y
        };
        let u_axis = ref_up.cross(sun_dir).normalize().unwrap_or(Vec3::X);
        let v_axis = sun_dir.cross(u_axis).normalize().unwrap_or(Vec3::Z);
        let (mut u_min, mut u_max) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut v_min, mut v_max, mut s_max) =
            (f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for cx in [min_p.x, max_p.x] {
            for cy in [min_p.y, max_p.y] {
                for cz in [min_p.z, max_p.z] {
                    let c = Vec3::new(cx, cy, cz);
                    u_min = u_min.min(c.dot(u_axis));
                    u_max = u_max.max(c.dot(u_axis));
                    v_min = v_min.min(c.dot(v_axis));
                    v_max = v_max.max(c.dot(v_axis));
                    s_max = s_max.max(c.dot(sun_dir));
                }
            }
        }
        let pad = 0.05;
        let (u_min, u_max, v_min, v_max) = (u_min - pad, u_max + pad, v_min - pad, v_max + pad);
        let (span_u, span_v, emit_s) = (
            (u_max - u_min).max(1e-4),
            (v_max - v_min).max(1e-4),
            s_max + 0.5,
        );
        let da = (span_u * span_v) / f64::from(grid_n * grid_n);

        let mut cells: HashMap<(u8, i32, i32, i32), [f64; 3]> = HashMap::new();
        let mut focused_hits = 0usize;
        for iy in 0..grid_n {
            let vf = v_min + ((f64::from(iy) + 0.5) / f64::from(grid_n)) * span_v;
            for ix in 0..grid_n {
                let uf = u_min + ((f64::from(ix) + 0.5) / f64::from(grid_n)) * span_u;
                let origin = u_axis * uf + v_axis * vf + sun_dir * emit_s;
                let mut ray = Ray::new(origin, -sun_dir);
                let mut w = [1.0_f64; 3];
                let mut sigma = [0.0_f64; 3];
                let mut entered_glass = false;

                for _ in 0..=CAUSTIC_MAX_INTERFACES {
                    let Some(hit) = trace.intersect(&ray, MAX_DISTANCE) else {
                        break;
                    };
                    if sigma[0] > 0.0 || sigma[1] > 0.0 || sigma[2] > 0.0 {
                        let t = beer_lambert(sigma, hit.distance);
                        for c in 0..3 {
                            w[c] *= t[c];
                        }
                    }
                    let Some(mat) = trace.materials.get(hit.material) else {
                        break;
                    };
                    if let Bsdf::Dielectric { ior, sigma_a, .. } = mat.bsdf {
                        entered_glass = true;
                        let (ei, et) = if hit.front_face {
                            (1.0, ior)
                        } else {
                            (ior, 1.0)
                        };
                        let vi = -ray.dir;
                        let f =
                            fresnel_dielectric_exact(hit.normal.dot(vi).clamp(0.0, 1.0), ei, et);
                        if let Some(td) = refract(vi, hit.normal, ei / et) {
                            for ch in &mut w {
                                *ch *= 1.0 - f;
                            }
                            sigma = if hit.front_face { sigma_a } else { [0.0; 3] };
                            ray = Ray::new(hit.point - hit.geo_normal * EPSILON, td);
                        } else {
                            let rd = (hit.normal * (2.0 * hit.normal.dot(vi)) - vi)
                                .normalize()
                                .unwrap_or(hit.normal);
                            ray = Ray::new(hit.point + hit.geo_normal * EPSILON, rd);
                        }
                    } else {
                        if entered_glass {
                            focused_hits += 1;
                            for (key, kw) in plane_bilinear_taps(hit.point, hit.normal, cell) {
                                let e = cells.entry(key).or_insert([0.0; 3]);
                                for c in 0..3 {
                                    e[c] += w[c] * da * kw;
                                }
                            }
                        }
                        break;
                    }
                }
            }
        }

        Self {
            cell,
            cells,
            focused_hits,
        }
    }

    fn irradiance_factor(&self, p: Vec3, n: Vec3) -> [f64; 3] {
        let inv_area = 1.0 / (self.cell * self.cell);
        let mut out = [0.0; 3];
        for (key, kw) in plane_bilinear_taps(p, n, self.cell) {
            if let Some(val) = self.cells.get(&key) {
                for c in 0..3 {
                    out[c] += val[c] * inv_area * kw;
                }
            }
        }
        out
    }
}

/// Evaluates the world-space light-traced caustic radiance arriving along `ray`,
/// splitting cleanly across smooth dielectric interfaces (exact Fresnel
/// reflection + Snell refraction + Beer–Lambert absorption) so caustics seen
/// both directly on the tablecloth and refracted through the water glass match
/// the path tracer's transport without reusing `CausticMap`.
#[allow(clippy::too_many_arguments)]
fn eval_world_caustic_along_ray(
    trace: &TraceScene,
    hash_grid: &WorldCausticHashGrid,
    ray: Ray,
    sun_dir: Vec3,
    sun_lux: f64,
    sun_color: [f32; 3],
    medium_sigma: [f64; 3],
    depth: u32,
) -> [f64; 3] {
    if depth == 0 {
        return [0.0; 3];
    }
    let Some(hit) = trace.intersect(&ray, MAX_DISTANCE) else {
        return [0.0; 3];
    };
    let atten = if medium_sigma[0] > 0.0 || medium_sigma[1] > 0.0 || medium_sigma[2] > 0.0 {
        beer_lambert(medium_sigma, hit.distance)
    } else {
        [1.0; 3]
    };
    let Some(mat) = trace.materials.get(hit.material) else {
        return [0.0; 3];
    };
    if let Bsdf::Dielectric { ior, sigma_a, .. } = mat.bsdf {
        let (ei, et) = if hit.front_face {
            (1.0, ior)
        } else {
            (ior, 1.0)
        };
        let vi = -ray.dir;
        let f = fresnel_dielectric_exact(hit.normal.dot(vi).clamp(0.0, 1.0), ei, et);
        let mut out = [0.0; 3];
        let refl_w = if let Some(td) = refract(vi, hit.normal, ei / et) {
            let next_sigma = if hit.front_face { sigma_a } else { [0.0; 3] };
            let t_rad = eval_world_caustic_along_ray(
                trace,
                hash_grid,
                Ray::new(hit.point - hit.geo_normal * EPSILON, td),
                sun_dir,
                sun_lux,
                sun_color,
                next_sigma,
                depth - 1,
            );
            for c in 0..3 {
                out[c] += (1.0 - f) * t_rad[c];
            }
            if f > 0.02 {
                f
            } else {
                0.0
            }
        } else {
            1.0
        };
        if refl_w > 0.0 {
            let rd = (hit.normal * (2.0 * hit.normal.dot(vi)) - vi)
                .normalize()
                .unwrap_or(hit.normal);
            let r_rad = eval_world_caustic_along_ray(
                trace,
                hash_grid,
                Ray::new(hit.point + hit.geo_normal * EPSILON, rd),
                sun_dir,
                sun_lux,
                sun_color,
                medium_sigma,
                depth - 1,
            );
            for c in 0..3 {
                out[c] += refl_w * r_rad[c];
            }
        }
        return [out[0] * atten[0], out[1] * atten[1], out[2] * atten[2]];
    }

    let origin = hit.point + hit.geo_normal * EPSILON;
    if trace.occluded_opaque(origin, sun_dir, MAX_DISTANCE) {
        return [0.0; 3];
    }
    let e_factor = hash_grid.irradiance_factor(hit.point, hit.normal);
    if e_factor[0] <= 0.0 && e_factor[1] <= 0.0 && e_factor[2] <= 0.0 {
        return [0.0; 3];
    }
    let f = mat.bsdf.eval_in_frame(
        hit.normal,
        hit.tangent,
        hit.bitangent,
        -ray.dir,
        sun_dir,
        trace.ess_lut.as_ref(),
    );
    [
        atten[0] * f[0] * e_factor[0] * sun_lux * f64::from(sun_color[0]),
        atten[1] * f[1] * e_factor[1] * sun_lux * f64::from(sun_color[1]),
        atten[2] * f[2] * e_factor[2] * sun_lux * f64::from(sun_color[2]),
    ]
}

/// Brute-force world-space light-tracer reference for a directional sun:
/// traces sun photons through dielectric meshes directly into a 3D world-space
/// spatial hash grid (independent of `CausticFrame` / `CausticMap`) and adds
/// the resulting receiver caustic radiance onto the non-caustic path-traced
/// base image before AgX tonemapping.
#[allow(clippy::too_many_arguments)]
fn render_brute_force_sun_light_trace(
    base_trace: &TraceScene,
    cam: &OrbitCamera,
    sun_dir: Vec3,
    sun_lux: f64,
    sun_color: [f32; 3],
    width: u32,
    height: u32,
    spp: u32,
) -> RgbImage {
    let mut no_caustic_trace = base_trace.clone();
    no_caustic_trace.caustic_map = None;

    let hash_grid = WorldCausticHashGrid::build(&no_caustic_trace, sun_dir, 384, 0.008);
    assert!(
        hash_grid.focused_hits > 100,
        "world-space brute-force light tracer must deposit refracted sun photons on the tablecloth, got {}",
        hash_grid.focused_hits
    );

    let photo_base = PhotoRenderer::with_seed(no_caustic_trace.clone(), cam, width, height, 42);
    let aspect = f64::from(width) / f64::from(height);
    let eye = cam.eye();
    let inv_vp = cam
        .view_projection(aspect)
        .inverse()
        .unwrap_or(Mat4::IDENTITY);
    let near_c = inv_vp.transform_point(Vec3::new(0.0, 0.0, -1.0));
    let far_c = inv_vp.transform_point(Vec3::new(0.0, 0.0, 1.0));
    let fallback_dir = (far_c - near_c).normalize().unwrap_or(-Vec3::Z);
    let exp_scale = exposure(no_caustic_trace.ev100);

    let mut pixels = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0.0_f64; 3];
            for pass in 0..spp {
                let base_rad = photo_base.trace_pixel_sample(x, y, pass);
                for c in 0..3 {
                    sum[c] += base_rad[c];
                }
            }
            let inv_spp = 1.0 / f64::from(spp);
            let mut lin = [sum[0] * inv_spp, sum[1] * inv_spp, sum[2] * inv_spp];

            let ndc_x = 2.0 * (f64::from(x) + 0.5) / f64::from(width) - 1.0;
            let ndc_y = 1.0 - 2.0 * (f64::from(y) + 0.5) / f64::from(height);
            let near = inv_vp.transform_point(Vec3::new(ndc_x, ndc_y, -1.0));
            let far = inv_vp.transform_point(Vec3::new(ndc_x, ndc_y, 1.0));
            let cam_ray = Ray::new(eye, (far - near).normalize().unwrap_or(fallback_dir));
            let caustic_rad = eval_world_caustic_along_ray(
                &no_caustic_trace,
                &hash_grid,
                cam_ray,
                sun_dir,
                sun_lux,
                sun_color,
                [0.0; 3],
                6,
            );
            for c in 0..3 {
                lin[c] += caustic_rad[c];
            }

            let exposed = [lin[0] * exp_scale, lin[1] * exp_scale, lin[2] * exp_scale];
            let mapped = tonemap(exposed);
            pixels.push([
                srgb_encode(mapped[0]),
                srgb_encode(mapped[1]),
                srgb_encode(mapped[2]),
            ]);
        }
    }

    RgbImage {
        width,
        height,
        pixels,
    }
}

/// Target acceptance test (`photo_caustic_matches_brute_force_light_tracer`: `FLIP <= 0.08`):
/// compares the caustic-map photo render of `glass_of_water_scene` lit by a
/// directional sun against the independent world-space hash-grid light tracer.
#[test]
fn photo_caustic_matches_brute_force_light_tracer() {
    let mut scene = glass_of_water_scene(1.333, 0.0, 0.0);
    scene.lights.clear();
    let sun_dir = Vec3::new(0.45, 0.82, 0.35).normalize().unwrap();
    let (sun_lux, sun_color) = (38_000.0, [1.0f32, 0.96, 0.90]);
    scene.lights.push(LightSource::Sun {
        direction: sun_dir,
        lux: sun_lux,
        color: sun_color,
    });
    scene.ev100 = 11.5;
    let cam = OrbitCamera {
        target: Vec3::new(-0.08, 0.12, -0.06),
        distance: 1.35,
        yaw: 0.35,
        pitch: 0.45,
        ..OrbitCamera::default()
    };

    let (w, h, spp) = (64, 40, 8);
    let mut trace = TraceScene::from_scene(&scene);
    let frame = CausticFrame::fit_trace(&trace, sun_dir, 256).expect("glass fits frame");
    trace.caustic_map = Some(CausticMap::trace_cpu(&trace, &frame, 4, 101));

    let mut photo = PhotoRenderer::with_seed(trace.clone(), &cam, w, h, 42);
    render_photo_passes(&mut photo, spp);
    let test_img = RgbImage::from_rgba8(w, h, photo.pixels());
    let ref_img =
        render_brute_force_sun_light_trace(&trace, &cam, sun_dir, sun_lux, sun_color, w, h, spp);

    let (mean_flip, _) = flip(&ref_img, &test_img);
    assert!(
        mean_flip <= 0.08,
        "photo_caustic_matches_brute_force_light_tracer FLIP = {mean_flip:.4} > 0.08"
    );
}

/// Target acceptance test (`bottle_shadow_is_green`: `G / R >= 1.5`):
/// verifies the Flagship Period Room noon caustic ratio map averaged over the
/// green glass bottle's shadow on the writing table is distinctly green (`G / R >= 1.5`).
#[test]
fn bottle_shadow_is_green() {
    let view = FlagshipView::new(FlagshipPreset::Noon, FlagshipViewMode::Room, 101);
    let scene = &view.room.scene;
    let sun_dir = find_sun_direction(&scene.lights).expect("noon flagship room has sun");
    let trace = TraceScene::from_scene(scene);
    let frame = CausticFrame::fit(scene, sun_dir, 256).expect("flagship room has glass casters");
    let map = CausticMap::trace_cpu(&trace, &frame, 1, 0);

    let (mut sum_r, mut sum_g, mut count) = (0.0_f64, 0.0_f64, 0usize);
    for &[r, g, _b] in &map.ratio {
        if r < 0.75 && g > r * 1.1 {
            sum_r += f64::from(r);
            sum_g += f64::from(g);
            count += 1;
        }
    }
    assert!(
        count >= 8,
        "expected >= 8 tinted bottle-shadow texels, found {count}"
    );
    let g_over_r = sum_g / sum_r.max(1e-9);
    assert!(
        g_over_r >= 1.5,
        "bottle_shadow_is_green: expected G/R >= 1.5, got {g_over_r:.3}"
    );
}

/// Target acceptance test (`flagship_realism_flip_unchanged`: `FLIP <= 0.05`):
/// compares the live Flagship Period Room view (with its shipped baked lightmap)
/// against a re-rendered caustic-enabled path-traced photo reference to verify
/// removing opaque glass shadows and adding caustics keeps room-wide FLIP <= 0.05.
#[test]
fn flagship_realism_flip_unchanged() {
    let root = repo_root();
    let bake_path = root.join("site/demos/flagship-room/ref/flagship-room-noon.sbbake");
    let bytes = fs::read(&bake_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", bake_path.display()));
    let baked = BakedLight::from_bytes(&bytes).expect("noon .sbbake must decode");

    let mut view =
        FlagshipView::new_for_bake(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
    let sun_dir = find_sun_direction(&view.room.scene.lights).expect("noon flagship room has sun");
    let mut ref_trace = TraceScene::from_scene(&view.room.scene);
    let frame =
        CausticFrame::fit(&view.room.scene, sun_dir, 128).expect("flagship fits caustic frame");
    ref_trace.caustic_map = Some(CausticMap::trace_cpu(&ref_trace, &frame, 1, 0));

    let (w, h, spp) = (80, 50, 48);
    let mut photo = PhotoRenderer::with_seed(ref_trace, &view.camera, w, h, 7);
    render_photo_passes(&mut photo, spp);
    let ref_img = RgbImage::from_rgba8(w, h, photo.pixels());

    prepare_scene_for_bake(&mut view.room.scene, baked.atlas_config());
    view.room.scene.baked_light = Some(baked);
    let (live_img, _) = render_live(&view.room.scene, &view.camera, w, h);

    let (mean_flip, _) = flip(&ref_img, &live_img);
    assert!(
        mean_flip <= 0.05,
        "flagship_realism_flip_unchanged: live vs re-rendered caustic reference FLIP = {mean_flip:.4} > 0.05"
    );
}
