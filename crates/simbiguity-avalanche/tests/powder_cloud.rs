//! Quantitative acceptance tests for the suspended avalanche powder-snow cloud:
//! exponential gravitational settling, conservative 5-point turbulent spreading,
//! drag-decelerated upwind centroid drift, exact exponential speed decay,
//! numerical diffusion-number clamping at 0.22, and bit-exact SIMD/scalar parity.

use simbiguity_avalanche::{AvalancheField, Boundary, PowderParams, VoellmyParams};
use simbiguity_core::{Seconds, Simulation};

const GRID_W: usize = 160;
const GRID_H: usize = 160;
const DX: f64 = 5.0;
const DT: f64 = 0.05;
const STEPS_5S: usize = 100;
const PUFF_SIGMA_M: f64 = 20.0;

fn gaussian_puff(width: usize, height: usize, dx: f64, peak: f64, sigma_m: f64) -> Vec<f64> {
    let cx = ((width / 2) as f64 + 0.5) * dx;
    let cz = ((height / 2) as f64 + 0.5) * dx;
    let inv_two_sigma2 = 1.0 / (2.0 * sigma_m * sigma_m);
    let mut density = Vec::with_capacity(width * height);
    for iz in 0..height {
        let dz = (iz as f64 + 0.5) * dx - cz;
        for ix in 0..width {
            let dx_c = (ix as f64 + 0.5) * dx - cx;
            density.push(peak * (-(dx_c * dx_c + dz * dz) * inv_two_sigma2).exp());
        }
    }
    density
}

fn flat_powder_field(
    width: usize,
    height: usize,
    dx: f64,
    powder_params: PowderParams,
    density: &[f64],
    velocity: (f64, f64),
) -> AvalancheField {
    let bed = vec![0.0; width * height];
    let mut field = AvalancheField::new(width, height, &bed, dx, VoellmyParams::dry_snow(), 0xC10D)
        .expect("valid flat powder field");
    field.set_boundary(Boundary::Closed);
    field
        .set_depth(&vec![0.0; width * height])
        .expect("zero dense depth");
    field
        .set_powder_params(powder_params)
        .expect("valid powder params");
    field
        .set_powder_cloud(density, velocity)
        .expect("valid powder cloud");
    field
}

/// A quiescent powder cloud with default `k = 0.14 s⁻¹` settles so that after
/// 5 s (`100 × 0.05 s`) its total mass ratio `M(5 s) / M0` matches
/// `e^(-0.7) = 0.496585` within `±0.5%`.
#[test]
fn powder_cloud_mass_settles_as_exp_minus_k_t() {
    let puff = gaussian_puff(GRID_W, GRID_H, DX, 7.0, PUFF_SIGMA_M);
    let mut field = flat_powder_field(
        GRID_W,
        GRID_H,
        DX,
        PowderParams::default(),
        &puff,
        (0.0, 0.0),
    );
    let (m0, _, _, _, _) = field.powder_moments();
    assert!(m0 > 0.0);

    for _ in 0..STEPS_5S {
        field.try_step(DT).expect("step");
    }

    let (m_end, _, _, _, _) = field.powder_moments();
    let ratio = m_end / m0;
    let expected = 0.496585_f64;
    let exact = (-0.14_f64 * 5.0).exp();
    assert!((exact - expected).abs() < 1.0e-6);
    let rel_err = (ratio - expected).abs() / expected;
    assert!(
        rel_err <= 0.005,
        "settling mass ratio {ratio:.6} differed from e^-0.7 = {expected:.6} by {:.3}% (> 0.5%)",
        rel_err * 100.0
    );
}

/// A still powder cloud with `settling_rate = 0` and default `D = 16 m²/s`
/// grows its x- and z-variances by `2 D t = 160 m²` in 5 s within `±3%`
/// (accounting for the `1e-4` density floor trimming Gaussian tails).
#[test]
fn powder_cloud_variance_grows_by_two_d_t() {
    let puff = gaussian_puff(GRID_W, GRID_H, DX, 5.0, PUFF_SIGMA_M);
    let params = PowderParams {
        settling_rate: 0.0,
        ..PowderParams::default()
    };
    let mut field = flat_powder_field(GRID_W, GRID_H, DX, params, &puff, (0.0, 0.0));
    let (_, _, _, vx0, vz0) = field.powder_moments();

    for _ in 0..STEPS_5S {
        field.try_step(DT).expect("step");
    }

    let (_, _, _, vx1, vz1) = field.powder_moments();
    let dvx = vx1 - vx0;
    let dvz = vz1 - vz0;
    let expected = 160.0_f64;
    assert_eq!(
        expected,
        2.0 * params.diffusivity_m2_s * (STEPS_5S as f64 * DT)
    );
    let err_x = (dvx - expected).abs() / expected;
    let err_z = (dvz - expected).abs() / expected;
    assert!(
        err_x <= 0.03 && err_z <= 0.03,
        "variance growth (dvx={dvx:.3}, dvz={dvz:.3} m²) differed from 2Dt={expected:.1} m² by ({:.2}%, {:.2}%) (> 3%)",
        err_x * 100.0,
        err_z * 100.0
    );
}

/// A powder cloud initialized at `u0 = 10 m/s` with `settling_rate = 0` drifts
/// by the exact discrete drag-decayed sum `Σ_{n<100} u0·dt·e^(-0.45 n dt) = 20.1045 m`
/// in 5 s within `±0.5%`, with no lateral z-drift.
#[test]
fn powder_cloud_centroid_drifts_by_drag_decayed_sum() {
    let puff = gaussian_puff(GRID_W, GRID_H, DX, 5.0, PUFF_SIGMA_M);
    let params = PowderParams {
        settling_rate: 0.0,
        ..PowderParams::default()
    };
    let u0 = 10.0;
    let mut field = flat_powder_field(GRID_W, GRID_H, DX, params, &puff, (u0, 0.0));
    let (_, cx0, cz0, _, _) = field.powder_moments();

    for _ in 0..STEPS_5S {
        field.try_step(DT).expect("step");
    }

    let (_, cx1, cz1, _, _) = field.powder_moments();
    let actual_dx = cx1 - cx0;
    let expected_dx = 20.1045_f64;
    let drag = (-0.45_f64 * DT).exp();
    let exact_sum: f64 = (0..STEPS_5S).map(|n| u0 * DT * drag.powi(n as i32)).sum();
    assert!((exact_sum - expected_dx).abs() < 1.0e-4);
    let rel_err = (actual_dx - expected_dx).abs() / expected_dx;
    assert!(
        rel_err <= 0.005,
        "centroid drift {actual_dx:.5} m differed from discrete sum {expected_dx:.5} m by {:.3}% (> 0.5%)",
        rel_err * 100.0
    );
    assert!(
        (cz1 - cz0).abs() < 1.0e-6,
        "expected zero lateral z-drift, got {:.6} m",
        cz1 - cz0
    );
}

/// On the 5 s drag-decelerated drift run from `u0 = 10 m/s`, the uniform cloud
/// speed decays purely by `e^(-0.45 t)` to `10·e^(-2.25) = 1.05399 m/s` within
/// `±1e-9` relative error.
#[test]
fn powder_cloud_speed_decays_as_exp_minus_0_45_t() {
    let puff = gaussian_puff(GRID_W, GRID_H, DX, 5.0, PUFF_SIGMA_M);
    let params = PowderParams {
        settling_rate: 0.0,
        ..PowderParams::default()
    };
    let u0 = 10.0;
    let mut field = flat_powder_field(GRID_W, GRID_H, DX, params, &puff, (u0, 0.0));

    for _ in 0..STEPS_5S {
        field.try_step(DT).expect("step");
    }

    let expected_vx = u0 * (-0.45_f64 * (STEPS_5S as f64 * DT)).exp();
    assert!((expected_vx - 1.05399_f64).abs() < 1.0e-5);
    for (ix, iz) in [(80, 80), (10, 10), (150, 140)] {
        let (vx, vz) = field
            .powder_velocity_at(ix, iz)
            .expect("in-bounds cell velocity");
        let rel_err = (vx - expected_vx).abs() / expected_vx;
        assert!(
            rel_err <= 1.0e-9,
            "cell ({ix},{iz}) speed {vx:.12} differed from {expected_vx:.12} by rel_err={rel_err:.3e} (> 1e-9)"
        );
        assert_eq!(vz, 0.0);
    }
}

/// An extreme diffusivity `D = 1000 m²/s` (unclamped `D dt / dx² = 2.0`) is
/// clamped to an effective diffusion number of exactly `0.22 ± 1e-12` per step
/// (`Δvar = 2 · 0.22 · dx²`) and remains strictly non-negative and stable.
#[test]
fn powder_cloud_diffusion_number_is_clamped_at_0_22() {
    let (w, h, dx) = (32, 32, 5.0);
    let params = PowderParams {
        diffusivity_m2_s: 1000.0,
        settling_rate: 0.0,
        ..PowderParams::default()
    };
    let mut spike = vec![0.0; w * h];
    spike[(h / 2) * w + (w / 2)] = 5.0;
    let mut field = flat_powder_field(w, h, dx, params, &spike, (0.0, 0.0));
    let (m0, _, _, vx0, vz0) = field.powder_moments();
    assert_eq!(vx0, 0.0);
    assert_eq!(vz0, 0.0);

    field.try_step(DT).expect("clamped diffusion step");

    let (m1, _, _, vx1, vz1) = field.powder_moments();
    assert!((m1 - m0).abs() / m0 < 1.0e-12);
    let eff_diff_x = (vx1 - vx0) / (2.0 * dx * dx);
    let eff_diff_z = (vz1 - vz0) / (2.0 * dx * dx);
    assert!(
        (eff_diff_x - 0.22).abs() <= 1.0e-12 && (eff_diff_z - 0.22).abs() <= 1.0e-12,
        "expected clamped diffusion number 0.22 ± 1e-12, got ({eff_diff_x:.15}, {eff_diff_z:.15})"
    );

    for _ in 0..10 {
        field.try_step(DT).expect("subsequent stable step");
        for &rho in &field.state().powder_density {
            assert!(
                rho.is_finite() && (0.0..=5.0).contains(&rho),
                "clamped diffusion produced invalid density {rho}"
            );
        }
    }
}

/// The SIMD (`try_step`) and scalar (`step_scalar`) powder advection-diffusion
/// paths produce bit-identical state and equal 64-bit fingerprints on the drift run.
#[test]
fn powder_scalar_and_simd_paths_agree_bit_for_bit() {
    let puff = gaussian_puff(GRID_W, GRID_H, DX, 5.0, PUFF_SIGMA_M);
    let params = PowderParams {
        settling_rate: 0.0,
        ..PowderParams::default()
    };
    let mut sim_simd = flat_powder_field(GRID_W, GRID_H, DX, params, &puff, (10.0, 0.0));
    let mut sim_scalar = sim_simd.clone();

    for _ in 0..STEPS_5S {
        sim_simd.try_step(DT).expect("simd step");
        sim_scalar.step_scalar(Seconds(DT));
    }

    assert_eq!(sim_simd.fingerprint(), sim_scalar.fingerprint());
    assert_eq!(sim_simd.powder_moments(), sim_scalar.powder_moments());
    assert_eq!(sim_simd.state(), sim_scalar.state());
}
