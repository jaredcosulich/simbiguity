//! Acceptance tests verifying Nye (1960) kinematic-wave propagation on an
//! inclined shallow-ice slab: a small thickness perturbation travels down-glacier
//! at `c = ∂q/∂H = (n + 1) · u_s = 4 · u_s`, four times faster than the surface
//! ice carrying it, while conserving bump volume and remaining invariant to the
//! time step.

use simbiguity_core::{Seconds, Simulation};
use simbiguity_glaciers::{
    Boundary, Glacier, GlacierParams, GLEN_N, GRAVITY, ICE_DENSITY, SECONDS_PER_YEAR, TEMPERATE_A,
};

const NX: usize = 120;
const NZ: usize = 5;
const DX_M: f64 = 100.0;
const SLOPE_DEG: f64 = 5.0;
const SLAB_H_M: f64 = 100.0;
const BUMP_M: f64 = 0.2;
const BUMP_X0_M: f64 = 4_000.0;
const BUMP_SIGMA_M: f64 = 300.0;
const DURATION_YR: f64 = 100.0;
const DEFAULT_STEP_YR: f64 = 1.0;

/// Analytical Nye (1960) kinematic-wave speed `c = (n + 1) · u_s` in `m/yr`
/// computed directly from Glen's flow-law constants (`A`, `ρ`, `g`, `α`, `H`).
fn nye_kinematic_wave_speed_m_yr() -> f64 {
    let sin_a = SLOPE_DEG.to_radians().sin();
    let rho_g_sin = ICE_DENSITY * GRAVITY * sin_a;
    let u_s_m_s = (2.0 * TEMPERATE_A / (GLEN_N + 1.0)) * rho_g_sin.powi(3) * SLAB_H_M.powi(4);
    (GLEN_N + 1.0) * u_s_m_s * SECONDS_PER_YEAR
}

/// Gaussian thickness bump `bump_m · exp(-0.5 · ((x - x0) / σ)²)` at cell `ix`.
fn gaussian_bump(ix: usize, bump_m: f64) -> f64 {
    let x = ix as f64 * DX_M;
    let z = (x - BUMP_X0_M) / BUMP_SIGMA_M;
    bump_m * (-0.5 * z * z).exp()
}

/// Builds a `120 × 5` inclined `5°` glacier slab of uniform thickness `100 m`
/// plus an optional Gaussian bump of amplitude `bump_m` (`σ = 300 m`, centred
/// at `x = 4 km`), using `pure_sia()`, `Boundary::OpenEnds`, and zero uniform
/// mass balance.
fn build_slab(bump_m: f64) -> Glacier {
    let tan_a = SLOPE_DEG.to_radians().tan();
    let mut bed = vec![0.0; NX * NZ];
    for iz in 0..NZ {
        for ix in 0..NX {
            bed[iz * NX + ix] = 3_000.0 - (ix as f64) * DX_M * tan_a;
        }
    }

    let mut glacier = Glacier::with_params(NX, NZ, &bed, DX_M, GlacierParams::pure_sia())
        .expect("inclined slab constructs");
    glacier.set_boundary(Boundary::OpenEnds);
    glacier
        .set_uniform_balance(Some(0.0))
        .expect("zero uniform balance");

    let mut thickness = vec![0.0; NX * NZ];
    for iz in 0..NZ {
        for ix in 0..NX {
            thickness[iz * NX + ix] = SLAB_H_M + gaussian_bump(ix, bump_m);
        }
    }
    glacier
        .set_thickness(&thickness)
        .expect("slab thickness sets");
    glacier
}

/// Steps the inclined slab for `DURATION_YR` years in chunks of `step_yr`
/// through the [`Simulation`] trait and returns the centre-row thickness slice.
fn run_slab_with_step(bump_m: f64, step_yr: f64) -> Vec<f64> {
    let mut glacier = build_slab(bump_m);
    let n_steps = (DURATION_YR / step_yr).round() as usize;
    let dt = Seconds((DURATION_YR / n_steps as f64) * SECONDS_PER_YEAR);
    for _ in 0..n_steps {
        glacier.step(dt);
    }

    let expected_elapsed_s = DURATION_YR * SECONDS_PER_YEAR;
    assert!(
        (glacier.elapsed_seconds() - expected_elapsed_s).abs() / expected_elapsed_s < 1.0e-9,
        "elapsed time clipped (substep cap hit?): got {} s, expected {} s",
        glacier.elapsed_seconds(),
        expected_elapsed_s
    );

    let mid_z = (NZ / 2) as f64 * DX_M;
    (0..NX)
        .map(|ix| glacier.thickness_at(ix as f64 * DX_M, mid_z))
        .collect()
}

/// Runs the inclined slab at the default `1 yr` step for `100 yr` and returns
/// the centre-row thickness profile.
fn run_slab(bump_m: f64) -> Vec<f64> {
    run_slab_with_step(bump_m, DEFAULT_STEP_YR)
}

/// Computes the centroid wave speed (`m/yr`) and volume retention ratio from
/// perturbed and undisturbed reference centre-row thickness profiles.
fn bump_metrics(perturbed: &[f64], reference: &[f64]) -> (f64, f64) {
    let mut init_sum = 0.0_f64;
    let mut init_moment = 0.0_f64;
    let mut final_sum = 0.0_f64;
    let mut final_moment = 0.0_f64;

    for ix in 0..NX {
        let x = ix as f64 * DX_M;
        let dh0 = gaussian_bump(ix, BUMP_M);
        init_sum += dh0;
        init_moment += x * dh0;

        let dh = perturbed[ix] - reference[ix];
        final_sum += dh;
        final_moment += x * dh;
    }

    let x_init = init_moment / init_sum;
    let x_final = final_moment / final_sum;
    let speed_m_yr = (x_final - x_init) / DURATION_YR;
    let volume_ratio = final_sum / init_sum;
    (speed_m_yr, volume_ratio)
}

/// Computes the centroid wave speed (`m/yr`) and volume retention ratio of a
/// Gaussian thickness bump evolved with time step `step_yr`.
fn measure_bump(step_yr: f64) -> (f64, f64) {
    let perturbed = run_slab_with_step(BUMP_M, step_yr);
    let reference = run_slab_with_step(0.0, step_yr);
    bump_metrics(&perturbed, &reference)
}

/// Asserts that `measured_m_yr` agrees with `expected_m_yr` within `rel_tol`.
fn assert_speed_within_tolerance(
    measured_m_yr: f64,
    expected_m_yr: f64,
    rel_tol: f64,
    label: &str,
) {
    let rel_err = (measured_m_yr - expected_m_yr).abs() / expected_m_yr;
    assert!(
        rel_err <= rel_tol,
        "{label} wave speed rel err {:.4}% > {:.2}% (measured={measured_m_yr:.5} m/yr, expected={expected_m_yr:.5} m/yr)",
        rel_err * 100.0,
        rel_tol * 100.0
    );
}

/// A small `0.2 m` thickening on a `100 m`, `5°` glacier slab travels at Nye's
/// kinematic-wave speed `c = (n + 1) · u_s = 7.30043 m/yr` within `±2%`.
#[test]
fn surge_bump_travels_at_nye_kinematic_wave_speed() {
    let expected_c = nye_kinematic_wave_speed_m_yr();
    assert!(
        (expected_c - 7.30043).abs() < 1.0e-4,
        "Nye kinematic-wave reference should be 7.30043 m/yr, got {expected_c:.6}"
    );

    let perturbed = run_slab(BUMP_M);
    let reference = run_slab(0.0);
    let (measured_c, _) = bump_metrics(&perturbed, &reference);
    assert_speed_within_tolerance(measured_c, expected_c, 0.02, "kinematic-wave");
}

/// The kinematic-wave speed of the bump is `n + 1 = 4` times the diagnostic
/// surface velocity `u_s` of the undisturbed slab within `±2%`.
#[test]
fn surge_bump_outruns_the_ice_four_to_one() {
    let (wave_speed_m_yr, _) = measure_bump(DEFAULT_STEP_YR);
    let undisturbed = build_slab(0.0);
    let mid_z = (NZ / 2) as f64 * DX_M;
    let u_s_m_yr = undisturbed.surface_velocity_at(BUMP_X0_M, mid_z).x * SECONDS_PER_YEAR;
    assert!(
        u_s_m_yr > 0.0,
        "undisturbed slab surface velocity must be positive, got {u_s_m_yr}"
    );

    let ratio = wave_speed_m_yr / u_s_m_yr;
    let expected_ratio = GLEN_N + 1.0;
    assert!(
        (expected_ratio - 4.000).abs() < 1.0e-12,
        "Nye kinematic-wave ratio n + 1 should be 4.000, got {expected_ratio:.6}"
    );
    let rel_err = (ratio - expected_ratio).abs() / expected_ratio;
    assert!(
        rel_err <= 0.02,
        "c / u_s ratio rel err {:.4}% > 2% (measured={ratio:.5}, expected={expected_ratio:.3}, c={wave_speed_m_yr:.5} m/yr, u_s={u_s_m_yr:.5} m/yr)",
        rel_err * 100.0
    );
}

/// Under zero mass balance, the integrated thickness difference of the bump
/// conserves its initial volume to `≤ 1e-6` relative error.
#[test]
fn surge_bump_keeps_its_volume() {
    let (_, volume_ratio) = measure_bump(DEFAULT_STEP_YR);
    let rel_err = (volume_ratio - 1.0).abs();
    assert!(
        rel_err <= 1.0e-6,
        "bump volume relative error {rel_err:.3e} > 1e-6 (volume_ratio={volume_ratio:.12})"
    );
}

/// Halving the simulation time step produces the same kinematic-wave speed,
/// matching Nye's `7.30043 m/yr` within `±2%` at both the default and half step.
#[test]
fn surge_bump_speed_does_not_depend_on_the_time_step() {
    let expected_c = nye_kinematic_wave_speed_m_yr();
    assert!(
        (expected_c - 7.30043).abs() < 1.0e-4,
        "Nye kinematic-wave reference should be 7.30043 m/yr, got {expected_c:.6}"
    );
    let (speed_default, _) = measure_bump(DEFAULT_STEP_YR);
    let (speed_half, _) = measure_bump(0.5 * DEFAULT_STEP_YR);

    assert_speed_within_tolerance(speed_default, expected_c, 0.02, "default-step");
    assert_speed_within_tolerance(speed_half, expected_c, 0.02, "half-step");
}
