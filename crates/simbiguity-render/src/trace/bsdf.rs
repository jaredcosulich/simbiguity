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

use crate::brdf::{
    alpha, fresnel_dielectric_exact, ggx_d, ggx_transmission, lambert, refract, schlick_f,
    smith_lambda, visibility, DIELECTRIC_F0, PI,
};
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
/// Each variant implements [`Bsdf::eval`], [`Bsdf::pdf`], and [`Bsdf::sample`].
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
    /// Physically based smooth or rough dielectric (glass, water, crystal,
    /// diamond) with exact Fresnel reflection/refraction, total internal
    /// reflection, Beer–Lambert volumetric absorption, and Cauchy dispersion.
    Dielectric {
        /// Index of refraction at 589.3 nm (`n ≥ 1`).
        ior: f64,
        /// Perceptual surface roughness (`0` = smooth glass, `0.5` = frosted).
        roughness: f64,
        /// Volumetric Beer–Lambert absorption coefficients `σ_a` (`m⁻¹`).
        sigma_a: [f64; 3],
        /// Cauchy dispersion coefficient `B` (`µm²`; `0` = non-dispersive).
        dispersion: f64,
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

/// Reflects unit direction `v` across unit normal `h` (`2 (v·h) h − v`).
fn reflect_dir(v: Vec3, h: Vec3) -> Option<Vec3> {
    (h * (2.0 * v.dot(h)) - v).normalize()
}

/// Roughness threshold below which a dielectric interface is treated as
/// optically smooth (exact delta Snell refraction / mirror reflection).
const SMOOTH_DIELECTRIC: f64 = 0.025;

/// Maximum internal bounces inside a rough dielectric microsurface (Heitz
/// et al. 2016 stochastic multiple-scattering microfacet random walk) so
/// rough glass conserves energy in a white furnace.
const MICROFACET_MAX_BOUNCES: usize = 16;

/// Importance-samples a scattering direction from a smooth or rough dielectric
/// interface with incident medium `eta_i` and transmitted medium `eta_t`.
///
/// Returns `(dir, transmitted)`: `transmitted == true` means `dir` crosses
/// into the opposite hemisphere (`n·dir < 0`), `false` means reflection or
/// total internal reflection on the incident side (`n·dir > 0`). Energy
/// throughput of the sampled ray is `1.0` (exact Fresnel choice + Heitz 2016
/// stochastic microfacet multiple scattering).
pub fn sample_dielectric(
    n: Vec3,
    v: Vec3,
    eta_i: f64,
    eta_t: f64,
    roughness: f64,
    rng: &mut Rng,
) -> Option<(Vec3, bool)> {
    let n_dot_v = n.dot(v);
    if n_dot_v <= 0.0 || eta_i <= 0.0 || eta_t <= 0.0 {
        return None;
    }
    let r = roughness.clamp(0.0, 1.0);
    if r <= SMOOTH_DIELECTRIC {
        let f = fresnel_dielectric_exact(n_dot_v, eta_i, eta_t);
        if rng.next_f64() < f {
            let l = reflect_dir(v, n)?;
            return Some((l, false));
        }
        return match refract(v, n, eta_i / eta_t) {
            Some(t) => Some((t, true)),
            None => Some((reflect_dir(v, n)?, false)),
        };
    }

    let a = (r * r).max(1e-6);
    let mut wi = v;
    let mut side = 1.0f64;
    for _ in 0..MICROFACET_MAX_BOUNCES {
        let nn = if side > 0.0 { n } else { -n };
        let (cur_ei, cur_et) = if side > 0.0 {
            (eta_i, eta_t)
        } else {
            (eta_t, eta_i)
        };
        if nn.dot(wi) <= 0.0 {
            wi = nn;
        }
        let u1 = rng.next_f64();
        let u2 = rng.next_f64();
        let h = sample_ggx_vndf(nn, wi, a, u1, u2);
        let vh = wi.dot(h);
        if vh <= 0.0 {
            wi = nn;
            continue;
        }
        let f = fresnel_dielectric_exact(vh, cur_ei, cur_et);
        if rng.next_f64() < f {
            let Some(l) = reflect_dir(wi, h) else {
                wi = nn;
                continue;
            };
            let nl = nn.dot(l);
            if nl > 0.0 && rng.next_f64() < smith_g1(nl, a) {
                return Some((l, side < 0.0));
            }
            wi = -l;
        } else {
            match refract(wi, h, cur_ei / cur_et) {
                Some(l) => {
                    side = -side;
                    let nn2 = if side > 0.0 { n } else { -n };
                    let nl = nn2.dot(l);
                    if nl > 0.0 && rng.next_f64() < smith_g1(nl, a) {
                        return Some((l, side < 0.0));
                    }
                    wi = -l;
                }
                None => {
                    let Some(l) = reflect_dir(wi, h) else {
                        wi = nn;
                        continue;
                    };
                    let nl = nn.dot(l);
                    if nl > 0.0 && rng.next_f64() < smith_g1(nl, a) {
                        return Some((l, side < 0.0));
                    }
                    wi = -l;
                }
            }
        }
    }
    // Fallback if a grazing microfacet walk did not escape within the bounce cap.
    let nn = if side > 0.0 { n } else { -n };
    Some((nn, side < 0.0))
}

impl Bsdf {
    /// Converts a scene [`Material`] into its path-tracer [`Bsdf`].
    pub fn from_material(material: &Material) -> Bsdf {
        let color = material.color.map(|c| f64::from(c).clamp(0.0, 1.0));
        match material.shading {
            Shading::Pbr if material.is_transmissive() => Bsdf::Dielectric {
                ior: f64::from(material.ior).max(1.0),
                roughness: f64::from(material.roughness).clamp(0.0, 1.0),
                sigma_a: material.sigma_a(),
                dispersion: f64::from(material.dispersion).max(0.0),
            },
            Shading::Pbr => Bsdf::Ggx {
                color,
                roughness: f64::from(material.roughness).clamp(0.0, 1.0),
                metallic: f64::from(material.metallic).clamp(0.0, 1.0),
            },
            Shading::Lit => Bsdf::Lambert { albedo: color },
            Shading::Unlit | Shading::Glow => Bsdf::Lambert { albedo: [0.0; 3] },
        }
    }

    /// Evaluates the BSDF `f(l, v)` per linear RGB channel.
    ///
    /// For opaque variants, returns zero if either `v` or `l` lies behind the
    /// surface normal `n`. For [`Bsdf::Dielectric`], evaluates rough GGX
    /// reflection for `n·l > 0` and Walter et al. (2007) rough transmission
    /// [`ggx_transmission`] for `n·l < 0` (entering from air into `ior`).
    pub fn eval(&self, n: Vec3, v: Vec3, l: Vec3) -> [f64; 3] {
        let n_dot_v = n.dot(v);
        let n_dot_l = n.dot(l);
        if n_dot_v <= 0.0 {
            return [0.0; 3];
        }
        match *self {
            Bsdf::Lambert { albedo } => {
                if n_dot_l <= 0.0 {
                    return [0.0; 3];
                }
                albedo.map(lambert)
            }
            Bsdf::Ggx {
                color,
                roughness,
                metallic,
            } => {
                if n_dot_l <= 0.0 {
                    return [0.0; 3];
                }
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
            Bsdf::Dielectric { ior, roughness, .. } => {
                let r = roughness.clamp(0.0, 1.0);
                if r <= SMOOTH_DIELECTRIC {
                    return [0.0; 3];
                }
                let a = (r * r).max(1e-6);
                if n_dot_l > 0.0 {
                    let Some(h) = (v + l).normalize() else {
                        return [0.0; 3];
                    };
                    let n_dot_h = n.dot(h).clamp(0.0, 1.0);
                    let v_dot_h = v.dot(h).clamp(0.0, 1.0);
                    let f = fresnel_dielectric_exact(v_dot_h, 1.0, ior);
                    let val = ggx_d(n_dot_h, a) * visibility(n_dot_v, n_dot_l, a) * f;
                    [val; 3]
                } else if n_dot_l < 0.0 {
                    [ggx_transmission(n, v, l, 1.0, ior, a); 3]
                } else {
                    [0.0; 3]
                }
            }
        }
    }

    /// Solid-angle probability density `p(l)` of [`Bsdf::sample`] choosing
    /// direction `l` given shading normal `n` and view direction `v`.
    pub fn pdf(&self, n: Vec3, v: Vec3, l: Vec3) -> f64 {
        let n_dot_v = n.dot(v);
        let n_dot_l = n.dot(l);
        if n_dot_v <= 0.0 {
            return 0.0;
        }
        match *self {
            Bsdf::Lambert { .. } => {
                if n_dot_l <= 0.0 {
                    0.0
                } else {
                    n_dot_l / PI
                }
            }
            Bsdf::Ggx {
                color,
                roughness,
                metallic,
            } => {
                if n_dot_l <= 0.0 {
                    return 0.0;
                }
                let a = alpha(roughness);
                let p_s = specular_choice_prob(color, metallic, n_dot_v);
                let spec_pdf = ggx_vndf_pdf(n, v, l, a);
                if p_s >= 1.0 {
                    spec_pdf
                } else {
                    p_s * spec_pdf + (1.0 - p_s) * (n_dot_l / PI)
                }
            }
            Bsdf::Dielectric { ior, roughness, .. } => {
                let r = roughness.clamp(0.0, 1.0);
                if r <= SMOOTH_DIELECTRIC {
                    return 0.0;
                }
                let a = (r * r).max(1e-6);
                if n_dot_l > 0.0 {
                    let Some(h) = (v + l).normalize() else {
                        return 0.0;
                    };
                    let f = fresnel_dielectric_exact(v.dot(h), 1.0, ior);
                    f * ggx_vndf_pdf(n, v, l, a)
                } else if n_dot_l < 0.0 {
                    let Some(mut h) = (v + l * ior).normalize() else {
                        return 0.0;
                    };
                    if n.dot(h) < 0.0 {
                        h = -h;
                    }
                    let vh = v.dot(h);
                    let lh = l.dot(h);
                    if vh * lh >= 0.0 {
                        return 0.0;
                    }
                    let denom = vh + ior * lh;
                    let denom2 = denom * denom;
                    if denom2 <= 1e-24 {
                        return 0.0;
                    }
                    let f = fresnel_dielectric_exact(vh, 1.0, ior);
                    let p_h =
                        smith_g1(n_dot_v, a) * float::abs(vh) * ggx_d(n.dot(h).clamp(0.0, 1.0), a)
                            / n_dot_v;
                    let jacobian = ior * ior * float::abs(lh) / denom2;
                    (1.0 - f) * p_h * jacobian
                } else {
                    0.0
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
        if let Bsdf::Dielectric { ior, roughness, .. } = *self {
            let (dir, _) = sample_dielectric(n, v, 1.0, ior, roughness, rng)?;
            let cos_l = float::abs(n.dot(dir)).max(1e-6);
            return Some(BsdfSample {
                dir,
                f: [1.0 / cos_l; 3],
                pdf: 1.0,
            });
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
            Bsdf::Dielectric { .. } => return None,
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
