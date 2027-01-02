//! Analytical acceptance tests for the spatial profile and variance growth of
//! [`TrailField::diffuse_and_evaporate`] in `simbiguity-stigmergy`.
//!
//! Each step exchanges `d/4` of every cell with its four cardinal neighbours
//! and then retains `(1 − ρ)`:
//!
//! 1. **Spreading variance.** On an unbounded (or sufficiently wide periodic)
//!    lattice, every diffusion step adds `d/2` cell² to the variance along each
//!    axis regardless of initial shape or evaporation rate:
//!    `σ²(n) = σ²(0) + n · d / 2`.
//! 2. **Screened-diffusion steady state.** A point source depositing `S` per
//!    step settles to total mass `M = S(1 − ρ)/ρ` and continuum profile
//!    `c(r) = S / (2π D′) · K₀(r / ℓ)` with `D′ = d / 4`, `k = ρ / (1 − ρ)`,
//!    and screening length `ℓ = √(D′ / k) = √(d(1 − ρ) / (4ρ))` cells
//!    (Carslaw & Jaeger, *Conduction of Heat in Solids*, §10.4).

use std::f64::consts::{PI, SQRT_2};
use std::sync::OnceLock;

use simbiguity_stigmergy::{BoundaryMode, TrailField};

const GRID_SIZE: usize = 128;
const CENTRE: usize = 64;
const SOURCE_POS: f64 = 64.5;
const SOURCE_RATE: f64 = 1.0;
const DIFFUSION: f64 = 0.8;
const EVAPORATION: f64 = 1.0 / 501.0;
const STEADY_STEPS: usize = 12_000;
const VARIANCE_STEPS: usize = 200;

/// 12-digit reference values for the modified Bessel function `K₀(x)`.
const K0_AT_1: f64 = 0.421_024_438_241;
const K0_AT_2: f64 = 0.113_893_872_750;
const K0_AT_3: f64 = 0.034_739_504_386;
const EULER_GAMMA: f64 = 0.577_215_664_901_532_9;

/// Effective continuum diffusivity `D′ = d / 4` (cell² per step).
fn effective_diffusivity(d: f64) -> f64 {
    0.25 * d
}

/// Effective continuum linear-loss rate `k = ρ / (1 − ρ)` (per step).
fn effective_decay_rate(rho: f64) -> f64 {
    rho / (1.0 - rho)
}

/// Screening length `ℓ = √(D′ / k) = √(d(1 − ρ) / (4ρ))` in cells.
fn screening_length(d: f64, rho: f64) -> f64 {
    (effective_diffusivity(d) / effective_decay_rate(rho)).sqrt()
}

/// Modified Bessel function of the second kind `K₀(x)` for moderate positive
/// `x`, evaluated via its exact power series.
fn bessel_k0(x: f64) -> f64 {
    let half_x = 0.5 * x;
    let half_x_sq = half_x * half_x;
    let mut term = 1.0;
    let mut i0 = 1.0;
    let mut harmonic = 0.0;
    let mut harmonic_sum = 0.0;
    for k in 1..=32 {
        let kf = k as f64;
        term *= half_x_sq / (kf * kf);
        i0 += term;
        harmonic += 1.0 / kf;
        harmonic_sum += harmonic * term;
        if term < 1e-17 * i0 {
            break;
        }
    }
    -(half_x.ln() + EULER_GAMMA) * i0 + harmonic_sum
}

/// Runs the 128 × 128 periodic fed-spot benchmark once for 12,000 steps and
/// returns the converged [`TrailField`].
fn fed_steady_field() -> &'static TrailField {
    static FIELD: OnceLock<TrailField> = OnceLock::new();
    FIELD.get_or_init(|| {
        let mut field = TrailField::new(GRID_SIZE, GRID_SIZE, 1.0, 1)
            .expect("build periodic trail field")
            .with_boundary(BoundaryMode::Periodic);
        for _ in 0..STEADY_STEPS {
            field.deposit(0, SOURCE_POS, SOURCE_POS, SOURCE_RATE);
            field
                .diffuse_and_evaporate(DIFFUSION, EVAPORATION, None)
                .expect("diffuse and evaporate");
        }
        field
    })
}

/// Averages the four cardinal cells at distance `offset` from `(CENTRE, CENTRE)`.
fn cardinal_average(field: &TrailField, offset: usize) -> f64 {
    let px = field.cell(0, CENTRE + offset, CENTRE);
    let nx = field.cell(0, CENTRE - offset, CENTRE);
    let pz = field.cell(0, CENTRE, CENTRE + offset);
    let nz = field.cell(0, CENTRE, CENTRE - offset);
    0.25 * (px + nx + pz + nz)
}

/// Signed periodic offset of `index` from `CENTRE` on a `GRID_SIZE` torus.
fn periodic_offset(index: usize) -> f64 {
    let half = (GRID_SIZE / 2) as isize;
    let size = GRID_SIZE as isize;
    ((index as isize - CENTRE as isize + half).rem_euclid(size) - half) as f64
}

/// Computes `(σ_x², σ_z²)` about the distribution mean on the periodic torus.
fn periodic_variances(field: &TrailField) -> (f64, f64) {
    let mass = field.total_mass(0);
    assert!(mass > 0.0, "trail mass must be positive");

    let mut sum_x = 0.0;
    let mut sum_z = 0.0;
    for iz in 0..GRID_SIZE {
        let dz = periodic_offset(iz);
        for ix in 0..GRID_SIZE {
            let dx = periodic_offset(ix);
            let c = field.cell(0, ix, iz);
            sum_x += c * dx;
            sum_z += c * dz;
        }
    }
    let mean_x = sum_x / mass;
    let mean_z = sum_z / mass;

    let mut var_x = 0.0;
    let mut var_z = 0.0;
    for iz in 0..GRID_SIZE {
        let dz = periodic_offset(iz) - mean_z;
        for ix in 0..GRID_SIZE {
            let dx = periodic_offset(ix) - mean_x;
            let c = field.cell(0, ix, iz);
            var_x += c * dx * dx;
            var_z += c * dz * dz;
        }
    }
    (var_x / mass, var_z / mass)
}

/// Deposits a unit impulse at the grid centre and advances `steps` diffusion +
/// evaporation iterations on the periodic `GRID_SIZE × GRID_SIZE` domain.
fn diffuse_point_deposit(steps: usize, diffusion: f64, evaporation: f64) -> TrailField {
    let mut field = TrailField::new(GRID_SIZE, GRID_SIZE, 1.0, 1)
        .expect("build periodic trail field")
        .with_boundary(BoundaryMode::Periodic);
    field.deposit(0, SOURCE_POS, SOURCE_POS, 1.0);
    for _ in 0..steps {
        field
            .diffuse_and_evaporate(diffusion, evaporation, None)
            .expect("diffuse and evaporate");
    }
    field
}

/// Verifies `c(multiple · ℓ) / c(ℓ)` against `K₀(multiple) / K₀(1)` within
/// relative tolerance `tol`, after checking `bessel_k0` against the 12-digit
/// reference table and confirming `plan_expected` matches to 5 decimal places.
fn assert_cardinal_k0_ratio(multiple: usize, k0_at_multiple: f64, plan_expected: f64, tol: f64) {
    assert!((bessel_k0(1.0) - K0_AT_1).abs() <= 1e-12);
    assert!((bessel_k0(multiple as f64) - k0_at_multiple).abs() <= 1e-12);

    let field = fed_steady_field();
    let step_ell = screening_length(DIFFUSION, EVAPORATION).round() as usize;

    let c_1 = cardinal_average(field, step_ell);
    let c_m = cardinal_average(field, multiple * step_ell);
    let ratio = c_m / c_1;
    let expected = k0_at_multiple / K0_AT_1;
    assert!(
        (expected - plan_expected).abs() <= 1e-5,
        "analytic ratio {expected:.6} must match plan target {plan_expected:.5}"
    );

    let rel_err = (ratio - expected).abs() / expected;
    assert!(
        rel_err <= tol,
        "c({multiple}*ell)/c(ell) = {ratio:.6} differed from K0({multiple})/K0(1) = {expected:.6} by {:.4}% (limit ±{:.2}%)",
        rel_err * 100.0,
        tol * 100.0
    );
}

/// A steadily fed spot settles to total mass `S(1 − ρ)/ρ = 500.0` within
/// `1e-9` relative error.
#[test]
fn fed_trail_mass_settles_at_s_times_one_minus_rho_over_rho() {
    let field = fed_steady_field();
    let mass = field.total_mass(0);
    let expected = SOURCE_RATE * (1.0 - EVAPORATION) / EVAPORATION;
    assert!(
        (expected - 500.0).abs() <= 1e-12,
        "analytic steady mass {expected:.12} must equal 500.0"
    );

    let rel_err = (mass - expected).abs() / expected;
    assert!(
        rel_err <= 1e-9,
        "steady mass {mass:.12} differed from S(1-rho)/rho = {expected:.12} by {rel_err:.3e} (limit <= 1e-9)"
    );
}

/// At one screening length `ℓ = √(D′/k) = 10` cells, the normalised amplitude
/// `c(ℓ) · 2π D′ / S` equals `K₀(1) = 0.421024438241` within ±1%.
#[test]
fn fed_trail_at_one_screening_length_is_k0_of_one() {
    assert!((bessel_k0(1.0) - K0_AT_1).abs() <= 1e-12);

    let field = fed_steady_field();
    let ell = screening_length(DIFFUSION, EVAPORATION);
    assert!(
        (ell - 10.0).abs() <= 1e-12,
        "screening length {ell:.12} must equal 10 cells"
    );
    let step_ell = ell.round() as usize;

    let d_prime = effective_diffusivity(DIFFUSION);
    let c_avg = cardinal_average(field, step_ell);
    let c_plus_x = field.cell(0, CENTRE + step_ell, CENTRE);
    assert!(
        (c_plus_x - c_avg).abs() / c_avg <= 1e-12,
        "cardinal values at r=ell should be symmetric (+x={c_plus_x:.12}, avg={c_avg:.12})"
    );

    let measured = c_avg * (2.0 * PI * d_prime) / SOURCE_RATE;
    assert!(
        (K0_AT_1 - 0.42102).abs() <= 1e-5,
        "K0(1) = {K0_AT_1:.12} must match plan target 0.42102"
    );
    let rel_err = (measured - K0_AT_1).abs() / K0_AT_1;
    assert!(
        rel_err <= 0.01,
        "normalised c(ell) = {measured:.6} differed from K0(1) = {K0_AT_1:.6} by {:.4}% (limit ±1%)",
        rel_err * 100.0
    );
}

/// Between one and two screening lengths along the axes, `c(2ℓ)/c(ℓ)` matches
/// `K₀(2)/K₀(1) = 0.270516...` within ±0.5%.
#[test]
fn fed_trail_falls_by_k0_ratio_between_one_and_two_lengths() {
    assert_cardinal_k0_ratio(2, K0_AT_2, 0.27052, 0.005);
}

/// Between one and three screening lengths along the axes, `c(3ℓ)/c(ℓ)` matches
/// `K₀(3)/K₀(1) = 0.082512...` within ±1%.
#[test]
fn fed_trail_falls_by_k0_ratio_between_one_and_three_lengths() {
    assert_cardinal_k0_ratio(3, K0_AT_3, 0.08251, 0.01);
}

/// On the diagonal at offset `(±7, ±7)` (`r = 7√2 ≈ 9.90` cells), the steady
/// concentration matches `K₀(7√2/ℓ) · S / (2π D′)` within ±1%, verifying
/// equal diffusion along both axes.
#[test]
fn fed_trail_is_isotropic_on_the_diagonal() {
    let field = fed_steady_field();
    let ell = screening_length(DIFFUSION, EVAPORATION);
    let d_prime = effective_diffusivity(DIFFUSION);

    let diag_offset = 7usize;
    let r_diag = diag_offset as f64 * SQRT_2;
    let expected_c = bessel_k0(r_diag / ell) * SOURCE_RATE / (2.0 * PI * d_prime);

    let c_pp = field.cell(0, CENTRE + diag_offset, CENTRE + diag_offset);
    let c_np = field.cell(0, CENTRE - diag_offset, CENTRE + diag_offset);
    let c_pn = field.cell(0, CENTRE + diag_offset, CENTRE - diag_offset);
    let c_nn = field.cell(0, CENTRE - diag_offset, CENTRE - diag_offset);
    let c_avg = 0.25 * (c_pp + c_np + c_pn + c_nn);

    assert!(
        (c_pp - c_avg).abs() / c_avg <= 1e-12,
        "four diagonal quadrants must match (+,+={c_pp:.12}, avg={c_avg:.12})"
    );

    let ratio = c_pp / expected_c;
    let rel_err = (ratio - 1.0).abs();
    assert!(
        rel_err <= 0.01,
        "diagonal ratio c(7,7)/c_K0 = {ratio:.6} differed from 1.000 by {:.4}% (limit ±1%)",
        rel_err * 100.0
    );
}

/// A unit deposit diffused for 200 steps at `d = 0.8` grows in variance by
/// `n · d / 2 = 80.000` cell² along both `x` and `z` within `1e-9` relative
/// error, and positive evaporation `ρ > 0` scales mass without changing the
/// spatial variance.
#[test]
fn trail_variance_grows_by_half_d_per_step() {
    let expected_var = VARIANCE_STEPS as f64 * DIFFUSION * 0.5;
    assert!(
        (expected_var - 80.0).abs() <= 1e-12,
        "expected variance {expected_var:.12} must equal 80.0"
    );

    // Pure diffusion (rho = 0).
    let pure = diffuse_point_deposit(VARIANCE_STEPS, DIFFUSION, 0.0);
    let (var_x, var_z) = periodic_variances(&pure);
    let err_x = (var_x - expected_var).abs() / expected_var;
    let err_z = (var_z - expected_var).abs() / expected_var;
    assert!(
        err_x <= 1e-9 && err_z <= 1e-9,
        "pure diffusion variances ({var_x:.12}, {var_z:.12}) differed from {expected_var:.12} (rel errs {err_x:.3e}, {err_z:.3e}, limit <= 1e-9)"
    );

    // With evaporation (rho > 0): total mass decays, variance stays unchanged.
    let rho = 0.01;
    let decaying = diffuse_point_deposit(VARIANCE_STEPS, DIFFUSION, rho);
    let expected_mass = (1.0 - rho).powi(VARIANCE_STEPS as i32);
    assert!(
        (decaying.total_mass(0) - expected_mass).abs() / expected_mass <= 1e-9,
        "decaying mass should match (1 - rho)^n"
    );
    let (dvar_x, dvar_z) = periodic_variances(&decaying);
    let derr_x = (dvar_x - expected_var).abs() / expected_var;
    let derr_z = (dvar_z - expected_var).abs() / expected_var;
    assert!(
        derr_x <= 1e-9 && derr_z <= 1e-9,
        "evaporating diffusion variances ({dvar_x:.12}, {dvar_z:.12}) differed from {expected_var:.12} (rel errs {derr_x:.3e}, {derr_z:.3e}, limit <= 1e-9)"
    );
}
