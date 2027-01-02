//! Acceptance tests verifying Sherman (1978) exact linear sinusoidal ridge
//! speed-up, crest/trough antisymmetry, vertical `sinh` decay, precision-ratio
//! scaling, and discrete divergence-freeness.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::PI;
use std::sync::OnceLock;

use simbiguity_math::Vec3;

use super::{ApproachWind, MassConsistentField, MassConsistentScratch, DEFAULT_ALPHA_RATIO};

const NX: usize = 160;
const NZ: usize = 120;
const NY: usize = 32;
const CELL_SIZE_M: f64 = 25.0;
const DOMAIN_HEIGHT_M: f64 = 400.0;
const AMPLITUDE_M: f64 = 2.0;
const WAVELENGTH_M: f64 = 1000.0;
const APPROACH_SPEED_M_S: f64 = 10.0;
const MID_Z_M: f64 = (NZ as f64) * 0.5 * CELL_SIZE_M;

/// Two interior ridge crests (at `x = λ` and `x = 2λ` on the `4λ` domain).
const INTERIOR_CREST_XS: [f64; 2] = [WAVELENGTH_M, 2.0 * WAVELENGTH_M];

/// Two interior valley troughs (at `x = 1.5λ` and `x = 2.5λ` on the `4λ` domain).
const INTERIOR_TROUGH_XS: [f64; 2] = [1.5 * WAVELENGTH_M, 2.5 * WAVELENGTH_M];

/// Exact Sherman (1978) linear sinusoidal fractional speed-up at height `y`
/// above a crest: `ΔS(y) = r · a · k · sinh(r k (H − y)) / cosh(r k H)`.
fn sherman_linear_speed_up(alpha_ratio: f64, amplitude: f64, k: f64, h_domain: f64, y: f64) -> f64 {
    let rk = alpha_ratio * k;
    alpha_ratio * amplitude * k * (rk * (h_domain - y)).sinh() / (rk * h_domain).cosh()
}

/// Generates the `160 × 120` sinusoidal terrain heightfield
/// `h(x) = a · cos(2π x / λ)` evaluated at cell centres `(ix + 0.5) · dx` so
/// crests coincide with the lateral `x = 0` and `x = 4λ` boundaries.
fn build_sinusoid_heights(
    nx: usize,
    nz: usize,
    cell_size: f64,
    amplitude: f64,
    wavelength: f64,
) -> Vec<f64> {
    let k = 2.0 * PI / wavelength;
    let mut heights = vec![0.0; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            let x = (ix as f64 + 0.5) * cell_size;
            heights[iz * nx + ix] = amplitude * (k * x).cos();
        }
    }
    heights
}

/// Solves the 3D mass-consistent Sherman field over the sinusoidal terrain
/// under a uniform approach wind `U = 10 m/s` along `+X` for `alpha_ratio`.
fn solve_sinusoid_field(alpha_ratio: f64) -> (MassConsistentField, Vec<f64>) {
    let heights = build_sinusoid_heights(NX, NZ, CELL_SIZE_M, AMPLITUDE_M, WAVELENGTH_M);
    let z0 = vec![0.03; NX * NZ];
    let disp = vec![0.0; NX * NZ];
    let mut field = MassConsistentField::new(NX, NY, NZ, CELL_SIZE_M);
    let mut scratch = MassConsistentScratch::new(NX, NY, NZ);
    field
        .solve_in_place(
            &mut scratch,
            DOMAIN_HEIGHT_M,
            &heights,
            &z0,
            &disp,
            APPROACH_SPEED_M_S,
            1.0,
            0.0,
            10.0,
            alpha_ratio,
            ApproachWind::Uniform,
        )
        .expect("sinusoid uniform-approach solve should succeed");
    (field, heights)
}

/// Returns the cached default-ratio (`r = 1.25`) solved sinusoidal field so
/// the acceptance tests share the expensive 160 × 32 × 120 solve.
fn default_sinusoid_solution() -> &'static (MassConsistentField, Vec<f64>) {
    static SOLUTION: OnceLock<(MassConsistentField, Vec<f64>)> = OnceLock::new();
    SOLUTION.get_or_init(|| solve_sinusoid_field(DEFAULT_ALPHA_RATIO))
}

/// Samples the fractional horizontal speed-up `(u − U) / U` at height `agl`
/// above the local terrain elevation at `(x, MID_Z_M)`.
fn sample_fractional_speed_up(
    field: &MassConsistentField,
    heights: &[f64],
    x: f64,
    agl: f64,
) -> f64 {
    let terrain_h = crate::sample_2d(heights, NX, NZ, CELL_SIZE_M, x, MID_Z_M);
    let v = field.sample(Vec3::new(x, terrain_h + agl, MID_Z_M), heights);
    (v.x - APPROACH_SPEED_M_S) / APPROACH_SPEED_M_S
}

/// Averages the fractional speed-up across `xs` at height `agl` on the centre row.
fn mean_fractional_speed_up(
    field: &MassConsistentField,
    heights: &[f64],
    xs: &[f64],
    agl: f64,
) -> f64 {
    let sum: f64 = xs
        .iter()
        .map(|&x| sample_fractional_speed_up(field, heights, x, agl))
        .sum();
    sum / xs.len() as f64
}

/// Verifies that 10 m above sinusoidal ridge crests under a uniform approach
/// wind the solver matches Sherman's exact linear speed-up
/// `ΔS(10 m) = r·a·k·sinh(rk(H − 10))/cosh(rkH) = 0.014463` within ±5%.
#[test]
fn sinusoid_crest_speed_up_matches_sherman_linear_theory() {
    let (field, heights) = default_sinusoid_solution();
    let k = 2.0 * PI / WAVELENGTH_M;
    let formula_expected =
        sherman_linear_speed_up(DEFAULT_ALPHA_RATIO, AMPLITUDE_M, k, DOMAIN_HEIGHT_M, 10.0);
    assert!(
        (formula_expected - 0.014463).abs() < 1e-6,
        "analytical formula {formula_expected:.6} should match 0.014463"
    );
    let measured = mean_fractional_speed_up(field, heights, &INTERIOR_CREST_XS, 10.0);
    let rel_err = (measured - 0.014463).abs() / 0.014463;
    assert!(
        (measured - 0.014463).abs() <= 0.014463 * 0.05,
        "crest ΔS(10 m) = {measured:.6} differed from Sherman theory 0.014463 by {:.2}% (> 5%)",
        rel_err * 100.0
    );
}

/// Verifies that 10 m above sinusoidal valley troughs under a uniform approach
/// wind the solver matches Sherman's exact linear slow-down `-0.014463` within
/// ±5%, confirming crest/trough antisymmetry.
#[test]
fn sinusoid_trough_slow_down_matches_sherman_linear_theory() {
    let (field, heights) = default_sinusoid_solution();
    let k = 2.0 * PI / WAVELENGTH_M;
    let formula_expected =
        -sherman_linear_speed_up(DEFAULT_ALPHA_RATIO, AMPLITUDE_M, k, DOMAIN_HEIGHT_M, 10.0);
    assert!(
        (formula_expected - (-0.014463)).abs() < 1e-6,
        "analytical formula {formula_expected:.6} should match -0.014463"
    );
    let measured = mean_fractional_speed_up(field, heights, &INTERIOR_TROUGH_XS, 10.0);
    let rel_err = (measured - (-0.014463)).abs() / 0.014463;
    assert!(
        (measured - (-0.014463)).abs() <= 0.014463 * 0.05,
        "trough ΔS(10 m) = {measured:.6} differed from Sherman theory -0.014463 by {:.2}% (> 5%)",
        rel_err * 100.0
    );
}

/// Verifies that the sinusoidal crest speed-up decays vertically between 10 m
/// and 100 m according to `sinh(rk(H − 100)) / sinh(rk(H − 10)) = 0.4898`
/// within ±5%.
#[test]
fn sinusoid_speed_up_decays_as_sinh_with_height() {
    let (field, heights) = default_sinusoid_solution();
    let k = 2.0 * PI / WAVELENGTH_M;
    let ds_10 = mean_fractional_speed_up(field, heights, &INTERIOR_CREST_XS, 10.0);
    let ds_100 = mean_fractional_speed_up(field, heights, &INTERIOR_CREST_XS, 100.0);
    let measured_ratio = ds_100 / ds_10;
    let formula_ratio =
        sherman_linear_speed_up(DEFAULT_ALPHA_RATIO, AMPLITUDE_M, k, DOMAIN_HEIGHT_M, 100.0)
            / sherman_linear_speed_up(DEFAULT_ALPHA_RATIO, AMPLITUDE_M, k, DOMAIN_HEIGHT_M, 10.0);
    assert!(
        (formula_ratio - 0.4898).abs() < 1e-4,
        "analytical sinh ratio {formula_ratio:.5} should match 0.4898"
    );
    let rel_err = (measured_ratio - 0.4898).abs() / 0.4898;
    assert!(
        (measured_ratio - 0.4898).abs() <= 0.4898 * 0.05,
        "vertical decay ΔS(100 m)/ΔS(10 m) = {measured_ratio:.5} (ds_10={ds_10:.6}, ds_100={ds_100:.6}) differed from sinh ratio 0.4898 by {:.2}% (> 5%)",
        rel_err * 100.0
    );
}

/// Verifies that changing the horizontal-to-vertical precision ratio from
/// `r = 1.0` to `r = 1.25` scales the 10 m crest speed-up by Sherman's exact
/// anisotropy factor `1.2428` within ±3%.
#[test]
fn sinusoid_speed_up_scales_with_precision_ratio() {
    let (field_default, heights_default) = default_sinusoid_solution();
    let (field_iso, heights_iso) = solve_sinusoid_field(1.0);
    let k = 2.0 * PI / WAVELENGTH_M;

    let ds_default =
        mean_fractional_speed_up(field_default, heights_default, &INTERIOR_CREST_XS, 10.0);
    let ds_iso = mean_fractional_speed_up(&field_iso, &heights_iso, &INTERIOR_CREST_XS, 10.0);
    let measured_ratio = ds_default / ds_iso;

    let formula_ratio =
        sherman_linear_speed_up(DEFAULT_ALPHA_RATIO, AMPLITUDE_M, k, DOMAIN_HEIGHT_M, 10.0)
            / sherman_linear_speed_up(1.0, AMPLITUDE_M, k, DOMAIN_HEIGHT_M, 10.0);
    assert!(
        (formula_ratio - 1.2428).abs() < 1e-4,
        "analytical precision-ratio scaling {formula_ratio:.5} should match 1.2428"
    );

    let rel_err = (measured_ratio - 1.2428).abs() / 1.2428;
    assert!(
        (measured_ratio - 1.2428).abs() <= 1.2428 * 0.03,
        "precision-ratio scaling ΔS(r=1.25)/ΔS(r=1.0) = {measured_ratio:.5} (r=1.25:{ds_default:.6}, r=1.0:{ds_iso:.6}) differed from theory 1.2428 by {:.2}% (> 3%)",
        rel_err * 100.0
    );
}

/// Verifies that the solved mass-consistent field over the sinusoidal ridge
/// domain enforces discrete divergence `max |∇·v| <= 1e-6 s⁻¹` everywhere.
#[test]
fn sinusoid_adjusted_field_is_divergence_free() {
    let (field, _heights) = default_sinusoid_solution();
    assert!(
        (field.max_divergence - 0.0).abs() <= 1e-6,
        "expected max discrete divergence 0 ± 1e-6 s^-1, got {:.3e}",
        field.max_divergence
    );
}
