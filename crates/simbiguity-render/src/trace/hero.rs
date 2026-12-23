//! Hero-wavelength spectral path-tracing context and BSDF evaluation
//! (Wilkie et al. 2014).
//!
//! Precomputes the three reflectance-basis vectors and normalised D65 factors
//! once per path so every bounce lifts RGB materials and lights via a 3×3
//! dot product with zero per-hit table lookups.

use simbiguity_colour::uplift::{basis_and_d65_at, hero_wavelengths, observer_srgb_weight};
use simbiguity_colour::Spectrum;
use simbiguity_math::Vec3;

#[cfg(not(target_arch = "wasm32"))]
use crate::brdf::{alpha, schlick_f, DIELECTRIC_F0};
use crate::brdf::{brdf_in_frame_channels, lambert, spectral_fresnel};
#[cfg(not(target_arch = "wasm32"))]
use crate::brdf::{ggx_d, visibility};
use crate::scene::Texture;
use crate::trace::bsdf::{dielectric_refl, Bsdf};

/// Per-path spectral state for [`crate::trace::scene::SpectralMode::Hero`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct HeroContext {
    /// Three wavelengths `[λ₀, λ₁, λ₂]` carried by the path's three throughput lanes.
    pub lambdas: [f64; 3],
    /// Precomputed `[b_r, b_g, b_b]` at each of the three wavelengths.
    pub basis: [[f64; 3]; 3],
    /// Precomputed `D65(λ) / EMISSION_NORM_K` at each of the three wavelengths.
    pub d65_norm: [f64; 3],
    /// True when `fixed_wavelength_nm` is active (all three lanes share one λ).
    pub fixed: bool,
}

impl HeroContext {
    /// Builds the per-path spectral state from hero draw `u ∈ [0, 1)` or an
    /// explicit monochrome `fixed_wavelength_nm`.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[cfg_attr(not(target_arch = "wasm32"), inline)]
    pub(crate) fn new(u: f64, fixed_wavelength_nm: Option<f64>) -> Self {
        if let Some(nm) = fixed_wavelength_nm.filter(|v| v.is_finite() && *v > 0.0) {
            let (b, d) = basis_and_d65_at(nm);
            Self {
                lambdas: [nm; 3],
                basis: [b; 3],
                d65_norm: [d; 3],
                fixed: true,
            }
        } else {
            let lambdas = hero_wavelengths(u);
            let mut basis = [[0.0; 3]; 3];
            let mut d65_norm = [0.0; 3];
            for j in 0..3 {
                let (b, d) = basis_and_d65_at(lambdas[j]);
                basis[j] = b;
                d65_norm[j] = d;
            }
            Self {
                lambdas,
                basis,
                d65_norm,
                fixed: false,
            }
        }
    }

    /// Lifts a linear-sRGB reflectance or absorption triple to the path's three wavelengths.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[cfg_attr(not(target_arch = "wasm32"), inline)]
    pub(crate) fn lift_refl(&self, rgb: [f64; 3]) -> [f64; 3] {
        let mut out = [0.0; 3];
        for (dst, b) in out.iter_mut().zip(self.basis.iter()) {
            *dst = rgb[0] * b[0] + rgb[1] * b[1] + rgb[2] * b[2];
        }
        out
    }

    /// Lifts a linear-sRGB emission or sky radiance triple to the path's three wavelengths.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[cfg_attr(not(target_arch = "wasm32"), inline)]
    pub(crate) fn lift_emit(&self, rgb: [f64; 3]) -> [f64; 3] {
        let mut r = self.lift_refl(rgb);
        for (dst, &d) in r.iter_mut().zip(self.d65_norm.iter()) {
            *dst *= d;
        }
        r
    }

    /// Evaluates a measured spectrum at the path's three wavelengths.
    #[cfg(not(target_arch = "wasm32"))]
    #[inline]
    pub(crate) fn sample_spectrum(&self, spec: &Spectrum) -> [f64; 3] {
        [
            spec.at(self.lambdas[0]),
            spec.at(self.lambdas[1]),
            spec.at(self.lambdas[2]),
        ]
    }

    /// Converts the accumulated three-wavelength path radiances to unclamped
    /// linear sRGB through the CIE 1931 2° standard observer.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[cfg_attr(not(target_arch = "wasm32"), inline)]
    pub(crate) fn resolve_linear_srgb(&self, total: [f64; 3]) -> [f64; 3] {
        let mut out = [0.0; 3];
        if self.fixed {
            let w0 = observer_srgb_weight(self.lambdas[0]);
            let mean = (total[0] + total[1] + total[2]) * (1.0 / 3.0);
            for c in 0..3 {
                out[c] = mean * w0[c];
            }
            return out;
        }
        for (&lam, &tot) in self.lambdas.iter().zip(total.iter()) {
            let w = observer_srgb_weight(lam);
            let t = tot * (1.0 / 3.0);
            for (dst, &wc) in out.iter_mut().zip(w.iter()) {
                *dst += t * wc;
            }
        }
        out
    }
}

/// Evaluates `bsdf` in either hero-wavelength spectral mode (`hero = Some`) or
/// plain linear-sRGB mode (`hero = None`) through one shared dispatch body.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_bsdf_opt(
    bsdf: &Bsdf,
    measured: Option<&Spectrum>,
    n: Vec3,
    t: Vec3,
    b: Vec3,
    v: Vec3,
    l: Vec3,
    lut: Option<&Texture>,
    hero: Option<&HeroContext>,
) -> [f64; 3] {
    #[cfg(not(target_arch = "wasm32"))]
    let Some(hero) = hero
    else {
        return bsdf.eval_in_frame(n, t, b, v, l, lut);
    };
    #[cfg(target_arch = "wasm32")]
    let _ = measured;
    let n_dot_v = n.dot(v);
    let n_dot_l = n.dot(l);
    if n_dot_v <= 0.0 || n_dot_l <= 0.0 {
        return [0.0; 3];
    }
    match *bsdf {
        Bsdf::Lambert { albedo } => {
            #[cfg(not(target_arch = "wasm32"))]
            let alb = match measured {
                Some(spec) => hero.sample_spectrum(spec),
                None => hero.lift_refl(albedo),
            };
            #[cfg(target_arch = "wasm32")]
            let alb = match hero {
                Some(h) => h.lift_refl(albedo),
                None => albedo,
            };
            [lambert(alb[0]), lambert(alb[1]), lambert(alb[2])]
        }
        #[cfg(not(target_arch = "wasm32"))]
        Bsdf::Ggx {
            color,
            roughness,
            metallic,
        } => {
            let Some(h) = (v + l).normalize() else {
                return [0.0; 3];
            };
            let n_dot_h = n.dot(h).max(0.0);
            let v_dot_h = v.dot(h).max(0.0);
            let a = alpha(roughness);
            let spec_scalar = ggx_d(n_dot_h, a) * visibility(n_dot_v, n_dot_l, a);
            let alb = match measured {
                Some(spec) => hero.sample_spectrum(spec),
                None => hero.lift_refl(color),
            };
            let m = metallic.clamp(0.0, 1.0);
            let f0 = alb.map(|c| DIELECTRIC_F0 * (1.0 - m) + c * m);
            let f = schlick_f(f0, v_dot_h);
            let mut out = [0.0; 3];
            for c in 0..3 {
                let kd = (1.0 - f[c]) * (1.0 - m);
                out[c] = kd * lambert(alb[c]) + f[c] * spec_scalar;
            }
            out
        }
        Bsdf::Dielectric { ior, roughness, .. } | Bsdf::Subsurface { ior, roughness, .. } => {
            let r = roughness.clamp(0.0, 1.0);
            if r <= 0.025 || (matches!(*bsdf, Bsdf::Subsurface { .. }) && ior <= 1.0 + 1e-6) {
                return [0.0; 3];
            }
            [dielectric_refl(n, v, l, n_dot_v, n_dot_l, ior, (r * r).max(1e-6)); 3]
        }
        _ => {
            let mat = bsdf.as_material();
            #[cfg(not(target_arch = "wasm32"))]
            let hero = Some(hero);
            let Some(hero) = hero else {
                return brdf_in_frame_channels(n, t, b, v, l, &mat, lut, None, None, None);
            };
            let mat_rgb = [
                f64::from(mat.color[0]),
                f64::from(mat.color[1]),
                f64::from(mat.color[2]),
            ];
            #[cfg(not(target_arch = "wasm32"))]
            let color = match measured {
                Some(spec) => hero.sample_spectrum(spec),
                None => hero.lift_refl(mat_rgb),
            };
            #[cfg(target_arch = "wasm32")]
            let color = hero.lift_refl(mat_rgb);
            let sheen_rgb = [
                f64::from(mat.sheen_color[0]).clamp(0.0, 1.0),
                f64::from(mat.sheen_color[1]).clamp(0.0, 1.0),
                f64::from(mat.sheen_color[2]).clamp(0.0, 1.0),
            ];
            let sheen = if sheen_rgb[0].max(sheen_rgb[1]).max(sheen_rgb[2]) > 0.0 {
                let s = hero.lift_refl(sheen_rgb);
                [
                    s[0].clamp(0.0, 1.0),
                    s[1].clamp(0.0, 1.0),
                    s[2].clamp(0.0, 1.0),
                ]
            } else {
                [0.0; 3]
            };
            let f_override = (v + l).normalize().and_then(|h| {
                let vh = v.dot(h).clamp(0.0, 1.0);
                spectral_fresnel(&mat, vh).map(|f_rgb| {
                    let lifted = hero.lift_refl(f_rgb);
                    [
                        lifted[0].clamp(0.0, 1.0),
                        lifted[1].clamp(0.0, 1.0),
                        lifted[2].clamp(0.0, 1.0),
                    ]
                })
            });
            brdf_in_frame_channels(
                n,
                t,
                b,
                v,
                l,
                &mat,
                lut,
                Some(&color),
                Some(&sheen),
                f_override.as_ref(),
            )
        }
    }
}
