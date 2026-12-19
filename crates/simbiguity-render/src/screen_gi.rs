//! The screen-space half of indirect light: ambient occlusion and
//! reflections, worked out from the finished frame's depth.
//!
//! Probes ([`crate::probes`]) are a metre or so apart, so they cannot see
//! the dark crease under a sofa or a vase standing on a polished floor.
//! Both live in the picture itself:
//!
//! - **Ground-truth ambient occlusion (GTAO).** For each pixel, look
//!   along a few lines across the screen and find how high the nearby
//!   depth rises on each side: the *horizons*. Light from below a horizon
//!   is blocked. For a matte surface the fraction of light that still
//!   arrives between two horizons has an exact formula ([`gtao_slice`]);
//!   average it over the lines. Unlike older screen-space AO, it is the
//!   true cosine-weighted integral, so an open floor gets exactly 1 and a
//!   90° corner exactly what the textbooks say.
//! - **Screen-space reflections (SSR).** For each shiny pixel, march the
//!   mirrored view ray through the depth image until it passes behind
//!   something: that pixel is what it reflects. Rougher surfaces blur the
//!   result; where the ray leaves the screen or finds nothing, the probes
//!   stand in.
//!
//! Both run as full-screen passes after the scene is drawn
//! (`site/js/shaders/gtao.frag`, `ssr.frag`). These functions are the
//! formulas they use, in `f64`, so they can be tested.

use simbiguity_math::float;

/// Default world-space reach (metres) of screen-space contact shadows.
pub const DEFAULT_CONTACT_SHADOW_DISTANCE: f64 = 0.25;

/// Fixed step count of the screen-space contact-shadow ray march.
pub const CONTACT_SHADOW_STEPS: usize = 8;

/// Which screen-space passes a frame runs, and their reach.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenGi {
    /// Ground-truth ambient occlusion.
    pub ao: bool,
    /// Screen-space reflections.
    pub reflections: bool,
    /// Short screen-space ray-marched contact shadows toward shadow-casting lights.
    pub contact_shadows: bool,
    /// How far (metres) the occlusion search reaches around each pixel.
    pub ao_radius: f64,
    /// How far (metres) a reflected ray marches.
    pub reflection_distance: f64,
    /// How far (metres) a contact-shadow ray marches toward each light.
    pub contact_shadow_distance: f64,
}

impl Default for ScreenGi {
    /// All off: a frame with no screen-space passes pays nothing.
    fn default() -> ScreenGi {
        ScreenGi {
            ao: false,
            reflections: false,
            contact_shadows: false,
            ao_radius: 0.6,
            reflection_distance: 8.0,
            contact_shadow_distance: DEFAULT_CONTACT_SHADOW_DISTANCE,
        }
    }
}

impl ScreenGi {
    /// All screen-space passes on, with the default reach.
    pub fn on() -> ScreenGi {
        ScreenGi {
            ao: true,
            reflections: true,
            contact_shadows: true,
            ..ScreenGi::default()
        }
    }

    /// Whether any screen-space pass runs.
    pub fn active(&self) -> bool {
        self.ao || self.reflections || self.contact_shadows
    }

    /// Packs `u_contactShadow`: `[distance_m, thickness_m, strength, active]`.
    pub fn contact_shadow_uniform(&self) -> [f32; 4] {
        [
            self.contact_shadow_distance.max(0.02) as f32,
            0.06,
            0.85,
            if self.contact_shadows { 1.0 } else { 0.0 },
        ]
    }
}

/// CPU reference of the fixed-step screen-space contact-shadow ray march
/// (`ssr.frag`): marches `steps` points along `dir` up to `max_dist` metres
/// and calls `behind_depth(t)` which returns `Some(behind_m)` when the ray at
/// distance `t` lies `behind_m` metres behind the scene depth buffer.
///
/// Returns direct-light visibility in `[0, 1]` (`0` = occluded right at
/// contact, `1` = unoccluded), fading smoothly near the end of the march.
pub fn contact_shadow_visibility(
    max_dist: f64,
    thickness: f64,
    steps: usize,
    behind_depth: impl Fn(f64) -> Option<f64>,
) -> f64 {
    let n = steps.max(1);
    let dist = max_dist.max(1e-4);
    let thick = thickness.max(1e-4);
    for i in 1..=n {
        let frac = i as f64 / n as f64;
        let t = dist * frac;
        if let Some(behind) = behind_depth(t) {
            if behind > 0.004 && behind < thick + 0.15 * t {
                // Smooth fade out toward the far end of the short march.
                let edge = ((1.0 - frac) / 0.3).clamp(0.0, 1.0);
                return (1.0 - edge).clamp(0.0, 1.0);
            }
        }
    }
    1.0
}

/// The open arc of one GTAO slice.
///
/// The slice is the plane through the view direction and one screen
/// direction. Angles are measured in that plane from the view direction:
/// `n` is the surface normal's angle (projected into the slice), `h1 ≤ 0`
/// the horizon on one side and `h2 ≥ 0` on the other. Light arrives only
/// between the horizons and above the surface, so each horizon is first
/// clamped to the hemisphere around the normal (`n ± π/2`). Then the
/// cosine-weighted integral over the open arc is exact:
///
/// `a = ¼ (−cos(2h₁ − n) + cos n + 2h₁ sin n) + ¼ (−cos(2h₂ − n) + cos n + 2h₂ sin n)`
///
/// (Jiménez et al. 2016, "Practical Realtime Strategies for Accurate
/// Indirect Occlusion"). Weighted by the length of the projected normal
/// and averaged over slices all around the view direction, it is the
/// visible fraction of the surroundings: exactly 1 for an open surface.
/// A surface facing the viewer (`n = 0`) gives 1 in every open slice.
pub fn gtao_slice(h1: f64, h2: f64, n: f64) -> f64 {
    let half_pi = core::f64::consts::FRAC_PI_2;
    let h1 = n + (h1 - n).max(-half_pi);
    let h2 = n + (h2 - n).min(half_pi);
    let (sn, cn) = float::sin_cos(n);
    let arc = |h: f64| 0.25 * (-float::cos(2.0 * h - n) + cn + 2.0 * h * sn);
    arc(h1) + arc(h2)
}

/// The split-sum specular reflectance of a surface under even light from
/// every direction: how much of the surroundings a surface of
/// reflectance `f0`, `roughness`, seen at `n·v`, mirrors back.
/// Karis's analytic fit (2014) to the GGX integral, so the shader needs
/// no lookup texture. A mirror seen head-on returns `f0`; at grazing
/// angles everything reflects more (Fresnel), roughness takes some away.
pub fn env_brdf(f0: [f64; 3], roughness: f64, n_dot_v: f64) -> [f64; 3] {
    let c0 = [-1.0, -0.0275, -0.572, 0.022];
    let c1 = [1.0, 0.0425, 1.04, -0.04];
    let r: [f64; 4] = core::array::from_fn(|k| roughness * c0[k] + c1[k]);
    let grazing = float::exp(-9.28 * n_dot_v.clamp(0.0, 1.0) * core::f64::consts::LN_2);
    let a004 = (r[0] * r[0]).min(grazing) * r[0] + r[1];
    let scale = -1.04 * a004 + r[2];
    let bias = 1.04 * a004 + r[3];
    f0.map(|f| (f * scale + bias).clamp(0.0, 1.0))
}

/// Split-sum specular directional albedo for a surface whose Fresnel curve is
/// given explicitly by `fresnel` (from [`crate::brdf::spectral_fresnel`] for
/// measured conductor optical constants or Airy thin-film interference): scales
/// the white-conductor GGX directional albedo `E_ss(n·v, roughness)` by
/// `fresnel`.
pub fn env_brdf_spectral(fresnel: [f64; 3], roughness: f64, n_dot_v: f64) -> [f64; 3] {
    let e_white = env_brdf([1.0; 3], roughness, n_dot_v)[0];
    fresnel.map(|f| (f * e_white).clamp(0.0, 1.0))
}

/// Extends [`env_brdf`] with a dielectric clearcoat layer (IOR 1.5, `F₀ = 0.04`,
/// Filament §4.9): returns `(combined_spec, coat_fresnel)` where `combined_spec`
/// attenuates the base split-sum specular by `1 − F_c` and adds the coat's own
/// split-sum reflection. When `clearcoat == 0` this returns `(base, 0.0)`.
pub fn env_brdf_clearcoat(
    f0: [f64; 3],
    roughness: f64,
    n_dot_v: f64,
    clearcoat: f64,
    clearcoat_roughness: f64,
) -> ([f64; 3], f64) {
    let base = env_brdf(f0, roughness, n_dot_v);
    let c = clearcoat.clamp(0.0, 1.0);
    if c <= 0.0 {
        return (base, 0.0);
    }
    let coat_spec = env_brdf(
        [crate::brdf::DIELECTRIC_F0; 3],
        clearcoat_roughness,
        n_dot_v,
    )[0] * c;
    let fc = crate::brdf::schlick_f([crate::brdf::DIELECTRIC_F0; 3], n_dot_v)[0] * c;
    let combined = base.map(|b| (b * (1.0 - fc) + coat_spec).clamp(0.0, 1.0));
    (combined, fc)
}

/// Energy-conserving split-sum IBL specular reflectance with Kulla–Conty /
/// Fdez-Agüera (2019) multiple-scattering bounce recovery on rough conductors.
///
/// Under a uniform white furnace (`L = 1`), a white metal (`f0 = [1, 1, 1]`)
/// returns `1.0` across every roughness and view angle instead of losing up to
/// ~40% energy at high roughness. Mirrored in `pbr.frag`, `pbr.wgsl`, and
/// `simbiguity-reference`.
pub fn env_brdf_multiscatter(f0: [f64; 3], roughness: f64, n_dot_v: f64) -> [f64; 3] {
    let single = env_brdf(f0, roughness, n_dot_v);
    let e_ss = env_brdf([1.0; 3], roughness, n_dot_v)[0];
    let e_ms = (1.0 - e_ss).max(0.0);
    core::array::from_fn(|k| {
        let f = f0[k].clamp(0.0, 1.0);
        let f_avg = f + (1.0 - f) / 21.0;
        let f_ms = (e_ss * f_avg) / (1.0 - f_avg * e_ms).max(1e-4);
        (single[k] + f_ms * e_ms).clamp(0.0, 1.0)
    })
}

/// Smooth geometric horizon occlusion (Marmoset / Filament): attenuates
/// specular reflection rays dipping below the geometric surface tangent plane
/// (e.g., from normal mapping on rough bump surfaces) to prevent light leaks.
pub fn horizon_occlusion(r_dot_n: f64) -> f64 {
    let h = (1.0 + 1.3 * r_dot_n).clamp(0.0, 1.0);
    h * h
}

/// Lagarde & de Rousiers (2014) roughness-aware specular occlusion from ambient
/// occlusion `ao ∈ [0, 1]`, view angle `n_dot_v ∈ [0, 1]`, and perceptual
/// `roughness ∈ [0, 1]`.
pub fn specular_occlusion(n_dot_v: f64, ao: f64, roughness: f64) -> f64 {
    let nv = n_dot_v.clamp(0.0, 1.0);
    let a = ao.clamp(0.0, 1.0);
    let r = roughness.clamp(0.0, 1.0);
    let p = float::exp(-16.0 * r - 1.0);
    (float::powf(nv + a, p) - 1.0 + a).clamp(0.0, 1.0)
}

/// GTAO bent-normal horizon occlusion for specular reflections: given the
/// open-cone angle implied by ambient occlusion (`cos_cone = 1 - ao`) and the
/// cosine between reflection direction `r` and GTAO bent normal `bn`, softly
/// attenuates reflections pointing outside the unoccluded cone.
///
/// When `bn` is unset (zero vector) or `r` lies inside the open cone, returns `1.0`.
pub fn gtao_specular_horizon_occlusion(r_dot_bn: f64, ao: f64, roughness: f64) -> f64 {
    let a = ao.clamp(0.0, 1.0);
    let r = roughness.clamp(0.0, 1.0);
    let cos_cone = 1.0 - a;
    let width = 0.15 + 0.35 * r;
    let t = ((r_dot_bn - (cos_cone - width)) / width.max(1e-4)).clamp(0.0, 1.0);
    let s = t * t * (3.0 - 2.0 * t);
    0.25 + 0.75 * s
}

/// Roughness- and view-facing-aware SSR blend weight in `[0, 1]`: smoothly
/// hands off from screen-space reflections into local reflection probes and the
/// 256² prefiltered sky as roughness rises or the reflection ray turns back
/// toward the camera (where screen depth cannot see behind the viewer).
pub fn ssr_roughness_fade(roughness: f64, r_dot_v: f64) -> f64 {
    let r_t = ((roughness - 0.20) / 0.45).clamp(0.0, 1.0);
    let rough_fade = 1.0 - r_t * r_t * (3.0 - 2.0 * r_t);
    let b_t = ((r_dot_v - 0.75) / 0.23).clamp(0.0, 1.0);
    let back_fade = 1.0 - b_t * b_t * (3.0 - 2.0 * b_t);
    rough_fade * back_fade
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};

    fn near(a: f64, b: f64, tol: f64) -> bool {
        float::abs(a - b) <= tol
    }

    /// Nothing in the way: horizons at ±90° on a surface facing the viewer
    /// (`n = 0`) give exactly 1 — an open floor is not darkened at all.
    #[test]
    fn open_slice_facing_the_viewer_is_one() {
        assert!(near(gtao_slice(-FRAC_PI_2, FRAC_PI_2, 0.0), 1.0, 1e-12));
    }

    /// A tilted surface with nothing in the way. One slice alone is not 1
    /// any more (it sees the surface edge-on in some slices), but the GTAO
    /// recipe — each slice weighted by the length of the normal projected
    /// into it, averaged over slices all round the view direction — must
    /// give exactly 1 for every tilt α. Here the average is done with the
    /// midpoint rule over 4000 slices: in slice φ the projected normal has
    /// length √(sin²α cos²φ + cos²α) and angle atan(tan α cos φ).
    #[test]
    fn open_surface_averages_to_one_for_any_tilt() {
        let slices = 4000;
        for k in 0..=7 {
            let alpha = k as f64 * 0.2;
            let (sa, ca) = float::sin_cos(alpha);
            let mut total = 0.0;
            for s in 0..slices {
                let phi = (s as f64 + 0.5) / slices as f64 * PI;
                let x = sa * float::cos(phi);
                let len = float::sqrt(x * x + ca * ca);
                let n = float::atan2(x, ca);
                total += len * gtao_slice(-PI, PI, n);
            }
            let visible = total / slices as f64;
            assert!(near(visible, 1.0, 1e-4), "α = {alpha}: {visible}");
        }
    }

    /// Walls rising to 45° on both sides (a pixel at the bottom of a
    /// V-shaped trench, seen head-on) leave the arc between −45° and +45°
    /// open. With `n = 0` each side contributes ¼(1 − cos 2h) =
    /// ¼(1 − cos 90°) = ¼, so half the light gets in.
    #[test]
    fn trench_with_45_degree_walls_lets_half_in() {
        assert!(near(gtao_slice(-FRAC_PI_4, FRAC_PI_4, 0.0), 0.5, 1e-12));
    }

    /// Fully closed (both horizons at the view direction): no light at all.
    #[test]
    fn closed_slice_is_zero() {
        assert!(near(gtao_slice(0.0, 0.0, 0.0), 0.0, 1e-12));
    }

    /// Raising a horizon can only block more light: occlusion never goes
    /// the wrong way.
    #[test]
    fn higher_horizons_never_let_more_in() {
        let mut last = gtao_slice(-FRAC_PI_2, FRAC_PI_2, 0.2);
        for k in 1..=10 {
            let h = FRAC_PI_2 * (1.0 - k as f64 / 10.0);
            let a = gtao_slice(-FRAC_PI_2, h, 0.2);
            assert!(a <= last + 1e-12);
            last = a;
        }
    }

    /// A perfect mirror of the dielectric kind (f0 = 4 %, roughness 0)
    /// seen head-on reflects about its f0; seen at a grazing angle it
    /// reflects far more — the Fresnel effect that makes a floor shine at
    /// a low angle.
    #[test]
    fn env_brdf_grows_toward_grazing() {
        let head_on = env_brdf([0.04; 3], 0.0, 1.0)[0];
        let grazing = env_brdf([0.04; 3], 0.0, 0.05)[0];
        assert!(near(head_on, 0.04, 0.02), "{head_on}");
        assert!(grazing > 0.4, "{grazing}");
    }

    /// A white metal (f0 = 1) head-on reflects (nearly) everything, and
    /// roughness only takes light away, never adds it.
    #[test]
    fn env_brdf_white_metal_and_roughness() {
        assert!(env_brdf([1.0; 3], 0.0, 1.0)[0] > 0.95);
        let smooth = env_brdf([0.5; 3], 0.1, 0.5)[0];
        let rough = env_brdf([0.5; 3], 0.9, 0.5)[0];
        assert!(rough <= smooth);
        for r in [0.0, 0.5, 1.0] {
            for nv in [0.0, 0.3, 1.0] {
                let e = env_brdf([0.3, 0.6, 0.9], r, nv);
                assert!(e.iter().all(|x| (0.0..=1.0).contains(x)));
            }
        }
    }

    /// Both passes are off by default, so a scene that never asks for them
    /// pays nothing; `on()` turns both on and `active` notices either.
    #[test]
    fn screen_gi_defaults_off() {
        assert!(!ScreenGi::default().active());
        assert!(ScreenGi::on().active());
        let ao_only = ScreenGi {
            ao: true,
            ..ScreenGi::default()
        };
        assert!(ao_only.active());
    }

    /// Clearcoat split-sum reflectance matches base `env_brdf` when `clearcoat = 0`,
    /// adds ~4% dielectric reflection head-on when `clearcoat = 1`, and stays in `[0, 1]`.
    #[test]
    fn env_brdf_clearcoat_attenuates_base_and_adds_coat() {
        let base = env_brdf([0.04; 3], 0.8, 1.0);
        let (zero_spec, zero_fc) = env_brdf_clearcoat([0.04; 3], 0.8, 1.0, 0.0, 0.1);
        assert_eq!(zero_spec, base);
        assert_eq!(zero_fc, 0.0);

        let (coated_spec, coated_fc) = env_brdf_clearcoat([0.04; 3], 0.8, 1.0, 1.0, 0.1);
        assert!(near(coated_fc, 0.04, 1e-6));
        assert!(coated_spec[0] > base[0]);
        assert!(coated_spec.iter().all(|x| (0.0..=1.0).contains(x)));

        let (grazing_spec, grazing_fc) = env_brdf_clearcoat([0.5; 3], 0.5, 0.05, 1.0, 0.1);
        assert!(grazing_fc > coated_fc);
        assert!(grazing_spec.iter().all(|x| (0.0..=1.0).contains(x)));
    }

    /// Screen-space contact shadows return `1.0` when unoccluded or beyond
    /// thickness, darken toward `0.0` for close occluders, and fade smoothly
    /// near the end of the march; `contact_shadow_uniform` packs active flag.
    #[test]
    fn contact_shadow_visibility_grounds_contacts_and_fades_at_reach() {
        assert_eq!(contact_shadow_visibility(0.25, 0.06, 8, |_| None), 1.0);
        // Immediate contact hit near the start of the march blocks light fully.
        let near_hit =
            contact_shadow_visibility(0.25, 0.06, 8, |t| if t > 0.02 { Some(0.02) } else { None });
        assert_eq!(near_hit, 0.0);
        // Background surface far behind the ray exceeds thickness -> no false shadow.
        let far_bg = contact_shadow_visibility(0.25, 0.06, 8, |_| Some(0.8));
        assert_eq!(far_bg, 1.0);
        // Hit right at the end of the march fades out smoothly (no hard cutoff).
        let end_hit =
            contact_shadow_visibility(0.25, 0.06, 8, |t| if t >= 0.24 { Some(0.02) } else { None });
        assert!(end_hit > 0.5 && end_hit <= 1.0, "end_hit={end_hit}");

        assert_eq!(ScreenGi::default().contact_shadow_uniform()[3], 0.0);
        let u = ScreenGi::on().contact_shadow_uniform();
        assert_eq!(u[3], 1.0);
        assert!(u[0] > 0.0 && u[1] > 0.0 && u[2] > 0.0);
    }

    /// `env_brdf_spectral` scales the white-conductor GGX directional albedo
    /// `E_ss(n·v, roughness)` by an explicit spectral/thin-film Fresnel curve,
    /// preserves channel ordering for copper/gold conductors, stays in `[0, 1]`,
    /// and decreases monotonically with roughness at fixed `n·v`.
    #[test]
    fn env_brdf_spectral_scales_white_directional_albedo_and_matches_conductor_fresnel() {
        let copper = crate::scene::Material::pbr([0.95, 0.64, 0.54], 0.35, 1.0)
            .with_optical_metal("copper", crate::scene::TextureId(0));
        let nv = 0.6;
        let fresnel = crate::brdf::spectral_fresnel(&copper, nv).expect("conductor Fresnel");
        let spec = env_brdf_spectral(fresnel, 0.35, nv);
        let e_white = env_brdf([1.0; 3], 0.35, nv)[0];
        for c in 0..3 {
            assert!(
                near(spec[c], (fresnel[c] * e_white).clamp(0.0, 1.0), 1e-12),
                "channel {c}: got {} expected {}",
                spec[c],
                fresnel[c] * e_white
            );
            assert!((0.0..=1.0).contains(&spec[c]));
        }
        assert!(
            spec[0] > spec[1] && spec[1] > spec[2],
            "copper reflects R > G > B: {spec:?}"
        );
        let rough = env_brdf_spectral(fresnel, 0.85, nv);
        for c in 0..3 {
            assert!(rough[c] <= spec[c] + 1e-12);
        }
    }

    /// On a rough dielectric at grazing view (`roughness = 0.85`, `n·v = 0.15`),
    /// indirect diffuse weighted by `(1 - env_brdf)` plus specular `env_brdf`
    /// matches the upper-hemisphere integral of `crate::brdf::brdf` under uniform
    /// illumination far closer than `(1 - schlick_f(f0, n·v))`, which falsely
    /// darkens rough grazing floors because `F(n·v)` ignores microfacet spread.
    #[test]
    fn rough_grazing_indirect_diffuse_energy_matches_hemisphere_brdf_integral() {
        let albedo = [0.72, 0.68, 0.60];
        let roughness = 0.85;
        let mat = crate::scene::Material::pbr(albedo, roughness, 0.0);
        let n = simbiguity_math::Vec3::Y;
        let nv = 0.15_f64;
        let v = simbiguity_math::Vec3::new(float::sqrt(1.0 - nv * nv), nv, 0.0);

        // Numerical integral over the upper hemisphere under uniform unit radiance:
        // R(v) = ∫_Ω brdf(n, v, l) · (n·l) dω (brdf diffuse already includes 1/π).
        let n_theta = 48usize;
        let n_phi = 96usize;
        let d_theta = FRAC_PI_2 / n_theta as f64;
        let d_phi = 2.0 * PI / n_phi as f64;
        let mut integral = [0.0; 3];
        for it in 0..n_theta {
            let theta = (it as f64 + 0.5) * d_theta;
            let (st, ct) = float::sin_cos(theta);
            let weight = ct * st * d_theta * d_phi;
            for ip in 0..n_phi {
                let phi = (ip as f64 + 0.5) * d_phi;
                let (sp, cp) = float::sin_cos(phi);
                let l = simbiguity_math::Vec3::new(st * cp, ct, st * sp);
                let f = crate::brdf::brdf(n, v, l, &mat);
                for c in 0..3 {
                    integral[c] += f[c] * weight;
                }
            }
        }

        let f0 = [crate::brdf::DIELECTRIC_F0; 3];
        let eb = env_brdf(f0, roughness as f64, nv);
        let fv = crate::brdf::schlick_f(f0, nv);
        for c in 0..3 {
            let alb = f64::from(albedo[c]);
            let fixed_total = (1.0 - eb[c]) * alb + eb[c];
            let old_total = (1.0 - fv[c]) * alb + eb[c];
            let err_fixed = float::abs(fixed_total - integral[c]);
            let err_old = float::abs(old_total - integral[c]);
            assert!(
                err_fixed < 0.05 && err_fixed * 3.0 < err_old,
                "channel {c}: integral={:.4}, fixed={:.4} (err={:.4}), old={:.4} (err={:.4})",
                integral[c],
                fixed_total,
                err_fixed,
                old_total,
                err_old
            );
        }
    }

    /// `env_brdf_multiscatter` recovers Kulla–Conty multiple-scattering energy
    /// on rough conductors so a white metal (`f0 = [1, 1, 1]`) stays within
    /// `1.0 ± 1%` across all roughnesses and view angles, and coloured metals
    /// stay strictly brighter than single-scattering `env_brdf` without
    /// exceeding `1.0`.
    #[test]
    fn env_brdf_multiscatter_conserves_white_furnace_energy_at_all_roughnesses() {
        for r in [0.0, 0.15, 0.35, 0.55, 0.75, 0.9, 1.0] {
            for nv in [0.05, 0.25, 0.5, 0.85, 1.0] {
                let w = env_brdf_multiscatter([1.0; 3], r, nv);
                for (c, &wc) in w.iter().enumerate() {
                    assert!(
                        (wc - 1.0).abs() <= 0.01,
                        "white metal r={r} nv={nv} ch={c}: got {wc}"
                    );
                }
                let gold = [1.0, 0.766, 0.336];
                let ms = env_brdf_multiscatter(gold, r, nv);
                let ss = env_brdf(gold, r, nv);
                for c in 0..3 {
                    assert!(ms[c] >= ss[c] - 1e-12 && ms[c] <= 1.0);
                }
            }
        }
    }

    /// Geometric `horizon_occlusion`, Lagarde `specular_occlusion`, GTAO
    /// bent-normal `gtao_specular_horizon_occlusion`, and `ssr_roughness_fade`
    /// behave monotonically across open/occluded crevices and smooth/rough
    /// grazing reflections.
    #[test]
    fn horizon_specular_occlusion_and_ssr_roughness_fade_invariants() {
        // Horizon occlusion: 1 above horizon, smoothly falls to 0 below.
        assert_eq!(horizon_occlusion(0.5), 1.0);
        assert_eq!(horizon_occlusion(0.0), 1.0);
        assert!(horizon_occlusion(-0.4) < 0.3 && horizon_occlusion(-0.4) > 0.0);
        assert_eq!(horizon_occlusion(-1.0), 0.0);

        // Lagarde specular occlusion: open surface (ao = 1) is unoccluded,
        // occluded crevices (ao = 0.2) darken more strongly on mirror surfaces
        // than on rough surfaces.
        assert!(near(specular_occlusion(0.8, 1.0, 0.1), 1.0, 1e-6));
        let occ_smooth = specular_occlusion(0.6, 0.2, 0.05);
        let occ_rough = specular_occlusion(0.6, 0.2, 0.9);
        assert!(occ_smooth < occ_rough && occ_smooth >= 0.0 && occ_rough <= 1.0);

        // GTAO bent-normal horizon occlusion: reflections aligned with bent
        // normal pass at 1.0; rays pointing outside the open cone are attenuated.
        assert!(near(
            gtao_specular_horizon_occlusion(1.0, 0.4, 0.2),
            1.0,
            1e-6
        ));
        let away = gtao_specular_horizon_occlusion(-0.5, 0.2, 0.1);
        assert!((0.25..0.5).contains(&away), "away={away}");

        // SSR roughness & backward-ray handoff: 1 for smooth forward rays,
        // smoothly fades to 0 for rough or camera-facing rays.
        assert_eq!(ssr_roughness_fade(0.05, 0.0), 1.0);
        let mid_r = ssr_roughness_fade(0.425, 0.0);
        assert!(mid_r > 0.3 && mid_r < 0.7, "mid_r={mid_r}");
        assert_eq!(ssr_roughness_fade(0.75, 0.0), 0.0);
        assert_eq!(ssr_roughness_fade(0.05, 0.99), 0.0);
    }
}
