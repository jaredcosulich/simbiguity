//! How light bounces off a surface, and how much light arrives there, in
//! real units.
//!
//! ## The reflectance model
//!
//! A *BRDF* (bidirectional reflectance distribution function) `f(l, v)`
//! answers: of the light arriving from direction `l`, how much leaves
//! toward the eye at `v`? The light reaching the eye from a surface lit
//! with illuminance `E` (lux) is
//!
//! ```text
//! L = f(l, v) · E          (luminance, cd/m², "nits")
//! ```
//!
//! where `E` already contains the `cos θ` of the light's slant (see
//! [`illuminance`]). This module uses the standard real-time
//! physically based model, as in Filament and Unreal Engine 4:
//!
//! - **Diffuse:** Lambert, `albedo / π`. Light that enters the surface,
//!   scatters, and leaves equally in every direction.
//! - **Specular:** Cook-Torrance microfacets, `D · V · F`:
//!   - `D` — [`ggx_d`], the GGX / Trowbridge-Reitz distribution of
//!     microfacet slopes (Walter et al. 2007);
//!   - `V` — [`visibility`], Smith's height-correlated masking-shadowing
//!     term divided by `4 (n·l)(n·v)` (Heitz 2014);
//!   - `F` — [`schlick_f`], Schlick's approximation to Fresnel (1994):
//!     every surface becomes a mirror at a grazing angle.
//!
//! A metal (`metallic = 1`) has no diffuse part; its colour tints the
//! reflection. A non-metal reflects about 4 % at normal incidence (`F₀ =
//! 0.04`) and its colour is the diffuse albedo.
//!
//! Everything here is `f64` and unit-tested. `site/js/shaders/pbr.frag`
//! repeats the same formulas, line for line, in GLSL: the accuracy is
//! proven here, and the shader is a port.
//!
//! ## Real light units
//!
//! See [`LightSource`] for lux, lumens and candela. [`exposure`] turns
//! luminance into a pixel value the way a camera does.

use simbiguity_math::{float, Vec3};

pub use crate::brdf_fresnel::{
    metal_fresnel_lut, sample_fresnel_lut, spectral_fresnel, thin_film_lut, ThinFilm, ThinFilmBase,
    FRESNEL_LUT_WIDTH, THIN_FILM_LUT_HEIGHT, THIN_FILM_LUT_WIDTH, THIN_FILM_MAX_NM,
};
pub use crate::brdf_layers::{
    aniso_alphas, charlie_d, clearcoat_lobe, directional_albedo, ggx_d_aniso, multiscatter_lut,
    multiscatter_scale, neubelt_v, rotate_tangent, sample_multiscatter_lut, sheen_albedo_approx,
    smith_v_aniso, MULTISCATTER_LUT_SIZE,
};
pub use crate::brdf_spectral::{
    bands_to_linear_srgb, brdf_bands, brdf_bands_in_frame, normalise_light_bands, shade_bands,
    shade_lights_spectral,
};
pub use crate::ltc::{ltc_ggx, ltc_rect_irradiance, LtcTables};
use crate::photometry::IesProfile;
use crate::scene::{LightShape, LightSource, Material, Texture};

/// π.
pub const PI: f64 = core::f64::consts::PI;

/// Reflectance of a typical non-metal (plastic, wood, plaster, glass) at
/// normal incidence: about 4 %.
pub const DIELECTRIC_F0: f64 = 0.04;

/// The smallest roughness used, so a "perfect mirror" still has a finite
/// highlight instead of a division by zero (Filament uses the same floor).
pub const MIN_ROUGHNESS: f64 = 0.045;

/// Screen-space normal-derivative variance scale for geometric specular
/// anti-aliasing (Tokuyoshi & Kaplanyan 2019; Filament §4.12).
///
/// The isotropic pixel filter kernel adds `2 · SPECULAR_AA_VARIANCE ·
/// (‖∂n/∂x‖² + ‖∂n/∂y‖²)` to `α²`, capped by [`SPECULAR_AA_THRESHOLD`].
pub const SPECULAR_AA_VARIANCE: f64 = 0.25;

/// Maximum geometric normal-derivative variance added to `α²` per pixel
/// (Tokuyoshi & Kaplanyan 2019; Filament §4.12).
pub const SPECULAR_AA_THRESHOLD: f64 = 0.25;

/// Maximum Toksvig normal-map slope variance `(1 − L) / L` added to `α²` when
/// mip-filtered normal vectors cancel inside a pixel footprint.
pub const TOKSVIG_MAX_VARIANCE: f64 = 0.5;

/// Combined sub-pixel normal slope variance in `α²` space from:
/// - **Toksvig normal-map filtering** (`filtered_normal_len` = length of the
///   mip-filtered normal before renormalising; `1.0` for an un-filtered or flat
///   normal), and
/// - **Geometric screen-space normal variation** (`dn_dx`, `dn_dy` = `dFdx(n)`,
///   `dFdy(n)`, Tokuyoshi & Kaplanyan 2019).
///
/// Returns exact `0.0` when `filtered_normal_len >= 1.0` and both derivatives
/// are zero, so flat surfaces with a constant normal keep their roughness
/// untouched. Mirrors `site/js/shaders/pbr.frag::specular_aa_variance`.
pub fn specular_aa_variance(filtered_normal_len: f64, dn_dx: Vec3, dn_dy: Vec3) -> f64 {
    let tok = if filtered_normal_len.is_finite() && filtered_normal_len < 1.0 {
        let l = filtered_normal_len.clamp(0.01, 1.0);
        ((1.0 - l) / l).min(TOKSVIG_MAX_VARIANCE)
    } else {
        0.0
    };
    let d2 = dn_dx.length_squared() + dn_dy.length_squared();
    let geo = if d2.is_finite() && d2 > 0.0 {
        (2.0 * SPECULAR_AA_VARIANCE * d2).min(SPECULAR_AA_THRESHOLD)
    } else {
        0.0
    };
    (tok + geo).clamp(0.0, 1.0)
}

/// Widens perceptual `roughness` by sub-pixel normal slope variance from
/// Toksvig normal-map filtering (`filtered_normal_len`) and screen-space normal
/// derivatives (`dn_dx`, `dn_dy`), conserving energy across GGX, clearcoat and
/// sheen lobes.
///
/// Combines variance in `α² = roughness⁴` space:
/// `α'² = clamp(α² + variance, α², 1)` and returns `√α'`. On a flat surface
/// with a constant normal (`filtered_normal_len >= 1.0`, `dn_dx = dn_dy = 0`),
/// returns `roughness.clamp(MIN_ROUGHNESS, 1.0)` with zero change.
/// Mirrors `site/js/shaders/pbr.frag::specular_aa_roughness`.
pub fn specular_aa_roughness(
    roughness: f64,
    filtered_normal_len: f64,
    dn_dx: Vec3,
    dn_dy: Vec3,
) -> f64 {
    let r = roughness.clamp(MIN_ROUGHNESS, 1.0);
    let var = specular_aa_variance(filtered_normal_len, dn_dx, dn_dy);
    if var <= 0.0 {
        return r;
    }
    let a = r * r;
    let a2 = (a * a + var).clamp(a * a, 1.0);
    float::sqrt(float::sqrt(a2)).clamp(r, 1.0)
}

/// Normal-incidence Fresnel reflectance `F₀ = ((n − 1) / (n + 1))²` for a
/// dielectric of refractive index `ior`, matching `pbr.frag::dielectric_f0`
/// (falls back to `ior = 1.5`, i.e. [`DIELECTRIC_F0`] = `0.04`, when `ior ≤ 1`).
pub(crate) fn dielectric_f0(ior: f64) -> f64 {
    let n = if ior.is_finite() && ior > 1.0 {
        ior
    } else {
        1.5
    };
    let r = (n - 1.0) / (n + 1.0);
    r * r
}

/// GGX width `α` from perceptual roughness: `α = roughness²`, after
/// clamping roughness to `[MIN_ROUGHNESS, 1]`. Squaring makes equal steps
/// of the roughness slider *look* equally different.
pub fn alpha(roughness: f64) -> f64 {
    let r = roughness.clamp(MIN_ROUGHNESS, 1.0);
    r * r
}

/// The GGX (Trowbridge-Reitz) normal distribution
///
/// ```text
/// D(h) = α² / (π · ((n·h)² (α² − 1) + 1)²)
/// ```
///
/// the density of microfacets whose normal is the half-vector `h`.
/// Small `α` piles them up around `n` (a mirror); `α = 1` spreads them
/// evenly (chalk). It is normalised so that `∫ D(h) (n·h) dω = 1`: the
/// microfacets always cover exactly one unit of surface.
/// Source: Walter, Marschner, Li, Torrance, *Microfacet Models for
/// Refraction through Rough Surfaces*, EGSR 2007.
pub fn ggx_d(n_dot_h: f64, alpha: f64) -> f64 {
    let a2 = alpha * alpha;
    let d = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    a2 / (PI * d * d)
}

/// Smith's `Λ` for GGX: how much of the microsurface hides behind its own
/// bumps when seen at `cos θ = n_dot_x`.
/// `Λ = (−1 + √(1 + α² tan²θ)) / 2`.
pub fn smith_lambda(n_dot_x: f64, alpha: f64) -> f64 {
    let c2 = n_dot_x * n_dot_x;
    let tan2 = (1.0 - c2) / c2;
    (-1.0 + float::sqrt(1.0 + alpha * alpha * tan2)) / 2.0
}

/// Smith's height-correlated masking-shadowing `G₂ = 1 / (1 + Λ(v) + Λ(l))`:
/// the fraction of microfacets both lit by the light and seen by the eye.
/// Source: Heitz, *Understanding the Masking-Shadowing Function in
/// Microfacet-Based BRDFs*, JCGT 2014.
pub fn smith_g(n_dot_v: f64, n_dot_l: f64, alpha: f64) -> f64 {
    1.0 / (1.0 + smith_lambda(n_dot_v, alpha) + smith_lambda(n_dot_l, alpha))
}

/// The visibility term `V = G₂ / (4 (n·l)(n·v))`, written in the closed
/// form shaders use (Filament, eq. 15):
///
/// ```text
/// V = 0.5 / ( n·l · √((n·v)² (1 − α²) + α²) + n·v · √((n·l)² (1 − α²) + α²) )
/// ```
pub fn visibility(n_dot_v: f64, n_dot_l: f64, alpha: f64) -> f64 {
    let a2 = alpha * alpha;
    let gv = n_dot_l * float::sqrt(n_dot_v * n_dot_v * (1.0 - a2) + a2);
    let gl = n_dot_v * float::sqrt(n_dot_l * n_dot_l * (1.0 - a2) + a2);
    0.5 / (gv + gl)
}

/// Schlick's Fresnel approximation, per colour channel:
/// `F = F₀ + (1 − F₀)(1 − v·h)⁵`. At normal incidence it is `F₀`; at a
/// grazing angle every surface reflects everything.
/// Source: Schlick, *An Inexpensive BRDF Model for Physically-based
/// Rendering*, Computer Graphics Forum 1994.
pub fn schlick_f(f0: [f64; 3], v_dot_h: f64) -> [f64; 3] {
    let x = (1.0 - v_dot_h).clamp(0.0, 1.0);
    let x5 = x * x * x * x * x;
    [
        f0[0] + (1.0 - f0[0]) * x5,
        f0[1] + (1.0 - f0[1]) * x5,
        f0[2] + (1.0 - f0[2]) * x5,
    ]
}

/// Lambert's diffuse BRDF, `albedo / π`. The `π` is what makes a white
/// surface reflect exactly the light it receives, no more.
pub fn lambert(albedo: f64) -> f64 {
    albedo / PI
}

/// Diffuse transmission for thin translucent surfaces such as leaves and
/// paper: `albedo_t · max(−n·l, 0) / π`.
///
/// When light falls on the back of a thin sheet (`n·l < 0`), it enters the
/// far face by Lambert's cosine law (`−n·l`) and leaves the viewer's face
/// diffusely (`1 / π`) tinted by the leaf's transmitted colour `albedo_t`.
/// Zero when the light is on the front side (`n·l ≥ 0`).
pub fn diffuse_transmission(albedo_t: [f64; 3], n_dot_l: f64) -> [f64; 3] {
    let back = (-n_dot_l).max(0.0);
    if back <= 0.0 {
        return [0.0; 3];
    }
    let k = back / PI;
    [
        albedo_t[0].clamp(0.0, 1.0) * k,
        albedo_t[1].clamp(0.0, 1.0) * k,
        albedo_t[2].clamp(0.0, 1.0) * k,
    ]
}

/// The full BRDF `f(l, v)` of `material`, per RGB channel, for unit
/// vectors `n` (surface normal), `v` (toward the eye) and `l` (toward the
/// light). Zero when either the light or the eye is behind the surface.
///
/// Combines:
/// - **Base:** `(1 − F) · diffuse / π + D · V · F · ms`, where `D` and `V`
///   are isotropic GGX when `anisotropy == 0` or anisotropic GGX otherwise,
///   and `ms = multiscatter_scale(F₀, E_ss)` when `multiscatter` is enabled.
/// - **Sheen:** `sheen_color · charlie_d · neubelt_v`, attenuating the base
///   by `1 − max(sheen_color) · max(E_sheen(v), E_sheen(l))`.
/// - **Clearcoat:** dielectric GGX (IOR 1.5), attenuating everything beneath
///   by `1 − F_c`.
///
/// When all layered fields are off/zero this evaluates identically to the
/// base Cook-Torrance + Lambert model.
pub fn brdf(n: Vec3, v: Vec3, l: Vec3, material: &Material) -> [f64; 3] {
    let (t, b) = crate::pathtrace::basis(n);
    brdf_in_frame(n, t, b, v, l, material, None)
}

/// Like [`brdf`], with an explicit tangent frame `(t, b)` for anisotropy and
/// an optional precomputed directional-albedo `lut` (when `None`, falls back
/// to [`directional_albedo`] whenever `material.multiscatter` is `true`).
pub fn brdf_in_frame(
    n: Vec3,
    t: Vec3,
    b: Vec3,
    v: Vec3,
    l: Vec3,
    material: &Material,
    lut: Option<&Texture>,
) -> [f64; 3] {
    brdf_in_frame_channels(n, t, b, v, l, material, lut, None, None, None)
}

/// Shared Cook-Torrance + Lambert + sheen + clearcoat evaluator used by both
/// RGB [`brdf_in_frame`] and hero-wavelength spectral BSDF evaluation.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn brdf_in_frame_channels(
    n: Vec3,
    t: Vec3,
    b: Vec3,
    v: Vec3,
    l: Vec3,
    material: &Material,
    lut: Option<&Texture>,
    color_override: Option<&[f64; 3]>,
    sheen_override: Option<&[f64; 3]>,
    f_override: Option<&[f64; 3]>,
) -> [f64; 3] {
    let n_dot_v = n.dot(v);
    let n_dot_l = n.dot(l);
    if n_dot_v <= 0.0 || n_dot_l <= 0.0 {
        return [0.0; 3];
    }
    let Some(h) = (v + l).normalize() else {
        return [0.0; 3];
    };
    let n_dot_h = n.dot(h).clamp(0.0, 1.0);
    let v_dot_h = v.dot(h).clamp(0.0, 1.0);
    let r = f64::from(material.roughness).clamp(MIN_ROUGHNESS, 1.0);
    let a = r * r;
    let metallic = f64::from(material.metallic).clamp(0.0, 1.0);
    let color = color_override.copied().unwrap_or([
        f64::from(material.color[0]),
        f64::from(material.color[1]),
        f64::from(material.color[2]),
    ]);
    let df0 = dielectric_f0(f64::from(material.ior));
    let f0 = [
        df0 * (1.0 - metallic) + color[0] * metallic,
        df0 * (1.0 - metallic) + color[1] * metallic,
        df0 * (1.0 - metallic) + color[2] * metallic,
    ];
    let f = f_override
        .copied()
        .or_else(|| spectral_fresnel(material, v_dot_h))
        .unwrap_or_else(|| schlick_f(f0, v_dot_h));

    let aniso = f64::from(material.anisotropy).clamp(-1.0, 1.0);
    let dv = if aniso != 0.0 {
        let (tr, br) = rotate_tangent(t, b, f64::from(material.anisotropy_rotation));
        let (at, ab) = aniso_alphas(a, aniso);
        let d = ggx_d_aniso(n_dot_h, tr.dot(h), br.dot(h), at, ab);
        let vis = smith_v_aniso(
            n_dot_v,
            n_dot_l,
            tr.dot(v),
            br.dot(v),
            tr.dot(l),
            br.dot(l),
            at,
            ab,
        );
        d * vis
    } else {
        ggx_d(n_dot_h, a) * visibility(n_dot_v, n_dot_l, a)
    };

    let ms = if material.multiscatter {
        let e_ss = match lut {
            Some(tex) => sample_multiscatter_lut(tex, n_dot_v, r),
            None => directional_albedo(n_dot_v, r),
        };
        multiscatter_scale(f0, e_ss)
    } else {
        [1.0; 3]
    };

    let td = f64::from(material.transmission_diffuse).clamp(0.0, 1.0);
    let tr = f64::from(material.transmission).clamp(0.0, 1.0);
    let mut out = [0.0; 3];
    for k in 0..3 {
        let diffuse = lambert(color[k] * (1.0 - metallic) * (1.0 - tr) * (1.0 - td));
        out[k] = (1.0 - f[k]) * diffuse + dv * f[k] * ms[k];
    }

    let sheen = sheen_override.copied().unwrap_or([
        f64::from(material.sheen_color[0]).clamp(0.0, 1.0),
        f64::from(material.sheen_color[1]).clamp(0.0, 1.0),
        f64::from(material.sheen_color[2]).clamp(0.0, 1.0),
    ]);
    let sheen_max = sheen[0].max(sheen[1]).max(sheen[2]);
    if sheen_max > 0.0 {
        let sr = f64::from(material.sheen_roughness).clamp(MIN_ROUGHNESS, 1.0);
        let sv = charlie_d(n_dot_h, sr) * neubelt_v(n_dot_v, n_dot_l);
        let e_s = sheen_albedo_approx(n_dot_v, sr).max(sheen_albedo_approx(n_dot_l, sr));
        let atten = (1.0 - sheen_max * e_s).clamp(0.0, 1.0);
        for k in 0..3 {
            out[k] = out[k] * atten + sheen[k] * sv;
        }
    }

    let coat = f64::from(material.clearcoat).clamp(0.0, 1.0);
    if coat > 0.0 {
        let (fc_lobe, fc) = clearcoat_lobe(
            n_dot_v,
            n_dot_l,
            n_dot_h,
            v_dot_h,
            coat,
            f64::from(material.clearcoat_roughness),
        );
        let atten = 1.0 - fc;
        for c in &mut out {
            *c = *c * atten + fc_lobe;
        }
    }

    out
}

/// Luminance (nits) a surface sends to the eye when it sits inside an even,
/// all-around glow that puts `lux` on any surface: bounced light from the
/// walls of a room. Such an environment has radiance `L = E / π` in every
/// direction, and the surface returns a fraction of it equal to its
/// *directional albedo*: the diffuse part `(1 − F) · albedo` plus a
/// mirror-like part `F`, with Fresnel taken at the viewing angle,
/// `F = schlick_f(F₀, n·v)`. Sheen and clearcoat layers layer on top in the
/// same order as [`brdf`].
pub fn ambient(material: &Material, n_dot_v: f64, lux: f64) -> [f64; 3] {
    let nv = n_dot_v.clamp(0.0, 1.0);
    let metallic = f64::from(material.metallic).clamp(0.0, 1.0);
    let color = [
        f64::from(material.color[0]),
        f64::from(material.color[1]),
        f64::from(material.color[2]),
    ];
    let df0 = dielectric_f0(f64::from(material.ior));
    let f0 = [
        df0 * (1.0 - metallic) + color[0] * metallic,
        df0 * (1.0 - metallic) + color[1] * metallic,
        df0 * (1.0 - metallic) + color[2] * metallic,
    ];
    let f = spectral_fresnel(material, nv).unwrap_or_else(|| schlick_f(f0, nv));
    let radiance = lux / PI;
    let mut out = [0.0; 3];
    for k in 0..3 {
        out[k] = (1.0 - f[k]) * color[k] * (1.0 - metallic) + f[k];
    }
    let sheen = [
        f64::from(material.sheen_color[0]).clamp(0.0, 1.0),
        f64::from(material.sheen_color[1]).clamp(0.0, 1.0),
        f64::from(material.sheen_color[2]).clamp(0.0, 1.0),
    ];
    let sheen_max = sheen[0].max(sheen[1]).max(sheen[2]);
    if sheen_max > 0.0 {
        let sr = f64::from(material.sheen_roughness).clamp(MIN_ROUGHNESS, 1.0);
        let e_s = sheen_albedo_approx(nv, sr);
        let atten = (1.0 - sheen_max * e_s).clamp(0.0, 1.0);
        for k in 0..3 {
            out[k] = out[k] * atten + sheen[k] * e_s;
        }
    }
    let coat = f64::from(material.clearcoat).clamp(0.0, 1.0);
    if coat > 0.0 {
        let fc = schlick_f([DIELECTRIC_F0; 3], nv)[0] * coat;
        for c in &mut out {
            *c = *c * (1.0 - fc) + fc;
        }
    }
    for c in &mut out {
        *c *= radiance;
    }
    out
}

/// The intensity of a bare bulb giving `lumens` evenly in all directions:
/// `I = Φ / 4π` candela (a sphere is 4π steradians).
pub fn point_candela(lumens: f64) -> f64 {
    lumens / (4.0 * PI)
}

/// The intensity of a spot that puts all its `lumens` into a cone of
/// half-angle `outer`: `I = Φ / (2π (1 − cos outer))` candela, since that
/// cone is `2π (1 − cos outer)` steradians. Narrow the cone and the same
/// flux is concentrated: the beam gets brighter.
pub fn spot_candela(lumens: f64, outer: f64) -> f64 {
    let solid_angle = 2.0 * PI * (1.0 - float::cos(outer));
    if solid_angle <= 0.0 {
        0.0
    } else {
        lumens / solid_angle
    }
}

/// The smooth cut-off at a light's `range`:
/// `(clamp(1 − (d/r)⁴, 0, 1))²` (Karis, *Real Shading in Unreal Engine 4*,
/// 2013). Near the light it is 1, so the inverse-square law is untouched;
/// it reaches exactly 0 at `range`. A range of `0` or infinity means no
/// cut-off.
pub fn range_window(distance: f64, range: f64) -> f64 {
    if !(range.is_finite() && range > 0.0) {
        return 1.0;
    }
    let x = distance / range;
    let w = (1.0 - x * x * x * x).clamp(0.0, 1.0);
    w * w
}

/// How much of a spot's beam reaches direction `cos_angle` off its axis:
/// 1 inside `inner`, 0 outside `outer`, and a smooth ramp
/// `t²`, `t = (cos θ − cos outer) / (cos inner − cos outer)`, between.
pub fn spot_cone(cos_angle: f64, inner: f64, outer: f64) -> f64 {
    let cos_outer = float::cos(outer);
    let cos_inner = float::cos(inner.min(outer));
    if cos_angle <= cos_outer {
        return 0.0;
    }
    let span = (cos_inner - cos_outer).max(1e-4);
    let t = ((cos_angle - cos_outer) / span).clamp(0.0, 1.0);
    t * t
}

/// Karis (2013) representative-point specular direction and GGX energy
/// normalisation factor `(α / α')²` for a spherical area light centred at
/// `center` with `radius` metres, seen from `point` with unit `normal` and
/// unit `view` direction.
///
/// The specular reflection ray `R = reflect(-V, N)` is snapped to the closest
/// point on the sphere, and the GGX width `α` is broadened by `r / (2d)` so
/// total reflected energy stays conserved from contact out to the far field.
pub fn sphere_light_representative_point(
    point: Vec3,
    normal: Vec3,
    view: Vec3,
    center: Vec3,
    radius: f64,
    alpha: f64,
) -> (Vec3, f64) {
    let to_light = center - point;
    let d = to_light.length().max(1e-6);
    let r = radius.max(0.0);
    let r_dir = normal * (2.0 * normal.dot(view)) - view;
    let center_to_ray = r_dir * to_light.dot(r_dir) - to_light;
    let ctr_len = center_to_ray.length();
    let closest = if ctr_len > 1e-12 {
        to_light + center_to_ray * (r / ctr_len).clamp(0.0, 1.0)
    } else {
        to_light
    };
    let l_rep = closest.normalize().unwrap_or_else(|| to_light * (1.0 / d));
    let a = simbiguity_math::clamp_f64(alpha, MIN_ROUGHNESS * MIN_ROUGHNESS, 1.0);
    let a_prime = simbiguity_math::clamp_f64(a + r / (2.0 * d), a, 1.0);
    let ratio = a / a_prime;
    (l_rep, ratio * ratio)
}

/// Horizon-clipped diffuse illuminance (lux) from a uniform spherical light of
/// `lumens` and `radius` metres at `center` on a surface at `point` facing unit
/// `normal` (Lagarde & de Rousiers, *Moving Frostbite to PBR*, 2014).
///
/// When the whole sphere lies above the surface horizon (`cos θ ≥ r / d`),
/// this equals the exact point-light formula `Φ / (4π d²) · cos θ`; near the
/// horizon it transitions smoothly to zero without a hard terminator.
pub fn sphere_light_irradiance(
    point: Vec3,
    normal: Vec3,
    center: Vec3,
    radius: f64,
    lumens: f64,
    range: f64,
) -> f64 {
    let to_light = center - point;
    let d2 = to_light.length_squared();
    let d = float::sqrt(d2);
    if d <= 1e-9 || lumens <= 0.0 {
        return 0.0;
    }
    let r = radius.max(0.0);
    let l = to_light * (1.0 / d);
    let cos_t = normal.dot(l);
    let h = d / r.max(1e-9);
    let form_factor = if r <= 1e-9 || cos_t * h >= 1.0 {
        // Sphere lies wholly above the horizon: exact F = (r/d)² · cos θ.
        let sin_s = (r / d).min(1.0);
        sin_s * sin_s * cos_t.max(0.0)
    } else if cos_t * h <= -1.0 {
        0.0
    } else {
        // Partially below horizon (Snyder / Frostbite exact sphere form factor).
        let x = float::sqrt((h * h - 1.0).max(0.0));
        let y = (-x * (cos_t / float::sqrt((1.0 - cos_t * cos_t).max(1e-12)))).clamp(-1.0, 1.0);
        let sin_t = float::sqrt((1.0 - cos_t * cos_t).max(0.0));
        let term1 = cos_t * float::acos(y) - x * sin_t * float::sqrt((1.0 - y * y).max(0.0));
        let term2 = float::atan(sin_t * float::sqrt((1.0 - y * y).max(0.0)) / x.max(1e-9));
        ((term1 / (h * h) + term2) / PI).clamp(0.0, 1.0)
    };
    let e = if r <= 1e-9 {
        point_candela(lumens) * cos_t.max(0.0) / d2
    } else {
        // L_emit = Φ / (4π² r²), E = π · L_emit · F = (Φ / (4π r²)) · F.
        (point_candela(lumens) / (r * r)) * form_factor
    };
    e * range_window(d, range)
}

/// Illuminance in lux that `light` puts on a surface at `point` facing
/// `normal` (unit): the light's intensity times the cosine of its slant,
/// divided by the squared distance (the inverse-square law),
/// `E = I · cos θ / d²`. A sun gives `lux · cos θ` everywhere.
/// Area lights use exact horizon-clipped sphere irradiance or LTC polygon
/// form factors. Light from behind the surface gives nothing.
pub fn illuminance(light: &LightSource, point: Vec3, normal: Vec3) -> f64 {
    illuminance_with_ies(light, point, normal, &[])
}

/// Like [`illuminance`], applying any [`crate::IesId`] photometric profile
/// registered in `ies_profiles`.
pub fn illuminance_with_ies(
    light: &LightSource,
    point: Vec3,
    normal: Vec3,
    ies_profiles: &[IesProfile],
) -> f64 {
    illuminance_with_ies_cached(light, point, normal, ies_profiles, &[])
}

/// Like [`illuminance_with_ies`], using optional precomputed `ies_avg_cd[i] =
/// ies_profiles[i].total_lumens() / (4 * PI)` to avoid repeating the 180-step
/// spherical flux quadrature on every shadow ray.
pub(crate) fn illuminance_with_ies_cached(
    light: &LightSource,
    point: Vec3,
    normal: Vec3,
    ies_profiles: &[IesProfile],
    ies_avg_cd: &[f64],
) -> f64 {
    match light.without_spectrum() {
        LightSource::Sun { direction, lux, .. } => lux * normal.dot(direction).max(0.0),
        LightSource::Point {
            position,
            lumens,
            range,
            ..
        } => {
            let to_light = position - point;
            let d2 = to_light.length_squared();
            let d = float::sqrt(d2);
            if d <= 0.0 {
                return 0.0;
            }
            let cos = normal.dot(to_light * (1.0 / d)).max(0.0);
            point_candela(lumens) * cos / d2 * range_window(d, range)
        }
        LightSource::Spot {
            position,
            direction,
            lumens,
            inner,
            outer,
            range,
            ..
        } => {
            let to_light = position - point;
            let d2 = to_light.length_squared();
            let d = float::sqrt(d2);
            if d <= 0.0 {
                return 0.0;
            }
            let l = to_light * (1.0 / d);
            let cos = normal.dot(l).max(0.0);
            let cone = spot_cone(-l.dot(direction), inner, outer);
            spot_candela(lumens, outer) * cone * cos / d2 * range_window(d, range)
        }
        LightSource::Projector {
            position,
            direction,
            lux,
            throw,
            half_width,
            half_height,
            range,
            ..
        } => {
            let d = (position - point).length();
            crate::projector::illuminance(
                position,
                direction,
                lux,
                throw,
                half_width,
                half_height,
                point,
                normal,
            ) * range_window(d, range)
        }
        LightSource::Area {
            position,
            shape,
            lumens,
            range,
            axis,
            ies,
            ..
        } => {
            if lumens <= 0.0 {
                return 0.0;
            }
            let to_light = position - point;
            let d2 = to_light.length_squared();
            if d2 <= 1e-18 || (range.is_finite() && range > 0.0 && d2 >= range * range) {
                return 0.0;
            }
            let d = float::sqrt(d2);
            let base = match shape {
                LightShape::Point => {
                    let cos = normal.dot(to_light * (1.0 / d)).max(0.0);
                    point_candela(lumens) * cos / d2 * range_window(d, range)
                }
                LightShape::Sphere { radius } => {
                    if to_light.dot(normal) <= -radius {
                        0.0
                    } else {
                        sphere_light_irradiance(point, normal, position, radius, lumens, range)
                    }
                }
                LightShape::Tube {
                    axis: tube_axis,
                    length,
                    radius,
                } => {
                    let r = radius.max(1e-4);
                    let len = length.max(1e-3);
                    let radiance = lumens / (2.0 * PI * PI * r * len);
                    let (hr, hu) =
                        crate::ltc::tube_ribbon_axes(point, position, tube_axis, len * 0.5, r);
                    ltc_rect_irradiance(point, normal, position, hr, hu, radiance, true)
                        * range_window(d, range)
                }
                LightShape::Rect {
                    right,
                    up,
                    width,
                    height,
                } => {
                    let w = width.max(1e-3);
                    let h = height.max(1e-3);
                    let radiance = lumens / (PI * w * h);
                    let hr = right.normalize().unwrap_or(Vec3::X) * (w * 0.5);
                    let hu = up.normalize().unwrap_or(Vec3::Y) * (h * 0.5);
                    ltc_rect_irradiance(point, normal, position, hr, hu, radiance, false)
                        * range_window(d, range)
                }
            };
            if base <= 0.0 {
                return 0.0;
            }
            let Some(ies_id) = ies else {
                return base;
            };
            let idx = ies_id.0 as usize;
            let Some(prof) = ies_profiles.get(idx) else {
                return base;
            };
            base * ies_multiplier(prof, ies_avg_cd.get(idx).copied(), point, position, d, axis)
        }
        #[cfg(feature = "spectral-shading")]
        LightSource::Spectral { .. } => 0.0,
    }
}

#[inline]
fn ies_multiplier(
    prof: &IesProfile,
    avg_cd: Option<f64>,
    point: Vec3,
    position: Vec3,
    d: f64,
    axis: Vec3,
) -> f64 {
    let from_light = (point - position) * (1.0 / d);
    let aim = axis.normalize().unwrap_or(-Vec3::Y);
    let cos_theta = from_light.dot(aim).clamp(-1.0, 1.0);
    let theta = float::acos(cos_theta);
    let phi = if prof.horizontal_angles_deg.len() <= 1 {
        0.0
    } else {
        let (tx, ty) = crate::pathtrace::basis(aim);
        float::atan2(from_light.dot(ty), from_light.dot(tx))
    };
    match avg_cd {
        Some(cd) if cd > 1e-12 => prof.candela_at(theta, phi) / cd,
        Some(_) => 0.0,
        None => prof.normalized_multiplier(theta, phi),
    }
}

/// A camera's exposure as a multiplier from luminance (cd/m²) to pixel
/// value: `1 / (1.2 · 2^EV₁₀₀)`. The 1.2 is the standard factor for a
/// saturation-based sensor at ISO 100 (Lagarde & de Rousiers, *Moving
/// Frostbite to PBR*, 2014). At EV 0 one pixel unit is 1.2 nits.
pub fn exposure(ev100: f64) -> f64 {
    1.0 / (1.2 * float::exp(ev100 * core::f64::consts::LN_2))
}

/// Reference sodium D-line wavelength (589.3 nm) at which catalog indices of
/// refraction are tabulated, in micrometres.
pub const FRAUNHOFER_D_UM: f64 = 0.5893;

/// Refracts unit direction `v` (pointing *away* from the hit point into the
/// incident medium) across surface normal `n` using Snell's law, with
/// `eta = n_from / n_to`. Returns `None` on total internal reflection.
pub fn refract(v: Vec3, n: Vec3, eta: f64) -> Option<Vec3> {
    if !eta.is_finite() || eta <= 0.0 {
        return None;
    }
    let mut cos_i = n.dot(v);
    let mut normal = n;
    if cos_i < 0.0 {
        cos_i = -cos_i;
        normal = -n;
    }
    let cos_i = cos_i.clamp(0.0, 1.0);
    let sin2_t = eta * eta * (1.0 - cos_i * cos_i).max(0.0);
    if sin2_t >= 1.0 {
        return None;
    }
    let cos_t = float::sqrt((1.0 - sin2_t).max(0.0));
    (-v * eta + normal * (eta * cos_i - cos_t)).normalize()
}

/// Critical angle (radians) for total internal reflection when light travels
/// from a denser medium `n_from` into a rarer medium `n_to`:
/// `θ_c = arcsin(n_to / n_from)`. Returns `None` when `n_from ≤ n_to`.
pub fn critical_angle(n_from: f64, n_to: f64) -> Option<f64> {
    if !(n_from.is_finite() && n_to.is_finite() && n_to > 0.0 && n_from > n_to) {
        return None;
    }
    Some(float::asin((n_to / n_from).clamp(0.0, 1.0)))
}

/// Exact unpolarised dielectric Fresnel reflectance (Born & Wolf) for cosine
/// of incidence `cos_i` from medium `eta_i` into medium `eta_t`. Returns
/// `1.0` at or beyond the critical angle (total internal reflection).
pub fn fresnel_dielectric_exact(cos_i: f64, eta_i: f64, eta_t: f64) -> f64 {
    if !(cos_i.is_finite() && eta_i.is_finite() && eta_t.is_finite() && eta_i > 0.0 && eta_t > 0.0)
    {
        return 1.0;
    }
    let ci = float::abs(cos_i).clamp(0.0, 1.0);
    let sin_i = float::sqrt((1.0 - ci * ci).max(0.0));
    let sin_t = (eta_i / eta_t) * sin_i;
    if sin_t >= 1.0 {
        return 1.0;
    }
    let ct = float::sqrt((1.0 - sin_t * sin_t).max(0.0));
    let r_par = (eta_t * ci - eta_i * ct) / (eta_t * ci + eta_i * ct);
    let r_perp = (eta_i * ci - eta_t * ct) / (eta_i * ci + eta_t * ct);
    0.5 * (r_par * r_par + r_perp * r_perp)
}

/// Rough dielectric microfacet transmission BTDF `f_t(l, v)` (Walter,
/// Marschner, Li, Torrance, EGSR 2007, eq. 21) for unit normal `n`, view
/// direction `v` on the incident side (`n·v > 0`, index `eta_i`), light
/// direction `l` on the transmitted side (`n·l < 0`, index `eta_t`), and
/// GGX roughness width `a`.
pub fn ggx_transmission(n: Vec3, v: Vec3, l: Vec3, eta_i: f64, eta_t: f64, a: f64) -> f64 {
    let n_dot_v = n.dot(v);
    let n_dot_l = n.dot(l);
    if n_dot_v <= 0.0 || n_dot_l >= 0.0 || eta_i <= 0.0 || eta_t <= 0.0 {
        return 0.0;
    }
    let Some(mut h) = (v * eta_i + l * eta_t).normalize() else {
        return 0.0;
    };
    if n.dot(h) < 0.0 {
        h = -h;
    }
    let v_dot_h = v.dot(h);
    let l_dot_h = l.dot(h);
    if v_dot_h * l_dot_h >= 0.0 {
        return 0.0;
    }
    let n_dot_h = n.dot(h).clamp(0.0, 1.0);
    let f = fresnel_dielectric_exact(v_dot_h, eta_i, eta_t);
    let d = ggx_d(n_dot_h, a);
    let g = smith_g(n_dot_v, -n_dot_l, a);
    let denom = eta_i * v_dot_h + eta_t * l_dot_h;
    let denom2 = denom * denom;
    if denom2 <= 1e-24 {
        return 0.0;
    }
    let factor = float::abs(v_dot_h * l_dot_h) / (n_dot_v * (-n_dot_l));
    factor * eta_t * eta_t * (1.0 - f) * g * d / denom2
}

/// Beer–Lambert volumetric transmittance `T = exp(−σ_a · d)` per linear RGB
/// channel for absorption coefficients `sigma_a` (`m⁻¹`) over path length
/// `distance` (metres).
pub fn beer_lambert(sigma_a: [f64; 3], distance: f64) -> [f64; 3] {
    let d = distance.max(0.0);
    if d == 0.0 || !d.is_finite() {
        return if d == 0.0 {
            [1.0; 3]
        } else {
            [
                if sigma_a[0] > 0.0 { 0.0 } else { 1.0 },
                if sigma_a[1] > 0.0 { 0.0 } else { 1.0 },
                if sigma_a[2] > 0.0 { 0.0 } else { 1.0 },
            ]
        };
    }
    [
        float::exp(-sigma_a[0].max(0.0) * d),
        float::exp(-sigma_a[1].max(0.0) * d),
        float::exp(-sigma_a[2].max(0.0) * d),
    ]
}

/// Converts glTF `KHR_materials_volume` `attenuation_color` (linear RGB
/// transmittance at `attenuation_distance` metres) into Beer–Lambert
/// absorption coefficients `σ_a = −ln(c) / d` (`m⁻¹`).
pub fn attenuation_to_sigma_a(attenuation_color: [f64; 3], attenuation_distance: f64) -> [f64; 3] {
    if !attenuation_distance.is_finite() || attenuation_distance <= 0.0 {
        return [0.0; 3];
    }
    let mut out = [0.0; 3];
    for c in 0..3 {
        let v = attenuation_color[c];
        out[c] = if v >= 1.0 {
            0.0
        } else {
            -float::ln(v.clamp(1e-6, 1.0)) / attenuation_distance
        };
    }
    out
}

/// Cauchy's two-term dispersion equation `n(λ) = a + b / λ²`, where `b` is in
/// square micrometres (`µm²`) and `wavelength_nm` is the vacuum wavelength in
/// nanometres.
pub fn cauchy_ior(a: f64, b_um2: f64, wavelength_nm: f64) -> f64 {
    if !wavelength_nm.is_finite() || wavelength_nm <= 0.0 {
        return a;
    }
    let lam_um = wavelength_nm * 1e-3;
    a + b_um2 / (lam_um * lam_um)
}

/// Index of refraction at `wavelength_nm` anchored to `ior_d` at the sodium D
/// line (589.3 nm) with Cauchy dispersion slope `b_um2` (`µm²`):
/// `n(λ) = ior_d + b · (1/λ² − 1/0.5893²)`.
pub fn dispersed_ior(ior_d: f64, b_um2: f64, wavelength_nm: f64) -> f64 {
    if b_um2 == 0.0 || !b_um2.is_finite() {
        return ior_d;
    }
    let a = ior_d - b_um2 / (FRAUNHOFER_D_UM * FRAUNHOFER_D_UM);
    cauchy_ior(a, b_um2, wavelength_nm).max(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn up() -> Vec3 {
        Vec3::Y
    }

    fn bulb(lumens: f64, y: f64) -> LightSource {
        LightSource::Point {
            position: Vec3::new(0.0, y, 0.0),
            lumens,
            range: f64::INFINITY,
            color: [1.0; 3],
        }
    }

    /// A direction on the upper hemisphere from polar angle `theta` (from
    /// +Y) and azimuth `phi`.
    fn dir(theta: f64, phi: f64) -> Vec3 {
        let (s, c) = float::sin_cos(theta);
        let (sp, cp) = float::sin_cos(phi);
        Vec3::new(s * cp, c, s * sp)
    }

    /// The inverse-square law: move a bulb twice as far from the floor and
    /// the floor gets a quarter of the light, because the same light is
    /// spread over a sphere with four times the area (4π·(2d)² = 4·4πd²).
    #[test]
    fn point_light_inverse_square() {
        let near = illuminance(&bulb(800.0, 1.0), Vec3::ZERO, up());
        let far = illuminance(&bulb(800.0, 2.0), Vec3::ZERO, up());
        assert!((far / near - 0.25).abs() <= 1e-9, "ratio {}", far / near);
    }

    /// A 1000 lumen bulb shines 1000 / 4π ≈ 79.577 candela in every
    /// direction, so a surface 1 m away, facing it squarely, receives
    /// E = 79.577 / 1² = 79.577 lux: about the light of a dim living room.
    #[test]
    fn point_light_lux_at_one_metre() {
        let e = illuminance(&bulb(1000.0, 1.0), Vec3::ZERO, up());
        assert!((e - 79.577).abs() <= 1e-3, "got {e}");
        assert!((point_candela(1000.0) - 79.577_471_545_947_67).abs() < 1e-9);
    }

    /// Tilt the surface and it catches less light: a bulb 1 m away at 60°
    /// off the normal gives cos 60° = half the head-on illuminance
    /// (Lambert's cosine law).
    #[test]
    fn slanted_surface_catches_cosine_of_the_light() {
        let head_on = illuminance(&bulb(1000.0, 1.0), Vec3::ZERO, up());
        let tilted = dir(60f64.to_radians(), 0.0);
        let slant = illuminance(&bulb(1000.0, 1.0), Vec3::ZERO, tilted);
        assert!((slant / head_on - 0.5).abs() < 1e-12);
        let away = illuminance(&bulb(1000.0, 1.0), Vec3::ZERO, -up());
        assert_eq!(away, 0.0, "light from behind lights nothing");
    }

    /// The sun is so far away that only its angle matters: 100 000 lx of
    /// summer sun at 30° above the horizon puts sin 30° = 50 000 lx on flat
    /// ground, wherever the ground is.
    #[test]
    fn sun_lux_follows_its_elevation() {
        let sun = LightSource::Sun {
            direction: dir(60f64.to_radians(), 0.0),
            lux: 100_000.0,
            color: [1.0; 3],
        };
        let here = illuminance(&sun, Vec3::ZERO, up());
        let there = illuminance(&sun, Vec3::new(500.0, 0.0, -30.0), up());
        assert!((here - 50_000.0).abs() < 1e-6);
        assert_eq!(here, there);
    }

    /// White furnace test for diffuse: a perfectly white Lambert surface
    /// under uniform light reflects exactly what it receives. Summing
    /// f · cos θ over the whole hemisphere of directions
    /// (∫ (1/π) cos θ dω = 1) must give an albedo of 1, which is why the
    /// Lambert BRDF divides by π.
    #[test]
    fn lambert_white_furnace() {
        let (nt, np) = (256, 32);
        let (dt, dp) = (PI / 2.0 / nt as f64, 2.0 * PI / np as f64);
        let mut sum = 0.0;
        for i in 0..nt {
            let t = (i as f64 + 0.5) * dt;
            let (s, c) = float::sin_cos(t);
            for _ in 0..np {
                sum += lambert(1.0) * c * s * dt * dp;
            }
        }
        assert!((sum - 1.0).abs() <= 1e-3, "albedo {sum}");
    }

    /// GGX is a proper distribution: its microfacets, projected onto the
    /// surface, cover exactly one unit of area (∫ D(h) cos θh dω = 1) for
    /// every roughness. Checked by summing D · cos θ · sin θ over a fine
    /// grid of polar angles (the azimuth contributes 2π), and at the peak,
    /// where D(n) = 1 / (π α²).
    #[test]
    fn ggx_microfacets_cover_the_surface_once() {
        for r in [0.3, 0.6, 1.0] {
            let a = alpha(r);
            let n = 20_000;
            let dt = PI / 2.0 / n as f64;
            let mut sum = 0.0;
            for i in 0..n {
                let (s, c) = float::sin_cos((i as f64 + 0.5) * dt);
                sum += ggx_d(c, a) * c * s * dt * 2.0 * PI;
            }
            assert!((sum - 1.0).abs() < 1e-6, "roughness {r}: {sum}");
            assert!((ggx_d(1.0, a) - 1.0 / (PI * a * a)).abs() < 1e-9);
        }
    }

    /// White furnace test for specular: a white mirror-like metal (F₀ = 1)
    /// can never reflect more light than falls on it. For every roughness
    /// from 0.05 to 1 and several viewing angles, the directional albedo
    /// ∫ f · cos θl dωl is estimated by sampling light directions where GGX
    /// puts its microfacets, on a fixed (deterministic) grid, and must stay
    /// at or below 1. Single-scatter models lose a little energy at high
    /// roughness; they must never gain it.
    #[test]
    fn ggx_white_furnace_never_gains_energy() {
        let n = up();
        let (nu, nv) = (256, 64);
        let mut min_albedo = f64::INFINITY;
        for step in 1..=20 {
            let roughness = step as f64 * 0.05;
            let m = Material::pbr([1.0; 3], roughness as f32, 1.0);
            let a = alpha(f64::from(m.roughness));
            for view_deg in [0.0, 30.0, 60.0, 80.0] {
                let v = dir(f64::to_radians(view_deg), 0.3);
                let mut sum = 0.0;
                for i in 0..nu {
                    let u1 = (i as f64 + 0.5) / nu as f64;
                    let ch = float::sqrt((1.0 - u1) / (1.0 + (a * a - 1.0) * u1));
                    let th = float::acos(ch);
                    for j in 0..nv {
                        let h = dir(th, 2.0 * PI * (j as f64 + 0.5) / nv as f64);
                        let vh = v.dot(h);
                        if vh <= 0.0 {
                            continue;
                        }
                        let l = h * (2.0 * vh) - v;
                        let nl = n.dot(l);
                        if nl <= 0.0 {
                            continue;
                        }
                        let pdf = ggx_d(ch, a) * ch / (4.0 * vh);
                        sum += brdf(n, v, l, &m)[0] * nl / pdf;
                    }
                }
                let albedo = sum / (nu * nv) as f64;
                assert!(
                    albedo <= 1.0,
                    "roughness {roughness}, view {view_deg}°: albedo {albedo}"
                );
                min_albedo = min_albedo.min(albedo);
                if roughness <= 0.3 {
                    assert!(albedo > 0.9, "a smooth metal reflects nearly all");
                }
            }
        }
        // The worst loss (fully rough, grazing view) is real but bounded.
        assert!(min_albedo > 0.2, "lowest albedo {min_albedo}");
    }

    /// Helmholtz reciprocity: light bouncing from l to v follows the same
    /// path backwards from v to l, so a physical BRDF must give
    /// f(l, v) = f(v, l). Checked for rough and smooth, metal and
    /// non-metal, at many pairs of directions.
    #[test]
    fn brdf_is_reciprocal() {
        let n = up();
        let materials = [
            Material::pbr([0.45, 0.3, 0.18], 0.75, 0.0),
            Material::pbr([0.91, 0.78, 0.42], 0.2, 1.0),
            Material::pbr([0.8, 0.8, 0.78], 0.9, 0.0),
            Material::pbr([0.5, 0.5, 0.5], 0.05, 0.5),
        ];
        for m in &materials {
            for i in 0..12 {
                for j in 0..12 {
                    let a = dir(0.07 + i as f64 * 0.12, i as f64 * 0.9);
                    let b = dir(0.05 + j as f64 * 0.125, 2.0 + j as f64 * 0.7);
                    let (f_ab, f_ba) = (brdf(n, a, b, m), brdf(n, b, a, m));
                    for k in 0..3 {
                        assert!((f_ab[k] - f_ba[k]).abs() <= 1e-12);
                    }
                }
            }
        }
    }

    /// Fresnel: a non-metal reflects 4 % looking straight on, and
    /// everything at a grazing angle. That is why a lake mirrors the far
    /// shore but lets you see the bottom at your feet.
    #[test]
    fn schlick_fresnel_from_four_percent_to_mirror() {
        assert_eq!(schlick_f([0.04; 3], 1.0), [0.04; 3]);
        assert_eq!(schlick_f([0.04; 3], 0.0), [1.0; 3]);
        let mid = schlick_f([0.04; 3], 0.5)[0];
        assert!((mid - (0.04 + 0.96 / 32.0)).abs() < 1e-15);
    }

    /// A metal has no diffuse colour: lit from one side and viewed from
    /// far away from the mirror direction, a rough brass ball is much
    /// darker than rough wood, while near the mirror direction brass is
    /// brighter.
    #[test]
    fn metals_reflect_instead_of_scattering() {
        let n = up();
        let brass = Material::pbr([0.91, 0.78, 0.42], 0.3, 1.0);
        let wood = Material::pbr([0.45, 0.3, 0.18], 0.3, 0.0);
        let l = dir(0.6, 0.0);
        let off = dir(0.3, PI * 0.5);
        assert!(brdf(n, off, l, &brass)[0] < brdf(n, off, l, &wood)[0]);
        let mirror = dir(0.6, PI);
        assert!(brdf(n, mirror, l, &brass)[0] > brdf(n, mirror, l, &wood)[0]);
        assert_eq!(brdf(n, -n, l, &wood), [0.0; 3], "eye behind the surface");
    }

    /// A spot lamp throws no light at all outside its outer cone: a
    /// point 60° off the axis of a 30° spot is exactly dark.
    #[test]
    fn spot_outside_cone_is_dark() {
        let spot = LightSource::Spot {
            position: Vec3::new(0.0, 2.0, 0.0),
            direction: -Vec3::Y,
            lumens: 500.0,
            inner: 20f64.to_radians(),
            outer: 30f64.to_radians(),
            range: f64::INFINITY,
            color: [1.0; 3],
        };
        let off_axis = Vec3::new(2.0 * 60f64.to_radians().tan(), 0.0, 0.0);
        let e = illuminance(&spot, off_axis, up());
        assert!(e.abs() <= 1e-12, "got {e}");
    }

    /// Inside its inner cone a spot is a point light that squeezed all its
    /// flux into the cone: I = Φ / (2π (1 − cos outer)). 500 lm in a 30°
    /// cone is 500 / (2π · 0.134) ≈ 594 cd, so 2 m straight below it
    /// gets 594 / 4 ≈ 148.5 lux, far more than the same bulb bare
    /// (500/4π/4 ≈ 9.9 lux).
    #[test]
    fn spot_concentrates_its_flux_in_the_cone() {
        let spot = LightSource::Spot {
            position: Vec3::new(0.0, 2.0, 0.0),
            direction: -Vec3::Y,
            lumens: 500.0,
            inner: 20f64.to_radians(),
            outer: 30f64.to_radians(),
            range: f64::INFINITY,
            color: [1.0; 3],
        };
        let i = 500.0 / (2.0 * PI * (1.0 - 30f64.to_radians().cos()));
        let e = illuminance(&spot, Vec3::ZERO, up());
        assert!((e - i / 4.0).abs() < 1e-9);
        assert!((e - 148.5).abs() < 0.5);
        let bare = illuminance(&bulb(500.0, 2.0), Vec3::ZERO, up());
        assert!(e > 10.0 * bare);
        // Halfway between the cones the beam is fading, not off.
        let c = spot_cone(
            25f64.to_radians().cos(),
            20f64.to_radians(),
            30f64.to_radians(),
        );
        assert!(c > 0.0 && c < 1.0);
    }

    /// A light's range only trims the far tail: it is exactly 1 at the
    /// light, (1 − 0.2⁴)² = 0.99680 at a fifth of the range (within a third
    /// of a percent of the pure inverse-square law), and exactly 0 at and
    /// beyond it.
    #[test]
    fn range_window_cuts_off_smoothly() {
        assert_eq!(range_window(0.0, 10.0), 1.0);
        assert!((range_window(2.0, 10.0) - 0.996_802_56).abs() < 1e-12);
        assert_eq!(range_window(10.0, 10.0), 0.0);
        assert_eq!(range_window(25.0, 10.0), 0.0);
        assert_eq!(range_window(1e9, f64::INFINITY), 1.0);
        assert_eq!(range_window(1e9, 0.0), 1.0);
        let mut b = bulb(800.0, 12.0);
        if let LightSource::Point { range, .. } = &mut b {
            *range = 10.0;
        }
        assert_eq!(illuminance(&b, Vec3::ZERO, up()), 0.0);
    }

    /// Inside an even glow of 100 lux the surroundings have a luminance of
    /// 100 / π ≈ 31.8 nits. A perfect white mirror (F₀ = 1) returns all of
    /// it; polished brass looked at head-on returns its reflectance (0.91
    /// red); and a white non-metal returns all of it too, split between
    /// diffuse and its 4 % sheen, so no energy is made or lost.
    #[test]
    fn ambient_room_light_is_reflected_not_created() {
        let l = 100.0 / PI;
        let mirror = ambient(&Material::pbr([1.0; 3], 0.1, 1.0), 1.0, 100.0);
        assert!((mirror[0] - l).abs() < 1e-9);
        let brass = ambient(&Material::pbr([0.91, 0.78, 0.42], 0.2, 1.0), 1.0, 100.0);
        assert!((brass[0] - 0.91 * l).abs() < 1e-5);
        let white = ambient(&Material::pbr([1.0; 3], 0.9, 0.0), 0.6, 100.0);
        assert!((white[1] - l).abs() < 1e-9);
        let grey = ambient(&Material::pbr([0.5; 3], 0.9, 0.0), 1.0, 100.0);
        assert!((grey[2] - (0.96 * 0.5 + 0.04) * l).abs() < 1e-5);
    }

    /// Exposure value works in powers of two: each +1 EV halves the
    /// pixel value, and at EV 0 a 1.2 nit surface is exactly pixel 1.
    #[test]
    fn exposure_halves_per_stop() {
        assert!((exposure(0.0) * 1.2 - 1.0).abs() < 1e-12);
        assert!((exposure(4.0) / exposure(3.0) - 0.5).abs() < 1e-12);
    }

    /// Looking straight down (n·x = 1) no bump hides another, so Λ = 0.
    /// At 60° (n·x = 0.5, tan²θ = 3) with α = 1, Λ = (−1 + √4) / 2 = 0.5
    /// worked by hand; rougher surfaces hide more at the same angle.
    #[test]
    fn smith_lambda_hand_values() {
        assert!(smith_lambda(1.0, 0.5).abs() < 1e-12);
        assert!((smith_lambda(0.5, 1.0) - 0.5).abs() < 1e-12);
        assert!(smith_lambda(0.5, 0.2) < smith_lambda(0.5, 0.8));
    }

    /// Head-on light and eye see every microfacet (G = 1). With both at
    /// 60° and α = 1, G = 1 / (1 + 0.5 + 0.5) = 0.5: half the facets are
    /// hidden from the eye or the light.
    #[test]
    fn smith_g_hand_values() {
        assert!((smith_g(1.0, 1.0, 0.7) - 1.0).abs() < 1e-12);
        assert!((smith_g(0.5, 0.5, 1.0) - 0.5).abs() < 1e-12);
        assert!(smith_g(0.3, 0.9, 0.6) < 1.0);
    }

    /// The visibility term is exactly G divided by 4 (n·v)(n·l), the
    /// closed form the shader uses agrees with the textbook one.
    #[test]
    fn visibility_matches_smith_g_over_four_cosines() {
        for &(v, l, a) in &[(0.9, 0.4, 0.3), (0.5, 0.5, 1.0), (0.2, 0.8, 0.6)] {
            let expected = smith_g(v, l, a) / (4.0 * v * l);
            assert!((visibility(v, l, a) - expected).abs() < 1e-12);
        }
    }

    /// A spot with a 90° half-angle lights a whole hemisphere (2π sr), so
    /// 1000 lm gives 1000 / 2π ≈ 159.15 cd, twice a bare bulb's 79.58 cd.
    /// A 60° cone covers π sr, doubling it again; a zero cone gives nothing
    /// rather than infinity.
    #[test]
    fn spot_candela_concentrates_flux() {
        let hemi = spot_candela(1000.0, PI / 2.0);
        assert!((hemi - 1000.0 / (2.0 * PI)).abs() < 1e-9);
        assert!((hemi - 2.0 * point_candela(1000.0)).abs() < 1e-9);
        assert!((spot_candela(1000.0, PI / 3.0) - 2.0 * hemi).abs() < 1e-9);
        assert_eq!(spot_candela(1000.0, 0.0), 0.0);
    }

    /// Snell's law: a ray entering glass (n = 1.5) from air (n = 1.0) at 45°
    /// refracts to arcsin(sin(45°)/1.5) = 28.1255°, matching 28.13° ± 0.01°.
    #[test]
    fn snell_45_degrees_into_glass() {
        let n = up();
        let theta_i = 45.0_f64.to_radians();
        let v = Vec3::new(theta_i.sin(), theta_i.cos(), 0.0);
        let t = refract(v, n, 1.0 / 1.5).expect("air-to-glass always refracts");
        let theta_t_deg = (-t).dot(n).clamp(-1.0, 1.0).acos().to_degrees();
        assert!(
            (theta_t_deg - 28.13).abs() <= 0.01,
            "expected 28.13° ± 0.01°, got {theta_t_deg:.5}°"
        );
        // Invalid eta returns None.
        assert!(refract(v, n, 0.0).is_none());
        assert!(refract(v, n, -1.5).is_none());
    }

    /// Critical angle for water-to-air total internal reflection:
    /// arcsin(1/1.33) = 48.7535° (48.75° ± 0.01°), and at the standard sodium-D
    /// index n = 1.333, arcsin(1/1.333) = 48.6066° (48.61° ± 0.01°). Beyond
    /// the critical angle, `refract` returns `None` and Fresnel returns `1.0`.
    #[test]
    fn critical_angle_water() {
        let deg_133 = critical_angle(1.33, 1.0).expect("water > air").to_degrees();
        assert!(
            (deg_133 - 48.75).abs() <= 0.01,
            "expected 48.75° ± 0.01° for n=1.33, got {deg_133:.5}°"
        );
        let deg_1333 = critical_angle(1.333, 1.0)
            .expect("water > air")
            .to_degrees();
        assert!(
            (deg_1333 - 48.61).abs() <= 0.01,
            "expected 48.61° ± 0.01° for n=1.333, got {deg_1333:.5}°"
        );
        // Ray past the critical angle experiences total internal reflection.
        let past = 55.0_f64.to_radians();
        let v_past = Vec3::new(past.sin(), past.cos(), 0.0);
        assert!(refract(v_past, up(), 1.333 / 1.0).is_none());
        assert_eq!(fresnel_dielectric_exact(past.cos(), 1.333, 1.0), 1.0);
        // Air into water has no critical angle.
        assert!(critical_angle(1.0, 1.333).is_none());
    }

    /// Critical angle for glass (n = 1.5) to air (n = 1.0):
    /// arcsin(1/1.5) = 41.8103°, matching 41.81° ± 0.01°.
    #[test]
    fn critical_angle_glass() {
        let deg = critical_angle(1.5, 1.0).expect("glass > air").to_degrees();
        assert!(
            (deg - 41.81).abs() <= 0.01,
            "expected 41.81° ± 0.01°, got {deg:.5}°"
        );
        let grazing = 45.0_f64.to_radians();
        let v = Vec3::new(grazing.sin(), grazing.cos(), 0.0);
        assert!(refract(v, up(), 1.5 / 1.0).is_none());
    }

    /// Beer–Lambert absorption over 1 cm with σ = 10 /m gives
    /// exp(−0.1) = 0.9048374..., matching 0.9048 ± 1e-4, and `attenuation_to_sigma_a`
    /// inverts it cleanly.
    #[test]
    fn beer_lambert_one_centimetre() {
        let t = beer_lambert([10.0, 10.0, 10.0], 0.01);
        for c in t {
            assert!(
                (c - 0.9048).abs() <= 1e-4,
                "expected 0.9048 ± 1e-4, got {c:.7}"
            );
        }
        assert_eq!(beer_lambert([10.0, 0.0, 5.0], 0.0), [1.0; 3]);
        assert_eq!(
            beer_lambert([10.0, 0.0, 5.0], f64::INFINITY),
            [0.0, 1.0, 0.0]
        );
        // Round-trip through glTF KHR_materials_volume attenuation colour/distance.
        let sigma = attenuation_to_sigma_a([0.5, 1.0, 0.25], 0.1);
        let back = beer_lambert(sigma, 0.1);
        assert!((back[0] - 0.5).abs() < 1e-12);
        assert!((back[1] - 1.0).abs() < 1e-12);
        assert!((back[2] - 0.25).abs() < 1e-12);
        assert_eq!(attenuation_to_sigma_a([0.5; 3], 0.0), [0.0; 3]);
    }

    /// Exact dielectric Fresnel, rough microfacet transmission BTDF, and Cauchy
    /// dispersion satisfy their physical bounds and monotonicities.
    #[test]
    fn dielectric_fresnel_transmission_and_cauchy_dispersion() {
        // Normal incidence air -> glass (n = 1.5): R = ((0.5)/(2.5))^2 = 0.04.
        let f0 = fresnel_dielectric_exact(1.0, 1.0, 1.5);
        assert!((f0 - 0.04).abs() < 1e-12);
        // Grazing incidence approaches 1.
        assert!(fresnel_dielectric_exact(1e-4, 1.0, 1.5) > 0.99);

        // Walter 2007 rough transmission BTDF is positive on the transmitted side and zero on the reflected side.
        let n = up();
        let v = Vec3::new(0.2, 0.98, 0.0).normalize().unwrap();
        let t_dir = refract(v, n, 1.0 / 1.5).unwrap();
        assert!(ggx_transmission(n, v, t_dir, 1.0, 1.5, 0.25) > 0.0);
        assert_eq!(ggx_transmission(n, v, v, 1.0, 1.5, 0.25), 0.0);

        // Cauchy dispersion bends shorter wavelengths (blue 450 nm) more than red (650 nm),
        // and matches ior_d exactly at the sodium D line (589.3 nm).
        let n_d = dispersed_ior(1.65, 0.015, 589.3);
        let n_red = dispersed_ior(1.65, 0.015, 650.0);
        let n_blue = dispersed_ior(1.65, 0.015, 450.0);
        assert!((n_d - 1.65).abs() < 1e-12);
        assert!(n_blue > n_d && n_d > n_red);
        assert_eq!(dispersed_ior(1.5, 0.0, 450.0), 1.5);
        assert!((cauchy_ior(1.5, 0.004, 500.0) - (1.5 + 0.004 / 0.25)).abs() < 1e-12);
    }

    /// Layered `brdf_in_frame` preserves Helmholtz reciprocity for clearcoat,
    /// sheen, anisotropy and combined layered materials, and `ambient` layers
    /// sheen and clearcoat without creating energy above a white mirror.
    #[test]
    fn layered_brdf_is_reciprocal_and_ambient_stays_bounded() {
        let (n, t, b) = (Vec3::Y, Vec3::X, Vec3::Z);
        let materials = [
            Material::pbr([0.42, 0.26, 0.13], 0.65, 0.0).with_clearcoat(1.0, 0.11),
            Material::pbr([0.22, 0.03, 0.05], 0.90, 0.0).with_sheen([0.92, 0.34, 0.40], 0.35),
            Material::pbr([0.72, 0.74, 0.77], 0.36, 1.0).with_anisotropy(0.85, 0.7),
            Material::pbr([0.3, 0.2, 0.5], 0.5, 0.0)
                .with_clearcoat(0.8, 0.15)
                .with_sheen([0.6, 0.7, 0.9], 0.4)
                .with_anisotropy(0.5, 0.3),
        ];
        for m in &materials {
            let v = dir(0.5, 0.4);
            let l = dir(0.8, 2.3);
            let f_vl = brdf_in_frame(n, t, b, v, l, m, None);
            let f_lv = brdf_in_frame(n, t, b, l, v, m, None);
            for k in 0..3 {
                assert!(
                    (f_vl[k] - f_lv[k]).abs() <= 1e-12,
                    "layered reciprocity failed on channel {k}: {} vs {}",
                    f_vl[k],
                    f_lv[k]
                );
            }
            let amb = ambient(m, 0.7, 100.0);
            for c in amb {
                assert!((0.0..=100.0 / PI + 1e-6).contains(&c));
            }
        }
    }

    /// Diffuse transmission for thin translucent surfaces (leaves, paper) is
    /// zero on front-lit faces (`n·l >= 0`) and positive Lambertian
    /// (`albedo_t / π * (-n·l)`) when back-lit (`n·l < 0`). Shader execution
    /// parity is verified in `site/integration/p0-shader-parity.test.js`.
    #[test]
    fn diffuse_transmission_glows_when_backlit() {
        let albedo_t = [0.6, 0.2, 0.05];
        assert_eq!(diffuse_transmission(albedo_t, 0.0), [0.0; 3]);
        assert_eq!(diffuse_transmission(albedo_t, 0.8), [0.0; 3]);

        let back = diffuse_transmission(albedo_t, -0.5);
        for (k, &v) in back.iter().enumerate() {
            let expected = albedo_t[k] / PI * 0.5;
            assert!(
                (v - expected).abs() <= 1e-12,
                "channel {k}: {v} vs {expected}"
            );
        }

        let mat = Material::pbr([0.8, 0.2, 0.1], 0.55, 0.0).with_transmission_diffuse(0.55);
        assert!((mat.transmission_diffuse - 0.55).abs() <= 1e-6);
    }

    /// Acceptance test (`required`, ≤ 0.5%): a 1 cm radius spherical light 5 m
    /// away produces the same illuminance and specular energy as a point light
    /// of identical lumens within 0.5%.
    #[test]
    fn sphere_light_far_field_matches_point() {
        let pos = Vec3::new(0.0, 5.0, 0.0);
        let lumens = 800.0;
        let sphere = LightSource::sphere(pos, 0.01, lumens, f64::INFINITY, [1.0; 3]);
        let point = LightSource::Point {
            position: pos,
            lumens,
            range: f64::INFINITY,
            color: [1.0; 3],
        };

        for p in [
            Vec3::ZERO,
            Vec3::new(2.0, 0.0, 1.5),
            Vec3::new(-3.0, 0.0, 0.0),
        ] {
            let e_sphere = illuminance(&sphere, p, up());
            let e_point = illuminance(&point, p, up());
            let rel = (e_sphere - e_point).abs() / e_point.max(1e-12);
            assert!(
                rel <= 0.005,
                "at {p:?}: sphere={e_sphere:.6} vs point={e_point:.6} (rel={:.4}% > 0.5%)",
                rel * 100.0
            );
        }

        // Karis representative-point specular normalisation approaches 1.0 in far field.
        let view = Vec3::new(0.0, 1.0, 0.2).normalize().unwrap();
        let (l_rep, norm) =
            sphere_light_representative_point(Vec3::ZERO, up(), view, pos, 0.01, 0.3 * 0.3);
        assert!((l_rep.dot(Vec3::Y) - 1.0).abs() < 0.005);
        assert!(norm > 0.95 && norm <= 1.0, "far-field norm={norm}");
    }

    /// Horizon-clipped sphere irradiance transitions smoothly across the
    /// horizon, and `illuminance_with_ies` shapes output by the fixture's
    /// normalized candela multiplier (e.g. downlight emits zero upward).
    #[test]
    fn area_light_illuminance_and_ies_shaping_behave_physically() {
        // Sphere straddling the horizon (center at y = 0, radius = 0.5) still
        // emits positive irradiance from its upper half.
        let horizon_e = sphere_light_irradiance(
            Vec3::ZERO,
            up(),
            Vec3::new(2.0, 0.0, 0.0),
            0.5,
            800.0,
            f64::INFINITY,
        );
        assert!(horizon_e > 0.0);

        let profiles = [IesProfile::downlight()];
        let lamp = LightSource::sphere(Vec3::new(0.0, 2.0, 0.0), 0.05, 800.0, 10.0, [1.0; 3])
            .with_ies(crate::IesId(0), -Vec3::Y);
        let below = illuminance_with_ies(&lamp, Vec3::ZERO, up(), &profiles);
        let above = illuminance_with_ies(&lamp, Vec3::new(0.0, 3.0, 0.0), -up(), &profiles);
        assert!(below > 0.0, "downlight lights floor below");
        assert_eq!(above, 0.0, "downlight emits zero uplight onto ceiling");

        let rect = LightSource::rect(
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::X,
            Vec3::Z,
            1.0,
            1.0,
            1000.0,
            10.0,
            [1.0; 3],
        );
        let tube = LightSource::tube(
            Vec3::new(0.0, 1.5, 0.0),
            Vec3::X,
            1.0,
            0.03,
            1000.0,
            10.0,
            [1.0; 3],
        );
        assert!(illuminance(&rect, Vec3::ZERO, up()) > 0.0);
        assert!(illuminance(&tube, Vec3::ZERO, up()) > 0.0);
    }

    /// `dielectric_f0` computes `((ior - 1)/(ior + 1))²`, falls back to `0.04`
    /// for `ior <= 1` or non-finite values, and drives specular reflectance in
    /// both `brdf_in_frame` and `ambient` matching `pbr.frag`.
    #[test]
    fn dielectric_f0_uses_material_ior_and_matches_shader_formula() {
        assert!((dielectric_f0(1.5) - DIELECTRIC_F0).abs() <= 1e-12);
        let f0_18 = (0.8f64 / 2.8).powi(2);
        assert!((dielectric_f0(1.8) - f0_18).abs() <= 1e-12);
        assert!((dielectric_f0(1.0) - DIELECTRIC_F0).abs() <= 1e-12);
        assert!((dielectric_f0(0.0) - DIELECTRIC_F0).abs() <= 1e-12);
        assert!((dielectric_f0(f64::NAN) - DIELECTRIC_F0).abs() <= 1e-12);

        let (n, t, b) = (Vec3::Y, Vec3::X, Vec3::Z);
        let v = dir(0.35, 0.2);
        let l = dir(0.35, 3.1);
        let low_ior = Material::pbr([0.35, 0.45, 0.65], 0.30, 0.0).with_ior(1.5);
        let high_ior = Material::pbr([0.35, 0.45, 0.65], 0.30, 0.0).with_ior(1.8);
        let r_low = brdf_in_frame(n, t, b, v, l, &low_ior, None);
        let r_high = brdf_in_frame(n, t, b, v, l, &high_ior, None);
        assert!(
            r_high[0] > r_low[0],
            "higher dielectric IOR must raise specular reflection in brdf_in_frame"
        );

        let a_low = ambient(&low_ior, 1.0, 100.0);
        let a_high = ambient(&high_ior, 1.0, 100.0);
        assert!(
            a_high[0] > a_low[0],
            "higher dielectric IOR must shift energy from diffuse to specular in ambient"
        );
    }

    /// `illuminance_with_ies_cached` agrees with `illuminance_with_ies` within
    /// 1e-12 across IES profiles and short-circuits to zero beyond range or
    /// below the sphere horizon.
    #[test]
    fn illuminance_with_ies_cached_matches_uncached_and_respects_range_cutoff() {
        let profiles = [IesProfile::drum_shade(), IesProfile::downlight()];
        let avg_cd: alloc::vec::Vec<f64> = profiles
            .iter()
            .map(|p| p.total_lumens() / (4.0 * PI))
            .collect();
        let lamp = LightSource::sphere(Vec3::new(0.0, 2.2, 0.0), 0.04, 800.0, 6.0, [1.0; 3])
            .with_ies(crate::IesId(0), -Vec3::Y);

        for point in [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.5, 0.5, 0.8),
            Vec3::new(0.0, 2.5, 0.5),
        ] {
            let uncached = illuminance_with_ies(&lamp, point, up(), &profiles);
            let cached = illuminance_with_ies_cached(&lamp, point, up(), &profiles, &avg_cd);
            assert!(
                (uncached - cached).abs() <= 1e-12,
                "at {point:?}: uncached={uncached} vs cached={cached}"
            );
        }

        // Beyond range (6.0 m) returns exact zero.
        let far =
            illuminance_with_ies_cached(&lamp, Vec3::new(7.0, 0.0, 0.0), up(), &profiles, &avg_cd);
        assert_eq!(far, 0.0);
        // Surface facing completely away from the sphere (below -radius horizon) returns zero.
        let back =
            illuminance_with_ies_cached(&lamp, Vec3::new(0.0, 0.0, 0.0), -up(), &profiles, &avg_cd);
        assert_eq!(back, 0.0);
    }

    /// A flat surface with a constant normal (`filtered_normal_len >= 1.0` and
    /// zero screen-space normal derivatives) keeps its roughness untouched
    /// within `1e-9` (acceptance value `flat_normal_keeps_roughness`).
    #[test]
    fn flat_normal_keeps_roughness() {
        for r in [MIN_ROUGHNESS, 0.08, 0.20, 0.45, 0.75, 1.0] {
            let var = specular_aa_variance(1.0, Vec3::ZERO, Vec3::ZERO);
            assert!(
                var.abs() <= 1e-9,
                "flat normal variance must be 0, got {var}"
            );
            let out = specular_aa_roughness(r, 1.0, Vec3::ZERO, Vec3::ZERO);
            assert!(
                (out - r).abs() <= 1e-9,
                "flat normal changed roughness {r} to {out}"
            );
            let out_over = specular_aa_roughness(r, 1.2, Vec3::ZERO, Vec3::ZERO);
            assert!(
                (out_over - r).abs() <= 1e-9,
                "normal_len > 1 changed roughness {r} to {out_over}"
            );
        }
        // Roughness below MIN_ROUGHNESS still clamps to MIN_ROUGHNESS.
        assert_eq!(
            specular_aa_roughness(0.0, 1.0, Vec3::ZERO, Vec3::ZERO),
            MIN_ROUGHNESS
        );
    }

    /// `specular_aa_variance` and `specular_aa_roughness` widen roughness
    /// monotonically with Toksvig normal shortening and screen-space normal
    /// derivatives, enforce both variance caps, and ignore non-finite inputs.
    #[test]
    fn specular_aa_variance_and_roughness_widen_and_respect_caps() {
        // Pure Toksvig: (1 - L) / L capped at TOKSVIG_MAX_VARIANCE.
        let tok_mid = specular_aa_variance(0.9, Vec3::ZERO, Vec3::ZERO);
        assert!((tok_mid - (0.1 / 0.9)).abs() <= 1e-12);
        let tok_cap = specular_aa_variance(0.1, Vec3::ZERO, Vec3::ZERO);
        assert!((tok_cap - TOKSVIG_MAX_VARIANCE).abs() <= 1e-12);

        // Pure geometric: 2 * SPECULAR_AA_VARIANCE * d2 capped at SPECULAR_AA_THRESHOLD.
        let d = Vec3::new(0.2, 0.0, 0.0);
        let geo_mid = specular_aa_variance(1.0, d, Vec3::ZERO);
        assert!((geo_mid - 2.0 * SPECULAR_AA_VARIANCE * 0.04).abs() <= 1e-12);
        let geo_cap = specular_aa_variance(1.0, Vec3::new(2.0, 0.0, 0.0), Vec3::ZERO);
        assert!((geo_cap - SPECULAR_AA_THRESHOLD).abs() <= 1e-12);

        // Combined caps sum cleanly and stay <= 1.0.
        let both = specular_aa_variance(0.1, Vec3::new(2.0, 0.0, 0.0), Vec3::new(0.0, 2.0, 0.0));
        assert!((both - (TOKSVIG_MAX_VARIANCE + SPECULAR_AA_THRESHOLD)).abs() <= 1e-12);

        // Non-finite inputs degrade safely to zero variance without NaN.
        assert_eq!(specular_aa_variance(f64::NAN, Vec3::ZERO, Vec3::ZERO), 0.0);
        assert_eq!(
            specular_aa_variance(1.0, Vec3::new(f64::NAN, 0.0, 0.0), Vec3::ZERO),
            0.0
        );

        // Monotonic roughness widening bounded in [r, 1.0].
        let r0 = specular_aa_roughness(0.15, 1.0, Vec3::ZERO, Vec3::ZERO);
        let r1 = specular_aa_roughness(0.15, 0.95, Vec3::ZERO, Vec3::ZERO);
        let r2 = specular_aa_roughness(0.15, 0.85, Vec3::new(0.3, 0.0, 0.0), Vec3::ZERO);
        assert!(r0 < r1 && r1 < r2 && r2 <= 1.0);
    }
}
