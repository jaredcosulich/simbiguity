//! Light-space caustic frame fitting, texture-slot policy, and HUD formatting
//! for deterministic sun caustics ([`crate::trace::caustic_map`]).

use alloc::string::String;

use simbiguity_math::{float, Vec3};

use crate::pathtrace::basis;
use crate::scene::{LightSource, Scene};
use crate::trace::bsdf::Bsdf;
use crate::trace::scene::TraceScene;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x1000_0000_01b3;

#[inline(never)]
fn fnv_u64(hash: &mut u64, word: u64) {
    *hash = (*hash ^ word).wrapping_mul(FNV_PRIME);
}

#[inline(never)]
fn fnv_f64_slice(hash: &mut u64, vals: &[f64]) {
    for &v in vals {
        let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
        fnv_u64(hash, bits);
    }
}

/// Which PBR texture binding slot carries the caustic ratio map for a frame.
///
/// Indoor scenes have neither volumetric clouds nor a projector light, so the
/// caustic map shares `t_projMap` / `u_projMap` (`SharedProjMap`) with zero
/// extra texture bindings. When clouds or a projector already occupy
/// `t_projMap`, the map uses the dedicated fallback slot (`Dedicated`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CausticTextureSlot {
    /// Shares `t_projMap` / `u_projMap` (WGSL binding 10, WebGL2 unit 12).
    SharedProjMap = 0,
    /// Uses the dedicated non-projector slot (WGSL binding 15, WebGL2 unit 6).
    Dedicated = 1,
}

/// Selects the texture slot policy for the caustic ratio map.
///
/// Shares `t_projMap` only when neither clouds nor a projector is active;
/// otherwise selects [`CausticTextureSlot::Dedicated`].
pub const fn caustic_texture_slot(has_clouds: bool, has_projector: bool) -> CausticTextureSlot {
    if !has_clouds && !has_projector {
        CausticTextureSlot::SharedProjMap
    } else {
        CausticTextureSlot::Dedicated
    }
}

/// Light-space projection frame fitted around a scene's transmissive caustic
/// casters for a directional sun.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CausticFrame {
    /// Unit direction *toward* the sun (photons travel along `-sun_dir`).
    pub sun_dir: Vec3,
    /// First orthonormal axis perpendicular to `sun_dir`.
    pub u_axis: Vec3,
    /// Second orthonormal axis perpendicular to `sun_dir`.
    pub v_axis: Vec3,
    /// Minimum light-space `u` coordinate (metres) covered by the map.
    pub u_min: f64,
    /// Minimum light-space `v` coordinate (metres) covered by the map.
    pub v_min: f64,
    /// Map width along `u_axis` (metres, positive).
    pub span_u: f64,
    /// Map height along `v_axis` (metres, positive).
    pub span_v: f64,
    /// Light-space `w = dot(p, sun_dir)` plane from which photons are emitted,
    /// strictly above all scene geometry along `+sun_dir`.
    pub w_emit: f64,
    /// Map resolution (texels per side).
    pub texels: u32,
    /// Deterministic revision hash of sun direction, transmissive caster
    /// transforms, and dielectric material parameters.
    pub revision: u64,
}

/// Per-scene live caustic map settings attached to [`Scene::caustics`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CausticConfig {
    /// Map resolution (texels per side, e.g. `512` WebGPU, `256` WebGL2 CPU).
    pub resolution: u32,
    /// Photons emitted per texel during a rebuild (`1` live, `16` photo mode).
    pub photons_per_texel: u32,
    /// Deterministic RNG seed (`0` = regular grid for live mode).
    pub seed: u32,
    /// Fitted light-space frame and revision hash.
    pub frame: CausticFrame,
}

impl CausticFrame {
    /// Fits a light-space caustic frame around every visible transmissive node
    /// in `scene` for directional light `sun_dir` (pointing *toward* the sun).
    ///
    /// Projects each transmissive caster's world AABB onto the orthonormal
    /// light plane `(u_axis, v_axis)`, pads it by `caster_height · tan(45°)`
    /// (making the footprint square so texels are isotropic), places `w_emit`
    /// above the scene's geometry along `+sun_dir`, and computes a deterministic
    /// `revision: u64` hash over sun direction, caster transforms, and
    /// dielectric material IOR / absorption / dispersion.
    ///
    /// Returns `None` when `scene` has no visible transmissive nodes or
    /// `sun_dir` cannot be normalized.
    #[inline(never)]
    pub fn fit(scene: &Scene, sun_dir: Vec3, texels: u32) -> Option<CausticFrame> {
        let dir = sun_dir.normalize()?;
        let (u_axis, v_axis) = basis(dir);
        let res = texels.max(8);

        let mut u_min = f64::INFINITY;
        let mut u_max = f64::NEG_INFINITY;
        let mut v_min = f64::INFINITY;
        let mut v_max = f64::NEG_INFINITY;
        let mut scene_w_max = f64::NEG_INFINITY;
        let mut caster_count = 0u64;

        let mut rev = FNV_OFFSET;
        fnv_f64_slice(&mut rev, &[dir.x, dir.y, dir.z]);
        fnv_u64(&mut rev, u64::from(res));

        for (node_idx, node) in scene.nodes.iter().enumerate() {
            if !node.visible {
                continue;
            }
            let Some(mesh) = scene.meshes.get(node.mesh.0 as usize) else {
                continue;
            };
            let local = mesh.bounds();
            if local.is_empty() {
                continue;
            }
            let world = local.transformed(&node.transform);
            let (_, w_hi) = aabb_project(world.min, world.max, dir);
            scene_w_max = scene_w_max.max(w_hi);
            if !node.material.is_transmissive() {
                continue;
            }
            caster_count += 1;
            let pad = (world.max.y - world.min.y).max(0.05);
            let (cu_min, cu_max) = aabb_project(world.min, world.max, u_axis);
            let (cv_min, cv_max) = aabb_project(world.min, world.max, v_axis);
            u_min = u_min.min(cu_min - pad);
            u_max = u_max.max(cu_max + pad);
            v_min = v_min.min(cv_min - pad);
            v_max = v_max.max(cv_max + pad);

            fnv_u64(&mut rev, node_idx as u64);
            fnv_u64(&mut rev, u64::from(node.mesh.0));
            fnv_f64_slice(&mut rev, &node.transform.m);
            let m = &node.material;
            for v in [
                m.ior,
                m.roughness,
                m.dispersion,
                m.attenuation_distance,
                m.attenuation_color[0],
                m.attenuation_color[1],
                m.attenuation_color[2],
            ] {
                fnv_u64(&mut rev, if v == 0.0 { 0 } else { u64::from(v.to_bits()) });
            }
        }

        if caster_count == 0 || !u_min.is_finite() || !v_min.is_finite() {
            return None;
        }
        fnv_u64(&mut rev, caster_count);
        if rev == 0 {
            rev = 1;
        }

        Some(finalize_frame(
            dir,
            u_axis,
            v_axis,
            u_min,
            u_max,
            v_min,
            v_max,
            scene_w_max + 0.1,
            res,
            rev,
        ))
    }

    /// Fits a light-space caustic frame directly from a compiled [`TraceScene`]'s
    /// dielectric triangles and `sun_dir` (useful for unit tests and photo mode).
    #[inline(never)]
    pub fn fit_trace(trace: &TraceScene, sun_dir: Vec3, texels: u32) -> Option<CausticFrame> {
        let dir = sun_dir.normalize()?;
        let (u_axis, v_axis) = basis(dir);
        let res = texels.max(8);

        let mut u_min = f64::INFINITY;
        let mut u_max = f64::NEG_INFINITY;
        let mut v_min = f64::INFINITY;
        let mut v_max = f64::NEG_INFINITY;
        let mut y_min = f64::INFINITY;
        let mut y_max = f64::NEG_INFINITY;
        let mut scene_w_max = f64::NEG_INFINITY;
        let mut caster_tris = 0u64;

        let mut rev = FNV_OFFSET;
        fnv_f64_slice(&mut rev, &[dir.x, dir.y, dir.z]);
        fnv_u64(&mut rev, u64::from(res));

        for tri in &trace.triangles {
            for &p in &tri.p {
                scene_w_max = scene_w_max.max(p.dot(dir));
            }
            let Some(mat) = trace.materials.get(tri.material) else {
                continue;
            };
            if let Bsdf::Dielectric {
                ior,
                roughness,
                sigma_a,
                dispersion,
            } = mat.bsdf
            {
                caster_tris += 1;
                for &p in &tri.p {
                    let u = p.dot(u_axis);
                    let v = p.dot(v_axis);
                    u_min = u_min.min(u);
                    u_max = u_max.max(u);
                    v_min = v_min.min(v);
                    v_max = v_max.max(v);
                    y_min = y_min.min(p.y);
                    y_max = y_max.max(p.y);
                }
                fnv_f64_slice(
                    &mut rev,
                    &[
                        ior, roughness, dispersion, sigma_a[0], sigma_a[1], sigma_a[2],
                    ],
                );
            }
        }

        if caster_tris == 0 || !u_min.is_finite() || !v_min.is_finite() {
            return None;
        }
        let pad = (y_max - y_min).max(0.05);
        fnv_u64(&mut rev, caster_tris);
        if rev == 0 {
            rev = 1;
        }
        Some(finalize_frame(
            dir,
            u_axis,
            v_axis,
            u_min - pad,
            u_max + pad,
            v_min - pad,
            v_max + pad,
            scene_w_max + 0.1,
            res,
            rev,
        ))
    }

    /// Projects a world-space point into normalized `[0, 1] × [0, 1]` light-space UVs.
    #[inline]
    pub fn world_to_uv(&self, world_pos: Vec3) -> (f64, f64) {
        let u = (world_pos.dot(self.u_axis) - self.u_min) / self.span_u;
        let v = (world_pos.dot(self.v_axis) - self.v_min) / self.span_v;
        (u, v)
    }

    /// World-space photon emission origin for normalized light-space `(u, v)`.
    #[inline]
    pub fn uv_to_emit_origin(&self, u: f64, v: f64) -> Vec3 {
        let lu = self.u_min + u * self.span_u;
        let lv = self.v_min + v * self.span_v;
        self.u_axis * lu + self.v_axis * lv + self.sun_dir * self.w_emit
    }

    /// Area of one map texel on the light plane (m²).
    #[inline]
    pub fn cell_area(&self) -> f64 {
        let n = f64::from(self.texels.max(1));
        (self.span_u / n) * (self.span_v / n)
    }

    /// Packs this frame into a column-major 4×4 uniform matrix (`Uniform::CausticMap`),
    /// shifting the light-space origin by `floating_origin` for camera-relative shading.
    #[inline(never)]
    pub fn uniform_mat4(&self, floating_origin: Vec3, active_mode: f32) -> [f32; 16] {
        let mut out = [0.0f32; 16];
        for (col, (axis, min_v, span)) in [
            (self.u_axis, self.u_min, self.span_u),
            (self.v_axis, self.v_min, self.span_v),
        ]
        .into_iter()
        .enumerate()
        {
            let inv = 1.0 / span.max(1e-9);
            let rel = min_v - floating_origin.dot(axis);
            let b = col * 4;
            out[b] = (axis.x * inv) as f32;
            out[b + 1] = (axis.y * inv) as f32;
            out[b + 2] = (axis.z * inv) as f32;
            out[b + 3] = (-rel * inv) as f32;
        }
        out[8] = self.sun_dir.x as f32;
        out[9] = self.sun_dir.y as f32;
        out[10] = self.sun_dir.z as f32;
        out[11] = (self.w_emit - floating_origin.dot(self.sun_dir)) as f32;
        out[12] = active_mode;
        out[13] = self.texels as f32;
        out[14] = self.span_u as f32;
        out[15] = self.span_v as f32;
        out
    }
}

#[allow(clippy::too_many_arguments)]
fn finalize_frame(
    sun_dir: Vec3,
    u_axis: Vec3,
    v_axis: Vec3,
    u_min: f64,
    u_max: f64,
    v_min: f64,
    v_max: f64,
    w_emit: f64,
    texels: u32,
    revision: u64,
) -> CausticFrame {
    let raw_su = (u_max - u_min).max(1e-3);
    let raw_sv = (v_max - v_min).max(1e-3);
    let span = raw_su.max(raw_sv);
    let cu = 0.5 * (u_min + u_max);
    let cv = 0.5 * (v_min + v_max);
    CausticFrame {
        sun_dir,
        u_axis,
        v_axis,
        u_min: cu - 0.5 * span,
        v_min: cv - 0.5 * span,
        span_u: span,
        span_v: span,
        w_emit,
        texels,
        revision,
    }
}

#[inline(never)]
fn aabb_project(min: Vec3, max: Vec3, a: Vec3) -> (f64, f64) {
    let (px, qx) = (min.x * a.x, max.x * a.x);
    let (py, qy) = (min.y * a.y, max.y * a.y);
    let (pz, qz) = (min.z * a.z, max.z * a.z);
    (
        px.min(qx) + py.min(qy) + pz.min(qz),
        px.max(qx) + py.max(qy) + pz.max(qz),
    )
}

/// Finds the first directional [`LightSource::Sun`] direction in `lights`, if any.
pub fn find_sun_direction(lights: &[LightSource]) -> Option<Vec3> {
    for light in lights {
        if let LightSource::Sun { direction, lux, .. } = *light {
            if lux > 0.0 {
                return direction.normalize();
            }
        }
    }
    None
}

fn push_u64_dec(out: &mut String, mut v: u64) {
    let mut buf = [0u8; 20];
    let mut i = 0usize;
    loop {
        buf[i] = b'0' + (v % 10) as u8;
        v /= 10;
        i += 1;
        if v == 0 {
            break;
        }
    }
    while i > 0 {
        i -= 1;
        out.push(buf[i] as char);
    }
}

/// Formats the caustic HUD status line from Rust telemetry without pulling in
/// `core::fmt::float` (keeping WASM bundles compact): e.g.
/// `Caustics: live · WebGPU 512² · rebuilt 2.1 ms` or
/// `Caustics: CPU (WebGL2) · 256²`.
#[inline(never)]
pub fn format_caustics_hud(
    active: bool,
    is_webgpu: bool,
    resolution: u32,
    rebuild_ms: Option<f64>,
) -> String {
    let mut s = String::new();
    if !active || resolution == 0 {
        s.push_str("Caustics: off");
        return s;
    }
    if is_webgpu {
        s.push_str("Caustics: live · WebGPU ");
        push_u64_dec(&mut s, u64::from(resolution));
        s.push('²');
        if let Some(ms) = rebuild_ms {
            if ms.is_finite() && ms >= 0.0 {
                let tenths = float::floor(ms * 10.0 + 0.5) as u64;
                s.push_str(" · rebuilt ");
                push_u64_dec(&mut s, tenths / 10);
                s.push('.');
                push_u64_dec(&mut s, tenths % 10);
                s.push_str(" ms");
            }
        }
    } else {
        s.push_str("Caustics: CPU (WebGL2) · ");
        push_u64_dec(&mut s, u64::from(resolution));
        s.push('²');
    }
    s
}
