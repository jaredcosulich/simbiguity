//! Normal-mode frequencies, nine-point stencil isotropy, and discrete energy
//! conservation for a closed [`crate::Tank`] with reflecting Dirichlet
//! boundaries.
//!
//! In a closed rectangular tank (`absorbing_width = 0`), the border rows and
//! columns (`i = 0`, `i = nx - 1`, `j = 0`, `j = ny - 1`) are held at `u = 0`,
//! giving effective cavity dimensions `Lx = (nx - 1)·h` and `Ly = (ny - 1)·h`.
//! The continuum fixed-edge membrane normal modes satisfy
//! `f_mn = (c/2)·sqrt((m/Lx)² + (n/Ly)²)` (Rayleigh, *The Theory of Sound*,
//! vol. 1 §194; Morse & Ingard, *Theoretical Acoustics*, §9.2), while the
//! leapfrog + nine-point isotropic stencil satisfies the exact discrete
//! dispersion relation
//! `sin²(ω·dt/2) = -(C²/4)·[⅔(2cos a + 2cos b) + ⅙·4cos a·cos b − 10/3]`.

#[path = "tank_modes_helpers.rs"]
mod helpers;

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::PI;

use crate::tank::Tank;
use helpers::{
    closed_tank, effective_extents, mode_shape, nine_point_eigenvalue, project_mode,
    spectral_peak_hz, DT, MODE_PERIODS, SPACING, WAVE_SPEED,
};

/// Exact continuum normal-mode frequency `f_mn = (c/2)·sqrt((m/Lx)² + (n/Ly)²)`
/// in hertz for a fixed-edge rectangular membrane of size `lx × ly`.
fn continuum_mode_hz(m: usize, n: usize, lx: f64, ly: f64, c: f64) -> f64 {
    let kx = m as f64 / lx;
    let ky = n as f64 / ly;
    0.5 * c * (kx * kx + ky * ky).sqrt()
}

/// Closed-form discrete normal-mode frequency in hertz for the tank's leapfrog
/// scheme with the nine-point isotropic Laplacian.
fn discrete_mode_hz(m: usize, n: usize, h: f64, dt: f64, c: f64, lx: f64, ly: f64) -> f64 {
    let h2_lambda = nine_point_eigenvalue(m, n, h, lx, ly);
    let courant = c * dt / h;
    let sin_half_sq = (-courant * courant * h2_lambda / 4.0).clamp(0.0, 1.0);
    let omega = (2.0 / dt) * sin_half_sq.sqrt().asin();
    omega / (2.0 * PI)
}

/// Seeds `tank` with pure standing mode `(m, n)` from zero velocity by setting
/// `cur = φ_mn` and `prev = (1 + ½ C² h²λ_mn) φ_mn = cos(−ω_disc·dt) φ_mn`.
fn excite_mode(tank: &mut Tank, m: usize, n: usize) {
    let (lx, ly) = effective_extents(tank);
    let h = tank.params().spacing;
    let h2_lambda = nine_point_eigenvalue(m, n, h, lx, ly);
    let c2 = tank.courant() * tank.courant();
    let prev_scale = 1.0 + 0.5 * c2 * h2_lambda;
    let cur = mode_shape(tank.nx(), tank.ny(), m, n);
    let prev: Vec<f64> = cur.iter().map(|u| u * prev_scale).collect();
    tank.set_field_for_test(&cur, &prev);
}

/// Measures the oscillation frequency (Hz) of mode `(m, n)` by projecting the
/// field onto `φ_mn` every step and fitting the mean period across at least
/// `periods` linearly interpolated upward zero crossings.
fn measure_mode_hz(tank: &mut Tank, m: usize, n: usize, periods: usize) -> f64 {
    let shape = mode_shape(tank.nx(), tank.ny(), m, n);
    let (lx, ly) = effective_extents(tank);
    let params = *tank.params();
    let f_est = discrete_mode_hz(m, n, params.spacing, params.dt, params.wave_speed, lx, ly);
    let total_steps = (((periods + 3) as f64 / f_est) / params.dt).ceil() as usize;

    let mut prev_proj = project_mode(tank.field(), &shape);
    let mut crossings = Vec::with_capacity(periods + 4);
    for step in 1..=total_steps {
        tank.advance();
        let proj = project_mode(tank.field(), &shape);
        if prev_proj < 0.0 && proj >= 0.0 {
            let frac = -prev_proj / (proj - prev_proj);
            crossings.push(((step - 1) as f64 + frac) * params.dt);
        }
        prev_proj = proj;
    }

    assert!(
        crossings.len() > periods,
        "mode ({m},{n}): expected more than {periods} crossings, got {}",
        crossings.len()
    );
    let counted = crossings.len() - 1;
    let avg_period = (crossings[counted] - crossings[0]) / counted as f64;
    1.0 / avg_period
}

/// Exact conserved discrete quadratic energy
/// `½ Σ_interior [(u^k − u^{k-1})² − C²·u^k·(h²∇²_9 u^{k-1})]`
/// of the undamped nine-point leapfrog scheme with zero Dirichlet boundaries.
fn discrete_leapfrog_energy(nx: usize, ny: usize, c2: f64, cur: &[f64], prev: &[f64]) -> f64 {
    let mut sum = 0.0_f64;
    for j in 1..ny - 1 {
        let row = j * nx;
        let up = &prev[row - nx..row];
        let mid = &prev[row..row + nx];
        let dn = &prev[row + nx..row + 2 * nx];
        for i in 1..nx - 1 {
            let du = cur[row + i] - mid[i];
            let edges = mid[i + 1] + mid[i - 1] + dn[i] + up[i];
            let corners = dn[i + 1] + dn[i - 1] + up[i + 1] + up[i - 1];
            let lap_prev = (2.0 / 3.0) * edges + (1.0 / 6.0) * corners - (10.0 / 3.0) * mid[i];
            sum += du * du - c2 * cur[row + i] * lap_prev;
        }
    }
    0.5 * sum
}

/// Excites mode `(m, n)` in the closed 1.0 × 0.8 m tank and returns
/// `(measured_hz, continuum_hz)`.
fn measure_rectangular_mode(m: usize, n: usize) -> (f64, f64) {
    let mut tank = closed_tank(1.0, 0.8);
    let (lx, ly) = effective_extents(&tank);
    assert!((lx - 1.0).abs() < 1e-12 && (ly - 0.8).abs() < 1e-12);

    let analytic = continuum_mode_hz(m, n, lx, ly, WAVE_SPEED);
    excite_mode(&mut tank, m, n);
    let measured = measure_mode_hz(&mut tank, m, n, MODE_PERIODS);
    (measured, analytic)
}

/// Verifies `Tank::set_field_for_test` copies interior cells while enforcing
/// zero displacement on all border and wall cells.
#[test]
fn set_field_for_test_keeps_borders_and_walls_zero() {
    let mut tank = closed_tank(0.10, 0.08);
    tank.add_wall(0.05, 0.04, 0.05, 0.04)
        .unwrap_or_else(|e| panic!("{e}"));
    let nx = tank.nx();
    let ny = tank.ny();
    let (wi, wj) = tank.cell_at(0.05, 0.04).unwrap_or_else(|e| panic!("{e}"));

    let cur = vec![2.5; nx * ny];
    let prev = vec![-1.25; nx * ny];
    tank.set_field_for_test(&cur, &prev);

    let field = tank.field();
    for j in 0..ny {
        for i in 0..nx {
            let k = j * nx + i;
            let on_border = i == 0 || i == nx - 1 || j == 0 || j == ny - 1;
            let is_wall = i == wi && j == wj;
            if on_border || is_wall {
                assert_eq!(field[k], 0.0, "cell ({i},{j}) must remain zero");
            } else {
                assert_eq!(field[k], 2.5, "interior cell ({i},{j}) must be copied");
            }
        }
    }
}

/// Verifies the extracted spectral peak estimator, mode orthogonality, and
/// discrete energy helper on synthetic inputs independent of tank stepping.
#[test]
fn mode_analysis_helpers_recover_synthetic_frequency_and_orthogonality() {
    let shape_11 = mode_shape(21, 17, 1, 1);
    let shape_21 = mode_shape(21, 17, 2, 1);
    assert!(project_mode(&shape_11, &shape_11) > 1.0);
    assert!(project_mode(&shape_11, &shape_21).abs() < 1e-12);

    let dt = 0.005;
    let target_hz = 1.37;
    let samples: Vec<f64> = (0..2000)
        .map(|k| (2.0 * PI * target_hz * k as f64 * dt).cos())
        .collect();
    let found = spectral_peak_hz(&samples, dt, 0.2, 3.0);
    assert!(
        (found - target_hz).abs() < 1e-4,
        "spectral_peak_hz returned {found:.6} Hz, expected {target_hz:.6} Hz"
    );

    let zeros = vec![0.0; 9 * 9];
    assert_eq!(discrete_leapfrog_energy(9, 9, 0.25, &zeros, &zeros), 0.0);
}

/// Acceptance test: mode (1,1) of a closed 1.0 × 0.8 m ripple tank (`c = 1 m/s`,
/// `h = 0.01 m`, `C = 0.5`) rings within `±0.1%` of the Rayleigh fixed-edge
/// membrane frequency `0.80039 Hz`.
#[test]
fn closed_tank_mode_11_matches_membrane_frequency() {
    let (measured, analytic) = measure_rectangular_mode(1, 1);
    assert!((analytic - 0.80039).abs() < 1e-5);
    let rel_err = (measured - 0.80039).abs() / 0.80039;
    assert!(
        rel_err <= 0.001,
        "mode (1,1): measured {measured:.6} Hz vs continuum {analytic:.6} Hz (rel err {rel_err:.3e})"
    );
}

/// Acceptance test: mode (2,1) of a closed 1.0 × 0.8 m ripple tank rings within
/// `±0.1%` of the Rayleigh fixed-edge membrane frequency `1.17925 Hz`.
#[test]
fn closed_tank_mode_21_matches_membrane_frequency() {
    let (measured, analytic) = measure_rectangular_mode(2, 1);
    assert!((analytic - 1.17925).abs() < 1e-5);
    let rel_err = (measured - 1.17925).abs() / 1.17925;
    assert!(
        rel_err <= 0.001,
        "mode (2,1): measured {measured:.6} Hz vs continuum {analytic:.6} Hz (rel err {rel_err:.3e})"
    );
}

/// Acceptance test: mode (3,2) of a closed 1.0 × 0.8 m ripple tank rings within
/// `±0.1%` of the Rayleigh fixed-edge membrane frequency `1.95256 Hz`.
#[test]
fn closed_tank_mode_32_matches_membrane_frequency() {
    let (measured, analytic) = measure_rectangular_mode(3, 2);
    assert!((analytic - 1.95256).abs() < 1e-5);
    let rel_err = (measured - 1.95256).abs() / 1.95256;
    assert!(
        rel_err <= 0.001,
        "mode (3,2): measured {measured:.6} Hz vs continuum {analytic:.6} Hz (rel err {rel_err:.3e})"
    );
}

/// Acceptance test: modes (1,1), (2,1), and (3,2) of the closed 1.0 × 0.8 m
/// ripple tank match the closed-form nine-point + leapfrog discrete dispersion
/// relation (`0.80033`, `1.17905`, and `1.95164 Hz`) to within `1e-4` relative.
#[test]
fn closed_tank_mode_32_matches_discrete_dispersion() {
    let cases = [(1, 1, 0.80033), (2, 1, 1.17905), (3, 2, 1.95164)];
    for (m, n, expected_discrete_hz) in cases {
        let mut tank = closed_tank(1.0, 0.8);
        let (lx, ly) = effective_extents(&tank);
        let discrete = discrete_mode_hz(m, n, SPACING, DT, WAVE_SPEED, lx, ly);
        assert!(
            (discrete - expected_discrete_hz).abs() < 1e-5,
            "mode ({m},{n}) discrete formula {discrete:.6} Hz != expected {expected_discrete_hz:.6} Hz"
        );

        excite_mode(&mut tank, m, n);
        let measured = measure_mode_hz(&mut tank, m, n, MODE_PERIODS);
        let rel_err = (measured - discrete).abs() / discrete;
        assert!(
            rel_err <= 1e-4,
            "mode ({m},{n}): measured {measured:.6} Hz vs discrete {discrete:.6} Hz (rel err {rel_err:.3e})"
        );
    }
}

/// Acceptance test: in a closed 0.35 m square tank (~9.9 cells per wavelength),
/// the continuum-degenerate pair `(7,1)` and `(5,5)` (`7² + 1² = 5² + 5² = 50`)
/// is split by the nine-point isotropic stencil by under `0.05%` (theory
/// `~0.010%`, whereas a five-point stencil splits them by `0.777%`).
#[test]
fn nine_point_stencil_splits_degenerate_modes_by_under_0_05_percent() {
    let mut tank_71 = closed_tank(0.35, 0.35);
    let mut tank_55 = closed_tank(0.35, 0.35);
    let (lx, ly) = effective_extents(&tank_71);
    assert!((lx - 0.35).abs() < 1e-12 && (ly - 0.35).abs() < 1e-12);

    let f_cont_71 = continuum_mode_hz(7, 1, lx, ly, WAVE_SPEED);
    let f_cont_55 = continuum_mode_hz(5, 5, lx, ly, WAVE_SPEED);
    assert!((f_cont_71 - f_cont_55).abs() < 1e-12);

    excite_mode(&mut tank_71, 7, 1);
    excite_mode(&mut tank_55, 5, 5);
    let f_71 = measure_mode_hz(&mut tank_71, 7, 1, MODE_PERIODS);
    let f_55 = measure_mode_hz(&mut tank_55, 5, 5, MODE_PERIODS);

    let d_71 = discrete_mode_hz(7, 1, SPACING, DT, WAVE_SPEED, lx, ly);
    let d_55 = discrete_mode_hz(5, 5, SPACING, DT, WAVE_SPEED, lx, ly);
    assert!(
        (f_71 - d_71).abs() / d_71 <= 1e-4,
        "(7,1): measured {f_71:.6} Hz vs discrete {d_71:.6} Hz"
    );
    assert!(
        (f_55 - d_55).abs() / d_55 <= 1e-4,
        "(5,5): measured {f_55:.6} Hz vs discrete {d_55:.6} Hz"
    );

    let mean_f = 0.5 * (f_71 + f_55);
    let split_percent = 100.0 * (f_55 - f_71).abs() / mean_f;
    assert!(
        split_percent <= 0.05,
        "degenerate pair split {split_percent:.4}% exceeds 0.05% (f_71={f_71:.5} Hz, f_55={f_55:.5} Hz)"
    );
}

/// Acceptance test: an off-centre broadband [`crate::Tank::drop_impulse`] in a
/// closed 1.0 × 0.8 m tank excites the lowest standing modes, whose projection
/// spectra peak within `±0.5%` of `f_11 = 0.80039 Hz` and `f_21 = 1.17925 Hz`.
#[test]
fn dropped_ripple_excites_the_lowest_mode() {
    let mut tank = closed_tank(1.0, 0.8);
    let (lx, ly) = effective_extents(&tank);
    tank.drop_impulse(0.27, 0.37, 0.06, 0.05)
        .unwrap_or_else(|e| panic!("{e}"));

    let shape_11 = mode_shape(tank.nx(), tank.ny(), 1, 1);
    let shape_21 = mode_shape(tank.nx(), tank.ny(), 2, 1);

    let steps = 8_000usize;
    let mut proj_11 = Vec::with_capacity(steps);
    let mut proj_21 = Vec::with_capacity(steps);
    for _ in 0..steps {
        proj_11.push(project_mode(tank.field(), &shape_11));
        proj_21.push(project_mode(tank.field(), &shape_21));
        tank.advance();
    }

    let f_11_expected = continuum_mode_hz(1, 1, lx, ly, WAVE_SPEED);
    let f_21_expected = continuum_mode_hz(2, 1, lx, ly, WAVE_SPEED);
    assert!((f_11_expected - 0.80039).abs() < 1e-5);
    assert!((f_21_expected - 1.17925).abs() < 1e-5);

    let f_11_peak = spectral_peak_hz(&proj_11, DT, 0.2, 3.0);
    let f_21_peak = spectral_peak_hz(&proj_21, DT, 0.2, 3.0);

    let rel_11 = (f_11_peak - 0.80039).abs() / 0.80039;
    let rel_21 = (f_21_peak - 1.17925).abs() / 1.17925;
    assert!(
        rel_11 <= 0.005,
        "mode (1,1) drop spectrum peaked at {f_11_peak:.5} Hz vs {f_11_expected:.5} Hz (rel err {rel_11:.3e})"
    );
    assert!(
        rel_21 <= 0.005,
        "mode (2,1) drop spectrum peaked at {f_21_peak:.5} Hz vs {f_21_expected:.5} Hz (rel err {rel_21:.3e})"
    );
}

/// Acceptance test: with `absorbing_width = 0`, the closed tank's discrete
/// leapfrog energy stays conserved within `≤ 1e-9` relative drift over `10^4`
/// steps, confirming no sponge damping leaks into a reflecting tank.
#[test]
fn closed_tank_keeps_its_discrete_energy() {
    let mut tank = closed_tank(1.0, 0.8);
    tank.drop_impulse(0.31, 0.29, 0.06, 0.05)
        .unwrap_or_else(|e| panic!("{e}"));

    let nx = tank.nx();
    let ny = tank.ny();
    let c2 = tank.courant() * tank.courant();

    let mut prev = tank.field().to_vec();
    tank.advance();
    let initial_energy = discrete_leapfrog_energy(nx, ny, c2, tank.field(), &prev);
    assert!(
        initial_energy > 0.0,
        "initial discrete energy must be positive, got {initial_energy}"
    );

    let total_steps = 10_000usize;
    let mut max_rel_drift = 0.0_f64;
    for step in 1..=total_steps {
        if step % 500 == 0 || step == total_steps {
            prev.copy_from_slice(tank.field());
            tank.advance();
            let energy = discrete_leapfrog_energy(nx, ny, c2, tank.field(), &prev);
            let rel_drift = (energy - initial_energy).abs() / initial_energy;
            if rel_drift > max_rel_drift {
                max_rel_drift = rel_drift;
            }
        } else {
            tank.advance();
        }
    }

    assert!(
        max_rel_drift <= 1e-9,
        "discrete leapfrog energy drifted by {max_rel_drift:.3e} over {total_steps} steps"
    );
}
