//! Acceptance tests verifying exact free-drift centroid transport (`u·t`, `v·t`),
//! donor-cell Bernoulli(`C`) numerical variance growth (`C(1 − C)·dx²` per step),
//! first-order grid convergence, volume conservation, and SIMD/scalar bit-exact
//! agreement for [`simbiguity_ice::IcePack`].

use simbiguity_core::Simulation;
use simbiguity_ice::{
    free_drift_velocity, free_drift_wind_factor, IcePack, PackForcing, PackParams,
    DEFAULT_AIR_DENSITY, DEFAULT_AIR_DRAG, DEFAULT_EKMAN_ANGLE_DEG, DEFAULT_WATER_DRAG,
    SEAWATER_DENSITY_REF,
};

const WIND_U_M_S: f64 = 10.0;
const DAY_SECONDS: f64 = 86_400.0;
const DEFAULT_DT_S: f64 = 600.0;
const DEFAULT_STEPS: usize = 144;

/// Analytical drift displacement and donor-cell numerical diffusion over `steps`
/// uniform-wind steps of `dt_s` on a grid with spacing `dx_m`.
struct ExpectedDriftStats {
    delta_cx_m: f64,
    delta_cy_m: f64,
    delta_var_x_m2: f64,
    delta_var_y_m2: f64,
}

fn uniform_westerly_forcing() -> PackForcing {
    PackForcing {
        wind_u: WIND_U_M_S,
        wind_v: 0.0,
        wind_divergence_x: 0.0,
        air_temp_c: -10.0,
        refreeze_leads: false,
    }
}

fn expected_free_drift_stats(dx_m: f64, dt_s: f64, steps: usize) -> ExpectedDriftStats {
    let wf = free_drift_wind_factor(
        DEFAULT_AIR_DENSITY,
        DEFAULT_AIR_DRAG,
        SEAWATER_DENSITY_REF,
        DEFAULT_WATER_DRAG,
    );
    let vel = free_drift_velocity(WIND_U_M_S, 0.0, wf, DEFAULT_EKMAN_ANGLE_DEG);
    let total_t = dt_s * (steps as f64);
    let c_x = vel.x.abs() * dt_s / dx_m;
    let c_y = vel.y.abs() * dt_s / dx_m;
    let n = steps as f64;
    ExpectedDriftStats {
        delta_cx_m: vel.x * total_t,
        delta_cy_m: vel.y * total_t,
        delta_var_x_m2: n * c_x * (1.0 - c_x) * dx_m * dx_m,
        delta_var_y_m2: n * c_y * (1.0 - c_y) * dx_m * dx_m,
    }
}

fn build_gaussian_patch_pack(
    width: usize,
    height: usize,
    cell_size_m: f64,
    center_x_cells: f64,
    center_y_cells: f64,
    sigma_cells: f64,
) -> IcePack {
    let params = PackParams {
        cell_size_m,
        ..PackParams::default()
    };
    let mut pack = IcePack::new(width, height, 0.0, 0.0, params).expect("valid empty ice pack");
    let inv_two_sig2 = 0.5 / (sigma_cells * sigma_cells);
    for y in 0..height {
        let dy = y as f64 - center_y_cells;
        for x in 0..width {
            let dx = x as f64 - center_x_cells;
            let conc = 0.5 * (-(dx * dx + dy * dy) * inv_two_sig2).exp();
            pack.set_cell(x, y, conc, 1.0)
                .expect("gaussian patch cell valid");
        }
    }
    pack
}

type VolumeMoments = (f64, f64, f64, f64, f64);

fn run_default_24h_scalar() -> (VolumeMoments, VolumeMoments) {
    let mut pack = build_gaussian_patch_pack(160, 160, 500.0, 40.0, 110.0, 4.0);
    let before = pack.state().volume_moments();
    let forcing = uniform_westerly_forcing();
    for _ in 0..DEFAULT_STEPS {
        pack.step_with_forcing_scalar(DEFAULT_DT_S, forcing);
    }
    let after = pack.state().volume_moments();
    (before, after)
}

/// Under a uniform 10 m/s westerly wind for 24 h, the volume-weighted patch
/// centroid moves east by exactly `wf · 10 · cos(25°) · 86,400 = 13,019.57 m`.
#[test]
fn free_drift_patch_centroid_moves_u_t_east() {
    let ((_, cx0, _, _, _), (_, cx1, _, _, _)) = run_default_24h_scalar();
    let delta_cx = cx1 - cx0;
    let expected = expected_free_drift_stats(500.0, DEFAULT_DT_S, DEFAULT_STEPS).delta_cx_m;

    let rel_exact = (delta_cx - expected).abs() / expected.abs();
    assert!(
        rel_exact <= 1e-6,
        "east centroid drift relative error {rel_exact:.3e} (got {delta_cx:.6} m, expected {expected:.6} m)"
    );
    assert!(
        (delta_cx - 13_019.57).abs() / 13_019.57 <= 1e-5,
        "east centroid drift {delta_cx:.6} m did not match literal 13,019.57 m"
    );
}

/// Under a uniform 10 m/s westerly wind and 25° Northern Hemisphere Ekman
/// turning, the volume-weighted patch centroid moves south by exactly
/// `−wf · 10 · sin(25°) · 86,400 = −6,071.13 m`.
#[test]
fn free_drift_patch_centroid_moves_v_t_south() {
    let ((_, _, cy0, _, _), (_, _, cy1, _, _)) = run_default_24h_scalar();
    let delta_cy = cy1 - cy0;
    let expected = expected_free_drift_stats(500.0, DEFAULT_DT_S, DEFAULT_STEPS).delta_cy_m;

    let rel_exact = (delta_cy - expected).abs() / expected.abs();
    assert!(
        rel_exact <= 1e-6,
        "south centroid drift relative error {rel_exact:.3e} (got {delta_cy:.6} m, expected {expected:.6} m)"
    );
    assert!(
        (delta_cy - (-6_071.13)).abs() / 6_071.13 <= 1e-5,
        "south centroid drift {delta_cy:.6} m did not match literal -6,071.13 m"
    );
}

/// Donor-cell upwind transport adds exactly `144 · Cx(1 − Cx) · dx² = 5.33264e6 m²`
/// to the x-variance of the drifting ice patch over 24 h.
#[test]
fn donor_cell_variance_grows_by_c_one_minus_c_in_x() {
    let ((_, _, _, var_x0, _), (_, _, _, var_x1, _)) = run_default_24h_scalar();
    let delta_var_x = var_x1 - var_x0;
    let expected = expected_free_drift_stats(500.0, DEFAULT_DT_S, DEFAULT_STEPS).delta_var_x_m2;

    let rel_exact = (delta_var_x - expected).abs() / expected;
    assert!(
        rel_exact <= 1e-6,
        "x-variance growth relative error {rel_exact:.3e} (got {delta_var_x:.6e} m², expected {expected:.6e} m²)"
    );
    assert!(
        (delta_var_x - 5.33264e6).abs() / 5.33264e6 <= 1e-5,
        "x-variance growth {delta_var_x:.6e} m² did not match literal 5.33264e6 m²"
    );
}

/// Donor-cell upwind transport adds exactly `144 · |Cy|(1 − |Cy|) · dx² = 2.77960e6 m²`
/// to the y-variance of the drifting ice patch over 24 h.
#[test]
fn donor_cell_variance_grows_by_c_one_minus_c_in_y() {
    let ((_, _, _, _, var_y0), (_, _, _, _, var_y1)) = run_default_24h_scalar();
    let delta_var_y = var_y1 - var_y0;
    let expected = expected_free_drift_stats(500.0, DEFAULT_DT_S, DEFAULT_STEPS).delta_var_y_m2;

    let rel_exact = (delta_var_y - expected).abs() / expected;
    assert!(
        rel_exact <= 1e-6,
        "y-variance growth relative error {rel_exact:.3e} (got {delta_var_y:.6e} m², expected {expected:.6e} m²)"
    );
    assert!(
        (delta_var_y - 2.77960e6).abs() / 2.77960e6 <= 1e-5,
        "y-variance growth {delta_var_y:.6e} m² did not match literal 2.77960e6 m²"
    );
}

/// Halving both `dx` (250 m) and `dt` (300 s, 288 steps = 24 h) keeps the
/// Courant number fixed and halves numerical variance growth to `2.66632e6 m²`,
/// proving first-order diffusive convergence in grid spacing.
#[test]
fn halving_dx_and_dt_halves_numerical_diffusion() {
    let dt_fine = 300.0;
    let steps_fine = (DAY_SECONDS / dt_fine) as usize;
    let mut pack = build_gaussian_patch_pack(320, 320, 250.0, 80.0, 220.0, 8.0);
    let (_, _, _, var_x0, _) = pack.state().volume_moments();
    let forcing = uniform_westerly_forcing();
    for _ in 0..steps_fine {
        pack.step_with_forcing_scalar(dt_fine, forcing);
    }
    let (_, _, _, var_x1, _) = pack.state().volume_moments();
    let delta_var_x = var_x1 - var_x0;

    let expected_coarse =
        expected_free_drift_stats(500.0, DEFAULT_DT_S, DEFAULT_STEPS).delta_var_x_m2;
    let expected_fine = expected_free_drift_stats(250.0, dt_fine, steps_fine).delta_var_x_m2;
    assert!(
        ((expected_fine / expected_coarse) - 0.5).abs() < 1e-12,
        "analytical fine/coarse ratio must equal 0.5"
    );

    let rel_exact = (delta_var_x - expected_fine).abs() / expected_fine;
    assert!(
        rel_exact <= 1e-6,
        "fine-grid x-variance growth relative error {rel_exact:.3e} (got {delta_var_x:.6e} m², expected {expected_fine:.6e} m²)"
    );
    assert!(
        (delta_var_x - 2.66632e6).abs() / 2.66632e6 <= 1e-5,
        "fine-grid x-variance growth {delta_var_x:.6e} m² did not match literal 2.66632e6 m²"
    );
}

/// Conservative donor-cell fluxes conserve total ice volume over 24 h of free
/// drift to within `1e-12` relative error.
#[test]
fn free_drift_transport_conserves_volume() {
    let ((total0, _, _, _, _), (total1, _, _, _, _)) = run_default_24h_scalar();
    let expected_rel_drift = 0.0;
    let rel_drift = (total1 - total0) / total0;
    assert!(
        (rel_drift - expected_rel_drift).abs() <= 1e-12,
        "volume conservation relative drift {rel_drift:.3e} vs expected {expected_rel_drift} (before={total0:.12}, after={total1:.12})"
    );
}

/// The SIMD `step_with_forcing` path agrees bit-for-bit with the scalar
/// reference `step_with_forcing_scalar` over the full 24 h free-drift run.
#[test]
fn simd_and_scalar_transport_agree_bit_for_bit() {
    let mut scalar = build_gaussian_patch_pack(160, 160, 500.0, 40.0, 110.0, 4.0);
    let mut simd = scalar.clone();
    let forcing = uniform_westerly_forcing();
    for _ in 0..DEFAULT_STEPS {
        scalar.step_with_forcing_scalar(DEFAULT_DT_S, forcing);
        simd.step_with_forcing(DEFAULT_DT_S, forcing);
    }
    assert_eq!(
        simd.fingerprint() ^ scalar.fingerprint(),
        0,
        "SIMD and scalar 24 h free-drift fingerprints must match bit-for-bit"
    );
}
