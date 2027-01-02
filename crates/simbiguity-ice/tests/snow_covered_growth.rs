//! Acceptance tests pinning [`IceColumn`] growth under fixed snow cover against
//! the exact snow-modified Stefan law `(h + r)² = (h₀ + r)² + 2 k_i ΔT t / (ρ L)`.

use simbiguity_core::{Seconds, Simulation};
use simbiguity_ice::growth::{ICE_CONDUCTIVITY, ICE_DENSITY, LATENT_HEAT_FUSION, SECONDS_PER_DAY};
use simbiguity_ice::{ColumnConfig, ColumnForcing, ColumnInput, IceColumn};

const INITIAL_ICE_M: f64 = 0.30;
const SNOW_DEPTH_M: f64 = 0.05;
const SNOW_DENSITY_KG_M3: f64 = 300.0;
const SNOW_CONDUCTIVITY_W_M_K: f64 = 0.20;
const AIR_TEMP_C: f64 = -10.0;
const DELTA_T_K: f64 = 10.0;

/// Exact snow-modified Stefan ice thickness (metres) after `seconds` of
/// freezing at `delta_t` degrees below freezing, starting from `h0` metres of
/// ice under `snow_m` metres of snow with conductivity `k_snow`:
///
/// `(h + r)² = (h₀ + r)² + 2 k_i ΔT t / (ρ L)` with `r = (k_i / k_s) · h_s`.
fn snow_covered_stefan_m(h0: f64, snow_m: f64, k_snow: f64, delta_t: f64, seconds: f64) -> f64 {
    let r = (ICE_CONDUCTIVITY / k_snow) * snow_m;
    let shifted = h0 + r;
    (shifted * shifted
        + 2.0 * ICE_CONDUCTIVITY * delta_t * seconds / (ICE_DENSITY * LATENT_HEAT_FUSION))
        .sqrt()
        - r
}

/// Builds a 0 °C freshwater column with 30 cm initial black ice, configured
/// with `initial_snow_depth_m` metres of settled snow and constant −10 °C calm
/// forcing (zero snowfall).
fn configured_column(initial_snow_depth_m: f64) -> IceColumn {
    let mut column = IceColumn::new(ColumnConfig {
        depth_m: 10.0,
        n_layers: 20,
        initial_temp_c: 0.0,
        initial_salinity_psu: 0.0,
        initial_black_ice_m: INITIAL_ICE_M,
        initial_snow_depth_m,
        snow_density_kg_m3: SNOW_DENSITY_KG_M3,
        snow_conductivity_w_m_k: SNOW_CONDUCTIVITY_W_M_K,
        ..ColumnConfig::default()
    })
    .expect("valid snow-covered lake column config");

    column.apply(ColumnInput::Forcing(ColumnForcing {
        air_temp_c: AIR_TEMP_C,
        wind_speed_m_s: 0.0,
        snowfall_m_per_day: 0.0,
        snow_density_kg_m3: SNOW_DENSITY_KG_M3,
        snow_conductivity_w_m_k: SNOW_CONDUCTIVITY_W_M_K,
    }));

    column
}

/// Under 5 cm of snow (`k_s = 0.20`, `r = 0.55 m`), 30 cm of lake ice at
/// −10 °C grows in 30 days to the exact snow-modified Stefan thickness
/// `0.496359 m` (`±1e-4 m`).
#[test]
fn snow_covered_ice_after_30_days_matches_snow_modified_stefan() {
    let mut column = configured_column(SNOW_DEPTH_M);
    column.step(Seconds(30.0 * SECONDS_PER_DAY));

    let measured = column.state().total_ice_m();
    let exact = snow_covered_stefan_m(
        INITIAL_ICE_M,
        SNOW_DEPTH_M,
        SNOW_CONDUCTIVITY_W_M_K,
        DELTA_T_K,
        30.0 * SECONDS_PER_DAY,
    );

    assert!(
        (measured - exact).abs() <= 1e-4,
        "30-day snow-covered ice {measured:.6} m disagreed with snow-modified Stefan {exact:.6} m"
    );
    assert!(
        (measured - 0.496_359).abs() <= 1e-4,
        "30-day snow-covered ice expected 0.496359 ± 1e-4 m, got {measured:.6} m"
    );
}

/// Under 5 cm of snow (`k_s = 0.20`, `r = 0.55 m`), 30 cm of lake ice at
/// −10 °C grows in 60 days to the exact snow-modified Stefan thickness
/// `0.661295 m` (`±1e-4 m`).
#[test]
fn snow_covered_ice_after_60_days_matches_snow_modified_stefan() {
    let mut column = configured_column(SNOW_DEPTH_M);
    column.step(Seconds(60.0 * SECONDS_PER_DAY));

    let measured = column.state().total_ice_m();
    let exact = snow_covered_stefan_m(
        INITIAL_ICE_M,
        SNOW_DEPTH_M,
        SNOW_CONDUCTIVITY_W_M_K,
        DELTA_T_K,
        60.0 * SECONDS_PER_DAY,
    );

    assert!(
        (measured - exact).abs() <= 1e-4,
        "60-day snow-covered ice {measured:.6} m disagreed with snow-modified Stefan {exact:.6} m"
    );
    assert!(
        (measured - 0.661_295).abs() <= 1e-4,
        "60-day snow-covered ice expected 0.661295 ± 1e-4 m, got {measured:.6} m"
    );
}

/// Without snow cover (`h_s = 0`), the same 30 cm lake ice column at −10 °C
/// grows in 30 days to the exact bare-ice Stefan thickness `0.679976 m`
/// (`±1e-4 m`).
#[test]
fn bare_ice_from_30_cm_after_30_days_matches_stefan() {
    let mut column = configured_column(0.0);
    column.step(Seconds(30.0 * SECONDS_PER_DAY));

    let measured = column.state().total_ice_m();
    let exact = snow_covered_stefan_m(
        INITIAL_ICE_M,
        0.0,
        SNOW_CONDUCTIVITY_W_M_K,
        DELTA_T_K,
        30.0 * SECONDS_PER_DAY,
    );

    assert!(
        (measured - exact).abs() <= 1e-4,
        "30-day bare ice {measured:.6} m disagreed with Stefan {exact:.6} m"
    );
    assert!(
        (measured - 0.679_976).abs() <= 1e-4,
        "30-day bare ice expected 0.679976 ± 1e-4 m, got {measured:.6} m"
    );
}

/// After 30 days under 5 cm of snow at −10 °C, the ice–snow interface
/// temperature matches the linear conductive profile
/// `−ΔT · (h/k_i) / (h/k_i + h_s/k_s) = −4.7437 °C` (`±0.001 °C`).
#[test]
fn snow_ice_interface_temperature_after_30_days_matches_linear_profile() {
    let mut column = configured_column(SNOW_DEPTH_M);
    column.step(Seconds(30.0 * SECONDS_PER_DAY));

    let h = snow_covered_stefan_m(
        INITIAL_ICE_M,
        SNOW_DEPTH_M,
        SNOW_CONDUCTIVITY_W_M_K,
        DELTA_T_K,
        30.0 * SECONDS_PER_DAY,
    );
    let r_ice = h / ICE_CONDUCTIVITY;
    let r_snow = SNOW_DEPTH_M / SNOW_CONDUCTIVITY_W_M_K;
    let expected = -DELTA_T_K * r_ice / (r_ice + r_snow);
    let measured = column.state().ice_surface_temp_c;

    assert!(
        (measured - expected).abs() <= 1e-3,
        "interface temperature {measured:.6} °C disagreed with linear profile {expected:.6} °C"
    );
    assert!(
        (measured - (-4.7437)).abs() <= 1e-3,
        "interface temperature expected -4.7437 ± 0.001 °C, got {measured:.6} °C"
    );
}

/// Throughout 60 days under 5 cm of snow (below the 0.083 m flooding threshold
/// for 30 cm ice), no snow-ice forms and the dry snow depth remains 0.05 m.
#[test]
fn snow_covered_growth_never_floods() {
    let mut column = configured_column(SNOW_DEPTH_M);

    for day in 1..=60 {
        column.step(Seconds(SECONDS_PER_DAY));
        let s = column.state();
        assert!(
            (s.snow_ice_m - 0.0).abs() <= 1e-12,
            "day {day}: unexpected snow-ice {:.6e} m (expected 0.0 ± 1e-12 m)",
            s.snow_ice_m
        );
        assert!(
            (s.snow_depth_m - SNOW_DEPTH_M).abs() <= 1e-12,
            "day {day}: snow depth drifted to {:.9} m (expected {SNOW_DEPTH_M} m)",
            s.snow_depth_m
        );
        assert!(
            !s.flooded,
            "day {day}: column unexpectedly reported flooded"
        );
    }
}

/// Guards the test helper's arithmetic: the closed-form snow-modified Stefan
/// formula agrees with 720 composed one-hour flow-map roots to `1e-12 m`.
#[test]
fn snow_covered_stefan_helper_matches_composed_hourly_roots() {
    let r = (ICE_CONDUCTIVITY / SNOW_CONDUCTIVITY_W_M_K) * SNOW_DEPTH_M;
    let dt_s = 3_600.0;
    let delta_rhs = 2.0 * ICE_CONDUCTIVITY * DELTA_T_K * dt_s / (ICE_DENSITY * LATENT_HEAT_FUSION);

    let mut h = INITIAL_ICE_M;
    for _ in 0..720 {
        let shifted = h + r;
        h += (shifted * shifted + delta_rhs).sqrt() - shifted;
    }

    let closed_form = snow_covered_stefan_m(
        INITIAL_ICE_M,
        SNOW_DEPTH_M,
        SNOW_CONDUCTIVITY_W_M_K,
        DELTA_T_K,
        30.0 * SECONDS_PER_DAY,
    );

    assert!(
        (closed_form - h).abs() <= 1e-12,
        "closed form {closed_form:.15} m disagreed with 720 hourly roots {h:.15} m"
    );
    assert!(
        (closed_form - 0.496_359).abs() <= 1e-6,
        "closed form expected 0.496359 m, got {closed_form:.9} m"
    );
}
