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

use crate::scene::{LightSource, Material};

/// π.
pub const PI: f64 = core::f64::consts::PI;

/// Reflectance of a typical non-metal (plastic, wood, plaster, glass) at
/// normal incidence: about 4 %.
pub const DIELECTRIC_F0: f64 = 0.04;

/// The smallest roughness used, so a "perfect mirror" still has a finite
/// highlight instead of a division by zero (Filament uses the same floor).
pub const MIN_ROUGHNESS: f64 = 0.045;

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
    f0.map(|c| c + (1.0 - c) * x5)
}

/// Lambert's diffuse BRDF, `albedo / π`. The `π` is what makes a white
/// surface reflect exactly the light it receives, no more.
pub fn lambert(albedo: f64) -> f64 {
    albedo / PI
}

/// The full BRDF `f(l, v)` of `material`, per RGB channel, for unit
/// vectors `n` (surface normal), `v` (toward the eye) and `l` (toward the
/// light). Zero when either the light or the eye is behind the surface.
///
/// `f = (1 − F) · diffuse / π + D · V · F`, with
/// `F₀ = mix(0.04, color, metallic)` and `diffuse = color · (1 − metallic)`.
/// Weighting the diffuse by `1 − F` keeps the light the specular took out
/// of the diffuse, and keeps `f` symmetric in `l` and `v` (Helmholtz
/// reciprocity), since `v·h = l·h`.
pub fn brdf(n: Vec3, v: Vec3, l: Vec3, material: &Material) -> [f64; 3] {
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
    let a = alpha(f64::from(material.roughness));
    let metallic = f64::from(material.metallic).clamp(0.0, 1.0);
    let color = material.color.map(f64::from);
    let f0 = color.map(|c| DIELECTRIC_F0 * (1.0 - metallic) + c * metallic);
    let f = schlick_f(f0, v_dot_h);
    let dv = ggx_d(n_dot_h, a) * visibility(n_dot_v, n_dot_l, a);
    let mut out = [0.0; 3];
    for k in 0..3 {
        let diffuse = lambert(color[k] * (1.0 - metallic));
        out[k] = (1.0 - f[k]) * diffuse + dv * f[k];
    }
    out
}

/// Luminance (nits) a surface sends to the eye when it sits inside an even,
/// all-around glow that puts `lux` on any surface: bounced light from the
/// walls of a room. Such an environment has radiance `L = E / π` in every
/// direction, and the surface returns a fraction of it equal to its
/// *directional albedo*: the diffuse part `(1 − F) · albedo` plus a
/// mirror-like part `F`, with Fresnel taken at the viewing angle,
/// `F = schlick_f(F₀, n·v)`. That is how a metal, which has no diffuse
/// colour at all, still shows its colour: it reflects the room.
pub fn ambient(material: &Material, n_dot_v: f64, lux: f64) -> [f64; 3] {
    let metallic = f64::from(material.metallic).clamp(0.0, 1.0);
    let color = material.color.map(f64::from);
    let f0 = color.map(|c| DIELECTRIC_F0 * (1.0 - metallic) + c * metallic);
    let f = schlick_f(f0, n_dot_v.clamp(0.0, 1.0));
    let radiance = lux / PI;
    let mut out = [0.0; 3];
    for k in 0..3 {
        out[k] = ((1.0 - f[k]) * color[k] * (1.0 - metallic) + f[k]) * radiance;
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

/// Illuminance in lux that `light` puts on a surface at `point` facing
/// `normal` (unit): the light's intensity times the cosine of its slant,
/// divided by the squared distance (the inverse-square law),
/// `E = I · cos θ / d²`. A sun gives `lux · cos θ` everywhere.
/// Light from behind the surface gives nothing.
pub fn illuminance(light: &LightSource, point: Vec3, normal: Vec3) -> f64 {
    match *light {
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
            sigma_a.map(|s| if s > 0.0 { 0.0 } else { 1.0 })
        };
    }
    sigma_a.map(|s| float::exp(-s.max(0.0) * d))
}

/// Converts glTF `KHR_materials_volume` `attenuation_color` (linear RGB
/// transmittance at `attenuation_distance` metres) into Beer–Lambert
/// absorption coefficients `σ_a = −ln(c) / d` (`m⁻¹`).
pub fn attenuation_to_sigma_a(attenuation_color: [f64; 3], attenuation_distance: f64) -> [f64; 3] {
    if !attenuation_distance.is_finite() || attenuation_distance <= 0.0 {
        return [0.0; 3];
    }
    attenuation_color.map(|c| {
        if c >= 1.0 {
            0.0
        } else {
            -float::ln(c.clamp(1e-6, 1.0)) / attenuation_distance
        }
    })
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
}
