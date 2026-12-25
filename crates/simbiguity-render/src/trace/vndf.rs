//! GGX visible-normal (VNDF) importance sampling and layered lobe mixture
//! weights for [`crate::trace::bsdf`].
//!
//! Uses Heitz (2018), *Sampling the GGX Distribution of Visible Normals*
//! (JCGT), in both isotropic and anisotropic forms so the path tracer samples
//! brushed metals, clearcoats, and velvet sheen without fireflies.

use simbiguity_core::Rng;
use simbiguity_math::{float, Vec3};

use crate::brdf::{ggx_d, ggx_d_aniso, schlick_f, smith_lambda, DIELECTRIC_F0, PI};
use crate::pathtrace::basis;

/// Smith's monodirectional masking function `G₁(v) = 1 / (1 + Λ(v))` for GGX.
pub fn smith_g1(n_dot_v: f64, a: f64) -> f64 {
    if n_dot_v <= 0.0 {
        return 0.0;
    }
    1.0 / (1.0 + smith_lambda(n_dot_v, a))
}

/// Anisotropic Smith monodirectional masking function `G₁(v)` for GGX with
/// widths `(at, ab)` in tangent frame `(t, b, n)` (Heitz 2014).
pub fn smith_g1_aniso(v: Vec3, n: Vec3, t: Vec3, b: Vec3, at: f64, ab: f64) -> f64 {
    let nv = n.dot(v);
    if nv <= 0.0 {
        return 0.0;
    }
    let tv = at * t.dot(v);
    let bv = ab * b.dot(v);
    let a2_tan2 = (tv * tv + bv * bv) / (nv * nv);
    let lam = 0.5 * (-1.0 + float::sqrt(1.0 + a2_tan2));
    1.0 / (1.0 + lam)
}

/// Samples a microfacet normal `h` in world space from the GGX distribution of
/// visible normals (Heitz 2018, *Sampling the GGX Distribution of Visible
/// Normals*, JCGT).
///
/// `n` is the unit surface normal, `v` is the unit view direction (`n·v > 0`),
/// `a` is the GGX width `α`, and `(u1, u2)` are uniform random numbers in `[0, 1)`.
pub fn sample_ggx_vndf(n: Vec3, v: Vec3, a: f64, u1: f64, u2: f64) -> Vec3 {
    let (t, b) = basis(n);
    sample_ggx_vndf_aniso(n, t, b, v, a, a, u1, u2)
}

/// Anisotropic Heitz (2018) GGX VNDF half-vector sampler with separate widths
/// `at` along tangent `t` and `ab` along bitangent `b`. Reduces identically to
/// [`sample_ggx_vndf`] when `at == ab`.
#[allow(clippy::too_many_arguments)]
pub fn sample_ggx_vndf_aniso(
    n: Vec3,
    t: Vec3,
    b: Vec3,
    v: Vec3,
    at: f64,
    ab: f64,
    u1: f64,
    u2: f64,
) -> Vec3 {
    let ve = Vec3::new(v.dot(t), v.dot(b), v.dot(n));
    if ve.z <= 0.0 {
        return n;
    }
    // Stretch the view vector into the hemisphere configuration.
    let vh = Vec3::new(at * ve.x, ab * ve.y, ve.z)
        .normalize()
        .unwrap_or(Vec3::Z);
    // Orthonormal basis around the stretched view direction.
    let lensq = vh.x * vh.x + vh.y * vh.y;
    let t1 = if lensq > 0.0 {
        let inv = 1.0 / float::sqrt(lensq);
        Vec3::new(-vh.y * inv, vh.x * inv, 0.0)
    } else {
        Vec3::X
    };
    let t2 = vh.cross(t1);
    // Parameterise the projected area on the unit disc.
    let r = float::sqrt(u1.clamp(0.0, 1.0 - 1e-12));
    let (s_phi, c_phi) = float::sin_cos(2.0 * PI * u2);
    let p1 = r * c_phi;
    let mut p2 = r * s_phi;
    let s = 0.5 * (1.0 + vh.z);
    p2 = (1.0 - s) * float::sqrt((1.0 - p1 * p1).max(0.0)) + s * p2;
    // Reproject onto the hemisphere and unstretch back to the GGX ellipsoid.
    let pz = float::sqrt((1.0 - p1 * p1 - p2 * p2).max(0.0));
    let nh = t1 * p1 + t2 * p2 + vh * pz;
    let ne = Vec3::new(at * nh.x, ab * nh.y, nh.z.max(0.0))
        .normalize()
        .unwrap_or(Vec3::Z);
    (t * ne.x + b * ne.y + n * ne.z).normalize().unwrap_or(n)
}

/// Solid-angle PDF `p(l)` of reflecting `v` across a microfacet normal drawn
/// from [`sample_ggx_vndf`]: `G₁(v) · D(h) / (4 · n·v)`.
pub fn ggx_vndf_pdf(n: Vec3, v: Vec3, l: Vec3, a: f64) -> f64 {
    let n_dot_v = n.dot(v);
    let n_dot_l = n.dot(l);
    if n_dot_v <= 0.0 || n_dot_l <= 0.0 {
        return 0.0;
    }
    let Some(h) = (v + l).normalize() else {
        return 0.0;
    };
    let n_dot_h = n.dot(h).clamp(0.0, 1.0);
    smith_g1(n_dot_v, a) * ggx_d(n_dot_h, a) / (4.0 * n_dot_v)
}

/// Solid-angle PDF `p(l)` of reflecting `v` across a microfacet normal drawn
/// from [`sample_ggx_vndf_aniso`]: `G₁_aniso(v) · D_aniso(h) / (4 · n·v)`.
#[allow(clippy::too_many_arguments)]
pub fn ggx_vndf_aniso_pdf(n: Vec3, t: Vec3, b: Vec3, v: Vec3, l: Vec3, at: f64, ab: f64) -> f64 {
    let n_dot_v = n.dot(v);
    let n_dot_l = n.dot(l);
    if n_dot_v <= 0.0 || n_dot_l <= 0.0 {
        return 0.0;
    }
    let Some(h) = (v + l).normalize() else {
        return 0.0;
    };
    let n_dot_h = n.dot(h).clamp(0.0, 1.0);
    let d = ggx_d_aniso(n_dot_h, t.dot(h), b.dot(h), at, ab);
    smith_g1_aniso(v, n, t, b, at, ab) * d / (4.0 * n_dot_v)
}

/// Uniformly samples a direction on the upper hemisphere around `n` (`pdf = 1 / 2π`),
/// giving good coverage at grazing angles where Charlie sheen peaks.
pub(crate) fn uniform_hemisphere(n: Vec3, rng: &mut Rng) -> Vec3 {
    let u1 = rng.next_f64();
    let u2 = rng.next_f64();
    let sin_t = float::sqrt((1.0 - u1 * u1).max(0.0));
    let (s_phi, c_phi) = float::sin_cos(2.0 * PI * u2);
    let (t, b) = basis(n);
    (t * (sin_t * c_phi) + b * (sin_t * s_phi) + n * u1)
        .normalize()
        .unwrap_or(n)
}

/// Probability of selecting the specular lobe in [`crate::trace::Bsdf::Ggx`]
/// mixture sampling. Depends only on the material and `n·v` so the mixture PDF
/// stays exact.
pub(crate) fn specular_choice_prob(color: [f64; 3], metallic: f64, n_dot_v: f64) -> f64 {
    let m = metallic.clamp(0.0, 1.0);
    if m >= 1.0 {
        return 1.0;
    }
    let f0 = [
        DIELECTRIC_F0 * (1.0 - m) + color[0] * m,
        DIELECTRIC_F0 * (1.0 - m) + color[1] * m,
        DIELECTRIC_F0 * (1.0 - m) + color[2] * m,
    ];
    let fv = schlick_f(f0, n_dot_v.clamp(0.0, 1.0));
    let w_spec = (fv[0] + fv[1] + fv[2]) / 3.0;
    let w_diff = ((1.0 - fv[0]) * color[0] + (1.0 - fv[1]) * color[1] + (1.0 - fv[2]) * color[2])
        * (1.0 - m)
        / 3.0;
    let total = w_spec + w_diff;
    if total <= 0.0 {
        0.5
    } else {
        (w_spec / total).clamp(0.08, 0.92)
    }
}

/// Lobe mixture probabilities `(p_coat, p_sheen, p_spec, p_diff)` summing to 1,
/// depending only on material parameters and `n·v`.
pub(crate) fn layered_probs(
    color: [f64; 3],
    metallic: f64,
    clearcoat: f64,
    sheen_color: [f64; 3],
    n_dot_v: f64,
) -> (f64, f64, f64, f64) {
    let c = clearcoat.clamp(0.0, 1.0);
    let p_coat = if c > 0.0 {
        (schlick_f([DIELECTRIC_F0; 3], n_dot_v.clamp(0.0, 1.0))[0] * c).clamp(0.15, 0.85)
    } else {
        0.0
    };
    let rem = 1.0 - p_coat;
    let sheen_max = sheen_color[0].max(sheen_color[1]).max(sheen_color[2]);
    let p_sheen = if sheen_max > 0.0 {
        rem * (0.25 * sheen_max).clamp(0.1, 0.35)
    } else {
        0.0
    };
    let base_rem = (rem - p_sheen).max(0.0);
    let p_s = specular_choice_prob(color, metallic, n_dot_v);
    (p_coat, p_sheen, base_rem * p_s, base_rem * (1.0 - p_s))
}
