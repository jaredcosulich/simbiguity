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
    alpha, aniso_alphas, brdf_in_frame, fresnel_dielectric_exact, ggx_d, ggx_transmission, lambert,
    refract, rotate_tangent, visibility, PI,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::brdf::{schlick_f, DIELECTRIC_F0};
use crate::pathtrace::{basis, cosine_direction, cosine_direction_uv};
use crate::scene::{Material, Shading, Texture};
pub use crate::trace::vndf::{
    ggx_vndf_aniso_pdf, ggx_vndf_pdf, sample_ggx_vndf, sample_ggx_vndf_aniso, smith_g1,
    smith_g1_aniso,
};
use crate::trace::vndf::{layered_probs, uniform_hemisphere};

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
/// (and frame-aware variants [`Bsdf::eval_in_frame`], [`Bsdf::pdf_in_frame`],
/// and [`Bsdf::sample_in_frame`] for tangent-aligned anisotropy and LUT lookup).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Bsdf {
    /// Matte Lambertian surface: `f = albedo / π`.
    Lambert {
        /// Linear RGB diffuse reflectance (`0..=1`).
        albedo: [f64; 3],
    },
    /// Physically based single-scattering Cook-Torrance GGX specular + Lambert
    /// diffuse surface matching [`crate::brdf::brdf`].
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
    /// Dielectric GGX clearcoat (IOR 1.5, `F₀ = 0.04`, Filament §4.9) layered
    /// over a base Cook-Torrance GGX + Lambert surface.
    Clearcoat {
        /// Base layer linear RGB colour (`0..=1`).
        color: [f64; 3],
        /// Base layer perceptual roughness (`0..=1`).
        roughness: f64,
        /// Base layer metalness (`0..=1`).
        metallic: f64,
        /// Clearcoat strength (`0..=1`).
        clearcoat: f64,
        /// Clearcoat perceptual roughness (`0..=1`).
        clearcoat_roughness: f64,
        /// Enables Kulla–Conty multiple-scattering energy compensation on the base.
        multiscatter: bool,
    },
    /// Charlie + Neubelt microfibre sheen (Estevez & Kulla 2017) layered over
    /// a base PBR surface for velvet, wool and woven fabrics.
    Sheen {
        /// Base layer linear RGB colour (`0..=1`).
        color: [f64; 3],
        /// Base layer perceptual roughness (`0..=1`).
        roughness: f64,
        /// Base layer metalness (`0..=1`).
        metallic: f64,
        /// Linear RGB sheen tint (`0..=1` per channel).
        sheen_color: [f64; 3],
        /// Sheen perceptual roughness (`0..=1`).
        sheen_roughness: f64,
    },
    /// Anisotropic Cook-Torrance GGX specular (Burley 2012; Heitz 2018 VNDF)
    /// and Lambert diffuse, with optional Kulla–Conty multiple-scattering
    /// energy compensation (`anisotropy = 0` reduces to isotropic GGX).
    AnisoGgx {
        /// Linear RGB base colour (`0..=1`).
        color: [f64; 3],
        /// Perceptual roughness (`0..=1`).
        roughness: f64,
        /// Metalness (`0..=1`).
        metallic: f64,
        /// Anisotropy strength (`-1..=1`).
        anisotropy: f64,
        /// Rotation of the anisotropy direction in the tangent plane, radians.
        anisotropy_rotation: f64,
        /// Enables Kulla–Conty multiple-scattering energy compensation.
        multiscatter: bool,
    },
    /// Full layered PBR surface combining clearcoat, sheen, anisotropy and
    /// multiple-scattering energy compensation simultaneously.
    Layered {
        /// Base linear RGB colour (`0..=1`).
        color: [f64; 3],
        /// Base perceptual roughness (`0..=1`).
        roughness: f64,
        /// Base metalness (`0..=1`).
        metallic: f64,
        /// Clearcoat strength (`0..=1`).
        clearcoat: f64,
        /// Clearcoat perceptual roughness (`0..=1`).
        clearcoat_roughness: f64,
        /// Linear RGB sheen tint (`0..=1`).
        sheen_color: [f64; 3],
        /// Sheen perceptual roughness (`0..=1`).
        sheen_roughness: f64,
        /// Anisotropy strength (`-1..=1`).
        anisotropy: f64,
        /// Rotation of the anisotropy direction in the tangent plane, radians.
        anisotropy_rotation: f64,
        /// Enables Kulla–Conty multiple-scattering energy compensation.
        multiscatter: bool,
    },
    /// Physically based surface whose Fresnel term is evaluated directly from
    /// measured spectral optical constants (`n + i·k`) and/or an Airy thin film
    /// across all 81 visible wavelengths (`380–780 nm`).
    Spectral {
        /// Base linear RGB colour (`0..=1`, used for importance-sampling weight
        /// and dielectric diffuse fallback).
        color: [f64; 3],
        /// Perceptual roughness (`0..=1`).
        roughness: f64,
        /// Metalness (`0..=1`).
        metallic: f64,
        /// Optional key into `simbiguity_colour::metals::METALS` (`"gold"`,
        /// `"copper"`, `"iron"`, `"brass"`, …).
        optical_metal: Option<&'static str>,
        /// Thin-film thickness in nanometres (`0` = bare substrate).
        film_thickness_nm: f64,
        /// Thin-film refractive index (`n_film ≥ 1`).
        film_ior: f64,
        /// Substrate dielectric refractive index when `optical_metal` is `None`.
        substrate_ior: f64,
        /// Enables Kulla–Conty multiple-scattering energy compensation.
        multiscatter: bool,
    },
    /// Volumetric subsurface scattering (marble, wax, skin, milk, jade, soap)
    /// simulated by an unbiased free-flight random walk inside closed meshes
    /// with the Henyey–Greenstein phase function (Chiang, Kutz & Burley 2016).
    Subsurface {
        /// Scattering coefficient `σ_s` per linear RGB channel (`m⁻¹`).
        sigma_s: [f64; 3],
        /// Absorption coefficient `σ_a` per linear RGB channel (`m⁻¹`).
        sigma_a: [f64; 3],
        /// Henyey–Greenstein phase asymmetry `g ∈ (-1, 1)`.
        g: f64,
        /// Boundary index of refraction (`1.0` = index-matched, `> 1.0` =
        /// dielectric Fresnel reflection + refraction).
        ior: f64,
        /// Surface perceptual roughness (`0..=1`) for the boundary specular lobe.
        roughness: f64,
    },
}

/// Reflects unit direction `v` across unit normal `h` (`2 (v·h) h − v`).
fn reflect_dir(v: Vec3, h: Vec3) -> Option<Vec3> {
    (h * (2.0 * v.dot(h)) - v).normalize()
}

#[inline(never)]
pub(crate) fn dielectric_refl(
    n: Vec3,
    v: Vec3,
    l: Vec3,
    n_dot_v: f64,
    n_dot_l: f64,
    ior: f64,
    a: f64,
) -> f64 {
    let Some(h) = (v + l).normalize() else {
        return 0.0;
    };
    let n_dot_h = n.dot(h).clamp(0.0, 1.0);
    let v_dot_h = v.dot(h).clamp(0.0, 1.0);
    let f = fresnel_dielectric_exact(v_dot_h, 1.0, ior);
    ggx_d(n_dot_h, a) * visibility(n_dot_v, n_dot_l, a) * f
}

#[inline(never)]
fn dielectric_refl_pdf(n: Vec3, v: Vec3, l: Vec3, ior: f64, a: f64) -> f64 {
    let Some(h) = (v + l).normalize() else {
        return 0.0;
    };
    let f = fresnel_dielectric_exact(v.dot(h), 1.0, ior);
    f * ggx_vndf_pdf(n, v, l, a)
}

#[inline(never)]
fn material_probs(m: &Material, n_dot_v: f64) -> (f64, f64, f64, f64) {
    layered_probs(
        m.color.map(f64::from),
        f64::from(m.metallic),
        f64::from(m.clearcoat),
        m.sheen_color.map(f64::from),
        n_dot_v,
    )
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

#[inline(never)]
fn unit_f32(x: f32) -> f64 {
    simbiguity_math::float::clamp_f64(f64::from(x), 0.0, 1.0)
}

impl Bsdf {
    /// Converts a scene [`Material`] into its path-tracer [`Bsdf`].
    pub fn from_material(material: &Material) -> Bsdf {
        let color = [
            unit_f32(material.color[0]),
            unit_f32(material.color[1]),
            unit_f32(material.color[2]),
        ];
        match material.shading {
            #[cfg(feature = "transmission")]
            Shading::Pbr if material.is_transmissive() => Bsdf::Dielectric {
                ior: f64::from(material.ior).max(1.0),
                roughness: unit_f32(material.roughness),
                sigma_a: material.sigma_a(),
                dispersion: f64::from(material.dispersion).max(0.0),
            },
            #[cfg(feature = "sss")]
            Shading::Pbr if material.has_subsurface() => {
                let sss = &material.subsurface;
                let scale = f64::from(sss.scale).max(0.0);
                let mfp = [
                    f64::from(sss.mfp[0]).max(0.0) * scale,
                    f64::from(sss.mfp[1]).max(0.0) * scale,
                    f64::from(sss.mfp[2]).max(0.0) * scale,
                ];
                let mut alpha = [0.0; 3];
                for c in 0..3 {
                    alpha[c] = if sss.single_scatter_albedo[c] > 0.0 {
                        unit_f32(sss.single_scatter_albedo[c])
                    } else {
                        crate::subsurface::single_scatter_from_albedo(color[c])
                    };
                }
                let g = simbiguity_math::float::clamp_f64(f64::from(sss.g), -0.999, 0.999);
                let (sigma_s, sigma_a) =
                    crate::subsurface::coefficients_from_mfp_albedo(mfp, alpha, g);
                Bsdf::Subsurface {
                    sigma_s,
                    sigma_a,
                    g,
                    ior: f64::from(material.ior).max(1.0),
                    roughness: unit_f32(material.roughness),
                }
            }
            Shading::Pbr => {
                let roughness = unit_f32(material.roughness);
                let metallic = unit_f32(material.metallic);
                let clearcoat = unit_f32(material.clearcoat);
                let clearcoat_roughness = unit_f32(material.clearcoat_roughness);
                let sheen_color = [
                    unit_f32(material.sheen_color[0]),
                    unit_f32(material.sheen_color[1]),
                    unit_f32(material.sheen_color[2]),
                ];
                let sheen_roughness = unit_f32(material.sheen_roughness);
                let anisotropy =
                    simbiguity_math::float::clamp_f64(f64::from(material.anisotropy), -1.0, 1.0);
                let anisotropy_rotation = f64::from(material.anisotropy_rotation);
                let multiscatter = material.multiscatter;

                #[cfg(feature = "spectral-fresnel")]
                if material.optical_metal.is_some()
                    || material.film_thickness_nm > 0.0
                    || (metallic < 0.5
                        && clearcoat <= 0.0
                        && sheen_color[0] <= 0.0
                        && sheen_color[1] <= 0.0
                        && sheen_color[2] <= 0.0
                        && anisotropy == 0.0
                        && (f64::from(material.ior) - 1.5).abs() > 0.05)
                {
                    return Bsdf::Spectral {
                        color,
                        roughness,
                        metallic,
                        optical_metal: material.optical_metal,
                        film_thickness_nm: f64::from(material.film_thickness_nm).max(0.0),
                        film_ior: f64::from(material.film_ior).max(1.0),
                        substrate_ior: f64::from(material.ior).max(1.0),
                        multiscatter,
                    };
                }

                let has_coat = clearcoat > 0.0;
                let has_sheen =
                    sheen_color[0] > 0.0 || sheen_color[1] > 0.0 || sheen_color[2] > 0.0;
                let has_aniso = anisotropy != 0.0;

                match (has_coat, has_sheen, has_aniso, multiscatter) {
                    (false, false, false, false) => Bsdf::Ggx {
                        color,
                        roughness,
                        metallic,
                    },
                    (true, false, false, _) => Bsdf::Clearcoat {
                        color,
                        roughness,
                        metallic,
                        clearcoat,
                        clearcoat_roughness,
                        multiscatter,
                    },
                    (false, true, false, false) => Bsdf::Sheen {
                        color,
                        roughness,
                        metallic,
                        sheen_color,
                        sheen_roughness,
                    },
                    (false, false, _, _) => Bsdf::AnisoGgx {
                        color,
                        roughness,
                        metallic,
                        anisotropy,
                        anisotropy_rotation,
                        multiscatter,
                    },
                    _ => Bsdf::Layered {
                        color,
                        roughness,
                        metallic,
                        clearcoat,
                        clearcoat_roughness,
                        sheen_color,
                        sheen_roughness,
                        anisotropy,
                        anisotropy_rotation,
                        multiscatter,
                    },
                }
            }
            Shading::Lit => Bsdf::Lambert { albedo: color },
            Shading::Unlit | Shading::Glow => Bsdf::Lambert { albedo: [0.0; 3] },
        }
    }

    /// Converts a non-Lambert BSDF into its equivalent [`Material`] for exact
    /// evaluation through [`crate::brdf::brdf_in_frame`].
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn as_material(&self) -> Material {
        let f3 = |v: [f64; 3]| [v[0] as f32, v[1] as f32, v[2] as f32];
        let mut m = Material::pbr([1.0; 3], 0.5, 0.0);
        match *self {
            Bsdf::Lambert { albedo } => {
                m.shading = Shading::Lit;
                m.color = f3(albedo);
            }
            Bsdf::Dielectric {
                ior,
                roughness,
                dispersion,
                ..
            } => {
                m.roughness = roughness as f32;
                m.transmission = 1.0;
                m.ior = ior as f32;
                m.dispersion = dispersion as f32;
            }
            Bsdf::Subsurface { ior, roughness, .. } => {
                m.roughness = roughness as f32;
                m.ior = ior as f32;
            }
            Bsdf::Ggx {
                color,
                roughness,
                metallic,
            }
            | Bsdf::Clearcoat {
                color,
                roughness,
                metallic,
                ..
            }
            | Bsdf::Sheen {
                color,
                roughness,
                metallic,
                ..
            }
            | Bsdf::AnisoGgx {
                color,
                roughness,
                metallic,
                ..
            }
            | Bsdf::Layered {
                color,
                roughness,
                metallic,
                ..
            }
            | Bsdf::Spectral {
                color,
                roughness,
                metallic,
                ..
            } => {
                m.color = f3(color);
                m.roughness = roughness as f32;
                m.metallic = metallic as f32;
                match *self {
                    Bsdf::Clearcoat {
                        clearcoat,
                        clearcoat_roughness,
                        multiscatter,
                        ..
                    } => {
                        m.clearcoat = clearcoat as f32;
                        m.clearcoat_roughness = clearcoat_roughness as f32;
                        m.multiscatter = multiscatter;
                    }
                    Bsdf::Sheen {
                        sheen_color,
                        sheen_roughness,
                        ..
                    } => {
                        m.sheen_color = f3(sheen_color);
                        m.sheen_roughness = sheen_roughness as f32;
                    }
                    Bsdf::AnisoGgx {
                        anisotropy,
                        anisotropy_rotation,
                        multiscatter,
                        ..
                    } => {
                        m.anisotropy = anisotropy as f32;
                        m.anisotropy_rotation = anisotropy_rotation as f32;
                        m.multiscatter = multiscatter;
                    }
                    Bsdf::Layered {
                        clearcoat,
                        clearcoat_roughness,
                        sheen_color,
                        sheen_roughness,
                        anisotropy,
                        anisotropy_rotation,
                        multiscatter,
                        ..
                    } => {
                        m.clearcoat = clearcoat as f32;
                        m.clearcoat_roughness = clearcoat_roughness as f32;
                        m.sheen_color = f3(sheen_color);
                        m.sheen_roughness = sheen_roughness as f32;
                        m.anisotropy = anisotropy as f32;
                        m.anisotropy_rotation = anisotropy_rotation as f32;
                        m.multiscatter = multiscatter;
                    }
                    Bsdf::Spectral {
                        optical_metal,
                        film_thickness_nm,
                        film_ior,
                        substrate_ior,
                        multiscatter,
                        ..
                    } => {
                        m.ior = substrate_ior as f32;
                        m.multiscatter = multiscatter;
                        m.optical_metal = optical_metal;
                        m.film_thickness_nm = film_thickness_nm as f32;
                        m.film_ior = film_ior as f32;
                    }
                    _ => {}
                }
            }
        }
        m
    }

    /// Effective perceptual roughness of this BSDF's primary scattering lobe,
    /// used for path-space roughness regularization (Jendersie & Grosch 2019).
    pub fn primary_roughness(&self) -> f64 {
        match *self {
            Bsdf::Lambert { .. } => 1.0,
            Bsdf::Ggx { roughness, .. }
            | Bsdf::Dielectric { roughness, .. }
            | Bsdf::Clearcoat { roughness, .. }
            | Bsdf::Sheen { roughness, .. }
            | Bsdf::AnisoGgx { roughness, .. }
            | Bsdf::Layered { roughness, .. }
            | Bsdf::Spectral { roughness, .. }
            | Bsdf::Subsurface { roughness, .. } => roughness.clamp(0.0, 1.0),
        }
    }

    /// Returns a copy whose microfacet roughnesses are at least `min_r`
    /// (path-space roughness regularization to eliminate glossy-after-diffuse
    /// fireflies on secondary bounces while preserving energy).
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn regularized(&self, min_r: f64) -> Bsdf {
        if min_r <= 0.0 {
            return *self;
        }
        let r = min_r.clamp(0.0, 1.0);
        let mut out = *self;
        match &mut out {
            Bsdf::Lambert { .. } | Bsdf::Dielectric { .. } | Bsdf::Subsurface { .. } => {}
            Bsdf::Ggx { roughness, .. }
            | Bsdf::AnisoGgx { roughness, .. }
            | Bsdf::Spectral { roughness, .. } => *roughness = roughness.max(r),
            Bsdf::Clearcoat {
                roughness,
                clearcoat_roughness,
                ..
            } => {
                *roughness = roughness.max(r);
                *clearcoat_roughness = clearcoat_roughness.max(r);
            }
            Bsdf::Sheen {
                roughness,
                sheen_roughness,
                ..
            } => {
                *roughness = roughness.max(r);
                *sheen_roughness = sheen_roughness.max(r);
            }
            Bsdf::Layered {
                roughness,
                clearcoat_roughness,
                sheen_roughness,
                ..
            } => {
                *roughness = roughness.max(r);
                *clearcoat_roughness = clearcoat_roughness.max(r);
                *sheen_roughness = sheen_roughness.max(r);
            }
        }
        out
    }

    /// Evaluates the BSDF `f(l, v)` per linear RGB channel using a default
    /// tangent frame from [`basis`].
    ///
    /// For opaque variants, returns zero if either `v` or `l` lies behind the
    /// surface normal `n`. For [`Bsdf::Dielectric`], evaluates rough GGX
    /// reflection for `n·l > 0` and Walter et al. (2007) rough transmission
    /// [`ggx_transmission`] for `n·l < 0` (entering from air into `ior`).
    pub fn eval(&self, n: Vec3, v: Vec3, l: Vec3) -> [f64; 3] {
        let (t, b) = basis(n);
        self.eval_in_frame(n, t, b, v, l, None)
    }

    /// Evaluates the BSDF `f(l, v)` in an explicit orthonormal tangent frame
    /// `(t, b, n)` with an optional precomputed directional-albedo `lut`.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn eval_in_frame(
        &self,
        n: Vec3,
        t: Vec3,
        b: Vec3,
        v: Vec3,
        l: Vec3,
        lut: Option<&Texture>,
    ) -> [f64; 3] {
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
            #[cfg(not(target_arch = "wasm32"))]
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
                    [dielectric_refl(n, v, l, n_dot_v, n_dot_l, ior, a); 3]
                } else if n_dot_l < 0.0 {
                    [ggx_transmission(n, v, l, 1.0, ior, a); 3]
                } else {
                    [0.0; 3]
                }
            }
            Bsdf::Subsurface { ior, roughness, .. } => {
                let r = roughness.clamp(0.0, 1.0);
                if n_dot_l <= 0.0 || ior <= 1.0 + 1e-6 || r <= SMOOTH_DIELECTRIC {
                    return [0.0; 3];
                }
                let a = (r * r).max(1e-6);
                [dielectric_refl(n, v, l, n_dot_v, n_dot_l, ior, a); 3]
            }
            Bsdf::Clearcoat { .. }
            | Bsdf::Sheen { .. }
            | Bsdf::AnisoGgx { .. }
            | Bsdf::Layered { .. }
            | Bsdf::Spectral { .. } => {
                if n_dot_l <= 0.0 {
                    return [0.0; 3];
                }
                let mat = self.as_material();
                brdf_in_frame(n, t, b, v, l, &mat, lut)
            }
            #[cfg(target_arch = "wasm32")]
            Bsdf::Ggx { .. } => {
                if n_dot_l <= 0.0 {
                    return [0.0; 3];
                }
                let mat = self.as_material();
                brdf_in_frame(n, t, b, v, l, &mat, lut)
            }
        }
    }

    /// Solid-angle probability density `p(l)` of [`Bsdf::sample`] choosing
    /// direction `l` given shading normal `n` and view direction `v`.
    pub fn pdf(&self, n: Vec3, v: Vec3, l: Vec3) -> f64 {
        let (t, b) = basis(n);
        self.pdf_in_frame(n, t, b, v, l)
    }

    /// Solid-angle probability density `p(l)` in an explicit tangent frame
    /// `(t, b, n)`.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn pdf_in_frame(&self, n: Vec3, t: Vec3, b: Vec3, v: Vec3, l: Vec3) -> f64 {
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
            Bsdf::Dielectric { ior, roughness, .. } => {
                let r = roughness.clamp(0.0, 1.0);
                if r <= SMOOTH_DIELECTRIC {
                    return 0.0;
                }
                let a = (r * r).max(1e-6);
                if n_dot_l > 0.0 {
                    dielectric_refl_pdf(n, v, l, ior, a)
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
            Bsdf::Subsurface { ior, roughness, .. } => {
                let r = roughness.clamp(0.0, 1.0);
                if n_dot_l <= 0.0 || ior <= 1.0 + 1e-6 || r <= SMOOTH_DIELECTRIC {
                    return 0.0;
                }
                dielectric_refl_pdf(n, v, l, ior, (r * r).max(1e-6))
            }
            _ => {
                if n_dot_l <= 0.0 {
                    return 0.0;
                }
                let m = self.as_material();
                let (p_coat, p_sheen, p_spec, p_diff) = material_probs(&m, n_dot_v);
                let mut pdf = 0.0;
                if p_coat > 0.0 {
                    pdf += p_coat * ggx_vndf_pdf(n, v, l, alpha(f64::from(m.clearcoat_roughness)));
                }
                if p_sheen > 0.0 {
                    pdf += p_sheen / (2.0 * PI);
                }
                if p_spec > 0.0 {
                    let a = alpha(f64::from(m.roughness));
                    let aniso = f64::from(m.anisotropy);
                    let sp = if aniso != 0.0 {
                        let (tr, br) = rotate_tangent(t, b, f64::from(m.anisotropy_rotation));
                        let (at, ab) = aniso_alphas(a, aniso);
                        ggx_vndf_aniso_pdf(n, tr, br, v, l, at, ab)
                    } else {
                        ggx_vndf_pdf(n, v, l, a)
                    };
                    pdf += p_spec * sp;
                }
                if p_diff > 0.0 {
                    pdf += p_diff * (n_dot_l / PI);
                }
                pdf
            }
        }
    }

    /// Importance-samples a scattering direction `l` from `n` and `v`.
    ///
    /// Returns `None` when the sampled microfacet reflection points below the
    /// geometric horizon (`n·l ≤ 0`); treating such samples as zero preserves
    /// exact unbiasedness with [`Bsdf::pdf`].
    pub fn sample(&self, n: Vec3, v: Vec3, rng: &mut Rng) -> Option<BsdfSample> {
        let (t, b) = basis(n);
        self.sample_in_frame(n, t, b, v, None, rng)
    }

    /// Importance-samples a scattering direction `l` in an explicit tangent
    /// frame `(t, b, n)` with an optional precomputed directional-albedo `lut`.
    pub fn sample_in_frame(
        &self,
        n: Vec3,
        t: Vec3,
        b: Vec3,
        v: Vec3,
        lut: Option<&Texture>,
        rng: &mut Rng,
    ) -> Option<BsdfSample> {
        self.sample_in_frame_stratified(n, t, b, v, lut, None, None, rng)
    }

    /// Samples `(dir, pdf)` without evaluating the RGB BSDF so spectral Hero
    /// mode can evaluate the BSDF once instead of twice.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn sample_dir_and_pdf_stratified(
        &self,
        n: Vec3,
        t: Vec3,
        b: Vec3,
        v: Vec3,
        uv: Option<(f64, f64)>,
        lobe_u: Option<f64>,
        rng: &mut Rng,
    ) -> Option<(Vec3, f64)> {
        let n_dot_v = n.dot(v);
        if n_dot_v <= 0.0 {
            return None;
        }
        let reflect_vndf = |tr: Vec3, br: Vec3, at: f64, ab: f64, rng: &mut Rng| -> Option<Vec3> {
            let (u1, u2) = uv.unwrap_or_else(|| (rng.next_f64(), rng.next_f64()));
            let h = sample_ggx_vndf_aniso(n, tr, br, v, at, ab, u1, u2);
            let vh = v.dot(h);
            if vh <= 0.0 {
                return None;
            }
            let l = (h * (2.0 * vh) - v).normalize()?;
            (n.dot(l) > 0.0).then_some(l)
        };
        let cos_dir = |rng: &mut Rng| -> Vec3 {
            match uv {
                Some((u1, u2)) => cosine_direction_uv(n, u1, u2),
                None => cosine_direction(n, rng),
            }
        };
        let dir = match *self {
            Bsdf::Lambert { .. } => cos_dir(rng),
            Bsdf::Dielectric { .. } | Bsdf::Subsurface { .. } => return None,
            #[cfg(not(target_arch = "wasm32"))]
            Bsdf::Ggx {
                color,
                roughness,
                metallic,
            } => {
                let (_, _, p_spec, _) = layered_probs(color, metallic, 0.0, [0.0; 3], n_dot_v);
                let u = if p_spec >= 1.0 {
                    0.0
                } else {
                    lobe_u.unwrap_or_else(|| rng.next_f64())
                };
                if u < p_spec {
                    let a = alpha(roughness);
                    reflect_vndf(t, b, a, a, rng)?
                } else {
                    cos_dir(rng)
                }
            }
            _ => {
                let m = self.as_material();
                let (p_coat, p_sheen, p_spec, _) = material_probs(&m, n_dot_v);
                let u = if p_coat == 0.0 && p_sheen == 0.0 && p_spec >= 1.0 {
                    0.0
                } else {
                    lobe_u.unwrap_or_else(|| rng.next_f64())
                };
                if u < p_coat {
                    let ac = alpha(f64::from(m.clearcoat_roughness));
                    reflect_vndf(t, b, ac, ac, rng)?
                } else if u < p_coat + p_sheen {
                    uniform_hemisphere(n, rng)
                } else if u < p_coat + p_sheen + p_spec {
                    let a = alpha(f64::from(m.roughness));
                    let aniso = f64::from(m.anisotropy);
                    if aniso != 0.0 {
                        let (tr, br) = rotate_tangent(t, b, f64::from(m.anisotropy_rotation));
                        let (at, ab) = aniso_alphas(a, aniso);
                        reflect_vndf(tr, br, at, ab, rng)?
                    } else {
                        reflect_vndf(t, b, a, a, rng)?
                    }
                } else {
                    cos_dir(rng)
                }
            }
        };
        let pdf = self.pdf_in_frame(n, t, b, v, dir);
        if pdf <= 0.0 || !pdf.is_finite() {
            return None;
        }
        Some((dir, pdf))
    }

    /// Like [`Bsdf::sample_in_frame`], optionally accepting a stratified
    /// low-discrepancy pair `uv = Some((u1, u2))` in `[0, 1)²` and lobe
    /// selection draw `lobe_u = Some(u)` in `[0, 1)` (keeps Monte Carlo
    /// unbiased while accelerating indirect convergence).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn sample_in_frame_stratified(
        &self,
        n: Vec3,
        t: Vec3,
        b: Vec3,
        v: Vec3,
        lut: Option<&Texture>,
        uv: Option<(f64, f64)>,
        lobe_u: Option<f64>,
        rng: &mut Rng,
    ) -> Option<BsdfSample> {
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
        if let Bsdf::Subsurface { ior, roughness, .. } = *self {
            let (dir, _) = sample_dielectric(n, v, 1.0, ior, roughness, rng)?;
            let cos_l = float::abs(n.dot(dir)).max(1e-6);
            return Some(BsdfSample {
                dir,
                f: [1.0 / cos_l; 3],
                pdf: 1.0,
            });
        }
        let (dir, pdf) = self.sample_dir_and_pdf_stratified(n, t, b, v, uv, lobe_u, rng)?;
        Some(BsdfSample {
            dir,
            f: self.eval_in_frame(n, t, b, v, dir, lut),
            pdf,
        })
    }
}
