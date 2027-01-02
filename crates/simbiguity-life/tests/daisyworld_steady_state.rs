//! Exact analytical coexistence steady-state acceptance tests for
//! Watson & Lovelock's (1983) Daisyworld (`simbiguity_life::Daisyworld`).
//!
//! When black and white daisies coexist with zero mutation, steady-state
//! balance `x·β(T_i) = γ` forces equal growth rates `β(T_b) = β(T_w)` on the
//! symmetric parabola (`T_b + T_w = 2·T_opt`, so `T_b = T_opt + d` and
//! `T_w = T_opt − d`), while the radiative local-temperature law fixes
//! `T_b⁴ − T_w⁴ = q'·(A_w − A_b)`, i.e. `8·T_opt³·d + 8·T_opt·d³ = q'·(A_w − A_b)`.
//! Both daisy local temperatures and the bare fertile fraction `x = γ/β(T_b)`
//! are therefore exact constants independent of solar luminosity `L`, and the
//! planetary effective temperature `T_e` *falls* as `L` rises (over-regulation).

use simbiguity_life::{
    Daisyworld, CLASSIC_BLACK_ALBEDO, CLASSIC_DEATH_RATE, CLASSIC_GROUND_ALBEDO,
    CLASSIC_INSULATION, CLASSIC_OPTIMUM_TEMP_C, CLASSIC_SOLAR_FLUX, CLASSIC_TOLERANCE_HALF_WIDTH_C,
    CLASSIC_WHITE_ALBEDO, STEFAN_BOLTZMANN, ZERO_CELSIUS,
};

/// Solves `8·T_opt·d·(T_opt² + d²) = q'·(A_w − A_b)` on `[0, half_width]` by
/// bisection for the luminosity-independent coexistence temperature half-gap
/// `d = T_b − T_opt = T_opt − T_w` in kelvin.
fn coexistence_half_gap_k() -> f64 {
    let t_opt_k = CLASSIC_OPTIMUM_TEMP_C + ZERO_CELSIUS;
    let rhs = CLASSIC_INSULATION * (CLASSIC_WHITE_ALBEDO - CLASSIC_BLACK_ALBEDO);

    // The left-hand side is strictly increasing on [0, ∞) and crosses rhs inside the bracket.
    let mut lo = 0.0_f64;
    let mut hi = CLASSIC_TOLERANCE_HALF_WIDTH_C;
    for _ in 0..80 {
        let mid = 0.5 * (lo + hi);
        let lhs = 8.0 * t_opt_k * mid * (t_opt_k * t_opt_k + mid * mid);
        if lhs < rhs {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Closed-form classic Daisyworld coexistence steady state at relative solar
/// luminosity `luminosity`, returning `(d, x, a_b, a_w, t_e_c)`:
///
/// - `d`: exact half-gap `T_b − T_opt = T_opt − T_w` in kelvin
/// - `x`: bare fertile ground fraction `γ / β(T_opt + d)`
/// - `a_b`, `a_w`: black and white daisy fractional coverages
/// - `t_e_c`: planetary effective temperature `T_e` in `°C`
fn coexistence(luminosity: f64) -> (f64, f64, f64, f64, f64) {
    let t_opt_k = CLASSIC_OPTIMUM_TEMP_C + ZERO_CELSIUS;
    let albedo_gap = CLASSIC_WHITE_ALBEDO - CLASSIC_BLACK_ALBEDO;
    let d = coexistence_half_gap_k();

    let delta = d / CLASSIC_TOLERANCE_HALF_WIDTH_C;
    let beta = 1.0 - delta * delta;
    let x = CLASSIC_DEATH_RATE / beta;

    // Solve the 2×2 linear system in (A_p, T_e⁴):
    //   T_e⁴ = (S·L / σ)·(1 − A_p)
    //   T_e⁴ = T_b⁴ − q'·(A_p − A_b)
    let tb_k = t_opt_k + d;
    let tb4 = tb_k * tb_k * tb_k * tb_k;
    let solar_t4 = CLASSIC_SOLAR_FLUX * luminosity / STEFAN_BOLTZMANN;
    let a_p = (solar_t4 - tb4 - CLASSIC_INSULATION * CLASSIC_BLACK_ALBEDO)
        / (solar_t4 - CLASSIC_INSULATION);
    let te4 = solar_t4 * (1.0 - a_p);
    let t_e_c = te4.sqrt().sqrt() - ZERO_CELSIUS;

    // With fertile_fraction p = 1.0, α_b + α_w = 1 − x and
    // A_p = x·A_g + α_b·A_b + (1 − x − α_b)·A_w.
    let total_daisies = 1.0 - x;
    let a_b = (x * CLASSIC_GROUND_ALBEDO + total_daisies * CLASSIC_WHITE_ALBEDO - a_p) / albedo_gap;
    let a_w = total_daisies - a_b;

    (d, x, a_b, a_w, t_e_c)
}

fn relax_classic(luminosity: f64) -> Daisyworld {
    let mut world = Daisyworld::classic();
    world
        .set_luminosity(luminosity)
        .expect("valid positive luminosity");
    world
        .relax_to_equilibrium(0.01, 1000.0)
        .expect("valid relaxation parameters");
    world
}

/// Coexisting black and white daisies sit exactly `d = 4.98070 K` above and
/// below `T_opt = 22.5 °C` (`27.4807 °C` and `17.5193 °C`) within `±1e-4 K`.
#[test]
fn coexisting_daisies_sit_the_exact_half_gap_either_side_of_the_optimum() {
    let (d, _, _, _, _) = coexistence(1.0);
    let expected_black_c = CLASSIC_OPTIMUM_TEMP_C + d;
    let expected_white_c = CLASSIC_OPTIMUM_TEMP_C - d;
    assert!(
        (d - 4.98070).abs() < 1e-4,
        "closed-form half-gap {d:.6} K diverged from 4.98070 K"
    );
    assert!(
        (expected_black_c - 27.4807).abs() < 1e-4 && (expected_white_c - 17.5193).abs() < 1e-4,
        "closed-form temperatures ({expected_black_c:.5}, {expected_white_c:.5}) °C diverged from (27.4807, 17.5193) °C"
    );

    let world = relax_classic(1.0);
    let black_c = world
        .local_temperature_c(0)
        .expect("black daisy species exists");
    let white_c = world
        .local_temperature_c(1)
        .expect("white daisy species exists");

    assert!(
        (black_c - expected_black_c).abs() <= 1e-4,
        "expected black daisy temperature {expected_black_c:.5} ± 1e-4 °C, got {black_c:.5} °C"
    );
    assert!(
        (white_c - expected_white_c).abs() <= 1e-4,
        "expected white daisy temperature {expected_white_c:.5} ± 1e-4 °C, got {white_c:.5} °C"
    );
}

/// Across coexisting luminosities `L = 0.9, 1.0, 1.1`, bare fertile ground
/// stays pinned at `x = γ / β(T_opt + d) = 0.326443` within `±1e-6`.
#[test]
fn bare_ground_is_gamma_over_beta_at_every_coexisting_luminosity() {
    for luminosity in [0.9, 1.0, 1.1] {
        let (_, expected_x, _, _, _) = coexistence(luminosity);
        assert!(
            (expected_x - 0.326443).abs() < 1e-6,
            "closed-form bare ground {expected_x:.8} diverged from 0.326443"
        );

        let world = relax_classic(luminosity);
        let actual_x = world.bare_ground();
        assert!(
            (actual_x - expected_x).abs() <= 1e-6,
            "at L = {luminosity}, expected bare ground {expected_x:.8} ± 1e-6, got {actual_x:.8}"
        );
    }
}

/// Local temperatures of both black and white daisies are invariant across
/// coexisting solar luminosities (`L = 0.9` vs `L = 1.1` differ by `≤ 1e-6 K`).
#[test]
fn daisy_temperatures_do_not_move_with_luminosity() {
    let dim = relax_classic(0.9);
    let bright = relax_classic(1.1);

    let black_diff = (dim.local_temperature_c(0).expect("black at L=0.9")
        - bright.local_temperature_c(0).expect("black at L=1.1"))
    .abs();
    let white_diff = (dim.local_temperature_c(1).expect("white at L=0.9")
        - bright.local_temperature_c(1).expect("white at L=1.1"))
    .abs();

    assert!(
        black_diff <= 1e-6,
        "black daisy temperature shifted by {black_diff:e} K between L = 0.9 and L = 1.1 (limit 1e-6 K)"
    );
    assert!(
        white_diff <= 1e-6,
        "white daisy temperature shifted by {white_diff:e} K between L = 0.9 and L = 1.1 (limit 1e-6 K)"
    );
}

/// At unit solar luminosity `L = 1.0`, equilibrium black and white fractional
/// coverages match the exact steady state (`0.275474` and `0.398083`) within `±1e-6`.
#[test]
fn coexistence_covers_match_the_exact_steady_state() {
    let (_, _, expected_black, expected_white, _) = coexistence(1.0);
    assert!(
        (expected_black - 0.275474).abs() < 1e-6 && (expected_white - 0.398083).abs() < 1e-6,
        "closed-form covers ({expected_black:.8}, {expected_white:.8}) diverged from (0.275474, 0.398083)"
    );

    let world = relax_classic(1.0);
    let (actual_black, actual_white) = world.coverage();
    assert!(
        (actual_black - expected_black).abs() <= 1e-6,
        "expected black cover {expected_black:.8} ± 1e-6, got {actual_black:.8}"
    );
    assert!(
        (actual_white - expected_white).abs() <= 1e-6,
        "expected white cover {expected_white:.8} ± 1e-6, got {actual_white:.8}"
    );
}

/// At unit solar luminosity `L = 1.0`, planetary effective temperature `T_e`
/// matches the exact steady state (`22.0138 °C`) within `±1e-4 K`.
#[test]
fn planet_temperature_matches_the_exact_steady_state_at_unit_luminosity() {
    let (_, _, _, _, expected_te_c) = coexistence(1.0);
    assert!(
        (expected_te_c - 22.0138).abs() < 1e-4,
        "closed-form T_e {expected_te_c:.5} °C diverged from 22.0138 °C"
    );

    let world = relax_classic(1.0);
    let actual_te_c = world.planet_temperature_c();
    assert!(
        (actual_te_c - expected_te_c).abs() <= 1e-4,
        "expected planet T_e {expected_te_c:.5} ± 1e-4 °C, got {actual_te_c:.5} °C"
    );
}

/// Raising solar luminosity from `L = 0.9` to `L = 1.1` *cools* the coexisting
/// planet from `23.2230 °C` to `21.0426 °C` (`ΔT_e = −2.1804 K ± 1e-4 K`),
/// demonstrating Watson & Lovelock's classic over-regulation.
#[test]
fn a_brighter_sun_cools_the_coexisting_planet() {
    let (_, _, _, _, expected_te_09) = coexistence(0.9);
    let (_, _, _, _, expected_te_11) = coexistence(1.1);
    let expected_delta = expected_te_11 - expected_te_09;
    assert!(
        (expected_te_09 - 23.2230).abs() < 1e-4
            && (expected_te_11 - 21.0426).abs() < 1e-4
            && (expected_delta - (-2.1804)).abs() < 1e-4,
        "closed-form over-regulation ({expected_te_09:.5} -> {expected_te_11:.5} °C, delta {expected_delta:.5} K) diverged from reference"
    );

    let dim = relax_classic(0.9);
    let bright = relax_classic(1.1);
    let actual_te_09 = dim.planet_temperature_c();
    let actual_te_11 = bright.planet_temperature_c();
    let actual_delta = actual_te_11 - actual_te_09;

    assert!(
        actual_delta < 0.0,
        "expected brighter sun to cool coexisting planet, got delta {actual_delta:.5} K"
    );
    assert!(
        (actual_delta - expected_delta).abs() <= 1e-4,
        "expected T_e(1.1) − T_e(0.9) = {expected_delta:.5} ± 1e-4 K, got {actual_delta:.5} K ({actual_te_09:.5} -> {actual_te_11:.5} °C)"
    );
}
