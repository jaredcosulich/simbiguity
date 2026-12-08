//! Pluggable surface scattering lobes (`Bsdf`) for the reference path tracer.
//!
//! A trait-free enum keeps the path tracer `no_std`, deterministic, and
//! exhaustively testable. Each later material plan adds its own variant.
//! Specular microfacets use Heitz (2018), *Sampling the GGX Distribution of
//! Visible Normals* (VNDF), paired with [`crate::brdf`] so the path tracer
//! evaluates the exact same Cook-Torrance + Lambert reflectance as the live
//! renderer.

use simbiguity_core::Rng;
use simbiguity_math::{float, Vec3};

use crate::brdf::{alpha, ggx_d, lambert, schlick_f, smith_lambda, visibility, DIELECTRIC_F0, PI};
use crate::pathtrace::{basis, cosine_direction};
use crate::scene::{Material, Shading};

/// One importance-sampled scattering direction returned by [`Bsdf::sample`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BsdfSample {
    /// Sampled unit direction toward the incoming light (`l`).
    pub dir: Vec3,
    /// BSDF value `f(l, v)` per linear RGB channel.
    pub f: [f64; 3],
    /// Probability density `p(l)` per steradian with respect to solid angle.
    pub pdf: f64,
}

/// Surface scattering model for the reference path tracer.
///
/// Each variant implements [`Bsdf::eval`], [`Bsdf::pdf`], and [`Bsdf::sample`]
/// over the upper hemisphere around the shading normal `n`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Bsdf {
    /// Matte Lambertian surface: `f = albedo / π`.
    Lambert {
        /// Linear RGB diffuse reflectance (`0..=1`).
        albedo: [f64; 3],
    },
    /// Physically based Cook-Torrance GGX specular + Lambert diffuse surface
    /// matching [`crate::brdf::brdf`].
    Ggx {
        /// Linear RGB base colour (`0..=1`).
        color: [f64; 3],
        /// Perceptual roughness (`0..=1`), mapped to `α = max(r, MIN_ROUGHNESS)²`.
        roughness: f64,
        /// Metalness (`0..=1`): `0` is dielectric (`F₀ = 0.04`), `1` is metal.
        metallic: f64,
    },
}

/// Smith's monodirectional masking function `G₁(v) = 1 / (1 + Λ(v))` for GGX.
pub fn smith_g1(n_dot_v: f64, a: f64) -> f64 {
    if n_dot_v <= 0.0 {
        return 0.0;
    }
    1.0 / (1.0 + smith_lambda(n_dot_v, a))
}

/// Samples a microfacet normal `h` in world space from the GGX distribution of
/// visible normals (Heitz 2018, *Sampling the GGX Distribution of Visible
/// Normals*, JCGT).
///
/// `n` is the unit surface normal, `v` is the unit view direction (`n·v > 0`),
/// `a` is the GGX width `α`, and `(u1, u2)` are uniform random numbers in `[0, 1)`.
pub fn sample_ggx_vndf(n: Vec3, v: Vec3, a: f64, u1: f64, u2: f64) -> Vec3 {
    let (t, b) = basis(n);
    let ve = Vec3::new(v.dot(t), v.dot(b), v.dot(n));
    if ve.z <= 0.0 {
        return n;
    }
    // Stretch the view vector into the hemisphere configuration.
    let vh = Vec3::new(a * ve.x, a * ve.y, ve.z)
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
    let ne = Vec3::new(a * nh.x, a * nh.y, nh.z.max(0.0))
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

/// Probability of selecting the specular lobe in [`Bsdf::Ggx`] mixture sampling.
/// Depends only on the material and `n·v` so the mixture PDF stays exact.
fn specular_choice_prob(color: [f64; 3], metallic: f64, n_dot_v: f64) -> f64 {
    let m = metallic.clamp(0.0, 1.0);
    if m >= 1.0 {
        return 1.0;
    }
    let f0 = color.map(|c| DIELECTRIC_F0 * (1.0 - m) + c * m);
    let fv = schlick_f(f0, n_dot_v.clamp(0.0, 1.0));
    let w_spec = (fv[0] + fv[1] + fv[2]) / 3.0;
    let w_diff = ((1.0 - fv[0]) * color[0] + (1.0 - fv[1]) * color[1] + (1.0 - fv[2]) * color[2])
        * (1.0 - m)
        / 3.0;
    let total = w_spec + w_diff;
    if total <= 0.0 {
        0.5
    } else {
        (w_spec / total).clamp(0.35, 0.9)
    }
}

impl Bsdf {
    /// Converts a scene [`Material`] into its path-tracer [`Bsdf`].
    pub fn from_material(material: &Material) -> Bsdf {
        let color = material.color.map(|c| f64::from(c).clamp(0.0, 1.0));
        match material.shading {
            Shading::Pbr => Bsdf::Ggx {
                color,
                roughness: f64::from(material.roughness).clamp(0.0, 1.0),
                metallic: f64::from(material.metallic).clamp(0.0, 1.0),
            },
            Shading::Lit => Bsdf::Lambert { albedo: color },
            Shading::Unlit | Shading::Glow => Bsdf::Lambert { albedo: [0.0; 3] },
        }
    }

    /// Evaluates the BSDF `f(l, v)` per linear RGB channel. Returns zero if
    /// either `v` or `l` lies behind the surface normal `n`.
    pub fn eval(&self, n: Vec3, v: Vec3, l: Vec3) -> [f64; 3] {
        let n_dot_v = n.dot(v);
        let n_dot_l = n.dot(l);
        if n_dot_v <= 0.0 || n_dot_l <= 0.0 {
            return [0.0; 3];
        }
        match *self {
            Bsdf::Lambert { albedo } => albedo.map(lambert),
            Bsdf::Ggx {
                color,
                roughness,
                metallic,
            } => {
                let Some(h) = (v + l).normalize() else {
                    return [0.0; 3];
                };
                let n_dot_h = n.dot(h).clamp(0.0, 1.0);
                let v_dot_h = v.dot(h).clamp(0.0, 1.0);
                let a = alpha(roughness);
                let m = metallic.clamp(0.0, 1.0);
                let f0 = color.map(|c| DIELECTRIC_F0 * (1.0 - m) + c * m);
                let f = schlick_f(f0, v_dot_h);
                let dv = ggx_d(n_dot_h, a) * visibility(n_dot_v, n_dot_l, a);
                let mut out = [0.0; 3];
                for k in 0..3 {
                    let diff = lambert(color[k] * (1.0 - m));
                    out[k] = (1.0 - f[k]) * diff + dv * f[k];
                }
                out
            }
        }
    }

    /// Solid-angle probability density `p(l)` of [`Bsdf::sample`] choosing
    /// direction `l` given shading normal `n` and view direction `v`.
    pub fn pdf(&self, n: Vec3, v: Vec3, l: Vec3) -> f64 {
        let n_dot_v = n.dot(v);
        let n_dot_l = n.dot(l);
        if n_dot_v <= 0.0 || n_dot_l <= 0.0 {
            return 0.0;
        }
        match *self {
            Bsdf::Lambert { .. } => n_dot_l / PI,
            Bsdf::Ggx {
                color,
                roughness,
                metallic,
            } => {
                let a = alpha(roughness);
                let p_s = specular_choice_prob(color, metallic, n_dot_v);
                let spec_pdf = ggx_vndf_pdf(n, v, l, a);
                if p_s >= 1.0 {
                    spec_pdf
                } else {
                    p_s * spec_pdf + (1.0 - p_s) * (n_dot_l / PI)
                }
            }
        }
    }

    /// Importance-samples a scattering direction `l` from `n` and `v`.
    ///
    /// Returns `None` when the sampled microfacet reflection points below the
    /// geometric horizon (`n·l ≤ 0`); treating such samples as zero preserves
    /// exact unbiasedness with [`Bsdf::pdf`].
    pub fn sample(&self, n: Vec3, v: Vec3, rng: &mut Rng) -> Option<BsdfSample> {
        let n_dot_v = n.dot(v);
        if n_dot_v <= 0.0 {
            return None;
        }
        let dir = match *self {
            Bsdf::Lambert { .. } => cosine_direction(n, rng),
            Bsdf::Ggx {
                color,
                roughness,
                metallic,
            } => {
                let a = alpha(roughness);
                let p_s = specular_choice_prob(color, metallic, n_dot_v);
                let choose_spec = p_s >= 1.0 || rng.next_f64() < p_s;
                if choose_spec {
                    let u1 = rng.next_f64();
                    let u2 = rng.next_f64();
                    let h = sample_ggx_vndf(n, v, a, u1, u2);
                    let vh = v.dot(h);
                    if vh <= 0.0 {
                        return None;
                    }
                    let l = (h * (2.0 * vh) - v).normalize()?;
                    if n.dot(l) <= 0.0 {
                        return None;
                    }
                    l
                } else {
                    cosine_direction(n, rng)
                }
            }
        };
        let pdf = self.pdf(n, v, dir);
        if pdf <= 0.0 || !pdf.is_finite() {
            return None;
        }
        Some(BsdfSample {
            dir,
            f: self.eval(n, v, dir),
            pdf,
        })
    }
}
