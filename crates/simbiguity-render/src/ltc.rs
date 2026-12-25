//! Linearly transformed cosines (Heitz, Dupuy, Hill & Neubelt, SIGGRAPH 2016)
//! for polygonal (rectangle) and tube area lights.
//!
//! A linearly transformed cosine (LTC) warps the clamped cosine lobe
//! `D₀(ω₀) = max(0, ω₀·n) / π` through a 3×3 matrix `M` so that the warped
//! distribution closely matches the isotropic GGX microfacet BRDF at any
//! `(roughness, cos θ)`. Because a linear map sends a polygon to a polygon,
//! integrating GGX over a rectangular light reduces to clipping four
//! transformed vertices to the horizon (`z ≥ 0`) and summing exact Baum/Stokes
//! edge integrals.
//!
//! For Lambertian diffuse shading (`M⁻¹ = I`), the same edge integral is exact
//! and reproduces the analytical form factor `F` (`E = π · L · F`).
//!
//! Both lookup tables (`M⁻¹` and `(norm, fresnel)`) are generated directly in
//! Rust from the crate's own GGX BRDF — no hand-copied binary data.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{float, Vec3};

use crate::brdf::{ggx_d, visibility, MIN_ROUGHNESS, PI};

/// Side length of the generated LTC lookup tables (`16 × 16`).
pub const LTC_TABLE_SIZE: usize = 16;

/// Width (texels) of the combined GPU lighting LUT atlas:
/// - cols `0..16`, rows `0..16`: LTC `M⁻¹` (`[a, b, c, d]`, with `m11 = 1`);
/// - cols `16..32`, rows `0..16`: LTC amplitude (`[mag, fresnel, mag, 1.0]`);
/// - rows `16..`: one 32-sample polar IES multiplier row per registered profile.
pub const LIGHT_LUT_WIDTH: u32 = (LTC_TABLE_SIZE * 2) as u32;

/// Precomputed LTC tables for isotropic GGX, indexed by
/// `u = roughness ∈ [0, 1]` and `v = √(1 − cos θ) ∈ [0, 1]`.
#[derive(Debug, Clone, PartialEq)]
pub struct LtcTables {
    /// Table side length (texels per axis).
    pub size: usize,
    /// Inverse LTC matrix entries `[m00, m02, m20, m22]` (with `m11 = 1.0`),
    /// row-major (`v * size + u`).
    pub m_inv: Vec<[f32; 4]>,
    /// Pre-integrated GGX directional albedo `mag` (`∫ D·V·cos dω`) and
    /// Schlick Fresnel moment `fresnel` (`∫ D·V·(1−v·h)⁵·cos dω`) stored as
    /// `[mag, fresnel, mag, 1.0]`, row-major (`v * size + u`).
    pub amp: Vec<[f32; 4]>,
}

impl LtcTables {
    /// Generates a fresh pair of `size × size` LTC tables for isotropic GGX.
    pub fn generate(size: usize) -> LtcTables {
        generate_ltc_tables(size)
    }

    /// Generates the default `LTC_TABLE_SIZE × LTC_TABLE_SIZE` tables.
    pub fn default_tables() -> LtcTables {
        #[cfg(any(test, feature = "std"))]
        {
            static DEFAULT: std::sync::OnceLock<LtcTables> = std::sync::OnceLock::new();
            DEFAULT
                .get_or_init(|| generate_ltc_tables(LTC_TABLE_SIZE))
                .clone()
        }
        #[cfg(not(any(test, feature = "std")))]
        {
            generate_ltc_tables(LTC_TABLE_SIZE)
        }
    }

    /// Bilinearly samples `(m_inv, mag, fresnel)` at `(roughness, n_dot_v)`.
    pub fn sample(&self, roughness: f64, n_dot_v: f64) -> ([f64; 4], f64, f64) {
        let n = self.size;
        if n == 0 {
            return ([1.0, 0.0, 0.0, 1.0], 1.0, 0.0);
        }
        let u = roughness.clamp(0.0, 1.0) * (n - 1) as f64;
        let v = float::sqrt((1.0 - n_dot_v.clamp(0.0, 1.0)).max(0.0)) * (n - 1) as f64;
        let u0 = (u as usize).min(n - 1);
        let v0 = (v as usize).min(n - 1);
        let u1 = (u0 + 1).min(n - 1);
        let v1 = (v0 + 1).min(n - 1);
        let fu = u - u0 as f64;
        let fv = v - v0 as f64;

        let bilerp4 = |buf: &[[f32; 4]]| -> [f64; 4] {
            let a = buf[v0 * n + u0];
            let b = buf[v0 * n + u1];
            let c = buf[v1 * n + u0];
            let d = buf[v1 * n + u1];
            core::array::from_fn(|k| {
                let top = f64::from(a[k]) * (1.0 - fu) + f64::from(b[k]) * fu;
                let bot = f64::from(c[k]) * (1.0 - fu) + f64::from(d[k]) * fu;
                top * (1.0 - fv) + bot * fv
            })
        };
        let m = bilerp4(&self.m_inv);
        let a = bilerp4(&self.amp);
        (m, a[0], a[1])
    }

    /// Packs LTC tables and optional azimuth-averaged IES profile rows into
    /// a single RGBA16F-ready float atlas of width `2 * size`.
    pub fn pack_atlas(&self, ies_rows: &[Vec<f32>]) -> (u32, u32, Vec<f32>) {
        let s = self.size;
        let width = s * 2;
        let height = s + ies_rows.len();
        let mut texels = vec![0.0f32; width * height * 4];
        for row in 0..s {
            for col in 0..s {
                let src = row * s + col;
                let dst_m = (row * width + col) * 4;
                texels[dst_m..dst_m + 4].copy_from_slice(&self.m_inv[src]);
                let dst_a = (row * width + s + col) * 4;
                texels[dst_a..dst_a + 4].copy_from_slice(&self.amp[src]);
            }
        }
        for (i, prof) in ies_rows.iter().enumerate() {
            let row = s + i;
            for col in 0..width {
                let val = prof.get(col).copied().unwrap_or(1.0);
                let dst = (row * width + col) * 4;
                texels[dst] = val;
                texels[dst + 1] = val;
                texels[dst + 2] = val;
                texels[dst + 3] = 1.0;
            }
        }
        (width as u32, height as u32, texels)
    }
}

/// Evaluates the LTC probability density `D_LTC(ω)` for matrix `M`
/// (`[m00, m11, m02, m20]`, `m22 = 1`) at unit direction `w`.
fn ltc_eval_pdf(m: [f64; 4], w: Vec3) -> f64 {
    let [m00, m11, m02, m20] = m;
    let det_xz = m00 - m02 * m20;
    let det = det_xz * m11;
    if det <= 1e-12 || m11 <= 1e-6 {
        return 0.0;
    }
    let inv_xz = 1.0 / det_xz;
    let lx = (w.x - m02 * w.z) * inv_xz;
    let ly = w.y / m11;
    let lz = (-m20 * w.x + m00 * w.z) * inv_xz;
    let l2 = lx * lx + ly * ly + lz * lz;
    if l2 <= 1e-24 {
        return 0.0;
    }
    let len = float::sqrt(l2);
    let cos_l = lz / len;
    if cos_l <= 0.0 {
        return 0.0;
    }
    // Jacobian |dω₀/dω| = |det(M⁻¹)| / ||M⁻¹ ω||³ = 1 / (|det(M)| · len³).
    (cos_l / PI) / (det * l2 * len)
}

/// Stratified sample set `(l_dir, ggx_brdf_cos, sample_pdf)` drawn from GGX
/// half-vector importance sampling at `(n_dot_v, alpha)`.
struct FitSamples {
    dirs: Vec<Vec3>,
    target: Vec<f64>,
    inv_pdf: Vec<f64>,
    mag: f64,
    fresnel: f64,
    avg_dir: Vec3,
    var_x: f64,
    var_y: f64,
}

fn build_fit_samples(n_dot_v: f64, alpha: f64) -> FitSamples {
    let nv = n_dot_v.clamp(1e-3, 1.0);
    let sin_v = float::sqrt((1.0 - nv * nv).max(0.0));
    let v = Vec3::new(sin_v, 0.0, nv);
    let a2 = alpha * alpha;

    // 6 × 6 stratified GGX half-vector grid (36 samples; symmetric across y).
    let (nu, np) = (6usize, 6usize);
    let total_samples = (nu * np) as f64;
    let mut dirs = Vec::with_capacity(nu * np);
    let mut target = Vec::with_capacity(nu * np);
    let mut inv_pdf = Vec::with_capacity(nu * np);
    let mut mag_sum = 0.0;
    let mut fres_sum = 0.0;
    let mut avg = Vec3::ZERO;

    for i in 0..nu {
        let u1 = (i as f64 + 0.5) / nu as f64;
        let cos_h = float::sqrt(((1.0 - u1) / (1.0 + (a2 - 1.0) * u1)).clamp(0.0, 1.0));
        let sin_h = float::sqrt((1.0 - cos_h * cos_h).max(0.0));
        let d_h = ggx_d(cos_h, alpha);
        for j in 0..np {
            let phi = 2.0 * PI * (j as f64 + 0.5) / np as f64;
            let (sp, cp) = float::sin_cos(phi);
            let h = Vec3::new(sin_h * cp, sin_h * sp, cos_h);
            let vh = v.dot(h);
            if vh <= 1e-6 {
                continue;
            }
            let l = h * (2.0 * vh) - v;
            let nl = l.z;
            if nl <= 1e-6 {
                continue;
            }
            let pdf = (d_h * cos_h / (4.0 * vh)).max(1e-12);
            let vis = visibility(nv, nl, alpha);
            let brdf_cos = d_h * vis * nl;
            let w = brdf_cos / (pdf * total_samples);
            let one_m = (1.0 - vh).clamp(0.0, 1.0);
            let f5 = one_m * one_m * one_m * one_m * one_m;
            mag_sum += w;
            fres_sum += w * f5;
            avg += l * w;
            dirs.push(l);
            target.push(brdf_cos);
            inv_pdf.push(1.0 / (pdf * total_samples));
        }
    }

    let mag = mag_sum.clamp(1e-5, 1.0);
    let fresnel = simbiguity_math::clamp_f64(fres_sum, 0.0, mag);
    let avg_dir = Vec3::new(avg.x, 0.0, avg.z.max(1e-4))
        .normalize()
        .unwrap_or(Vec3::Z);

    // Measure tangent-plane spread around `avg_dir` for the initial LTC matrix.
    let t_dir = Vec3::new(avg_dir.z, 0.0, -avg_dir.x);
    let mut vx = 0.0;
    let mut vy = 0.0;
    for (k, &l) in dirs.iter().enumerate() {
        let w = (target[k] * inv_pdf[k]) / mag;
        let dx = l.dot(t_dir);
        let dy = l.y;
        vx += w * dx * dx;
        vy += w * dy * dy;
    }

    FitSamples {
        dirs,
        target,
        inv_pdf,
        mag,
        fresnel,
        avg_dir,
        var_x: vx.clamp(1e-4, 0.9),
        var_y: vy.clamp(1e-4, 0.9),
    }
}

/// Weighted L2 distribution error between `M` and the target GGX samples.
fn fit_error(m: [f64; 4], s: &FitSamples) -> f64 {
    let [m00, m11, m02, m20] = m;
    if m00 <= 1e-4 || m11 <= 1e-4 || (m00 - m02 * m20) <= 1e-5 {
        return 1e30;
    }
    let inv_mag = 1.0 / s.mag;
    let mut err = 0.0;
    for k in 0..s.dirs.len() {
        let p_ltc = ltc_eval_pdf(m, s.dirs[k]);
        let p_ggx = s.target[k] * inv_mag;
        let diff = float::sqrt(p_ltc.max(0.0)) - float::sqrt(p_ggx.max(0.0));
        err += diff * diff * s.inv_pdf[k];
    }
    err
}

/// Fits the 4-parameter LTC matrix `M = [[m00, 0, m02], [0, m11, 0], [m20, 0, 1]]`
/// for `(n_dot_v, alpha)` and returns `(m_inv_normalized, mag, fresnel)`.
fn fit_ltc_entry(n_dot_v: f64, alpha: f64) -> ([f32; 4], f32, f32) {
    let samples = build_fit_samples(n_dot_v, alpha);
    let ax = samples.avg_dir.x;
    let az = samples.avg_dir.z.max(0.08);
    // Clamped cosine has second moment <x²> = <y²> = 1/4, so width ≈ 2·√var.
    let sx = (2.0 * float::sqrt(samples.var_x)).clamp(0.04, 1.5);
    let sy = (2.0 * float::sqrt(samples.var_y)).clamp(0.04, 1.5);
    let mut best = [sx, sy / az, ax / az, -ax * sx / az];
    let mut best_err = fit_error(best, &samples);

    // Coordinate pattern search with shrinking steps — deterministic, fast,
    // converges tightly in ~12 passes.
    let mut step = [0.25 * sx.max(0.1), 0.25 * sy.max(0.1), 0.25, 0.25];
    for _ in 0..12 {
        let mut improved = false;
        for axis in 0..4 {
            let orig = best[axis];
            for dir in [-1.0, 1.0] {
                let mut cand = best;
                cand[axis] = orig + dir * step[axis];
                let e = fit_error(cand, &samples);
                if e < best_err {
                    best = cand;
                    best_err = e;
                    improved = true;
                    break;
                }
            }
        }
        if !improved {
            for s in &mut step {
                *s *= 0.5;
            }
        }
    }

    let [m00, m11, m02, m20] = best;
    let det_xz = (m00 - m02 * m20).max(1e-6);
    // Normalize M⁻¹ so entry (1, 1) is identically 1.0.
    let inv_scale = m11 / det_xz;
    let m_inv = [
        inv_scale as f32,
        (-m02 * inv_scale) as f32,
        (-m20 * inv_scale) as f32,
        (m00 * inv_scale) as f32,
    ];
    (m_inv, samples.mag as f32, samples.fresnel as f32)
}

/// Generates `size × size` LTC tables (`M⁻¹` and `(mag, fresnel)`) directly
/// from the crate's isotropic GGX BRDF.
pub fn generate_ltc_tables(size: usize) -> LtcTables {
    let n = size.max(2);
    let mut m_inv = Vec::with_capacity(n * n);
    let mut amp = Vec::with_capacity(n * n);
    for iv in 0..n {
        let v = iv as f64 / (n - 1) as f64;
        let cos_theta = (1.0 - v * v).clamp(1e-3, 1.0);
        for iu in 0..n {
            let rough = (iu as f64 / (n - 1) as f64).clamp(MIN_ROUGHNESS, 1.0);
            let a = rough * rough;
            let (mi, mag, fres) = fit_ltc_entry(cos_theta, a);
            m_inv.push(mi);
            amp.push([mag, fres, mag, 1.0]);
        }
    }
    LtcTables {
        size: n,
        m_inv,
        amp,
    }
}

/// Clips a convex quad `l[0..4]` in local shading space (`n = +Z`) to the
/// upper hemisphere `z ≥ 0`, returning `(clipped_vertices, count)`.
pub fn clip_quad_to_horizon(l: [Vec3; 4]) -> ([Vec3; 5], usize) {
    let mut out = [Vec3::ZERO; 5];
    let mut count = 0usize;
    for i in 0..4 {
        let a = l[i];
        let b = l[(i + 1) % 4];
        let a_in = a.z >= 0.0;
        let b_in = b.z >= 0.0;
        if a_in && count < 5 {
            out[count] = a;
            count += 1;
        }
        if a_in != b_in && count < 5 {
            let denom = a.z - b.z;
            if float::abs(denom) > 1e-12 {
                let t = (a.z / denom).clamp(0.0, 1.0);
                out[count] = Vec3::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t, 0.0);
                count += 1;
            }
        }
    }
    (out, count)
}

/// Exact Baum/Stokes edge integral over a clipped convex polygon (`count`
/// vertices in local shading space where `n = +Z`), returning the projected
/// cosine-weighted solid angle divided by `π` (i.e. the form factor `F ∈ [0, 1]`).
pub fn polygon_form_factor(verts: &[Vec3], two_sided: bool) -> f64 {
    let n = verts.len();
    if n < 3 {
        return 0.0;
    }
    let mut unit = [Vec3::ZERO; 5];
    for (u, &v) in unit.iter_mut().zip(verts.iter()) {
        let Some(norm) = v.normalize() else {
            return 0.0;
        };
        *u = norm;
    }
    let mut sum = 0.0;
    for i in 0..n {
        let a = unit[i];
        let b = unit[(i + 1) % n];
        let c = a.cross(b);
        let sin_t = c.length();
        if sin_t > 1e-12 {
            let cos_t = a.dot(b).clamp(-1.0, 1.0);
            let theta = float::atan2(sin_t, cos_t);
            sum += (c.z / sin_t) * theta;
        }
    }
    let f = if two_sided {
        float::abs(sum) / (2.0 * PI)
    } else {
        sum.max(0.0) / (2.0 * PI)
    };
    f.clamp(0.0, 1.0)
}

/// Evaluates the exact diffuse irradiance `E = π · L · F` (lux) at `point`
/// facing unit `normal` from a rectangular area light centred at `rect_center`
/// with half-edge vectors `half_right` and `half_up` and uniform surface
/// radiance `radiance` (`cd/m²`).
///
/// The light's emitting face normal is `half_right × half_up`. When
/// `two_sided` is `false`, points behind the light receive zero irradiance.
pub fn ltc_rect_irradiance(
    point: Vec3,
    normal: Vec3,
    rect_center: Vec3,
    half_right: Vec3,
    half_up: Vec3,
    radiance: f64,
    two_sided: bool,
) -> f64 {
    if radiance <= 0.0 || !radiance.is_finite() {
        return 0.0;
    }
    let Some(n) = normal.normalize() else {
        return 0.0;
    };
    let light_n = half_right.cross(half_up);
    if !two_sided && (point - rect_center).dot(light_n) <= 0.0 {
        return 0.0;
    }
    let (t1, t2) = crate::pathtrace::basis(n);
    // Ordered so `(-r-u) × (-r+u) = -2 (r × u)` gives positive z-flux when
    // `light_n` faces the shading point.
    let corners = [
        rect_center - half_right - half_up - point,
        rect_center - half_right + half_up - point,
        rect_center + half_right + half_up - point,
        rect_center + half_right - half_up - point,
    ];
    let mut local = [Vec3::ZERO; 4];
    for i in 0..4 {
        let p = corners[i];
        local[i] = Vec3::new(p.dot(t1), p.dot(t2), p.dot(n));
    }
    let (clipped, count) = clip_quad_to_horizon(local);
    let form_factor = polygon_form_factor(&clipped[..count], two_sided);
    PI * radiance * form_factor
}

/// Evaluates GGX specular radiance (`cd/m²`, per linear RGB channel) reflected
/// from a rectangular area light toward unit `view` at `point` facing `normal`
/// using Linearly Transformed Cosines ([`LtcTables`]).
#[allow(clippy::too_many_arguments)]
pub fn ltc_ggx(
    point: Vec3,
    normal: Vec3,
    view: Vec3,
    rect_center: Vec3,
    half_right: Vec3,
    half_up: Vec3,
    radiance: [f64; 3],
    f0: [f64; 3],
    roughness: f64,
    two_sided: bool,
    tables: &LtcTables,
) -> [f64; 3] {
    let Some(n) = normal.normalize() else {
        return [0.0; 3];
    };
    let Some(v) = view.normalize() else {
        return [0.0; 3];
    };
    let nv = n.dot(v);
    if nv <= 0.0 {
        return [0.0; 3];
    }
    let light_n = half_right.cross(half_up);
    if !two_sided && (point - rect_center).dot(light_n) <= 0.0 {
        return [0.0; 3];
    }
    // Orthonormal shading frame with `V` in the `+T1, +N` half-plane.
    let t1_raw = v - n * nv;
    let t1 = if t1_raw.length_squared() > 1e-12 {
        t1_raw.normalize().unwrap_or(Vec3::X)
    } else {
        crate::pathtrace::basis(n).0
    };
    let t2 = n.cross(t1);

    let (m_inv, mag, fresnel) = tables.sample(roughness, nv);
    let [a, b, c, d] = m_inv;
    let corners = [
        rect_center - half_right - half_up - point,
        rect_center - half_right + half_up - point,
        rect_center + half_right + half_up - point,
        rect_center + half_right - half_up - point,
    ];
    let mut transformed = [Vec3::ZERO; 4];
    for i in 0..4 {
        let p = corners[i];
        let lx = p.dot(t1);
        let ly = p.dot(t2);
        let lz = p.dot(n);
        transformed[i] = Vec3::new(a * lx + b * lz, ly, c * lx + d * lz);
    }
    let (clipped, count) = clip_quad_to_horizon(transformed);
    let form_factor = polygon_form_factor(&clipped[..count], true);
    let mut out = [0.0; 3];
    for k in 0..3 {
        let scale = f0[k] * (mag - fresnel) + fresnel;
        out[k] = (radiance[k] * scale * form_factor).max(0.0);
    }
    out
}

/// Computes a shading-point-facing ribbon rectangle `(half_right, half_up)` of
/// length `2 * half_length` and width `2 * radius` for a tube light centred at
/// `center` along unit `axis`.
pub fn tube_ribbon_axes(
    point: Vec3,
    center: Vec3,
    axis: Vec3,
    half_length: f64,
    radius: f64,
) -> (Vec3, Vec3) {
    let dir = axis.normalize().unwrap_or(Vec3::X);
    let to_pt = point - center;
    let side = dir
        .cross(to_pt)
        .normalize()
        .unwrap_or_else(|| crate::pathtrace::basis(dir).0);
    (dir * half_length.max(1e-4), side * radius.max(1e-4))
}

/// Packs unit vector `up` (perpendicular to unit `right`) into a single angle
/// `phi` (radians) relative to the canonical tangent basis around `right`.
pub fn pack_rect_up_angle(right: Vec3, up: Vec3) -> f64 {
    let r = right.normalize().unwrap_or(Vec3::X);
    let helper = if float::abs(r.y) < 0.99 {
        Vec3::Y
    } else {
        Vec3::X
    };
    let b1 = r.cross(helper).normalize().unwrap_or(Vec3::Z);
    let b2 = r.cross(b1);
    float::atan2(up.dot(b2), up.dot(b1))
}

/// Reconstructs unit vector `up` from unit `right` and `phi` produced by
/// [`pack_rect_up_angle`].
pub fn unpack_rect_up(right: Vec3, phi: f64) -> Vec3 {
    let r = right.normalize().unwrap_or(Vec3::X);
    let helper = if float::abs(r.y) < 0.99 {
        Vec3::Y
    } else {
        Vec3::X
    };
    let b1 = r.cross(helper).normalize().unwrap_or(Vec3::Z);
    let b2 = r.cross(b1);
    let (s, c) = float::sin_cos(phi);
    (b1 * c + b2 * s).normalize().unwrap_or(b1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brdf::{ggx_d, schlick_f, visibility};

    /// Acceptance test (`required`): diffuse irradiance on axis 1 m below a
    /// 1 m × 1 m square emitter matches the exact four-corner analytical form
    /// factor `F = 0.2395 ± 1e-3` (`E = π · L · F`).
    #[test]
    fn rect_light_irradiance_matches_form_factor() {
        let point = Vec3::ZERO;
        let normal = Vec3::Y;
        let rect_center = Vec3::new(0.0, 1.0, 0.0);
        // right × up = +X × +Z = -Y (shining straight down onto the origin).
        let half_right = Vec3::new(0.5, 0.0, 0.0);
        let half_up = Vec3::new(0.0, 0.0, 0.5);
        let radiance = 100.0;
        let e = ltc_rect_irradiance(
            point,
            normal,
            rect_center,
            half_right,
            half_up,
            radiance,
            false,
        );
        let form_factor = e / (PI * radiance);
        assert!(
            (form_factor - 0.2395).abs() <= 1e-3,
            "form factor {form_factor:.6} outside 0.2395 ± 1e-3"
        );
        // One-sided light emits zero irradiance behind its emitting plane.
        let behind = ltc_rect_irradiance(
            Vec3::new(0.0, 2.0, 0.0),
            -Vec3::Y,
            rect_center,
            half_right,
            half_up,
            radiance,
            false,
        );
        assert_eq!(behind, 0.0);
        // Two-sided mode emits identically on the back side.
        let behind_two = ltc_rect_irradiance(
            Vec3::new(0.0, 2.0, 0.0),
            -Vec3::Y,
            rect_center,
            half_right,
            half_up,
            radiance,
            true,
        );
        assert!((behind_two - e).abs() < 1e-9);
    }

    /// Reference path-tracer quadrature of exact GGX specular reflectance over
    /// a rectangular emitter (solid-angle integration over the emitter surface).
    #[allow(clippy::too_many_arguments)]
    fn reference_ggx_rect_integral(
        point: Vec3,
        normal: Vec3,
        view: Vec3,
        rect_center: Vec3,
        half_right: Vec3,
        half_up: Vec3,
        radiance: [f64; 3],
        f0: [f64; 3],
        roughness: f64,
    ) -> [f64; 3] {
        let n = normal.normalize().unwrap();
        let v = view.normalize().unwrap();
        let nv = n.dot(v);
        let light_n = half_right.cross(half_up).normalize().unwrap();
        let area = 4.0 * half_right.length() * half_up.length();
        let alpha = roughness * roughness;
        let steps = 48usize;
        let da = area / (steps * steps) as f64;
        let mut sum = [0.0; 3];
        for iy in 0..steps {
            let v_coord = ((iy as f64 + 0.5) / steps as f64) * 2.0 - 1.0;
            for ix in 0..steps {
                let u_coord = ((ix as f64 + 0.5) / steps as f64) * 2.0 - 1.0;
                let sample_p = rect_center + half_right * u_coord + half_up * v_coord;
                let to_l = sample_p - point;
                let d2 = to_l.length_squared();
                let d = float::sqrt(d2);
                let l = to_l * (1.0 / d);
                let nl = n.dot(l);
                let cos_light = (-l).dot(light_n);
                if nl <= 0.0 || cos_light <= 0.0 {
                    continue;
                }
                let h = (v + l).normalize().unwrap();
                let nh = n.dot(h).max(0.0);
                let vh = v.dot(h).max(0.0);
                let d_ggx = ggx_d(nh, alpha);
                let vis = visibility(nv, nl, alpha);
                let fres = schlick_f(f0, vh);
                let dw = (cos_light * da) / d2;
                for k in 0..3 {
                    sum[k] += radiance[k] * d_ggx * vis * fres[k] * nl * dw;
                }
            }
        }
        sum
    }

    /// Acceptance test (`target`, ≤ 3%): LTC GGX specular evaluation for a
    /// rectangular light at roughness 0.3 matches direct GGX solid-angle path
    /// tracing within 3%.
    #[test]
    fn ltc_matches_reference_path_tracer() {
        let tables = LtcTables::default_tables();
        let point = Vec3::ZERO;
        let normal = Vec3::Y;
        let view = Vec3::new(0.0, 1.0, 1.0).normalize().unwrap();
        let rect_center = Vec3::new(0.0, 1.6, -1.2);
        let half_right = Vec3::new(0.6, 0.0, 0.0);
        let half_up = Vec3::new(0.0, 0.0, 0.5);
        let radiance = [120.0, 100.0, 80.0];
        let f0 = [0.91, 0.78, 0.42];
        let roughness = 0.3;

        let ltc = ltc_ggx(
            point,
            normal,
            view,
            rect_center,
            half_right,
            half_up,
            radiance,
            f0,
            roughness,
            false,
            &tables,
        );
        let reference = reference_ggx_rect_integral(
            point,
            normal,
            view,
            rect_center,
            half_right,
            half_up,
            radiance,
            f0,
            roughness,
        );
        for k in 0..3 {
            let rel = (ltc[k] - reference[k]).abs() / reference[k].max(1e-9);
            assert!(
                rel <= 0.03,
                "channel {k}: ltc={:.4} vs ref={:.4} (rel={:.2}% > 3%)",
                ltc[k],
                reference[k],
                rel * 100.0
            );
        }
    }

    /// Packing and unpacking a rectangle light's `up` vector into a single
    /// scalar angle round-trips accurately for arbitrary orthogonal frames.
    #[test]
    fn pack_and_unpack_rect_up_round_trips() {
        let pairs = [
            (Vec3::X, Vec3::Y),
            (Vec3::Z, Vec3::Y),
            (Vec3::Y, Vec3::X),
            (Vec3::new(0.6, 0.8, 0.0), Vec3::new(-0.8, 0.6, 0.0)),
            (Vec3::new(0.0, 0.6, 0.8), Vec3::new(1.0, 0.0, 0.0)),
        ];
        for (right, up) in pairs {
            let phi = pack_rect_up_angle(right, up);
            let got = unpack_rect_up(right, phi);
            assert!(
                (got - up.normalize().unwrap()).length() < 1e-9,
                "right={right:?} up={up:?} got={got:?}"
            );
        }
    }

    /// Horizon clipping trims partially submerged quads to `z ≥ 0` and rejects
    /// quads completely below the horizon.
    #[test]
    fn clip_quad_to_horizon_handles_above_straddling_and_below() {
        let below = [
            Vec3::new(-1.0, -1.0, -2.0),
            Vec3::new(-1.0, 1.0, -2.0),
            Vec3::new(1.0, 1.0, -2.0),
            Vec3::new(1.0, -1.0, -2.0),
        ];
        let (_, count_below) = clip_quad_to_horizon(below);
        assert_eq!(count_below, 0);

        let straddle = [
            Vec3::new(-1.0, 0.0, -1.0),
            Vec3::new(-1.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, -1.0),
        ];
        let (clipped, count) = clip_quad_to_horizon(straddle);
        assert_eq!(count, 4);
        assert!(clipped[..count].iter().all(|v| v.z >= -1e-12));
    }

    /// `pack_atlas` lays out `M⁻¹` on columns `0..size`, `amp` on `size..2*size`,
    /// and appends IES profile rows starting at row `size`.
    #[test]
    fn ltc_pack_atlas_packs_tables_and_ies_rows() {
        let tables = generate_ltc_tables(4);
        assert_eq!(tables.size, 4);
        let ies = vec![vec![0.5f32; 8], vec![1.25f32; 8]];
        let (w, h, texels) = tables.pack_atlas(&ies);
        assert_eq!((w, h), (8, 6));
        assert_eq!(texels.len(), (w * h * 4) as usize);
        let row4_idx = (4 * w as usize) * 4;
        assert!((texels[row4_idx] - 0.5).abs() < 1e-6);
        let row5_idx = (5 * w as usize) * 4;
        assert!((texels[row5_idx] - 1.25).abs() < 1e-6);
        let (hr, hu) = tube_ribbon_axes(Vec3::ZERO, Vec3::new(0.0, 2.0, 0.0), Vec3::X, 0.5, 0.05);
        assert!((hr.length() - 0.5).abs() < 1e-9);
        assert!((hu.length() - 0.05).abs() < 1e-9);
        assert!(hr.dot(hu).abs() < 1e-9);

        let quad = [
            Vec3::new(-0.5, -0.5, 1.0),
            Vec3::new(0.5, -0.5, 1.0),
            Vec3::new(0.5, 0.5, 1.0),
            Vec3::new(-0.5, 0.5, 1.0),
        ];
        let ff = polygon_form_factor(&quad, false);
        assert!((ff - 0.2395).abs() <= 1e-3, "form factor={ff:.6}");
    }

    /// Cached `LtcTables::default_tables()` matches a freshly generated
    /// `LTC_TABLE_SIZE × LTC_TABLE_SIZE` table bit for bit across repeat calls.
    #[test]
    fn default_tables_cache_matches_fresh_generation() {
        let fresh = LtcTables::generate(LTC_TABLE_SIZE);
        let cached_a = LtcTables::default_tables();
        let cached_b = LtcTables::default_tables();
        assert_eq!(cached_a, fresh);
        assert_eq!(cached_b, cached_a);
    }
}
