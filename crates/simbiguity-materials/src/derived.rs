//! Small helpers every engine would otherwise rewrite: head-on reflectance,
//! how fast heat spreads, mass, how much a room soaks up sound, how long it
//! rings, and how much a wall blocks.

use crate::{in_range, Material, MaterialError, Transmission, OCTAVE_BANDS_HZ};
use simbiguity_colour::metals::metal_by_id;
use simbiguity_math::float::{ln, powf, sqrt};

const PI: f64 = core::f64::consts::PI;

/// Validates a strictly positive finite parameter, naming it in the error.
fn positive(value: f64, what: &'static str) -> Result<f64, MaterialError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(MaterialError::InvalidParameter(what))
    }
}

/// Combined Hertzian contact modulus `E*` (Pa) of two elastic solids:
///
/// `1/E* = (1 − ν₁²)/E₁ + (1 − ν₂²)/E₂`
///
/// The softer solid dominates: glass hitting wool carpet has an `E*` hundreds
/// of thousands of times smaller than glass hitting granite, spreading the
/// impact over a far wider patch and longer duration.
pub fn effective_modulus(e1: f64, nu1: f64, e2: f64, nu2: f64) -> Result<f64, MaterialError> {
    let e1 = positive(e1, "Young's modulus")?;
    let e2 = positive(e2, "Young's modulus")?;
    let nu1 = in_range(nu1, 0.0, 0.4999, "Poisson's ratio")?;
    let nu2 = in_range(nu2, 0.0, 0.4999, "Poisson's ratio")?;
    let compliance = (1.0 - nu1 * nu1) / e1 + (1.0 - nu2 * nu2) / e2;
    Ok(1.0 / compliance)
}

/// Maximum elastic indentation `δ_max` (m) of a Hertzian collision between two
/// bodies of effective mass `mass` (kg), contact radius of curvature `radius`
/// (m), closing speed `speed` (m/s) and combined modulus `e_star` (Pa):
///
/// `δ_max = (15·m·v² / (16·E*·√R))^(2/5)`
pub fn hertz_max_indentation(
    mass: f64,
    radius: f64,
    speed: f64,
    e_star: f64,
) -> Result<f64, MaterialError> {
    let m = positive(mass, "mass")?;
    let r = positive(radius, "contact radius")?;
    let v = positive(speed, "impact speed")?;
    let e = positive(e_star, "effective modulus")?;
    Ok(powf(15.0 * m * v * v / (16.0 * e * sqrt(r)), 0.4))
}

/// Duration `τ` (s) of a Hertzian impact pulse: `τ = 2.94 · δ_max / v`.
///
/// Hard contacts (steel on stone, glass on granite) last tenths of a
/// millisecond; soft contacts (on wool carpet) last tens of milliseconds.
pub fn hertz_contact_time(
    mass: f64,
    radius: f64,
    speed: f64,
    e_star: f64,
) -> Result<f64, MaterialError> {
    let d = hertz_max_indentation(mass, radius, speed, e_star)?;
    Ok(2.94 * d / speed)
}

/// Peak contact force `F_max` (N) of a Hertzian collision:
/// `F_max = (4/3) · E* · √R · δ_max^(3/2)`.
pub fn hertz_peak_force(
    mass: f64,
    radius: f64,
    speed: f64,
    e_star: f64,
) -> Result<f64, MaterialError> {
    let d = hertz_max_indentation(mass, radius, speed, e_star)?;
    let r = positive(radius, "contact radius")?;
    let e = positive(e_star, "effective modulus")?;
    Ok(4.0 / 3.0 * e * sqrt(r) * d * sqrt(d))
}

/// Peak Hertzian contact pressure `p₀` (Pa) at the centre of the circular
/// contact patch under normal force `force` (N), contact radius `radius` (m)
/// and combined modulus `e_star` (Pa):
///
/// `p₀ = (6 · F · E*² / (π³ · R²))^(1/3)`
///
/// (Johnson, *Contact Mechanics*, eq. 4.24).
pub fn hertz_peak_pressure(force: f64, radius: f64, e_star: f64) -> Result<f64, MaterialError> {
    let f = positive(force, "contact force")?;
    let r = positive(radius, "contact radius")?;
    let e = positive(e_star, "effective modulus")?;
    Ok(powf(6.0 * f * e * e / (PI * PI * PI * r * r), 1.0 / 3.0))
}

/// Peak radial tensile stress `σ_r` (Pa) around the rim of a Hertzian contact
/// circle, which initiates Auerbach cone cracks in brittle solids:
///
/// `σ_r = ((1 − 2ν) / 3) · p₀`
///
/// At the centre of the contact the stress is compressive; just outside the
/// contact circle it pulls radially outward in tension.
pub fn hertz_ring_tensile_stress(
    peak_pressure: f64,
    poisson_ratio: f64,
) -> Result<f64, MaterialError> {
    let p0 = in_range(peak_pressure, 0.0, f64::MAX, "peak pressure")?;
    let nu = in_range(poisson_ratio, 0.0, 0.4999, "Poisson's ratio")?;
    Ok(((1.0 - 2.0 * nu) / 3.0) * p0)
}

/// Griffith fracture strength `σ_f` (Pa) of a brittle solid with Young's
/// modulus `youngs_modulus` (Pa), fracture surface energy `surface_energy`
/// (`γ`, J/m²) and crack half-length `flaw_size` (`a`, m):
///
/// `σ_f = √(2 · E · γ / (π · a))`
///
/// For soda-lime glass (`E = 70 GPa`, `γ = 1 J/m²`) with a 1 µm flaw this
/// gives 211 MPa — far below the theoretical atomic bond strength (~10 GPa),
/// explaining why microscopic scratches dominate glass breakage.
pub fn griffith_strength(
    youngs_modulus: f64,
    surface_energy: f64,
    flaw_size: f64,
) -> Result<f64, MaterialError> {
    let e = positive(youngs_modulus, "Young's modulus")?;
    let gamma = positive(surface_energy, "surface energy")?;
    let a = positive(flaw_size, "flaw size")?;
    Ok(sqrt(2.0 * e * gamma / (PI * a)))
}

/// Irwin fracture strength `σ_f` (Pa) from mode-I fracture toughness
/// `fracture_toughness` (`K_IC`, Pa·√m), surface-flaw half-length `flaw_size`
/// (`a`, m) and dimensionless flaw geometry factor `geometry_factor` (`Y`,
/// typically `1.12` for a surface crack):
///
/// `σ_f = K_IC / (Y · √(π · a))`
pub fn irwin_strength(
    fracture_toughness: f64,
    flaw_size: f64,
    geometry_factor: f64,
) -> Result<f64, MaterialError> {
    let k = positive(fracture_toughness, "fracture toughness")?;
    let a = positive(flaw_size, "flaw size")?;
    let y = positive(geometry_factor, "geometry factor")?;
    Ok(k / (y * sqrt(PI * a)))
}

/// The fraction of light a smooth surface reflects when seen straight on,
/// from its index of refraction `n` (in air):
///
/// `F0 = ((n − 1) / (n + 1))²`
///
/// Glass (n = 1.5) gives 0.04: a window reflects 4% head on, which is why
/// you see a faint reflection of yourself. Water (1.333) gives about 2%.
/// Renderers start the Fresnel curve from this value.
pub fn fresnel_f0(ior: f64) -> Result<f64, MaterialError> {
    let n = in_range(ior, 1.0, 10.0, "index of refraction")?;
    let r = (n - 1.0) / (n + 1.0);
    Ok(r * r)
}

/// Normal-incidence linear sRGB reflectance derived from a metal's measured
/// complex refractive index table (`Look::optical_constants`) integrated
/// under CIE D65 daylight.
///
/// Fails with [`MaterialError::NoData`] if the material has no look or no
/// measured optical-constant key.
pub fn metal_albedo(m: &Material) -> Result<[f64; 3], MaterialError> {
    let key = m
        .look
        .and_then(|l| l.optical_constants)
        .ok_or(MaterialError::NoData("optical constants"))?;
    let optical = metal_by_id(key).map_err(|_| MaterialError::NoData("optical constants"))?;
    Ok(optical.fresnel_linear_srgb(1.0))
}

/// Converts a transmissive material's glTF-style attenuation colour and
/// reference distance into Beer–Lambert absorption coefficients `σ_a` (`m⁻¹`)
/// per linear RGB channel: `σ_a = −ln(color) / distance`.
pub fn attenuation_coefficients(t: &Transmission) -> Result<[f64; 3], MaterialError> {
    let d = in_range(
        t.attenuation_distance.value,
        f64::MIN_POSITIVE,
        f64::MAX,
        "attenuation distance",
    )?;
    let mut out = [0.0; 3];
    for (o, c) in out.iter_mut().zip(t.attenuation_color.value) {
        let clamped = in_range(c, 0.0, 1.0, "attenuation color")?;
        *o = if clamped >= 1.0 {
            0.0
        } else {
            -ln(clamped.max(1e-6)) / d
        };
    }
    Ok(out)
}

/// Thermal diffusivity `α = k / (ρ·c)` in m²/s: how fast a temperature
/// change spreads through the material. Metals spread heat thousands of
/// times faster than wood, which is why a brass handle warms through
/// quickly and an oak one does not.
pub fn thermal_diffusivity(m: &Material) -> f64 {
    m.heat.conductivity.value / (m.mechanics.density.value * m.heat.specific_heat.value)
}

/// Mass in kg of `volume_m3` cubic metres of the material: `m = ρ·V`.
/// A cubic metre of water is a tonne.
pub fn mass(m: &Material, volume_m3: f64) -> Result<f64, MaterialError> {
    let v = in_range(volume_m3, 0.0, f64::MAX, "volume")?;
    Ok(m.mechanics.density.value * v)
}

/// Sabine absorption area `A = S·α` in m² (metric sabins), per octave band,
/// of `surface_m2` square metres of the material. Add the areas of every
/// surface in a room to get its total absorption.
pub fn absorption_area(m: &Material, surface_m2: f64) -> Result<[f64; 6], MaterialError> {
    let s = in_range(surface_m2, 0.0, f64::MAX, "surface area")?;
    let alpha = m
        .sound
        .absorption
        .ok_or(MaterialError::NoData("sound absorption"))?
        .value;
    let mut out = [0.0; 6];
    for (o, a) in out.iter_mut().zip(alpha) {
        *o = s * a;
    }
    Ok(out)
}

/// Sabine's reverberation time `T60 = 0.161 · V / A` in seconds: how long a
/// room of `volume_m3` with total absorption `area_m2` takes for a sound to
/// fade by 60 dB. A bare stone hall rings for seconds; a carpeted bedroom
/// for well under one.
pub fn reverberation_time(volume_m3: f64, area_m2: f64) -> Result<f64, MaterialError> {
    let v = in_range(volume_m3, 0.0, f64::MAX, "volume")?;
    let a = in_range(area_m2, f64::MIN_POSITIVE, f64::MAX, "absorption area")?;
    Ok(0.161 * v / a)
}

/// Sound transmission loss in dB through a panel of the material at its
/// typical barrier thickness, at `frequency_hz`, by the field-incidence
/// mass law:
///
/// `TL = 20·log10(m_s · f) − 47`, with `m_s = ρ · thickness` in kg/m².
///
/// Doubling the mass or the frequency adds 6 dB. Real walls fall short of
/// this at their coincidence frequency and wherever air leaks round a door,
/// so treat it as an upper estimate (Long, *Architectural Acoustics*, ch. 9).
pub fn transmission_loss_db(m: &Material, frequency_hz: f64) -> Result<f64, MaterialError> {
    let f = in_range(
        frequency_hz,
        OCTAVE_BANDS_HZ[0] / 2.0,
        OCTAVE_BANDS_HZ[5] * 2.0,
        "frequency",
    )?;
    let t = m
        .sound
        .barrier_thickness
        .ok_or(MaterialError::NoData("barrier thickness"))?
        .value;
    let surface_density = m.mechanics.density.value * t;
    Ok(20.0 * log10(surface_density * f) - 47.0)
}

/// Base-10 logarithm from the deterministic natural log: `log10 x = ln x / ln 10`.
fn log10(x: f64) -> f64 {
    ln(x) / core::f64::consts::LN_10
}

/// Beverloo's law mass discharge rate `W` (kg/s) for dry grains flowing out of
/// a circular horizontal orifice of diameter `orifice_diameter` (`D`, metres):
///
/// `W = C · ρ_b · √g · (D − k·d)^(5/2)` when `D > k·d`, and `0` when the
/// opening is narrower than the empty annulus `k·d` (arching / jamming).
///
/// Independent of the fill height above the opening (Janssen stress
/// saturation): an hourglass runs at a steady rate from full to nearly empty.
pub fn beverloo_mass_flow_rate(
    beverloo_c: f64,
    bulk_density: f64,
    gravity: f64,
    orifice_diameter: f64,
    beverloo_k: f64,
    grain_diameter: f64,
) -> Result<f64, MaterialError> {
    let c = positive(beverloo_c, "Beverloo C")?;
    let rho_b = positive(bulk_density, "bulk density")?;
    let g = positive(gravity, "gravity")?;
    let d_orifice = positive(orifice_diameter, "orifice diameter")?;
    let k = in_range(beverloo_k, 0.0, 10.0, "Beverloo k")?;
    let d_grain = positive(grain_diameter, "grain diameter")?;
    let eff = d_orifice - k * d_grain;
    if eff <= 0.0 {
        return Ok(0.0);
    }
    Ok(c * rho_b * sqrt(g) * eff * eff * sqrt(eff))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find;

    /// The textbook case: glass with n = 1.5 reflects ((0.5)/(2.5))² = 4%
    /// of the light that hits it straight on.
    #[test]
    fn glass_reflects_four_percent_head_on() {
        assert!((fresnel_f0(1.5).unwrap() - 0.04).abs() < 1e-9);
    }

    /// Water's catalog index 1.333 gives (0.333/2.333)² ≈ 2.04%, half what
    /// glass reflects: why a still pond is a dimmer mirror than a window.
    #[test]
    fn water_reflects_two_percent_head_on() {
        let n = find("water").unwrap().look.unwrap().ior.unwrap().value;
        assert!((fresnel_f0(n).unwrap() - 0.0204).abs() < 1e-4);
    }

    /// n = 1 (air into air) reflects nothing; n below 1 or NaN is refused.
    #[test]
    fn fresnel_edges() {
        assert_eq!(fresnel_f0(1.0), Ok(0.0));
        assert!(fresnel_f0(0.5).is_err());
        assert!(fresnel_f0(f64::NAN).is_err());
    }

    /// A cubic metre of water weighs a tonne, the textbook fact behind the
    /// original definition of the kilogram.
    #[test]
    fn cubic_metre_of_water_has_a_mass_of_a_tonne() {
        let water = find("water").unwrap();
        assert!((mass(water, 1.0).unwrap() - 1000.0).abs() < 1e-9);
        assert_eq!(
            mass(water, -1.0),
            Err(MaterialError::InvalidParameter("volume"))
        );
    }

    /// Oak's diffusivity is k/(ρc) = 0.17 / (700 × 2385) ≈ 1.02e-7 m²/s,
    /// and copper spreads heat over a thousand times faster.
    #[test]
    fn copper_spreads_heat_far_faster_than_oak() {
        let oak = thermal_diffusivity(find("oak").unwrap());
        assert!((oak - 0.17 / (700.0 * 2385.0)).abs() < 1e-18);
        let copper = thermal_diffusivity(find("copper").unwrap());
        assert!(copper / oak > 1000.0);
    }

    /// 20 m² of carpet at 1 kHz (α = 0.37) adds 7.4 m² of absorption; in a
    /// 50 m³ room with that alone, Sabine gives 0.161 × 50 / 7.4 ≈ 1.09 s.
    #[test]
    fn carpet_absorption_and_sabine_reverberation() {
        let a = absorption_area(find("wool-carpet").unwrap(), 20.0).unwrap();
        assert!((a[3] - 7.4).abs() < 1e-12);
        let t = reverberation_time(50.0, a[3]).unwrap();
        assert!((t - 0.161 * 50.0 / 7.4).abs() < 1e-12);
        assert_eq!(
            absorption_area(find("air").unwrap(), 1.0),
            Err(MaterialError::NoData("sound absorption"))
        );
        assert!(reverberation_time(50.0, 0.0).is_err());
    }

    /// A 4 mm pane is 10 kg/m², so at 500 Hz the mass law gives
    /// 20·log10(5000) − 47 ≈ 27.0 dB, and doubling the frequency adds 6 dB.
    #[test]
    fn mass_law_for_a_window_pane() {
        let glass = find("glass").unwrap();
        let at_500 = transmission_loss_db(glass, 500.0).unwrap();
        assert!((at_500 - (20.0 * 5000f64.log10() - 47.0)).abs() < 1e-9);
        let at_1k = transmission_loss_db(glass, 1000.0).unwrap();
        assert!((at_1k - at_500 - 20.0 * 2f64.log10()).abs() < 1e-9);
        assert!(transmission_loss_db(find("marble").unwrap(), 500.0).is_err());
        assert!(transmission_loss_db(glass, 10.0).is_err());
    }

    /// Our deterministic log10 agrees with the platform's to rounding, on
    /// powers of ten and in between.
    #[test]
    fn log10_matches_std() {
        for x in [1.0, 10.0, 1000.0, 5000.0, 0.01, 2.0] {
            assert!((log10(x) - x.log10()).abs() < 1e-12, "{x}");
        }
    }

    /// Beer–Lambert absorption coefficients `σ_a = -ln(c) / d` are higher in
    /// red and blue than green for bottle glass, positive for water, and reject
    /// invalid non-positive attenuation distances.
    #[test]
    fn attenuation_coefficients_match_beer_lambert_definition() {
        let bottle_tx = find("bottle-glass")
            .unwrap()
            .look
            .unwrap()
            .transmission
            .unwrap();
        let bottle = attenuation_coefficients(&bottle_tx).unwrap();
        assert!(bottle[0] > bottle[1] && bottle[2] > bottle[1]);
        let water_tx = find("water").unwrap().look.unwrap().transmission.unwrap();
        let water = attenuation_coefficients(&water_tx).unwrap();
        // Water absorbs red much faster than blue.
        assert!(water[0] > water[2] && water[2] > 0.0);
        let mut bad = water_tx;
        bad.attenuation_distance.value = 0.0;
        assert_eq!(
            attenuation_coefficients(&bad),
            Err(MaterialError::InvalidParameter("attenuation distance"))
        );
    }

    /// Acceptance test: Griffith fracture strength of soda-lime glass
    /// (`E = 70 GPa`, `γ = 1 J/m²`, `a = 1 µm`) equals `√(2·E·γ / (π·a))`
    /// ≈ 211 MPa within ±1%.
    #[test]
    fn griffith_glass_strength_one_micron_flaw() {
        let sigma_mpa = griffith_strength(70.0e9, 1.0, 1.0e-6).unwrap() / 1.0e6;
        let expected_mpa = 211.0;
        let rel_err = (sigma_mpa - expected_mpa).abs() / expected_mpa;
        assert!(
            rel_err <= 0.01,
            "expected 211 MPa ±1%, got {sigma_mpa:.3} MPa (rel_err={rel_err:.4})",
        );
        assert!(griffith_strength(0.0, 1.0, 1.0e-6).is_err());
        assert!(griffith_strength(70.0e9, -1.0, 1.0e-6).is_err());
        assert!(griffith_strength(70.0e9, 1.0, 0.0).is_err());
    }

    /// Irwin fracture strength `K_IC / (Y·√(π·a))` scales inversely with `√a`
    /// and rejects non-positive inputs.
    #[test]
    fn irwin_strength_matches_glass_flaw_scaling() {
        let s50 = irwin_strength(0.75e6, 50.0e-6, 1.12).unwrap();
        let s200 = irwin_strength(0.75e6, 200.0e-6, 1.12).unwrap();
        // Quadrupling flaw size halves strength.
        assert!((s50 / s200 - 2.0).abs() < 1e-12);
        assert!((s50 / 1.0e6 - 53.44).abs() < 0.2);
        assert!(irwin_strength(0.0, 50.0e-6, 1.12).is_err());
        assert!(irwin_strength(0.75e6, -1.0, 1.12).is_err());
        assert!(irwin_strength(0.75e6, 50.0e-6, 0.0).is_err());
    }

    /// Shared Hertzian contact formulas: glass on granite develops thousands of
    /// times higher peak pressure and shorter pulse than glass on wool carpet,
    /// and ring tensile stress is `((1 − 2ν)/3)·p₀`.
    #[test]
    fn hertz_contact_glass_on_granite_vs_carpet() {
        let glass = find("glass").unwrap().mechanics.elastic.unwrap();
        let granite = find("granite").unwrap().mechanics.elastic.unwrap();
        let carpet = find("wool-carpet").unwrap().mechanics.elastic.unwrap();

        let e_stone = effective_modulus(
            glass.youngs_modulus.value,
            glass.poisson_ratio.value,
            granite.youngs_modulus.value,
            granite.poisson_ratio.value,
        )
        .unwrap();
        let e_carpet = effective_modulus(
            glass.youngs_modulus.value,
            glass.poisson_ratio.value,
            carpet.youngs_modulus.value,
            carpet.poisson_ratio.value,
        )
        .unwrap();
        assert!(e_stone > 1.0e10 && e_stone < 5.0e10);
        assert!(e_stone / e_carpet > 1.0e4);

        let m = 0.16;
        let r = 0.032;
        let v = 3.8; // ~0.75 m drop
        let d_stone = hertz_max_indentation(m, r, v, e_stone).unwrap();
        let t_stone = hertz_contact_time(m, r, v, e_stone).unwrap();
        let f_stone = hertz_peak_force(m, r, v, e_stone).unwrap();
        let p_stone = hertz_peak_pressure(f_stone, r, e_stone).unwrap();
        let sr_stone = hertz_ring_tensile_stress(p_stone, glass.poisson_ratio.value).unwrap();

        let t_carpet = hertz_contact_time(m, r, v, e_carpet).unwrap();
        let f_carpet = hertz_peak_force(m, r, v, e_carpet).unwrap();
        let p_carpet = hertz_peak_pressure(f_carpet, r, e_carpet).unwrap();
        let sr_carpet = hertz_ring_tensile_stress(p_carpet, glass.poisson_ratio.value).unwrap();

        assert!(d_stone > 0.0 && d_stone < 1e-3);
        assert!(t_stone < 1e-3 && t_carpet > t_stone * 10.0);
        assert!(
            sr_stone > 100.0e6,
            "expected >100 MPa on stone, got {sr_stone}"
        );
        assert!(
            sr_carpet < 1.0e6,
            "expected <1 MPa on carpet, got {sr_carpet}"
        );

        // Exact identity checks and invalid-parameter rejections.
        assert!((t_stone - 2.94 * d_stone / v).abs() < 1e-15);
        assert!(
            (sr_stone - ((1.0 - 2.0 * glass.poisson_ratio.value) / 3.0) * p_stone).abs() < 1e-6
        );
        assert!(effective_modulus(-1.0, 0.2, 1e9, 0.2).is_err());
        assert!(effective_modulus(1e9, 0.5, 1e9, 0.2).is_err());
        assert!(hertz_max_indentation(0.0, r, v, e_stone).is_err());
        assert!(hertz_peak_pressure(0.0, r, e_stone).is_err());
        assert!(hertz_ring_tensile_stress(-1.0, 0.2).is_err());
        assert_eq!(hertz_ring_tensile_stress(0.0, 0.22), Ok(0.0));
    }

    /// Acceptance test: gold's linear sRGB albedo derived from Johnson & Christy
    /// optical constants matches the catalog entry within 0.03 per channel.
    #[test]
    fn gold_rgb_from_spectra_matches_catalog() {
        let gold = find("gold").unwrap();
        let derived = metal_albedo(gold).unwrap();
        let catalog = gold.look.unwrap().albedo.value;
        for (c, (d, cat)) in derived.iter().zip(catalog.iter()).enumerate() {
            let diff = (d - cat).abs();
            assert!(
                (diff - 0.0).abs() <= 0.03,
                "gold channel {c}: expected diff 0.0 ± 0.03, got {diff} (derived={d}, catalog={cat})"
            );
        }
    }

    /// Every catalog metal carrying optical constants returns a valid linear
    /// sRGB reflectance from `metal_albedo` that matches its cited catalog
    /// albedo within tolerance, while dielectrics and air return `NoData`.
    #[test]
    fn metal_albedo_covers_catalog_metals_and_rejects_non_metals() {
        for (id, tol) in [
            ("gold", 0.03),
            ("silver", 0.08),
            ("copper", 0.12),
            ("aluminium", 0.08),
            ("brass", 0.15),
            ("steel", 0.12),
            ("brushed-steel", 0.18),
            ("cast-iron", 0.25),
            ("chromium", 0.10),
        ] {
            let m = find(id).unwrap();
            let rgb = metal_albedo(m).unwrap();
            let cited = m.look.unwrap().albedo.value;
            assert!(
                rgb.iter().all(|&c| (0.0..=1.0).contains(&c) && c > 0.2),
                "{id}: {rgb:?}"
            );
            for (ch, (d, cat)) in rgb.iter().zip(cited.iter()).enumerate() {
                assert!(
                    (d - cat).abs() <= tol,
                    "{id} channel {ch}: derived={d:.3} cited={cat:.3} (tol {tol})"
                );
            }
        }
        assert_eq!(
            metal_albedo(find("oak").unwrap()),
            Err(MaterialError::NoData("optical constants"))
        );
        assert_eq!(
            metal_albedo(find("air").unwrap()),
            Err(MaterialError::NoData("optical constants"))
        );
    }

    /// Beverloo's law for dry quartz sand (C = 0.58, ρ_b = 1500 kg/m³,
    /// D = 10 mm, d = 1 mm, k = 1.5) gives W ≈ 0.0182 kg/s, jams to 0 when
    /// D ≤ k·d, scales as (D − k·d)^(5/2), and rejects invalid parameters.
    #[test]
    fn beverloo_mass_flow_rate_matches_reference_and_arching() {
        let dry = find("dry-sand").unwrap().mechanics.granular.unwrap();
        let w = beverloo_mass_flow_rate(
            dry.beverloo_c.value,
            dry.bulk_density.value,
            9.80665,
            0.010,
            dry.beverloo_k.value,
            dry.grain_diameter.value,
        )
        .unwrap();
        assert!(
            (w - 0.01815).abs() < 2e-4,
            "expected ~0.0182 kg/s, got {w:.6}"
        );
        // Arching / jamming when D <= k * d.
        assert_eq!(
            beverloo_mass_flow_rate(0.58, 1500.0, 9.80665, 0.0015, 1.5, 0.001),
            Ok(0.0)
        );
        assert_eq!(
            beverloo_mass_flow_rate(0.58, 1500.0, 9.80665, 0.001, 1.5, 0.001),
            Ok(0.0)
        );
        // Doubling effective diameter multiplies flow by 2^(5/2) = 4√2.
        let w2 = beverloo_mass_flow_rate(0.58, 1500.0, 9.80665, 0.0185, 1.5, 0.001).unwrap();
        assert!((w2 / w - 4.0 * core::f64::consts::SQRT_2).abs() < 1e-9);
        // Invalid parameters are rejected.
        assert!(beverloo_mass_flow_rate(0.0, 1500.0, 9.81, 0.01, 1.5, 0.001).is_err());
        assert!(beverloo_mass_flow_rate(0.58, -1.0, 9.81, 0.01, 1.5, 0.001).is_err());
        assert!(beverloo_mass_flow_rate(0.58, 1500.0, 0.0, 0.01, 1.5, 0.001).is_err());
        assert!(beverloo_mass_flow_rate(0.58, 1500.0, 9.81, 0.0, 1.5, 0.001).is_err());
        assert!(beverloo_mass_flow_rate(0.58, 1500.0, 9.81, 0.01, -0.1, 0.001).is_err());
        assert!(beverloo_mass_flow_rate(0.58, 1500.0, 9.81, 0.01, 1.5, 0.0).is_err());
    }
}
