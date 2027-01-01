//! Deterministic `WGPT` binary scene packer for WebGPU compute path tracing.
//!
//! Flattens an existing [`TraceScene`] — its [`simbiguity_geometry::Bvh`] nodes
//! (32 bytes/node), leaf-ordered triangles (112 bytes/triangle, with per-triangle
//! tangent packed into the vertex-normal `w` lanes), BSDF materials (128 bytes),
//! spectral Fresnel LUTs, analytic lights, MIS sphere lights, `E_ss` LUT, and
//! IES polar tables — into a 16-byte-aligned little-endian binary buffer ready
//! for direct WebGPU storage-buffer upload.
//!
//! Pure `#![no_std]` + `alloc` with zero external dependencies and deterministic
//! byte-for-byte output across platforms.

use alloc::vec::Vec;

use simbiguity_geometry::BvhNode;
use simbiguity_math::{Mat4, Vec3};

use crate::brdf::{exposure, PI};
use crate::scene::Scene;
use crate::trace::gpu_pack_refit::write_wgpt_header;
use crate::trace::gpu_pack_shading::{
    append_area_lights, append_ess_lut, append_ies_profiles, append_lights,
    append_materials_and_fresnel, append_projector_textures, append_spectral_table,
};
use crate::trace::scene::{SpectralMode, TraceScene, TraceTriangle};

pub use crate::trace::gpu_pack_refit::{pack_trace_scene_refit, pack_trace_scene_refit_dirty};

/// Magic word for packed WebGPU path-tracer scenes (`"WGPT"`, little-endian).
pub const WGPT_MAGIC: u32 = 0x5747_5054;
/// Magic word for incremental WebGPU BVH + triangle + light refit packets (`"WGRF"`, little-endian).
pub const WGPT_REFIT_MAGIC: u32 = 0x5747_5246;
/// Header word-19 flag marking a sparse run-encoded `WGRF` dirty-node refit packet.
pub const WGRF_FLAG_SPARSE: u32 = 1;
/// Binary format version for `WGPT` scene buffers.
pub const WGPT_VERSION: u32 = 2;
/// Header byte size (`24 × u32 = 96` bytes, 16-byte aligned).
pub const WGPT_HEADER_BYTES: usize = 96;
/// Number of `f32` values per wavelength sample in the packed spectral LUT
/// (`[observer_srgb_weight.rgb, basis.rgb, D65/k]`).
pub const SPECTRAL_TABLE_STRIDE: usize = 7;
/// Angular samples per packed spectral Fresnel LUT (`cos_theta` in `0..=1`).
pub const FRESNEL_LUT_SAMPLES: usize = 64;
/// Polar samples per packed 1D IES profile (`0..=180` deg, padded to 192 floats).
pub const IES_SAMPLES: usize = 192;
/// `f32` count written by [`pack_camera_uniform_f32`] (matches WGSL `Params` floats `12..40`).
pub const GPU_CAMERA_UNIFORM_FLOATS: usize = 28;

#[inline(never)]
pub(super) fn f32_bits(v: f32) -> u32 {
    if v == 0.0 {
        0
    } else {
        v.to_bits()
    }
}

#[inline(never)]
pub(super) fn push_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

#[inline(never)]
pub(super) fn push_u32s(out: &mut Vec<u8>, words: &[u32]) {
    for &w in words {
        push_u32(out, w);
    }
}

#[inline(never)]
pub(super) fn push_f32s(out: &mut Vec<u8>, vals: &[f32]) {
    for &v in vals {
        push_u32(out, f32_bits(v));
    }
}

#[inline(never)]
pub(super) fn push_zeros(out: &mut Vec<u8>, words: usize) {
    out.resize(out.len() + words * 4, 0);
}

#[inline(never)]
pub(super) fn set_arr3(dst: &mut [f32], off: usize, c: [f64; 3]) {
    if let Some(s) = dst.get_mut(off..off + 3) {
        s[0] = c[0] as f32;
        s[1] = c[1] as f32;
        s[2] = c[2] as f32;
    }
}

#[inline(never)]
pub(super) fn set_vec3(dst: &mut [f32], off: usize, v: Vec3) {
    set_arr3(dst, off, [v.x, v.y, v.z]);
}

#[inline(never)]
pub(super) fn norm_or(v: Vec3, fallback: Vec3) -> Vec3 {
    v.normalize().unwrap_or(fallback)
}

#[inline(never)]
fn f64_to_f32_bound(v: f64, hi: bool) -> u32 {
    let f = v as f32;
    let adjusted = if !f.is_finite() {
        f
    } else {
        let fv = f64::from(f);
        if (!hi && fv > v) || (hi && fv < v) {
            let bits = f.to_bits();
            if f == 0.0 {
                f32::from_bits(if hi { 0x0000_0001 } else { 0x8000_0001 })
            } else if (f > 0.0) == hi {
                f32::from_bits(bits + 1)
            } else {
                f32::from_bits(bits - 1)
            }
        } else {
            f
        }
    };
    f32_bits(adjusted)
}

#[inline(never)]
pub(super) fn append_bvh_node_one(out: &mut Vec<u8>, n: &BvhNode) {
    let roc = if n.is_leaf() {
        0x8000_0000 | (n.count & 0x7FFF_FFFF)
    } else {
        n.right & 0x7FFF_FFFF
    };
    push_u32s(
        out,
        &[
            f64_to_f32_bound(n.bounds.min.x, false),
            f64_to_f32_bound(n.bounds.min.y, false),
            f64_to_f32_bound(n.bounds.min.z, false),
            n.start,
            f64_to_f32_bound(n.bounds.max.x, true),
            f64_to_f32_bound(n.bounds.max.y, true),
            f64_to_f32_bound(n.bounds.max.z, true),
            roc,
        ],
    );
}

#[inline(never)]
pub(super) fn append_bvh_nodes(out: &mut Vec<u8>, nodes: &[BvhNode]) {
    if nodes.is_empty() {
        push_zeros(out, 8);
        return;
    }
    for n in nodes {
        append_bvh_node_one(out, n);
    }
}

#[inline(never)]
fn set_vec4_u(dst: &mut [u32], off: usize, v: Vec3, w: u32) {
    if let Some(s) = dst.get_mut(off..off + 4) {
        s[0] = f32_bits(v.x as f32);
        s[1] = f32_bits(v.y as f32);
        s[2] = f32_bits(v.z as f32);
        s[3] = w;
    }
}

#[inline(never)]
pub(super) fn append_triangle_one(
    out: &mut Vec<u8>,
    orig_idx: u32,
    triangles: &[TraceTriangle],
    tangents: &[([Vec3; 3], f64)],
    casts_shadow: &[bool],
    alpha_masks: &[u32],
) {
    let Some(t) = triangles.get(orig_idx as usize) else {
        push_zeros(out, 28);
        return;
    };
    let p0 = t.p[0];
    let casts = u32::from(casts_shadow.get(t.material).copied().unwrap_or(true));
    let alpha_bits = alpha_masks.get(orig_idx as usize).copied().unwrap_or(0) & !1u32;
    let (tan, sign) = match tangents.get(orig_idx as usize) {
        Some(&(ts, s)) => (
            norm_or(ts[0] + ts[1] + ts[2], ts[0]),
            if s < 0.0 { -1.0f32 } else { 1.0f32 },
        ),
        None => (Vec3::ZERO, 0.0f32),
    };
    let mut u = [0u32; 28];
    set_vec4_u(&mut u, 0, p0, t.material as u32);
    set_vec4_u(&mut u, 4, t.p[1] - p0, casts | alpha_bits);
    set_vec4_u(&mut u, 8, t.p[2] - p0, orig_idx);
    set_vec4_u(&mut u, 12, t.n[0], f32_bits(tan.x as f32));
    set_vec4_u(&mut u, 16, t.n[1], f32_bits(tan.y as f32));
    set_vec4_u(&mut u, 20, t.n[2], f32_bits(tan.z as f32));
    set_vec4_u(&mut u, 24, t.face_normal, f32_bits(sign));
    push_u32s(out, &u);
}

#[inline(never)]
pub(super) fn append_triangles(
    out: &mut Vec<u8>,
    triangles: &[TraceTriangle],
    tangents: &[([Vec3; 3], f64)],
    order: &[u32],
    casts_shadow: &[bool],
    alpha_masks: &[u32],
) {
    if order.is_empty() {
        push_zeros(out, 28);
        return;
    }
    for &orig_idx in order {
        append_triangle_one(
            out,
            orig_idx,
            triangles,
            tangents,
            casts_shadow,
            alpha_masks,
        );
    }
}

/// Serializes `trace` (reusing its existing [`simbiguity_geometry::Bvh`],
/// materials, shadow flags, lights, and LUTs) into the deterministic `WGPT`
/// binary layout consumed by `site/js/webgpu-photo.js` and
/// `site/js/shaders/pathtrace.wgsl`.
#[inline(never)]
pub fn pack_trace_scene_only(trace: &TraceScene) -> Vec<u8> {
    let bvh_nodes = trace.bvh().nodes();
    let bvh_order = trace.bvh().order();
    let casts_shadow = trace.casts_shadow();
    let alpha_cutoffs = trace.alpha_cutoffs();

    let mut out = Vec::new();
    push_zeros(&mut out, 24);

    let bvh_off = out.len();
    append_bvh_nodes(&mut out, bvh_nodes);

    let tri_off = out.len();
    append_triangles(
        &mut out,
        &trace.triangles,
        trace.tangents(),
        bvh_order,
        casts_shadow,
        trace.alpha_masks(),
    );

    let mut fresnel_bytes = Vec::new();
    let mat_off = out.len();
    let fresnel_count = append_materials_and_fresnel(
        &mut out,
        &mut fresnel_bytes,
        &trace.materials,
        casts_shadow,
        alpha_cutoffs,
    );

    let light_off = out.len();
    append_lights(
        &mut out,
        &trace.lights,
        &trace.projector_texture_ids,
        &trace.projector_textures,
    );

    let area_off = out.len();
    append_area_lights(&mut out, trace);

    let fresnel_off = out.len();
    out.extend_from_slice(&fresnel_bytes);

    let ess_off = out.len();
    append_ess_lut(&mut out, trace);

    let ies_off = out.len();
    append_ies_profiles(&mut out, trace);

    let spectral_off = out.len();
    append_spectral_table(&mut out);
    append_projector_textures(&mut out, &trace.projector_textures);

    let total_bytes = out.len();
    let spectral_mode = match trace.spectral {
        SpectralMode::Rgb => 0u32,
        SpectralMode::Hero => 1u32,
    };
    let fixed_lambda_bits = trace
        .fixed_wavelength_nm
        .filter(|v| v.is_finite() && *v > 0.0)
        .map_or(0u32, |v| f32_bits(v as f32));
    write_wgpt_header(
        &mut out,
        &[
            WGPT_MAGIC,
            WGPT_VERSION,
            bvh_nodes.len() as u32,
            bvh_order.len() as u32,
            trace.materials.len() as u32,
            trace.lights.len() as u32,
            trace.area_lights.len() as u32,
            fresnel_count as u32,
            1024,
            trace.ies_profiles.len() as u32,
            bvh_off as u32,
            tri_off as u32,
            mat_off as u32,
            light_off as u32,
            area_off as u32,
            fresnel_off as u32,
            ess_off as u32,
            ies_off as u32,
            total_bytes as u32,
            spectral_off as u32,
            spectral_mode,
            fixed_lambda_bits,
            0,
            0,
        ],
    );
    out
}

/// Serializes `trace` (paired with its source [`Scene`]) into a deterministic
/// 16-byte-aligned `WGPT` binary buffer for WebGPU compute path tracing.
pub fn pack_trace_scene(_scene: &Scene, trace: &TraceScene) -> Vec<u8> {
    pack_trace_scene_only(trace)
}

pub use crate::trace::live_gpu::LiveGpuScene;

/// Packs the 28 camera & environment `f32` scalars matching WGSL `Params`
/// float words `12..40`: `eye.xyz`, `exposure_scale`, `fallback_dir.xyz`,
/// `ev100`, `sky.rgb`, `0.0`, and column-major `inv_vp` (16 floats).
#[inline(never)]
pub fn pack_camera_uniform_f32(
    eye: Vec3,
    view_projection: Mat4,
    sky: [f64; 3],
    ev100: f64,
) -> [f32; GPU_CAMERA_UNIFORM_FLOATS] {
    let inv_vp = view_projection.inverse().unwrap_or(Mat4::IDENTITY);
    let near = inv_vp.transform_point(Vec3::new(0.0, 0.0, -1.0));
    let far = inv_vp.transform_point(Vec3::new(0.0, 0.0, 1.0));
    let fb = norm_or(far - near, -Vec3::Z);
    let mut out = [0.0f32; GPU_CAMERA_UNIFORM_FLOATS];
    set_vec3(&mut out, 0, eye);
    out[3] = exposure(ev100) as f32;
    set_vec3(&mut out, 4, fb);
    out[7] = ev100 as f32;
    set_arr3(&mut out, 8, sky);
    for (i, c) in inv_vp.m.iter().enumerate() {
        out[12 + i] = *c as f32;
    }
    out
}

/// Convenience helper packing camera & sky uniform scalars directly from a
/// [`Scene`] and precomputed camera eye + view-projection matrix.
#[inline(never)]
pub fn pack_scene_camera_f32(
    scene: &Scene,
    eye: Vec3,
    view_projection: Mat4,
) -> [f32; GPU_CAMERA_UNIFORM_FLOATS] {
    let sky = if scene.ambient_lux > 0.0 {
        [scene.ambient_lux / PI; 3]
    } else {
        [0.0; 3]
    };
    pack_camera_uniform_f32(eye, view_projection, sky, scene.ev100)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::OrbitCamera;
    use crate::mesh::Mesh;
    use crate::photometry::IesProfile;
    use crate::scene::{LightShape, LightSource, Material, Scene};
    use simbiguity_geometry::Ray;
    use simbiguity_math::Mat4;

    fn read_u32(buf: &[u8], off: usize) -> u32 {
        u32::from_le_bytes(buf[off..off + 4].try_into().unwrap())
    }

    fn read_f32(buf: &[u8], off: usize) -> f32 {
        f32::from_bits(read_u32(buf, off))
    }

    fn sample_scene() -> Scene {
        let mut scene = Scene::new();
        scene.ambient_lux = 120.0;
        scene.ev100 = 9.0;
        let floor = scene.add_mesh(Mesh::cuboid(Vec3::new(4.0, 0.2, 4.0)));
        let sphere = scene.add_mesh(Mesh::sphere(0.4, 16, 12));
        let mut brass = Material::pbr([0.9, 0.7, 0.3], 0.25, 1.0);
        brass.anisotropy = 0.4;
        brass.optical_metal = Some("brass");
        let wax =
            Material::pbr([0.9, 0.85, 0.7], 0.35, 0.0).with_subsurface([0.02, 0.01, 0.005], 1.0);
        scene.add_node(
            floor,
            Mat4::translation(Vec3::new(0.0, -0.1, 0.0)),
            Material::pbr([0.7, 0.7, 0.65], 0.8, 0.0),
        );
        scene.add_node(sphere, Mat4::translation(Vec3::new(-0.6, 0.4, 0.0)), brass);
        scene.add_node(sphere, Mat4::translation(Vec3::new(0.6, 0.4, 0.0)), wax);
        let ies = scene.add_ies_profile(IesProfile::downlight());
        scene.lights.push(LightSource::Sun {
            direction: Vec3::new(0.3, 1.0, 0.4),
            lux: 1500.0,
            color: [1.0, 0.98, 0.92],
        });
        scene.lights.push(LightSource::Area {
            position: Vec3::new(0.0, 2.2, 0.0),
            shape: LightShape::Sphere { radius: 0.08 },
            lumens: 800.0,
            range: 8.0,
            color: [1.0, 0.85, 0.65],
            axis: -Vec3::Y,
            ies: Some(ies),
        });
        scene
    }

    fn traverse_packed_bvh_nearest(buf: &[u8], ray: Ray) -> Option<(f32, u32)> {
        let bvh_count = read_u32(buf, 8);
        if bvh_count == 0 {
            return None;
        }
        let bvh_off = read_u32(buf, 40) as usize;
        let tri_off = read_u32(buf, 44) as usize;
        let ro = [
            ray.origin.x as f32,
            ray.origin.y as f32,
            ray.origin.z as f32,
        ];
        let rd = [ray.dir.x as f32, ray.dir.y as f32, ray.dir.z as f32];
        let inv = rd.map(|c| 1.0 / if c.abs() < 1e-20 { 1e-20 } else { c });
        let slab = |node_idx: u32, max_t: f32| -> Option<f32> {
            let base = bvh_off + (node_idx as usize) * 32;
            let bmin = [
                read_f32(buf, base),
                read_f32(buf, base + 4),
                read_f32(buf, base + 8),
            ];
            let bmax = [
                read_f32(buf, base + 16),
                read_f32(buf, base + 20),
                read_f32(buf, base + 24),
            ];
            let mut tn = 0.0f32;
            let mut tf = max_t;
            for a in 0..3 {
                let t0 = (bmin[a] - ro[a]) * inv[a];
                let t1 = (bmax[a] - ro[a]) * inv[a];
                tn = tn.max(t0.min(t1));
                tf = tf.min(t0.max(t1));
            }
            (tn <= tf).then_some(tn)
        };
        let mut best = (1e6f32, u32::MAX);
        let mut stack = alloc::vec![0u32];
        while let Some(idx) = stack.pop() {
            if slab(idx, best.0).is_none() {
                continue;
            }
            let base = bvh_off + (idx as usize) * 32;
            let start = read_u32(buf, base + 12);
            let roc = read_u32(buf, base + 28);
            if (roc & 0x8000_0000) != 0 {
                let count = roc & 0x7FFF_FFFF;
                for i in 0..count {
                    let tb = tri_off + ((start + i) as usize) * 112;
                    let p0 = Vec3::new(
                        read_f32(buf, tb) as f64,
                        read_f32(buf, tb + 4) as f64,
                        read_f32(buf, tb + 8) as f64,
                    );
                    let e1 = Vec3::new(
                        read_f32(buf, tb + 16) as f64,
                        read_f32(buf, tb + 20) as f64,
                        read_f32(buf, tb + 24) as f64,
                    );
                    let e2 = Vec3::new(
                        read_f32(buf, tb + 32) as f64,
                        read_f32(buf, tb + 36) as f64,
                        read_f32(buf, tb + 40) as f64,
                    );
                    let h = ray.dir.cross(e2);
                    let a = e1.dot(h);
                    if a.abs() < 1e-12 {
                        continue;
                    }
                    let f = 1.0 / a;
                    let s = ray.origin - p0;
                    let u = f * s.dot(h);
                    if !(0.0..=1.0).contains(&u) {
                        continue;
                    }
                    let q = s.cross(e1);
                    let v = f * ray.dir.dot(q);
                    if v < 0.0 || u + v > 1.0 {
                        continue;
                    }
                    let t = (f * e2.dot(q)) as f32;
                    if t > 1e-4 && t < best.0 {
                        best = (t, read_u32(buf, tb + 44));
                    }
                }
            } else {
                stack.push(start);
                stack.push(roc);
            }
        }
        (best.1 != u32::MAX).then_some(best)
    }

    /// Verifies pack_trace_scene produces byte-for-byte deterministic output with valid 16-byte aligned WGPT header sections.
    #[test]
    fn pack_trace_scene_is_deterministic_and_aligned() {
        let scene = sample_scene();
        let trace = TraceScene::from_scene(&scene);
        let a = pack_trace_scene(&scene, &trace);
        let b = trace.pack_gpu_scene();
        let only = pack_trace_scene_only(&trace);
        assert_eq!(a, b);
        assert_eq!(a, only);
        assert!(a.len() >= WGPT_HEADER_BYTES);
        assert_eq!(read_u32(&a, 0), WGPT_MAGIC);
        assert_eq!(read_u32(&a, 4), WGPT_VERSION);
        assert_eq!(read_u32(&a, 8) as usize, trace.bvh().nodes().len());
        assert_eq!(read_u32(&a, 12) as usize, trace.triangles.len());
        assert_eq!(read_u32(&a, 16) as usize, trace.materials.len());
        assert_eq!(
            read_u32(&a, 28),
            1,
            "brass spectral material must emit 1 Fresnel LUT"
        );
        assert_eq!(read_u32(&a, 32), 1024);
        assert_eq!(read_u32(&a, 36), 1, "scene must pack 1 IES profile");
        assert_eq!(read_u32(&a, 72) as usize, a.len());
        for word_idx in 10..19 {
            assert_eq!(
                read_u32(&a, word_idx * 4) % 16,
                0,
                "section {word_idx} must be 16-byte aligned"
            );
        }
    }

    /// Verifies empty TraceScene packs valid non-zero sentinel storage sections without panicking.
    #[test]
    fn pack_empty_scene_emits_valid_sentinel_sections() {
        let scene = Scene::new();
        let trace = TraceScene::from_scene(&scene);
        let buf = pack_trace_scene(&scene, &trace);
        assert_eq!(read_u32(&buf, 0), WGPT_MAGIC);
        assert_eq!(read_u32(&buf, 8), 0);
        assert_eq!(read_u32(&buf, 12), 0);
        assert_eq!(read_u32(&buf, 72) as usize, buf.len());
        assert!(buf.len() > WGPT_HEADER_BYTES);
    }

    /// Verifies packed BVH bounds conservatively enclose CPU AABBs and ray traversal matches TraceScene::intersect.
    #[test]
    fn packed_bvh_matches_cpu_trace_scene_intersect() {
        let scene = sample_scene();
        let trace = TraceScene::from_scene(&scene);
        let buf = pack_trace_scene(&scene, &trace);
        let bvh_off = read_u32(&buf, 40) as usize;
        for (i, node) in trace.bvh().nodes().iter().enumerate() {
            let base = bvh_off + i * 32;
            assert!(f64::from(read_f32(&buf, base)) <= node.bounds.min.x);
            assert!(f64::from(read_f32(&buf, base + 4)) <= node.bounds.min.y);
            assert!(f64::from(read_f32(&buf, base + 8)) <= node.bounds.min.z);
            assert!(f64::from(read_f32(&buf, base + 16)) >= node.bounds.max.x);
            assert!(f64::from(read_f32(&buf, base + 20)) >= node.bounds.max.y);
            assert!(f64::from(read_f32(&buf, base + 24)) >= node.bounds.max.z);
        }
        let origins = [
            (Vec3::new(-0.57, 1.5, 2.0), Vec3::new(-0.01, -0.55, -1.0)),
            (Vec3::new(0.63, 0.8, 2.0), Vec3::new(-0.01, -0.2, -1.0)),
            (Vec3::new(0.13, 2.0, -0.17), Vec3::new(0.0, -1.0, 0.0)),
            (Vec3::new(0.0, 5.0, 0.0), Vec3::new(0.0, 1.0, 0.0)),
        ];
        for (o, d) in origins {
            let ray = Ray::new(o, d.normalize().unwrap());
            let cpu = trace.intersect(&ray, 1e6);
            let gpu = traverse_packed_bvh_nearest(&buf, ray);
            match (cpu, gpu) {
                (Some(c), Some((gt, _))) => assert!(
                    (c.distance as f32 - gt).abs() < 1e-3,
                    "ray {o:?} -> {d:?}: cpu={} gpu={gt}",
                    c.distance
                ),
                (None, None) => {}
                (c, g) => panic!("CPU/GPU BVH mismatch: cpu={c:?} gpu={g:?}"),
            }
        }
    }

    /// Verifies f64_to_f32_bound widens min downward and max upward without losing containment around zero.
    #[test]
    fn f64_to_f32_bound_widens_conservatively() {
        let vals = [
            -1e-12,
            -0.1,
            -1.0 / 3.0,
            0.0,
            1e-12,
            0.1,
            1.0 / 3.0,
            12345.67890123,
        ];
        for v in vals {
            let lo = f32::from_bits(f64_to_f32_bound(v, false));
            let hi = f32::from_bits(f64_to_f32_bound(v, true));
            assert!(f64::from(lo) <= v, "lo {lo} must be <= {v}");
            assert!(f64::from(hi) >= v, "hi {hi} must be >= {v}");
        }
    }

    /// Verifies pack_scene_camera_f32 writes eye, exposure scale, fallback ray dir, ev100, sky, and inv_vp.
    #[test]
    fn pack_scene_camera_f32_encodes_camera_and_sky() {
        let scene = sample_scene();
        let cam = OrbitCamera {
            target: Vec3::new(0.0, 0.4, 0.0),
            distance: 3.0,
            yaw: 0.0,
            pitch: 0.3,
            ..OrbitCamera::default()
        };
        let vp = cam.view_projection(16.0 / 10.0);
        let trace = TraceScene::from_scene(&scene);
        let packed = pack_scene_camera_f32(&scene, cam.eye(), vp);
        let from_uniform = pack_camera_uniform_f32(cam.eye(), vp, trace.sky, trace.ev100);
        assert_eq!(packed, from_uniform);
        assert_eq!(packed.len(), GPU_CAMERA_UNIFORM_FLOATS);
        assert!((packed[0] - cam.eye().x as f32).abs() < 1e-5);
        assert!((packed[3] - exposure(scene.ev100) as f32).abs() < 1e-6);
        assert!((packed[7] - 9.0).abs() < 1e-6);
        assert!((packed[8] - (120.0 / PI) as f32).abs() < 1e-4);
        let fb_len = (packed[4] * packed[4] + packed[5] * packed[5] + packed[6] * packed[6]).sqrt();
        assert!((fb_len - 1.0).abs() < 1e-5);
        let photo = crate::trace::PhotoRenderer::with_camera_frame(trace, cam.eye(), vp, 8, 8, 0);
        assert_eq!(photo.width(), 8);
        assert_eq!(photo.height(), 8);
    }

    /// Verifies pack_trace_scene_refit writes aligned WGRF delta headers and
    /// refitted BVH nodes matching CPU ray intersections after moving geometry.
    #[test]
    fn pack_trace_scene_refit_is_compact_and_matches_moved_rays() {
        let mut scene = sample_scene();
        let mut trace = TraceScene::from_scene(&scene);
        let full = pack_trace_scene_only(&trace);

        // Shift brass sphere (node 1) from x=-0.6 to x=0.0, y=1.1.
        scene.nodes[1].transform = Mat4::translation(Vec3::new(0.0, 1.1, 0.0));
        assert!(trace.refit_from_scene(&scene));

        let refit = pack_trace_scene_refit(&trace);
        assert_eq!(read_u32(&refit, 0), WGPT_REFIT_MAGIC);
        assert_eq!(read_u32(&refit, 4), WGPT_VERSION);
        assert_eq!(read_u32(&refit, 72) as usize, refit.len());
        assert!(refit.len() < full.len());

        let ray = Ray::new(Vec3::new(0.0, 1.1, 2.0), -Vec3::Z);
        let cpu = trace.intersect(&ray, 1e6).expect("CPU hit on moved sphere");
        let gpu = traverse_packed_bvh_nearest(&refit, ray).expect("GPU WGRF hit on moved sphere");
        assert!((cpu.distance as f32 - gpu.0).abs() < 1e-3);
    }

    /// Verifies `pack_trace_scene` encodes `LightSource::Projector` as `kind == 6`,
    /// packs finite normal IEEE-754 texel words after the 568-float spectral LUT
    /// with 16-byte alignment, and emits zero extra bytes when no projector exists.
    #[test]
    fn pack_trace_scene_encodes_projector_kind6_and_finite_f32_texels() {
        use crate::scene::Texture;
        use crate::trace::gpu_pack_shading::{pack_projector_texel_word, SPECTRAL_TABLE_F32_LEN};

        // Every extreme RGB8/alpha combination must pack to a positive normal f32.
        for px in [
            [0, 0, 0, 0],
            [255, 255, 255, 255],
            [1, 0, 128, 255],
            [0, 0, 255, 255],
            [17, 134, 240, 0],
        ] {
            let word = pack_projector_texel_word(px);
            let f = f32::from_bits(word);
            assert!(
                f.is_normal() && (0.5..2.0).contains(&f),
                "px={px:?} word={word:#x} f={f}"
            );
            assert_eq!((word & 0xff) as u8, px[0]);
            assert_eq!(((word >> 8) & 0xff) as u8, px[1]);
            assert_eq!(((word >> 16) & 0xff) as u8, px[2]);
        }

        let mut scene = Scene::new();
        let floor = scene.add_mesh(Mesh::cuboid(Vec3::new(4.0, 0.2, 4.0)));
        scene.add_node(
            floor,
            Mat4::translation(Vec3::new(0.0, -0.1, 0.0)),
            Material::pbr([0.8; 3], 0.8, 0.0),
        );
        // Without a projector, the spectral section is exactly SPECTRAL_TABLE_F32_LEN * 4 bytes.
        let trace_plain = TraceScene::from_scene(&scene);
        let buf_plain = pack_trace_scene_only(&trace_plain);
        let plain_spec_off = read_u32(&buf_plain, 76) as usize;
        assert_eq!(
            buf_plain.len() - plain_spec_off,
            (SPECTRAL_TABLE_F32_LEN as usize) * 4
        );

        // Add a 2×1 sRGB projector slide (2 words -> padded to 4 words = 16 bytes).
        let img = scene.add_texture(Texture {
            width: 2,
            height: 1,
            pixels: alloc::vec![255, 10, 20, 255, 30, 40, 255, 255],
            srgb: true,
        });
        scene.lights.push(LightSource::Projector {
            position: Vec3::new(0.0, 1.0, 2.0),
            direction: -Vec3::Z,
            lux: 5.0,
            throw: 3.0,
            half_width: 0.6,
            half_height: 0.4,
            image: img,
            blur: 0.03,
            range: 12.0,
            color: [1.0, 0.9, 0.8],
        });
        let trace_proj = TraceScene::from_scene(&scene);
        let buf = pack_trace_scene_only(&trace_proj);
        assert_eq!(buf.len() % 16, 0);
        let light_off = read_u32(&buf, 52) as usize;
        let spec_off = read_u32(&buf, 76) as usize;
        assert_eq!(
            buf.len() - spec_off,
            (SPECTRAL_TABLE_F32_LEN as usize + 4) * 4
        );

        // Check kind == 6.0, centre candela = 5 * 3^2 = 45, frustum, blur, and texture layout.
        assert_eq!(read_f32(&buf, light_off + 3 * 4), 6.0);
        assert!((read_f32(&buf, light_off + 7 * 4) - 45.0).abs() < 1e-5);
        assert!((read_f32(&buf, light_off + 11 * 4) - 0.6).abs() < 1e-6);
        assert!((read_f32(&buf, light_off + 12 * 4) - 0.4).abs() < 1e-6);
        assert!((read_f32(&buf, light_off + 13 * 4) - 0.03).abs() < 1e-6);
        assert_eq!(read_f32(&buf, light_off + 14 * 4), 2.0);
        assert_eq!(read_f32(&buf, light_off + 15 * 4), 1.0);
        assert_eq!(read_f32(&buf, light_off + 16 * 4), 12.0);
        let rel_off = read_f32(&buf, light_off + 17 * 4) as usize;
        assert_eq!(rel_off, SPECTRAL_TABLE_F32_LEN as usize);
        assert_eq!(read_f32(&buf, light_off + 19 * 4), 1.0);

        let t0 = read_u32(&buf, spec_off + rel_off * 4);
        let t1 = read_u32(&buf, spec_off + (rel_off + 1) * 4);
        assert!(f32::from_bits(t0).is_normal() && f32::from_bits(t1).is_normal());
        assert_eq!(
            (t0 & 0xff, (t0 >> 8) & 0xff, (t0 >> 16) & 0xff),
            (255, 10, 20)
        );
        assert_eq!(
            (t1 & 0xff, (t1 >> 8) & 0xff, (t1 >> 16) & 0xff),
            (30, 40, 255)
        );
    }
}
