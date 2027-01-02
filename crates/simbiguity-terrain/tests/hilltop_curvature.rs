//! Analytical acceptance tests for coupled tectonic uplift and linear
//! hillslope soil-creep diffusion (`∂h/∂t = U + D·∇²h`) in
//! `simbiguity-terrain`.
//!
//! A soil-mantled ridge rising uniformly at rate `U` between two channels held
//! at base level `x = ±L`, with diffusivity `D` and no fluvial incision
//! (`K = 0`), settles into Culling's (1963) parabola:
//!
//! ```text
//! h(x) = (U / (2 D)) · (L² − x²)
//! ```
//!
//! whose hilltop height is `h_ss = U·L²/(2D)` and whose uniform curvature is
//! `∂²h/∂x² = −U/D` (Roering, Perron & Kirchner, *EPSL* 264, 2007). Starting
//! from flat ground, the hilltop rises according to the Fourier series
//!
//! ```text
//! h(0, t) / h_ss = 1 − (32 / π³) · Σₙ (−1)ⁿ / (2n + 1)³ · exp(−(2n + 1)² t / τ),
//! τ = 4 L² / (π² D).
//! ```

use std::f64::consts::PI;
use std::sync::OnceLock;

use simbiguity_core::Simulation;
use simbiguity_terrain::{LandscapeParams, LandscapeSim, Layers, RockKind};

const WIDTH: usize = 41;
const HEIGHT: usize = 201;
const CELL_SIZE_M: f64 = 5.0;
const HALF_SPAN_M: f64 = ((WIDTH - 1) / 2) as f64 * CELL_SIZE_M;
const MID_X: usize = WIDTH / 2;
const MID_Y: usize = HEIGHT / 2;

const UPLIFT_M_PER_YR: f64 = 1.0e-4;
const DIFFUSIVITY_M2_PER_YR: f64 = 0.02;
const DT_YEARS: f64 = 1_000.0;
const STEADY_STEPS: usize = 3_000;
const TRANSIENT_STEPS: usize = 203;
const INIT_EPSILON: f64 = 1.0e-6;

/// Signed cross-ridge coordinate `x ∈ [−L, +L]` (m) for column index `x`.
fn cross_ridge_x_m(x: usize) -> f64 {
    (x as f64 - MID_X as f64) * CELL_SIZE_M
}

/// Analytic steady-state hilltop elevation `h_ss = U·L² / (2D)` (m).
fn analytic_hilltop_height() -> f64 {
    UPLIFT_M_PER_YR * HALF_SPAN_M * HALF_SPAN_M / (2.0 * DIFFUSIVITY_M2_PER_YR)
}

/// Analytic steady-state parabolic elevation `h_ss(x) = (U / 2D) · (L² − x²)`
/// at signed cross-ridge coordinate `x_m ∈ [−L, +L]`.
fn culling_parabola(x_m: f64) -> f64 {
    (UPLIFT_M_PER_YR / (2.0 * DIFFUSIVITY_M2_PER_YR)) * (HALF_SPAN_M * HALF_SPAN_M - x_m * x_m)
}

/// Largest absolute deviation `max_x |row[x] − h_ss(x)|` (m) across a
/// cross-ridge elevation row.
fn max_parabolic_deviation(row: &[f64]) -> f64 {
    row.iter()
        .enumerate()
        .map(|(x, &h_val)| (h_val - culling_parabola(cross_ridge_x_m(x))).abs())
        .fold(0.0_f64, f64::max)
}

/// Counts interior cells whose D8 flow receiver points to the cell itself.
fn count_self_draining_interior(receiver: &[u32]) -> usize {
    let mut self_draining = 0usize;
    for y in 1..(HEIGHT - 1) {
        let row = y * WIDTH;
        for x in 1..(WIDTH - 1) {
            let i = row + x;
            if receiver[i] as usize == i {
                self_draining += 1;
            }
        }
    }
    self_draining
}

/// Exact transient hilltop fraction `h(0, t) / h_ss` from the 1D Fourier
/// series for a ridge rising from flat ground between pinned channels at `±L`.
fn fourier_hilltop_fraction(t_years: f64, tau_years: f64) -> f64 {
    let mut series = 0.0;
    for n in 0..64 {
        let odd = (2 * n + 1) as f64;
        let sign = if n % 2 == 0 { 1.0 } else { -1.0 };
        let term = sign * (-(odd * odd) * t_years / tau_years).exp() / (odd * odd * odd);
        series += term;
        if term.abs() < 1e-16 {
            break;
        }
    }
    1.0 - (32.0 / (PI * PI * PI)) * series
}

/// Builds the 41 × 201 soil-mantled strip seeded at `ε = 1e-6` of the steady
/// parabola on interior cells (perimeter pinned at 0 m), with uniform uplift
/// `U = 1e-4 m/yr`, `D = 0.02 m²/yr`, zero fluvial incision, and talus off.
fn build_diffusive_ridge_sim() -> LandscapeSim {
    let mut heights = vec![0.0; WIDTH * HEIGHT];
    for y in 1..(HEIGHT - 1) {
        let row = y * WIDTH;
        for x in 1..(WIDTH - 1) {
            heights[row + x] = INIT_EPSILON * culling_parabola(cross_ridge_x_m(x));
        }
    }

    let mut params = LandscapeParams::default();
    params.stream_power.uplift_rate = UPLIFT_M_PER_YR;
    params.stream_power.erodibility_scale = 0.0;
    params.diffusivity = DIFFUSIVITY_M2_PER_YR;
    params.talus_enabled = false;

    LandscapeSim::from_heights(
        WIDTH,
        HEIGHT,
        CELL_SIZE_M,
        heights,
        Layers::uniform(RockKind::Sandstone),
        params,
        0,
    )
    .expect("valid diffusive ridge heightfield")
}

/// Runs the strip for 3,000 steps of 1,000 yr (3 Myr ≈ 14.8 τ) once and
/// returns the converged middle-row elevation profile (`y = 100`).
fn steady_middle_row() -> &'static [f64] {
    static ROW: OnceLock<Vec<f64>> = OnceLock::new();
    ROW.get_or_init(|| {
        let mut sim = build_diffusive_ridge_sim();
        for _ in 0..STEADY_STEPS {
            sim.step_years(DT_YEARS);
        }
        let heights = &sim.state().heights;
        let start = MID_Y * WIDTH;
        heights[start..(start + WIDTH)].to_vec()
    })
}

/// At steady state (3 Myr ≈ 14.8 τ), the hilltop elevation on the middle row
/// settles at Culling's `U·L² / (2D) = 25.000 m` within ±0.5%.
#[test]
fn diffusive_ridge_hilltop_reaches_u_l2_over_2d() {
    let row = steady_middle_row();
    let hilltop = row[MID_X];

    let expected = analytic_hilltop_height();
    assert!(
        (expected - 25.000).abs() < 1e-9,
        "analytic hilltop {expected:.12} must match table value 25.000 m"
    );

    let rel_err = (hilltop - expected).abs() / expected;
    assert!(
        rel_err <= 0.005,
        "hilltop height {hilltop:.6} m differed from U·L²/(2D) = {expected:.6} m by {:.4}% (limit ±0.5%)",
        rel_err * 100.0
    );
}

/// At steady state, the finite-difference hilltop curvature
/// `(h[i−1] − 2h[i] + h[i+1]) / dx²` equals `−U/D = −0.005000 m⁻¹` within
/// ±0.5% (Roering, Perron & Kirchner 2007).
#[test]
fn diffusive_ridge_hilltop_curvature_is_minus_u_over_d() {
    let row = steady_middle_row();
    let curvature =
        (row[MID_X - 1] - 2.0 * row[MID_X] + row[MID_X + 1]) / (CELL_SIZE_M * CELL_SIZE_M);

    let expected = -UPLIFT_M_PER_YR / DIFFUSIVITY_M2_PER_YR;
    assert!(
        (expected - (-0.005000)).abs() < 1e-9,
        "analytic curvature {expected:.12} must match table value -0.005000 m^-1"
    );

    let rel_err = (curvature - expected).abs() / expected.abs();
    assert!(
        rel_err <= 0.005,
        "hilltop curvature {curvature:.9} m^-1 differed from -U/D = {expected:.9} m^-1 by {:.4}% (limit ±0.5%)",
        rel_err * 100.0
    );
}

/// Across the entire middle row, the steady-state cross-section matches
/// Culling's parabola `h(x) = U·(L² − x²)/(2D)` with maximum relative
/// deviation ≤ 0.5% of the hilltop height.
#[test]
fn diffusive_ridge_profile_is_a_parabola() {
    let row = steady_middle_row();
    let h_ss = analytic_hilltop_height();
    assert!((h_ss - 25.000).abs() < 1e-9);

    let max_abs_dev = max_parabolic_deviation(row);
    let max_rel_dev = max_abs_dev / h_ss;
    assert!(
        (max_rel_dev - 0.0).abs() <= 0.005,
        "max relative deviation from Culling parabola was {:.4}% (max_abs={max_abs_dev:.6} m, limit <= 0.5%)",
        max_rel_dev * 100.0
    );
}

/// Starting from ε-flat ground, the hilltop at `t = 203 steps = 203,000 yr ≈ τ`
/// (`τ = 4L² / (π²D) = 202,642 yr`) matches the exact Fourier series
/// (`h(0, τ) / h_ss = 0.62034`) within ±2%.
#[test]
fn diffusive_ridge_reaches_0_620_of_its_height_at_one_tau() {
    let mut sim = build_diffusive_ridge_sim();
    for _ in 0..TRANSIENT_STEPS {
        sim.step_years(DT_YEARS);
    }

    let tau_years = 4.0 * HALF_SPAN_M * HALF_SPAN_M / (PI * PI * DIFFUSIVITY_M2_PER_YR);
    assert!(
        (tau_years - 202_642.367_284_675_54).abs() < 1e-6,
        "characteristic diffusion time tau={tau_years:.6} yr"
    );

    let at_one_tau = fourier_hilltop_fraction(tau_years, tau_years);
    assert!(
        (at_one_tau - 0.62034).abs() < 1e-5,
        "Fourier series at t=tau ({at_one_tau:.8}) must match table value 0.62034"
    );

    let t_years = TRANSIENT_STEPS as f64 * DT_YEARS;
    let expected_at_t = fourier_hilltop_fraction(t_years, tau_years);
    let h_ss = analytic_hilltop_height();
    let measured_fraction = sim.state().get(MID_X, MID_Y) / h_ss;

    let rel_err_exact = (measured_fraction - expected_at_t).abs() / expected_at_t;
    assert!(
        rel_err_exact <= 0.02,
        "transient fraction at t={t_years:.0} yr was {measured_fraction:.6}, expected {expected_at_t:.6} (err {:.4}%, limit ±2%)",
        rel_err_exact * 100.0
    );

    let rel_err_table = (measured_fraction - 0.62034).abs() / 0.62034;
    assert!(
        rel_err_table <= 0.02,
        "transient fraction {measured_fraction:.6} differed from 0.62034 by {:.4}% (limit ±2%)",
        rel_err_table * 100.0
    );
}

/// After the first geological step from ε-flat ground, zero interior cells in
/// `flow_workspace().receiver` drain to themselves, ensuring uniform uplift
/// reaches every interior cell.
#[test]
fn diffusive_ridge_has_no_self_draining_interior_cells() {
    let mut sim = build_diffusive_ridge_sim();
    sim.step_years(DT_YEARS);

    let self_draining = count_self_draining_interior(&sim.flow_workspace().receiver);
    assert_eq!(
        self_draining, 0,
        "expected 0 self-draining interior cells after first step, found {self_draining}"
    );
}
