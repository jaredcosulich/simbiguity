//! Plane Couette flow acceptance tests for the stable-fluids solver (`Fluid`).
//!
//! Between a fixed no-slip wall at `y = 0` and a wall sliding at speed `U` at
//! `y = H`, with periodic `x` boundaries, zero gravity, and no body force, the
//! flow stays strictly parallel (`v ≡ 0`, `u = u(y, t)`), so semi-Lagrangian
//! advection and pressure projection are exact identities and `Fluid::advance`
//! reduces to the implicit viscous solve `(I − ν·dt·∇²) u_new = u`.
//!
//! Three exact results are checked against Batchelor (*An Introduction to
//! Fluid Dynamics*, §4.3) and the discrete 1D tridiagonal operator:
//! 1. **Steady state**: `u(y) = U·y/H` is exact on the discrete staggered grid
//!    thanks to the no-slip (`−u`) and sliding-wall (`2U − u`) ghost cells.
//! 2. **Start-up transient**: from rest at `t = 0`,
//!    `u(y, t) = U·y/H + Σ_{n=1}^∞ (2U / nπ)(−1)^n sin(nπy/H) exp(−n²π²νt/H²)`.
//! 3. **First-order time accuracy**: backward Euler multiplies each discrete
//!    sine eigenmode by `1 / (1 + ν·dt·λ_h)` instead of `exp(−ν·dt·λ_h)`, so
//!    the L∞ error against the semi-discrete exact solution halves with `dt`.

#[path = "validation/couette.rs"]
mod couette_math;

use std::sync::OnceLock;

use couette_math::{
    couette_semidiscrete, couette_series, extract_x_profile, l_inf_diff, median_convergence_order,
};
use simbiguity_fluids::{Boundaries, Boundary, Fluid, FluidParams, Grid};

const NX: usize = 8;
const NY: usize = 32;
const H_GAP: f64 = 1.0;
const CELL_SIZE: f64 = H_GAP / (NY as f64);
const NU: f64 = 0.01;
const U_LID: f64 = 1.0;
const STARTUP_TIME: f64 = 5.0;
const SERIES_TERMS: usize = 4000;

/// Completed Couette channel run: grid geometry, final `x`-face velocities,
/// row-averaged `u` profile over all `NY` face rows, and worst-case column
/// spread across `x`.
struct CouetteRun {
    grid: Grid,
    u_faces: Vec<f64>,
    profile: Vec<f64>,
    max_x_spread: f64,
}

/// Builds the 8 × 32 × 1 periodic-in-`x` Couette channel parameters with
/// no-slip floor, sliding top lid at `u_lid`, `ν = 0.01 m²/s`, zero gravity,
/// and strict `1e-12` pressure tolerance.
fn couette_params(dt: f64, u_lid: f64) -> FluidParams {
    let mut p = FluidParams::air(NX, NY, 1, CELL_SIZE, dt);
    p.boundaries.x = [Boundary::Periodic; 2];
    p.boundaries.y = [Boundary::Wall, Boundary::Sliding([u_lid, 0.0, 0.0])];
    p.viscosity = NU;
    p.gravity = 0.0;
    p.body_force = [0.0; 3];
    p.pressure_tolerance = 1e-12;
    p
}

/// Advances a freshly constructed Couette channel for `steps` steps of size
/// `dt`, verifying on every step that the pressure solve converged,
/// `max_divergence() <= 1e-10`, and `max |v| <= 1e-12`.
fn run_couette(dt: f64, steps: usize, u_lid: f64) -> CouetteRun {
    let mut fluid = Fluid::new(couette_params(dt, u_lid)).expect("valid Couette params");
    for step in 0..steps {
        let stats = fluid.advance();
        assert!(
            stats.converged,
            "Couette solve failed at step {step} (residual={:.3e})",
            stats.residual
        );
        let div = fluid.max_divergence();
        assert!(
            div <= 1e-10,
            "step {step}: max_divergence = {div:.3e} (> 1e-10)"
        );
        let max_v = fluid.fields().u[1]
            .iter()
            .map(|v| v.abs())
            .fold(0.0_f64, f64::max);
        assert!(
            max_v <= 1e-12,
            "step {step}: max |v| = {max_v:.3e} (> 1e-12)"
        );
    }

    let grid = fluid.grid().clone();
    let u_faces = fluid.fields().u[0].clone();
    let (profile, max_x_spread) = extract_x_profile(&grid, &u_faces);

    CouetteRun {
        grid,
        u_faces,
        profile,
        max_x_spread,
    }
}

/// Shared deterministic start-up run (`dt = 0.05 s`, 100 steps, `t = 5.0 s`,
/// `U = 1.0 m/s`) reused across the mid-channel, full-profile, and reversed-lid
/// assertions.
fn cached_startup_run() -> &'static CouetteRun {
    static RUN: OnceLock<CouetteRun> = OnceLock::new();
    RUN.get_or_init(|| run_couette(0.05, 100, U_LID))
}

/// Verifies `couette_series` hits exact wall boundary values (`0` at `y = 0`,
/// `U` at `y = H`), reproduces the linear steady limit as `t → ∞`, scales
/// linearly with lid speed `U`, and matches `0.125588 m/s` at `y = 16.5/32`.
#[test]
fn couette_series_satisfies_boundaries_and_steady_limit() {
    assert!(couette_series(0.0, STARTUP_TIME, NU, H_GAP, U_LID, SERIES_TERMS).abs() <= 1e-15);
    assert!(
        (couette_series(H_GAP, STARTUP_TIME, NU, H_GAP, U_LID, SERIES_TERMS) - U_LID).abs()
            <= 1e-15
    );
    let steady_mid = couette_series(0.5, 200.0, NU, H_GAP, U_LID, SERIES_TERMS);
    assert!((steady_mid - 0.5 * U_LID).abs() <= 1e-8);
    let pos = couette_series(16.5 / 32.0, STARTUP_TIME, NU, H_GAP, U_LID, SERIES_TERMS);
    let neg = couette_series(16.5 / 32.0, STARTUP_TIME, NU, H_GAP, -U_LID, SERIES_TERMS);
    assert!((pos - 0.125588).abs() <= 1e-6);
    assert!((pos + neg).abs() <= 1e-15);
}

/// Verifies `couette_semidiscrete` handles `n = 0`, recovers zero velocity at
/// `t = 0`, converges to exact `U·y_j/H` at late time, and agrees with the
/// continuum series within `O(h²)` (`< 1e-3`) at `t = 5 s` on 32 cells.
#[test]
fn couette_semidiscrete_matches_zero_initial_steady_and_series() {
    assert!(couette_semidiscrete(0, STARTUP_TIME, NU, U_LID).is_empty());

    let at_zero = couette_semidiscrete(NY, 0.0, NU, U_LID);
    let zeros = vec![0.0; NY];
    assert!(l_inf_diff(&at_zero, &zeros) <= 1e-13);

    let at_steady = couette_semidiscrete(NY, 200.0, NU, U_LID);
    let linear: Vec<f64> = (0..NY)
        .map(|j| U_LID * (j as f64 + 0.5) * CELL_SIZE / H_GAP)
        .collect();
    assert!(l_inf_diff(&at_steady, &linear) <= 1e-8);

    let at_startup = couette_semidiscrete(NY, STARTUP_TIME, NU, U_LID);
    let series: Vec<f64> = (0..NY)
        .map(|j| {
            couette_series(
                (j as f64 + 0.5) * CELL_SIZE,
                STARTUP_TIME,
                NU,
                H_GAP,
                U_LID,
                SERIES_TERMS,
            )
        })
        .collect();
    assert!(l_inf_diff(&at_startup, &series) <= 1e-3);
}

/// Verifies `extract_x_profile`, `l_inf_diff`, and `median_convergence_order`
/// on synthetic grids and exact first-/second-order error sequences so profile
/// reduction and order estimation cannot silently mask regressions.
#[test]
fn couette_helpers_reduce_profiles_and_orders() {
    let grid = Grid::new(4, 3, 1, 0.25, Boundaries::closed()).expect("valid synthetic grid");
    let face_count: usize = grid.face_dims(0).into_iter().product();
    let mut u_faces = vec![0.0; face_count];
    for j in 0..3 {
        for i in 0..4 {
            let idx = grid.face(0, i, j, 0);
            u_faces[idx] = (j as f64) + if j == 2 { 0.1 * (i as f64) } else { 0.0 };
        }
    }
    let (profile, spread) = extract_x_profile(&grid, &u_faces);
    assert_eq!(profile.len(), 3);
    assert!((profile[0] - 0.0).abs() <= 1e-15);
    assert!((profile[1] - 1.0).abs() <= 1e-15);
    assert!((profile[2] - 2.15).abs() <= 1e-15);
    assert!((spread - 0.3).abs() <= 1e-15);

    assert!((l_inf_diff(&[1.0, -2.0, 3.5], &[1.0, -1.5, 3.0]) - 0.5).abs() <= 1e-15);
    assert_eq!(l_inf_diff(&[], &[]), 0.0);

    assert!((median_convergence_order(&[0.8, 0.4, 0.2, 0.1]) - 1.0).abs() <= 1e-15);
    assert!((median_convergence_order(&[0.64, 0.16, 0.04]) - 2.0).abs() <= 1e-15);
    assert!((median_convergence_order(&[1.0, 0.5, 0.125, 0.0625]) - 1.0).abs() <= 1e-15);
}

/// Steady plane Couette flow: after 4000 steps at `dt = 0.05 s` (`t = 200 s`,
/// where the continuum transient has decayed below `3e-9`), every `x`-face
/// matches the exact linear profile `U·y_j/H` within `0 ± 1e-6 m/s`.
#[test]
fn couette_steady_profile_is_exactly_linear() {
    let run = run_couette(0.05, 4000, U_LID);
    let grid = &run.grid;
    let u_faces = &run.u_faces;
    let face_nx = grid.face_dims(0)[0];
    let mut max_err = 0.0_f64;
    for j in 0..NY {
        let y_j = (j as f64 + 0.5) * CELL_SIZE;
        let expected = U_LID * y_j / H_GAP;
        for i in 0..face_nx {
            let err = (u_faces[grid.face(0, i, j, 0)] - expected).abs();
            max_err = max_err.max(err);
        }
    }
    assert!(
        (max_err - 0.0).abs() <= 1e-6,
        "steady Couette max |u - U*y/H| = {max_err:.3e} m/s (expected 0 ± 1e-6 m/s)"
    );
}

/// Start-up mid-channel speed: after 100 steps at `dt = 0.05 s` (`t = 5 s`,
/// `νt/H² = 0.05`), face row `j = 16` (`y = 16.5/32`) matches Batchelor's exact
/// Couette series value `0.125588 m/s` within `±0.003 m/s`.
#[test]
fn couette_startup_midchannel_matches_series() {
    let y_mid = 16.5 / (NY as f64);
    let series_mid = couette_series(y_mid, STARTUP_TIME, NU, H_GAP, U_LID, SERIES_TERMS);
    assert!(
        (series_mid - 0.125588).abs() <= 1e-6,
        "series reference at y=16.5/32: {series_mid:.8} differs from 0.125588"
    );

    let run = cached_startup_run();
    let u_mid = run.profile[16];
    assert!(
        (u_mid - 0.125588).abs() <= 0.003,
        "mid-channel u(j=16) = {u_mid:.6} m/s differs from 0.125588 m/s by {:.6} (> 0.003)",
        (u_mid - 0.125588).abs()
    );
}

/// Start-up full profile: at `t = 5 s` (`dt = 0.05 s`, 100 steps), the
/// row-averaged velocity across all 32 face rows stays uniform in `x` and
/// matches Batchelor's 4000-term Couette series to `0 ± 0.003 m/s` in L∞.
#[test]
fn couette_startup_profile_matches_series() {
    let run = cached_startup_run();
    assert!(
        run.max_x_spread <= 1e-12,
        "parallel Couette flow lost x-uniformity: max spread = {:.3e}",
        run.max_x_spread
    );

    let exact: Vec<f64> = (0..NY)
        .map(|j| {
            let y_j = (j as f64 + 0.5) * CELL_SIZE;
            couette_series(y_j, STARTUP_TIME, NU, H_GAP, U_LID, SERIES_TERMS)
        })
        .collect();
    let l_inf = l_inf_diff(&run.profile, &exact);
    assert!(
        (l_inf - 0.0).abs() <= 0.003,
        "Couette start-up L∞ error vs series = {l_inf:.6} m/s (expected 0 ± 0.003 m/s)"
    );
}

/// First-order temporal convergence: sweeping `dt = 0.1, 0.05, 0.025, 0.0125 s`
/// to `t = 5 s` against the exact semi-discrete tridiagonal solution yields
/// halving L∞ errors with a median log2 convergence order of `1.0 ± 0.1`.
#[test]
fn couette_startup_is_first_order_in_time() {
    let exact = couette_semidiscrete(NY, STARTUP_TIME, NU, U_LID);
    let cases = [(0.1, 50), (0.05, 100), (0.025, 200), (0.0125, 400)];
    let errors: Vec<f64> = cases
        .into_iter()
        .map(|(dt, steps)| {
            let run = run_couette(dt, steps, U_LID);
            l_inf_diff(&run.profile, &exact)
        })
        .collect();
    let median_order = median_convergence_order(&errors);

    assert!(
        (median_order - 1.0).abs() <= 0.1,
        "Couette temporal convergence order = {median_order:.4} (expected 1.0 ± 0.1; errors={errors:?})"
    );
}

/// Symmetry under lid reversal: driving the top lid at `U = −1 m/s` mirrors the
/// `U = +1 m/s` start-up velocity profile so `u(−U) + u(U)` vanishes across
/// every `x`-face within `0 ± 1e-12 m/s`.
#[test]
fn couette_reversed_lid_mirrors_the_profile() {
    let pos = cached_startup_run();
    let neg = run_couette(0.05, 100, -U_LID);

    let max_sum = pos
        .u_faces
        .iter()
        .zip(&neg.u_faces)
        .map(|(&up, &un)| (up + un).abs())
        .fold(0.0_f64, f64::max);
    assert!(
        (max_sum - 0.0).abs() <= 1e-12,
        "max |u(+U) + u(-U)| = {max_sum:.3e} m/s (expected 0 ± 1e-12 m/s)"
    );
}
