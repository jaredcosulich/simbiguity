//! Hero-wavelength spectral path-tracing context and BSDF evaluation
//! (Wilkie et al. 2014).
//!
//! Precomputes the three reflectance-basis vectors and normalised D65 factors
//! once per path so every bounce lifts RGB materials and lights via a 3×3
//! dot product with zero per-hit table lookups.

#[cfg(not(all(not(target_arch = "wasm32"), any(test, feature = "std"))))]
use simbiguity_colour::uplift::{basis_and_d65_at, hero_wavelengths, observer_srgb_weight};
use simbiguity_colour::Spectrum;
use simbiguity_math::Vec3;

#[cfg(all(not(target_arch = "wasm32"), any(test, feature = "std")))]
mod fast_lut {
    use simbiguity_colour::cie::colour_matching;
    use simbiguity_colour::spectrum::{SAMPLES, START_NM, STEP_NM};
    use simbiguity_colour::uplift::{
        basis_sample, d65_norm_sample, VISIBLE_RANGE_NM, Y_CMF_INTEGRAL,
    };
    use simbiguity_math::float;
    use std::sync::OnceLock;

    pub(super) struct HeroLut {
        basis: [[f64; 3]; SAMPLES],
        d65_norm: [f64; SAMPLES],
        cmf: [[f64; 3]; SAMPLES],
    }

    static HERO_LUT: OnceLock<HeroLut> = OnceLock::new();

    #[inline(always)]
    pub(super) fn lut() -> &'static HeroLut {
        HERO_LUT.get_or_init(|| {
            let mut basis = [[0.0; 3]; SAMPLES];
            let mut d65_norm = [0.0; SAMPLES];
            let mut cmf = [[0.0; 3]; SAMPLES];
            let mut i = 0;
            while i < SAMPLES {
                basis[i] = basis_sample(i);
                d65_norm[i] = d65_norm_sample(i);
                cmf[i] = colour_matching(i);
                i += 1;
            }
            HeroLut {
                basis,
                d65_norm,
                cmf,
            }
        })
    }

    #[inline(always)]
    pub(super) fn wavelengths(u: f64) -> [f64; 3] {
        let u0 = if u.is_finite() {
            u - float::floor(u)
        } else {
            0.0
        };
        let u1_raw = u0 + 1.0 / 3.0;
        let u1 = if u1_raw >= 1.0 { u1_raw - 1.0 } else { u1_raw };
        let u2_raw = u0 + 2.0 / 3.0;
        let u2 = if u2_raw >= 1.0 { u2_raw - 1.0 } else { u2_raw };
        [
            START_NM + VISIBLE_RANGE_NM * u0,
            START_NM + VISIBLE_RANGE_NM * u1,
            START_NM + VISIBLE_RANGE_NM * u2,
        ]
    }

    #[inline(always)]
    fn grid_lerp(nm: f64) -> (usize, usize, f64) {
        let t = (nm - START_NM) / STEP_NM;
        if t.is_nan() || t <= 0.0 {
            return (0, 0, 0.0);
        }
        let last = SAMPLES - 1;
        if t >= last as f64 {
            return (last, last, 0.0);
        }
        let i = float::floor(t) as usize;
        (i, i + 1, t - i as f64)
    }

    #[inline(always)]
    pub(super) fn basis_and_d65(t: &HeroLut, nm: f64) -> ([f64; 3], f64) {
        let (i, j, f) = grid_lerp(nm);
        let w0 = 1.0 - f;
        let a = t.basis[i];
        let b = t.basis[j];
        (
            [
                a[0] * w0 + b[0] * f,
                a[1] * w0 + b[1] * f,
                a[2] * w0 + b[2] * f,
            ],
            t.d65_norm[i] * w0 + t.d65_norm[j] * f,
        )
    }

    #[inline(always)]
    pub(super) fn observer_weight(t: &HeroLut, nm: f64) -> [f64; 3] {
        let (i, j, f) = grid_lerp(nm);
        let w0 = 1.0 - f;
        let a = t.cmf[i];
        let b = t.cmf[j];
        let x = a[0] * w0 + b[0] * f;
        let y = a[1] * w0 + b[1] * f;
        let z = a[2] * w0 + b[2] * f;
        let r = 3.2406 * x - 1.5372 * y - 0.4986 * z;
        let g = -0.9689 * x + 1.8758 * y + 0.0415 * z;
        let bl = 0.0557 * x - 0.2040 * y + 1.0570 * z;
        let scale = VISIBLE_RANGE_NM / Y_CMF_INTEGRAL;
        [r * scale, g * scale, bl * scale]
    }
}

#[inline(always)]
fn hero_wavelengths_fast(u: f64) -> [f64; 3] {
    #[cfg(all(not(target_arch = "wasm32"), any(test, feature = "std")))]
    {
        fast_lut::wavelengths(u)
    }
    #[cfg(not(all(not(target_arch = "wasm32"), any(test, feature = "std"))))]
    {
        hero_wavelengths(u)
    }
}

#[inline(always)]
fn basis_and_d65_fast(nm: f64) -> ([f64; 3], f64) {
    #[cfg(all(not(target_arch = "wasm32"), any(test, feature = "std")))]
    {
        fast_lut::basis_and_d65(fast_lut::lut(), nm)
    }
    #[cfg(not(all(not(target_arch = "wasm32"), any(test, feature = "std"))))]
    {
        basis_and_d65_at(nm)
    }
}

#[inline(always)]
fn observer_weight_fast(nm: f64) -> [f64; 3] {
    #[cfg(all(not(target_arch = "wasm32"), any(test, feature = "std")))]
    {
        fast_lut::observer_weight(fast_lut::lut(), nm)
    }
    #[cfg(not(all(not(target_arch = "wasm32"), any(test, feature = "std"))))]
    {
        observer_srgb_weight(nm)
    }
}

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
            let (b, d) = basis_and_d65_fast(nm);
            Self {
                lambdas: [nm; 3],
                basis: [b; 3],
                d65_norm: [d; 3],
                fixed: true,
            }
        } else {
            let lambdas = hero_wavelengths_fast(u);
            let (b0, d0) = basis_and_d65_fast(lambdas[0]);
            let (b1, d1) = basis_and_d65_fast(lambdas[1]);
            let (b2, d2) = basis_and_d65_fast(lambdas[2]);
            Self {
                lambdas,
                basis: [b0, b1, b2],
                d65_norm: [d0, d1, d2],
                fixed: false,
            }
        }
    }

    /// Lifts a linear-sRGB reflectance or absorption triple to the path's three wavelengths.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    pub(crate) fn lift_refl(&self, rgb: [f64; 3]) -> [f64; 3] {
        let b = &self.basis;
        [
            rgb[0] * b[0][0] + rgb[1] * b[0][1] + rgb[2] * b[0][2],
            rgb[0] * b[1][0] + rgb[1] * b[1][1] + rgb[2] * b[1][2],
            rgb[0] * b[2][0] + rgb[1] * b[2][1] + rgb[2] * b[2][2],
        ]
    }

    /// Lifts a linear-sRGB emission or sky radiance triple to the path's three wavelengths.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    pub(crate) fn lift_emit(&self, rgb: [f64; 3]) -> [f64; 3] {
        let r = self.lift_refl(rgb);
        let d = self.d65_norm;
        [r[0] * d[0], r[1] * d[1], r[2] * d[2]]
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
        if total[0] == 0.0 && total[1] == 0.0 && total[2] == 0.0 {
            return [0.0; 3];
        }
        if self.fixed {
            let w0 = observer_weight_fast(self.lambdas[0]);
            let mean = (total[0] + total[1] + total[2]) * (1.0 / 3.0);
            return [mean * w0[0], mean * w0[1], mean * w0[2]];
        }
        let w0 = observer_weight_fast(self.lambdas[0]);
        let w1 = observer_weight_fast(self.lambdas[1]);
        let w2 = observer_weight_fast(self.lambdas[2]);
        let t0 = total[0] * (1.0 / 3.0);
        let t1 = total[1] * (1.0 / 3.0);
        let t2 = total[2] * (1.0 / 3.0);
        [
            t0 * w0[0] + t1 * w1[0] + t2 * w2[0],
            t0 * w0[1] + t1 * w1[1] + t2 * w2[1],
            t0 * w0[2] + t1 * w1[2] + t2 * w2[2],
        ]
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
            let inv_m = DIELECTRIC_F0 * (1.0 - m);
            let f0 = [inv_m + alb[0] * m, inv_m + alb[1] * m, inv_m + alb[2] * m];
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
