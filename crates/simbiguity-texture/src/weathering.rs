//! Physically motivated surface weathering: dust, edge wear, rust spread,
//! fingerprints and walking-path scuffs.
//!
//! Wear is driven by surface geometry (world-space up-facing normal, cavity
//! ambient occlusion and per-vertex mean curvature from
//! `simbiguity-geometry`) and plain physical numbers (age in years, handling,
//! and [`Environment`]), rather than hand-painted masks:
//!
//! - **Dust** deposition rates are of the order of a few µg/(cm²·day) in
//!   indoor rooms (Nazaroff 2004; Adams et al.) and accumulate strictly on
//!   upward-facing surfaces (`normal.y > 0`): downward-facing faces always
//!   receive exact `0.0`.
//! - **Corrosion / rust** rates follow ISO 9223 first-year carbon-steel
//!   corrosivity categories (`C1` heated indoor ≈ 1.0 µm/yr, `C4` damp cellar
//!   ≈ 50 µm/yr, `C5` exposed outdoors ≈ 80 µm/yr) and the ISO 9224 power-law
//!   time progression `D(t) = r_corr · t^b`, nucleating first in concave
//!   crevices (`curvature < 0`, low AO) where moisture lingers.
//! - **Edge wear** acts on convex ridges (`curvature > 0`) proportional to
//!   age and handling, thinning clearcoat varnish and exposing bare substrate.
//! - **Fingerprints** break up specular roughness on handled smooth surfaces.
//! - **Scuffs** wear paths along a polyline (e.g. walking trails across
//!   floorboards), dulling finish and breaking up anisotropy.

use simbiguity_math::{clamp_f64, float};

use crate::noise::Noise;
use crate::{mix3, scale3, smoothstep};

pub use crate::lived_in::{
    blue_wool_jnf_mlux_h, light_dose_mlux_h, sun_fade, tarnish, traffic_suppression, vertex_wear,
    LivedIn, VertexWearGeometry, WearFamily,
};

/// The ambient environment in which an object ages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Environment {
    /// Heated indoor room: ISO 9223 C1 (`r_corr = 1.0 µm/yr`), steady indoor
    /// household dust deposition (`2.0 µg/(cm²·day)`).
    DryRoom = 0,
    /// Unheated damp cellar: ISO 9223 C4 (`r_corr = 50.0 µm/yr`), undisturbed
    /// dust (`3.5 µg/(cm²·day)`), high condensation in crevices.
    DampCellar = 1,
    /// Exposed temperate outdoors: ISO 9223 C5 (`r_corr = 80.0 µm/yr`),
    /// rain-washed dust (`0.8 µg/(cm²·day)`), strong weathering.
    Outdoors = 2,
}

impl Environment {
    /// Converts a bridge integer (`0` dry room, `1` damp cellar, `2` outdoors)
    /// into an [`Environment`], defaulting to [`Environment::DryRoom`].
    pub fn from_id(id: u32) -> Environment {
        match id {
            1 => Environment::DampCellar,
            2 => Environment::Outdoors,
            _ => Environment::DryRoom,
        }
    }

    /// Human-readable label.
    pub fn name(self) -> &'static str {
        match self {
            Environment::DryRoom => "dry room",
            Environment::DampCellar => "damp cellar",
            Environment::Outdoors => "outdoors",
        }
    }

    /// Household / ambient dust deposition flux in µg/(cm²·day).
    ///
    /// Indoor living rooms see ~1–5 µg/(cm²·day) (Nazaroff, *Indoor Air* 14,
    /// 2004); undisturbed cellars settle slightly faster; rain-washed outdoor
    /// surfaces retain less net loose dust.
    pub fn dust_flux_ug_cm2_day(self) -> f64 {
        match self {
            Environment::DryRoom => 2.0,
            Environment::DampCellar => 3.5,
            Environment::Outdoors => 0.8,
        }
    }

    /// ISO 9223 first-year carbon-steel corrosion rate `r_corr` in µm/year,
    /// and ISO 9224 time exponent `b` for `D(t) = r_corr · t^b`.
    pub fn iso9223_steel_rate(self) -> (f64, f64) {
        match self {
            Environment::DryRoom => (1.0, 0.523),
            Environment::DampCellar => (50.0, 0.575),
            Environment::Outdoors => (80.0, 0.60),
        }
    }

    /// Relative ambient humidity fraction (`0..=1`), used to drive brass
    /// tarnish and condensation in crevices.
    pub fn humidity(self) -> f64 {
        match self {
            Environment::DryRoom => 0.35,
            Environment::DampCellar => 0.85,
            Environment::Outdoors => 0.78,
        }
    }
}

/// Settled dust thickness in micrometres after `age_years` in `env`.
///
/// Converts `µg/(cm²·day)` to `µm/year` using an indoor dust bulk density of
/// `0.5 g/cm³` (`500 kg/m³`), with a gentle resuspension ceiling around
/// `450 µm` (~0.45 mm of undisturbed dust over a century).
pub fn dust_thickness_um(age_years: f64, env: Environment) -> f64 {
    if age_years <= 0.0 || !age_years.is_finite() {
        return 0.0;
    }
    // 1 µg/cm² at 0.5 g/cm³ = 2e-6 cm = 0.02 µm.
    let um_per_year = env.dust_flux_ug_cm2_day() * 365.25 * 0.02;
    let raw = um_per_year * age_years;
    let cap = 450.0;
    cap * (1.0 - float::exp(-raw / cap))
}

/// Carbon-steel corrosion depth in micrometres after `age_years` in `env`,
/// following ISO 9223 (`r_corr`) and ISO 9224 (`D(t) = r_corr · t^b`).
pub fn corrosion_depth_um(age_years: f64, env: Environment) -> f64 {
    if age_years <= 0.0 || !age_years.is_finite() {
        return 0.0;
    }
    let (r_corr, b) = env.iso9223_steel_rate();
    r_corr * float::powf(age_years, b)
}

/// Settled dust mask (`0..=1`) driven by surface up-facing `normal` (+Y up),
/// cavity sheltering `ao` (`0` = sheltered crevice, `1` = open), `age_years`,
/// `env`, and tileable noise at `(u, v)`.
///
/// Downward-facing and vertical surfaces (`normal[1] <= 0.0`) always return
/// exact `0.0`.
#[inline(never)]
pub fn dust(
    normal: [f64; 3],
    ao: f64,
    age_years: f64,
    env: Environment,
    noise: &Noise,
    u: f64,
    v: f64,
) -> f64 {
    let len = float::sqrt(normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]);
    if len <= 1e-12 || age_years <= 0.0 || !age_years.is_finite() {
        return 0.0;
    }
    let up = (normal[1] / len).max(0.0);
    if up <= 0.0 {
        return 0.0;
    }
    // Dust settles heavily on horizontal shelves (up ≈ 1) and slips off steep slopes.
    let slope_factor = up * up;
    // Sheltered areas (lower AO) hold dust more readily than exposed wind-swept tops.
    let shelter = 0.55 + 0.45 * (1.0 - clamp_f64(ao, 0.0, 1.0));
    let thickness = dust_thickness_um(age_years, env);
    // Optically opaque dust coverage saturates around ~180 µm.
    let age_cover = 1.0 - float::exp(-thickness / 120.0);
    let patch = 0.65 + 0.35 * (noise.fbm(u, v, 4, 4, 3, 0.5) * 0.5 + 0.5);
    clamp_f64(slope_factor * shelter * age_cover * patch, 0.0, 1.0)
}

/// Edge-wear mask (`0..=1`) driven by convex mesh mean curvature
/// (`curvature > 0`, m⁻¹), `age_years`, `handling` (`0..=1`), and tileable
/// noise at `(u, v)`. Flat or concave surfaces (`curvature <= 0`) return `0.0`.
#[inline(never)]
pub fn edge_wear(
    curvature: f64,
    age_years: f64,
    handling: f64,
    noise: &Noise,
    u: f64,
    v: f64,
) -> f64 {
    if curvature <= 0.0
        || age_years <= 0.0
        || handling <= 0.0
        || !curvature.is_finite()
        || !age_years.is_finite()
        || !handling.is_finite()
    {
        return 0.0;
    }
    let h = clamp_f64(handling, 0.0, 1.0);
    let age_factor = 1.0 - float::exp(-age_years * (0.04 + 0.08 * h));
    // Curvature of 2 m⁻¹ (0.5 m radius) begins wearing; sharp 15+ m⁻¹ edges wear fastest.
    let curv_factor = smoothstep(0.5, 14.0, curvature);
    let breakup = 0.55 + 0.45 * (noise.fbm(u, v, 5, 5, 3, 0.5) * 0.5 + 0.5);
    clamp_f64(curv_factor * age_factor * h * breakup * 1.35, 0.0, 1.0)
}

/// Rust-spread mask (`0..=1`) driven by mesh curvature (`< 0` marks concave
/// moisture-trapping crevices), cavity `ao`, `age_years`, `env`, and tileable
/// noise at `(u, v)`.
///
/// Driven by [`corrosion_depth_um`]: a dry room (ISO 9223 C1) barely specks
/// iron even after decades, whereas a damp cellar (C4) or outdoors (C5) grows
/// thick spreading rust fronts out of crevices.
pub fn rust_spread(
    curvature: f64,
    ao: f64,
    age_years: f64,
    env: Environment,
    noise: &Noise,
    u: f64,
    v: f64,
) -> f64 {
    if age_years <= 0.0 || !age_years.is_finite() {
        return 0.0;
    }
    let depth_um = corrosion_depth_um(age_years, env);
    // ~250 µm of iron oxide produces heavy surface coverage; C1 at 50 yr is ~7.7 µm.
    let base_drive = 1.0 - float::exp(-depth_um / 220.0);
    let crevice = smoothstep(0.0, 10.0, (-curvature).max(0.0));
    let cavity = 1.0 - clamp_f64(ao, 0.0, 1.0);
    let bias = 0.40 * crevice + 0.35 * cavity;
    let front = noise.warped(u, v, 4, 4, 3, 0.55, 0.35) * 0.5 + 0.5;
    let threshold = clamp_f64(0.88 - 0.82 * base_drive - 0.30 * bias, 0.04, 0.96);
    let mask = smoothstep(threshold - 0.14, threshold + 0.14, front);
    clamp_f64(
        mask * (0.20 + 0.80 * base_drive).min(1.0)
            * smoothstep(0.0, 12.0, depth_um + 4.0 * bias * depth_um),
        0.0,
        1.0,
    )
}

/// Fingerprint and handling-smudge roughness-breakup mask (`0..=1`) at `(u, v)`
/// proportional to `handling` (`0..=1`).
#[inline(never)]
pub fn fingerprints(handling: f64, noise: &Noise, u: f64, v: f64) -> f64 {
    if handling <= 0.0 || !handling.is_finite() {
        return 0.0;
    }
    let h = clamp_f64(handling, 0.0, 1.0);
    // Clustered elliptical oil smudges with subtle concentric ridge modulation.
    let blotch = noise.fbm(u, v, 6, 4, 3, 0.5) * 0.5 + 0.5;
    let print_area = smoothstep(0.56 - 0.20 * h, 0.78 - 0.12 * h, blotch);
    if print_area <= 0.0 {
        return 0.0;
    }
    let ridge_field = noise.fbm(u, v, 24, 24, 2, 0.5);
    let ridges =
        0.5 + 0.5 * float::sin((u * 48.0 + v * 36.0 + 4.5 * ridge_field) * core::f64::consts::PI);
    clamp_f64(print_area * (0.55 + 0.45 * ridges) * h, 0.0, 1.0)
}

/// Minimum squared distance from point `(px, py)` to line segment `a..b`.
#[inline]
fn dist_to_segment(px: f64, py: f64, a: [f64; 2], b: [f64; 2]) -> f64 {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let len2 = abx * abx + aby * aby;
    if len2 <= 1e-18 {
        let dx = px - a[0];
        let dy = py - a[1];
        return float::sqrt(dx * dx + dy * dy);
    }
    let t = clamp_f64(((px - a[0]) * abx + (py - a[1]) * aby) / len2, 0.0, 1.0);
    let dx = px - (a[0] + t * abx);
    let dy = py - (a[1] + t * aby);
    float::sqrt(dx * dx + dy * dy)
}

/// Scuff mask (`0..=1`) along a walking or contact `path` (polyline in UV
/// space) of half-width `width`, aged by `age_years`.
pub fn scuffs_along(
    path: &[[f64; 2]],
    u: f64,
    v: f64,
    width: f64,
    age_years: f64,
    noise: &Noise,
) -> f64 {
    if path.len() < 2
        || width <= 0.0
        || age_years <= 0.0
        || !width.is_finite()
        || !age_years.is_finite()
    {
        return 0.0;
    }
    let mut min_d = f64::INFINITY;
    for pair in path.windows(2) {
        let d = dist_to_segment(u, v, pair[0], pair[1]);
        if d < min_d {
            min_d = d;
        }
    }
    let corridor = 1.0 - smoothstep(width * 0.25, width, min_d);
    if corridor <= 0.0 {
        return 0.0;
    }
    let age_factor = 1.0 - float::exp(-age_years / 18.0);
    let scratches = noise.fbm(u, v, 8, 40, 3, 0.5) * 0.5 + 0.5;
    let wear = smoothstep(0.28, 0.78, scratches);
    clamp_f64(corridor * age_factor * (0.35 + 0.65 * wear), 0.0, 1.0)
}

/// Full per-texel material state before or after weathering, including the
/// layered-surface clearcoat and anisotropy fields.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WearState {
    /// Linear RGB albedo or metal reflectance.
    pub albedo: [f64; 3],
    /// Perceptual base roughness (`0..=1`).
    pub roughness: f64,
    /// Metalness (`0..=1`).
    pub metallic: f64,
    /// Height above mean surface, metres.
    pub height: f64,
    /// Clearcoat top-layer strength (`0..=1`, e.g. varnish on oak).
    pub clearcoat: f64,
    /// Clearcoat perceptual roughness (`0..=1`).
    pub clearcoat_roughness: f64,
    /// Specular anisotropy strength (`-1..=1`).
    pub anisotropy: f64,
}

/// The five weathering masks evaluated at one texel, each in `0..=1`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WearMasks {
    /// Settled dust coverage.
    pub dust: f64,
    /// Worn-through convex edge coverage.
    pub edge_wear: f64,
    /// Spreading ferric-oxide rust coverage.
    pub rust: f64,
    /// Handling fingerprint / oil smudge strength.
    pub fingerprints: f64,
    /// Walking-path or friction scuffing strength.
    pub scuffs: f64,
}

/// Applies `masks` to `base`, thinning clearcoat, breaking up anisotropy,
/// roughening fingerprints, growing rust crust and settling dust on top.
/// `bare_albedo` is the exposed substrate colour revealed where varnish or
/// finish wears through on edges.
pub fn apply_weathering(base: WearState, masks: WearMasks, bare_albedo: [f64; 3]) -> WearState {
    let mut s = base;
    let edge = clamp_f64(masks.edge_wear, 0.0, 1.0);
    let scuff = clamp_f64(masks.scuffs, 0.0, 1.0);
    let fp = clamp_f64(masks.fingerprints, 0.0, 1.0);
    let rust = clamp_f64(masks.rust, 0.0, 1.0);
    let dust_m = clamp_f64(masks.dust, 0.0, 1.0);

    // 1. Edge wear: strips clearcoat varnish, exposes paler bare substrate, raises roughness.
    if edge > 0.0 {
        s.albedo = mix3(s.albedo, bare_albedo, 0.72 * edge);
        s.roughness = clamp_f64(
            s.roughness + (0.78 - s.roughness).max(0.0) * 0.65 * edge,
            0.04,
            1.0,
        );
        s.clearcoat *= 1.0 - edge;
        s.clearcoat_roughness = clamp_f64(s.clearcoat_roughness + 0.45 * edge, 0.04, 1.0);
        s.anisotropy *= 1.0 - 0.7 * edge;
        s.height -= 0.00018 * edge;
    }

    // 2. Scuffs: dull finish, pale scratches, break up anisotropy and clearcoat.
    if scuff > 0.0 {
        s.albedo = mix3(s.albedo, scale3(bare_albedo, 1.08), 0.45 * scuff);
        s.roughness = clamp_f64(
            s.roughness + (0.85 - s.roughness).max(0.0) * 0.55 * scuff,
            0.04,
            1.0,
        );
        s.clearcoat *= 1.0 - 0.85 * scuff;
        s.anisotropy *= 1.0 - 0.80 * scuff;
        s.height -= 0.00010 * scuff;
    }

    // 3. Fingerprints: skin-oil smudges push smooth surfaces toward semi-matte roughness.
    if fp > 0.0 {
        let target_r = 0.44;
        s.roughness = clamp_f64(
            s.roughness + (target_r - s.roughness) * 0.75 * fp,
            0.04,
            1.0,
        );
        s.albedo = scale3(s.albedo, 1.0 - 0.14 * fp * s.metallic);
        s.clearcoat_roughness = clamp_f64(s.clearcoat_roughness + 0.25 * fp, 0.04, 1.0);
        s.anisotropy *= 1.0 - 0.50 * fp;
    }

    // 4. Rust: flaky hydrated iron oxide crust replaces bare metal and stands proud.
    if rust > 0.0 {
        let rust_col = mix3([0.36, 0.105, 0.026], [0.52, 0.19, 0.042], rust * 0.5);
        s.albedo = mix3(s.albedo, rust_col, rust);
        s.metallic *= 1.0 - rust;
        s.roughness = clamp_f64(s.roughness + (0.91 - s.roughness) * rust, 0.04, 1.0);
        s.clearcoat *= 1.0 - rust;
        s.anisotropy *= 1.0 - rust;
        s.height += 0.00055 * rust;
    }

    // 5. Dust: fine pale matte film settles on top of every underlying layer.
    if dust_m > 0.0 {
        let dust_col = [0.56, 0.53, 0.47];
        s.albedo = mix3(s.albedo, dust_col, 0.82 * dust_m);
        s.roughness = clamp_f64(s.roughness + (0.96 - s.roughness) * dust_m, 0.04, 1.0);
        s.metallic *= 1.0 - 0.85 * dust_m;
        s.clearcoat *= 1.0 - 0.90 * dust_m;
        s.anisotropy *= 1.0 - 0.90 * dust_m;
        s.height += 0.00022 * dust_m;
    }

    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Acceptance value (`dust_zero_on_downward_faces`): downward-facing
    /// normals (`normal.y < 0`) and vertical faces (`normal.y == 0`) always
    /// receive exact `0.0` dust regardless of age, environment or noise.
    #[test]
    fn dust_zero_on_downward_faces() {
        let noise = Noise::new(7);
        for env in [
            Environment::DryRoom,
            Environment::DampCellar,
            Environment::Outdoors,
        ] {
            for normal in [
                [0.0, -1.0, 0.0],
                [0.3, -0.9, 0.2],
                [1.0, 0.0, 0.0],
                [0.0, 0.0, -1.0],
            ] {
                for &(u, v) in &[(0.1, 0.2), (0.5, 0.5), (0.85, 0.91)] {
                    let d = dust(normal, 0.2, 100.0, env, &noise, u, v);
                    assert!(
                        d.abs() <= 1e-9,
                        "expected 0 dust for normal {normal:?} in {env:?}, got {d}"
                    );
                    assert_eq!(d, 0.0);
                }
            }
        }
    }

    /// Upward-facing horizontal surfaces collect dust monotonically with age,
    /// sheltered cavities (lower AO) hold more dust than open faces, and age 0
    /// or degenerate normals produce exact 0.
    #[test]
    fn dust_accumulates_on_upward_faces_and_sheltered_crevices() {
        let noise = Noise::new(3);
        assert_eq!(
            dust(
                [0.0, 1.0, 0.0],
                0.5,
                0.0,
                Environment::DryRoom,
                &noise,
                0.3,
                0.4
            ),
            0.0
        );
        assert_eq!(
            dust(
                [0.0, 0.0, 0.0],
                0.5,
                50.0,
                Environment::DryRoom,
                &noise,
                0.3,
                0.4
            ),
            0.0
        );
        let d10 = dust(
            [0.0, 1.0, 0.0],
            0.8,
            10.0,
            Environment::DryRoom,
            &noise,
            0.3,
            0.4,
        );
        let d80 = dust(
            [0.0, 1.0, 0.0],
            0.8,
            80.0,
            Environment::DryRoom,
            &noise,
            0.3,
            0.4,
        );
        let d_sheltered = dust(
            [0.0, 1.0, 0.0],
            0.1,
            10.0,
            Environment::DryRoom,
            &noise,
            0.3,
            0.4,
        );
        assert!(d10 > 0.0 && d80 > d10);
        assert!(d_sheltered > d10);
        assert!(dust_thickness_um(0.0, Environment::DryRoom) == 0.0);
        assert!(
            Environment::DampCellar.dust_flux_ug_cm2_day()
                > Environment::DryRoom.dust_flux_ug_cm2_day()
        );
        assert!(
            Environment::DryRoom.dust_flux_ug_cm2_day()
                > Environment::Outdoors.dust_flux_ug_cm2_day()
        );
        assert!(
            dust_thickness_um(50.0, Environment::DampCellar)
                > dust_thickness_um(50.0, Environment::Outdoors)
        );
    }

    /// Edge wear acts only on convex curvature (`curvature > 0`) with positive
    /// age and handling, increasing as edges sharpen or age grows.
    #[test]
    fn edge_wear_follows_convex_curvature_and_age() {
        let noise = Noise::new(11);
        assert_eq!(edge_wear(0.0, 50.0, 1.0, &noise, 0.4, 0.6), 0.0);
        assert_eq!(edge_wear(-5.0, 50.0, 1.0, &noise, 0.4, 0.6), 0.0);
        assert_eq!(edge_wear(10.0, 0.0, 1.0, &noise, 0.4, 0.6), 0.0);
        assert_eq!(edge_wear(10.0, 50.0, 0.0, &noise, 0.4, 0.6), 0.0);
        let gentle = edge_wear(2.0, 20.0, 0.8, &noise, 0.4, 0.6);
        let sharp = edge_wear(15.0, 20.0, 0.8, &noise, 0.4, 0.6);
        let old = edge_wear(15.0, 100.0, 0.8, &noise, 0.4, 0.6);
        assert!(gentle > 0.0 && sharp > gentle && old > sharp);
    }

    /// ISO 9223 / 9224 corrosion depth and `rust_spread` grow far faster in a
    /// damp cellar (C4) and outdoors (C5) than in a dry heated room (C1), and
    /// crevices (`curvature < 0`, low AO) rust ahead of open convex faces.
    #[test]
    fn rust_spread_matches_iso9223_environment_rates() {
        let noise = Noise::new(19);
        assert_eq!(corrosion_depth_um(0.0, Environment::DampCellar), 0.0);
        let (r_dry, b_dry) = Environment::DryRoom.iso9223_steel_rate();
        let (r_cellar, b_cellar) = Environment::DampCellar.iso9223_steel_rate();
        let (r_out, b_out) = Environment::Outdoors.iso9223_steel_rate();
        assert!(r_dry < r_cellar && r_cellar < r_out);
        assert!(b_dry > 0.0 && b_cellar > 0.0 && b_out > 0.0);
        let dry_50 = corrosion_depth_um(50.0, Environment::DryRoom);
        let cellar_50 = corrosion_depth_um(50.0, Environment::DampCellar);
        let out_50 = corrosion_depth_um(50.0, Environment::Outdoors);
        assert!(dry_50 < 15.0 && cellar_50 > 300.0 && out_50 > cellar_50);
        assert_eq!(
            rust_spread(-10.0, 0.2, 0.0, Environment::DampCellar, &noise, 0.5, 0.5),
            0.0
        );
        let dry_r = rust_spread(-8.0, 0.3, 40.0, Environment::DryRoom, &noise, 0.5, 0.5);
        let cellar_r = rust_spread(-8.0, 0.3, 40.0, Environment::DampCellar, &noise, 0.5, 0.5);
        assert!(cellar_r > dry_r + 0.3, "cellar {cellar_r} vs dry {dry_r}");
        let env_ids = [
            (0, Environment::DryRoom),
            (1, Environment::DampCellar),
            (2, Environment::Outdoors),
            (99, Environment::DryRoom),
        ];
        for (id, expected) in env_ids {
            assert_eq!(Environment::from_id(id), expected);
            assert!(!expected.name().is_empty());
        }
    }

    /// Fingerprints scale with handling (zero when unhandled) and `scuffs_along`
    /// wears only along the polyline corridor.
    #[test]
    fn fingerprints_and_scuffs_along_path() {
        let noise = Noise::new(23);
        assert_eq!(fingerprints(0.0, &noise, 0.5, 0.5), 0.0);
        let mut max_fp = 0.0f64;
        for i in 0..16 {
            for j in 0..16 {
                let f = fingerprints(0.9, &noise, i as f64 / 16.0, j as f64 / 16.0);
                max_fp = max_fp.max(f);
            }
        }
        assert!(max_fp > 0.2, "expected visible fingerprints, max={max_fp}");

        let path = [[0.2, 0.5], [0.8, 0.5]];
        let on_path = scuffs_along(&path, 0.5, 0.5, 0.12, 30.0, &noise);
        let far = scuffs_along(&path, 0.5, 0.95, 0.12, 30.0, &noise);
        assert!(on_path > 0.1, "on_path={on_path}");
        assert_eq!(far, 0.0);
        assert_eq!(
            scuffs_along(&[[0.5, 0.5]], 0.5, 0.5, 0.1, 30.0, &noise),
            0.0
        );
    }

    /// `apply_weathering` leaves a state untouched when all masks are zero,
    /// thins clearcoat and reveals bare substrate under edge wear, breaks up
    /// anisotropy under scuffs/fingerprints, turns metal non-metallic under
    /// rust, and settles matte pale dust on top.
    #[test]
    fn apply_weathering_thins_clearcoat_and_breaks_anisotropy() {
        let base = WearState {
            albedo: [0.30, 0.20, 0.10],
            roughness: 0.20,
            metallic: 1.0,
            height: 0.0,
            clearcoat: 0.90,
            clearcoat_roughness: 0.08,
            anisotropy: 0.80,
        };
        assert_eq!(
            apply_weathering(base, WearMasks::default(), [0.7, 0.5, 0.3]),
            base
        );
        let worn = apply_weathering(
            base,
            WearMasks {
                edge_wear: 0.8,
                ..WearMasks::default()
            },
            [0.7, 0.5, 0.3],
        );
        assert!(worn.clearcoat < base.clearcoat * 0.3);
        assert!(worn.roughness > base.roughness);
        assert!(worn.anisotropy < base.anisotropy);
        assert!(worn.albedo[0] > base.albedo[0]);

        let rusted = apply_weathering(
            base,
            WearMasks {
                rust: 0.9,
                ..WearMasks::default()
            },
            [0.7, 0.5, 0.3],
        );
        assert!(rusted.metallic < 0.2);
        assert!(rusted.roughness > 0.8);
        assert!(rusted.height > 0.0);

        let dusty = apply_weathering(
            base,
            WearMasks {
                dust: 0.85,
                ..WearMasks::default()
            },
            [0.7, 0.5, 0.3],
        );
        assert!(dusty.roughness > 0.8);
        assert!(dusty.clearcoat < 0.25);
        assert!(dusty.albedo[2] > base.albedo[2]);
    }
}
