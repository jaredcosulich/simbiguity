//! Flat-bed spreading acceptance tests for `simbiguity-lava`:
//! Huppert (1982) axisymmetric viscous spreading and Nye (1951) / Liu & Mei
//! (1989) Bingham yield-stress stopping profile.

use std::f64::consts::PI;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_lava::{LavaFlow, LavaKind, LavaParams, GRAVITY};

const RHO_BASALT: f64 = 2600.0;
const MU_BASALT: f64 = 1000.0;
const VOLUME_M3: f64 = 1000.0;
const WET_THRESHOLD_M: f64 = 1.0e-3;

/// Huppert (1982) axisymmetric viscous gravity-current similarity thickness
/// `h(r, t)` on a flat bed in the Barenblatt form
/// `τ^(-1/4) * (C - (3/64) r² τ^(-1/4))_+^(1/3)`.
fn huppert_axisymmetric(r: f64, t: f64, rho: f64, mu: f64, volume: f64) -> f64 {
    let tau = rho * GRAVITY * t / (12.0 * mu);
    let c = (volume / (16.0 * PI)).powf(0.75);
    let tau_inv_q = tau.powf(-0.25);
    let inner = c - (3.0 / 64.0) * r * r * tau_inv_q;
    if inner <= 0.0 {
        0.0
    } else {
        tau_inv_q * inner.cbrt()
    }
}

/// Huppert (1982) axisymmetric front radius
/// `r_N(t) = (1024 / (81 π³))^(1/8) * (ρ g V³ t / (3 μ))^(1/8)`.
fn huppert_front(t: f64, rho: f64, mu: f64, volume: f64) -> f64 {
    let coeff = (1024.0 / (81.0 * PI.powi(3))).powf(0.125);
    coeff * (rho * GRAVITY * volume.powi(3) * t / (3.0 * mu)).powf(0.125)
}

/// Nye (1951) / Liu & Mei (1989) axisymmetric Bingham equilibrium parameters
/// `(slope_k, R, h(0))` where `h(r) = √(slope_k * (R - r))`.
fn nye_equilibrium(volume: f64, tau_y: f64, rho: f64) -> (f64, f64, f64) {
    let slope_k = 2.0 * tau_y / (rho * GRAVITY);
    let r_final = (15.0 * volume / (8.0 * PI * slope_k.sqrt())).powf(0.4);
    let h0 = (slope_k * r_final).sqrt();
    (slope_k, r_final, h0)
}

/// Area-equivalent radius `√(A_wet / π)` of all cells with `h >= min_thickness`.
fn area_equiv_radius(flow: &LavaFlow, min_thickness: f64) -> f64 {
    let st = flow.state();
    let cell_area = st.cell_size() * st.cell_size();
    let wet = st
        .thickness()
        .iter()
        .filter(|&&h| h >= min_thickness)
        .count();
    ((wet as f64) * cell_area / PI).sqrt()
}

/// Advances `flow` until `flow.state().time()` reaches `target_time`, handling
/// per-call substep chunking transparently.
fn step_to_time(flow: &mut LavaFlow, target_time: f64) {
    while flow.state().time() + 1.0e-9 < target_time {
        let rem = target_time - flow.state().time();
        flow.step(Seconds(rem));
    }
}

/// Advances `flow` in `dt_chunk` steps until `max_speed() < stop_speed` or the
/// chunk budget is exhausted.
fn step_until_stopped(flow: &mut LavaFlow, dt_chunk: f64, max_chunks: usize, stop_speed: f64) {
    for _ in 0..max_chunks {
        flow.step(Seconds(dt_chunk));
        if flow.state().max_speed() < stop_speed {
            break;
        }
    }
}

/// Cell-centre coordinates of the pile centre on an `n × n` grid with spacing `dx`.
fn grid_centre(n: usize, dx: f64) -> (f64, f64) {
    let c = ((n / 2) as f64 + 0.5) * dx;
    (c, c)
}

/// Projects Huppert's similarity thickness at `t0` onto an `n × n` grid using
/// 4×4 sub-cell quadrature, scaled to exact `volume`.
fn build_huppert_sheet(n: usize, dx: f64, t0: f64, rho: f64, mu: f64, volume: f64) -> Vec<f64> {
    let (cx, cz) = grid_centre(n, dx);
    let mut sheet = vec![0.0; n * n];
    let mut vol_raw = 0.0;
    for iz in 0..n {
        for ix in 0..n {
            let mut sum = 0.0;
            for sz in 0..4 {
                let wz = (iz as f64 + (sz as f64 + 0.5) * 0.25) * dx;
                for sx in 0..4 {
                    let wx = (ix as f64 + (sx as f64 + 0.5) * 0.25) * dx;
                    let r = ((wx - cx).powi(2) + (wz - cz).powi(2)).sqrt();
                    sum += huppert_axisymmetric(r, t0, rho, mu, volume);
                }
            }
            let h = sum / 16.0;
            sheet[iz * n + ix] = h;
            vol_raw += h * dx * dx;
        }
    }
    let scale = volume / vol_raw;
    for h in &mut sheet {
        *h *= scale;
    }
    sheet
}

/// Builds a uniform circular cylinder of radius `r_init` centred on the grid,
/// scaled to exact `volume`.
fn build_cylinder_sheet(n: usize, dx: f64, r_init: f64, volume: f64) -> Vec<f64> {
    let (cx, cz) = grid_centre(n, dx);
    let mut sheet = vec![0.0; n * n];
    let mut area_raw = 0.0;
    for iz in 0..n {
        let wz = (iz as f64 + 0.5) * dx;
        for ix in 0..n {
            let wx = (ix as f64 + 0.5) * dx;
            let r = ((wx - cx).powi(2) + (wz - cz).powi(2)).sqrt();
            if r <= r_init {
                sheet[iz * n + ix] = 1.0;
                area_raw += dx * dx;
            }
        }
    }
    let h_init = volume / area_raw;
    for h in &mut sheet {
        *h *= h_init;
    }
    sheet
}

/// Maximum relative error of the azimuthally binned (1 m bins) profile `h(r)`
/// against Nye's `√(slope_k * (r_analytic - r))` over `r <= r_fraction * r_analytic`.
fn max_nye_profile_error(
    flow: &LavaFlow,
    cx: f64,
    cz: f64,
    slope_k: f64,
    r_analytic: f64,
    r_fraction: f64,
) -> f64 {
    let st = flow.state();
    let (n, dx) = (st.width(), st.cell_size());
    let r_cut = r_fraction * r_analytic;
    let n_bins = r_cut.ceil() as usize + 1;
    let mut sum_h = vec![0.0; n_bins];
    let mut sum_r = vec![0.0; n_bins];
    let mut count = vec![0usize; n_bins];
    let thick = st.thickness();
    for iz in 0..n {
        let wz = (iz as f64 + 0.5) * dx;
        for ix in 0..n {
            let wx = (ix as f64 + 0.5) * dx;
            let r = ((wx - cx).powi(2) + (wz - cz).powi(2)).sqrt();
            let b = r.floor() as usize;
            if b < n_bins {
                sum_h[b] += thick[iz * n + ix];
                sum_r[b] += r;
                count[b] += 1;
            }
        }
    }
    let mut max_err = 0.0_f64;
    for b in 0..n_bins {
        if count[b] == 0 {
            continue;
        }
        let r_mean = sum_r[b] / count[b] as f64;
        if r_mean > r_cut {
            continue;
        }
        let h_mean = sum_h[b] / count[b] as f64;
        let h_a = (slope_k * (r_analytic - r_mean)).sqrt();
        max_err = max_err.max((h_mean - h_a).abs() / h_a);
    }
    max_err
}

struct HuppertRun {
    r_100: f64,
    r_1000: f64,
    r_8000: f64,
    h_center_8000: f64,
    rel_vol_err: f64,
}

fn run_huppert_spreading(n: usize, dx: f64) -> HuppertRun {
    let bed = vec![0.0; n * n];
    let params = LavaParams::isothermal(RHO_BASALT, MU_BASALT, 0.0);
    let mut flow =
        LavaFlow::new(n, n, &bed, dx, LavaKind::Custom(params)).expect("flat bed constructs");
    let sheet = build_huppert_sheet(n, dx, 100.0, RHO_BASALT, MU_BASALT, VOLUME_M3);
    flow.set_initial_sheet(&sheet, 1440.0)
        .expect("similarity profile sets");

    let (cx, cz) = grid_centre(n, dx);
    let r_100 = area_equiv_radius(&flow, WET_THRESHOLD_M);
    step_to_time(&mut flow, 900.0);
    let r_1000 = area_equiv_radius(&flow, WET_THRESHOLD_M);
    step_to_time(&mut flow, 7900.0);
    let r_8000 = area_equiv_radius(&flow, WET_THRESHOLD_M);
    let h_center_8000 = flow.thickness_at(cx, cz);
    let init_vol = flow.state().initial_volume_m3();
    let rel_vol_err = (flow.state().stored_volume_m3() - init_vol).abs() / init_vol;

    HuppertRun {
        r_100,
        r_1000,
        r_8000,
        h_center_8000,
        rel_vol_err,
    }
}

/// Cross-checks the Huppert (1982) and Nye (1951) analytic formulas against
/// exact closed-form volumes, front radii, centre thicknesses, and boundary zeroes.
#[test]
fn flat_bed_analytic_reference_formulas_are_self_consistent() {
    let r100 = huppert_front(100.0, RHO_BASALT, MU_BASALT, VOLUME_M3);
    let r8000 = huppert_front(8000.0, RHO_BASALT, MU_BASALT, VOLUME_M3);
    let h0_100 = huppert_axisymmetric(0.0, 100.0, RHO_BASALT, MU_BASALT, VOLUME_M3);
    let h0_8000 = huppert_axisymmetric(0.0, 8000.0, RHO_BASALT, MU_BASALT, VOLUME_M3);
    assert!((r100 - 27.7004).abs() < 0.001, "r100={r100}");
    assert!((r8000 - 47.9039).abs() < 0.001, "r8000={r8000}");
    assert!(
        ((r8000 / r100) - 80.0_f64.powf(0.125)).abs() < 1.0e-12,
        "ratio mismatch"
    );
    assert!((h0_100 - 0.5531).abs() < 0.0002, "h0_100={h0_100}");
    assert!((h0_8000 - 0.18495).abs() < 0.0001, "h0_8000={h0_8000}");
    assert_eq!(
        huppert_axisymmetric(
            r100 * (1.0 + 1.0e-12),
            100.0,
            RHO_BASALT,
            MU_BASALT,
            VOLUME_M3
        ),
        0.0
    );
    assert_eq!(
        huppert_axisymmetric(r100 + 5.0, 100.0, RHO_BASALT, MU_BASALT, VOLUME_M3),
        0.0
    );

    let (slope_k, r_nye, h0_nye) = nye_equilibrium(VOLUME_M3, 1000.0, RHO_BASALT);
    assert!((r_nye - 21.452).abs() < 0.002, "r_nye={r_nye}");
    assert!((h0_nye - 1.2970).abs() < 0.0002, "h0_nye={h0_nye}");
    let v_nye = (8.0 * PI / 15.0) * slope_k.sqrt() * r_nye.powf(2.5);
    assert!(
        (v_nye - VOLUME_M3).abs() < 1.0e-9,
        "Nye volume mismatch {v_nye}"
    );
}

/// An isothermal Newtonian lava pile (`ρ = 2600 kg/m³`, `μ = 1000 Pa·s`,
/// `V = 1000 m³`) on a flat bed spreads at Huppert's (1982) `t^(1/8)`
/// axisymmetric similarity rate, matching front radius, front ratio `80^(1/8)`,
/// centre thickness, and strict volume conservation.
#[test]
fn huppert_axisymmetric_front_spreads_as_t_to_the_eighth() {
    let run = run_huppert_spreading(128, 1.0);
    let r_100_a = huppert_front(100.0, RHO_BASALT, MU_BASALT, VOLUME_M3);
    let r_1000_a = huppert_front(1000.0, RHO_BASALT, MU_BASALT, VOLUME_M3);
    let r_8000_a = huppert_front(8000.0, RHO_BASALT, MU_BASALT, VOLUME_M3);
    let h_8000_a = huppert_axisymmetric(0.0, 8000.0, RHO_BASALT, MU_BASALT, VOLUME_M3);
    let ratio_sim = run.r_8000 / run.r_100;
    let ratio_a = 80.0_f64.powf(0.125);

    eprintln!(
        "Huppert (1982) axisymmetric spreading (128x128, dx=1 m):\n\
         t= 100 s: r_sim={:.3} m, r_analytic={:.3} m\n\
         t=1000 s: r_sim={:.3} m, r_analytic={:.3} m\n\
         t=8000 s: r_sim={:.3} m, r_analytic={:.3} m, h0_sim={:.5} m, h0_analytic={:.5} m\n\
         ratio r(8000)/r(100): sim={:.5}, analytic={:.5}, rel_vol_err={:.3e}",
        run.r_100,
        r_100_a,
        run.r_1000,
        r_1000_a,
        run.r_8000,
        r_8000_a,
        run.h_center_8000,
        h_8000_a,
        ratio_sim,
        ratio_a,
        run.rel_vol_err
    );

    let expected_ratio = 1.72895;
    let expected_r_8000 = 47.914;
    let expected_h0_8000 = 0.18495;

    assert!(
        (ratio_sim - expected_ratio).abs() / expected_ratio <= 0.02,
        "front ratio r(8000)/r(100) = {ratio_sim:.5}, expected {expected_ratio:.5} ± 2%"
    );
    assert!(
        (run.r_8000 - expected_r_8000).abs() / expected_r_8000 <= 0.03,
        "front radius at t=8000 s = {:.3} m, expected {expected_r_8000:.3} m ± 3%",
        run.r_8000
    );
    assert!(
        (run.h_center_8000 - expected_h0_8000).abs() / expected_h0_8000 <= 0.03,
        "centre thickness at t=8000 s = {:.5} m, expected {expected_h0_8000:.5} m ± 3%",
        run.h_center_8000
    );
    assert!(
        run.rel_vol_err <= 1.0e-9,
        "relative volume error {:.3e} exceeded 1e-9",
        run.rel_vol_err
    );
}

/// Halving the grid spacing from `dx = 2 m` (64×64) to `dx = 1 m` (128×128)
/// reduces the Huppert (1982) front-radius error at `t = 8000 s`.
#[test]
fn huppert_front_error_shrinks_with_grid_refinement() {
    let r_8000_a = huppert_front(8000.0, RHO_BASALT, MU_BASALT, VOLUME_M3);
    let coarse = run_huppert_spreading(64, 2.0);
    let fine = run_huppert_spreading(128, 1.0);
    let err_coarse = (coarse.r_8000 - r_8000_a).abs();
    let err_fine = (fine.r_8000 - r_8000_a).abs();
    let reduction = err_coarse / err_fine.max(1.0e-12);

    eprintln!(
        "Huppert grid refinement at t=8000 s (analytic={r_8000_a:.3} m): \
         dx=2 m r={:.3} m (err={err_coarse:.3} m), \
         dx=1 m r={:.3} m (err={err_fine:.3} m), ratio={reduction:.2}x",
        coarse.r_8000, fine.r_8000
    );

    assert!(
        err_coarse > err_fine,
        "coarse error ({err_coarse:.4} m) should exceed fine error ({err_fine:.4} m)"
    );
    assert!(
        reduction >= 1.5,
        "grid-refinement error ratio {reduction:.2}x was below target 1.5x"
    );
}

/// A Bingham lava cylinder (`τ_y = 1000 Pa`, `ρ = 2600 kg/m³`, `V = 1000 m³`)
/// released on a flat bed spreads and halts in Nye's (1951) / Liu & Mei's (1989)
/// square-root equilibrium profile `h(r) = √(2 τ_y (R - r) / (ρ g))`.
#[test]
fn bingham_pile_stops_in_the_nye_profile() {
    let (n, dx, tau_y) = (128, 1.0, 1000.0);
    let bed = vec![0.0; n * n];
    let params = LavaParams::isothermal(RHO_BASALT, MU_BASALT, tau_y);
    let mut flow =
        LavaFlow::new(n, n, &bed, dx, LavaKind::Custom(params)).expect("flat bed constructs");
    let sheet = build_cylinder_sheet(n, dx, 8.0, VOLUME_M3);
    flow.set_initial_sheet(&sheet, 1440.0)
        .expect("initial cylinder sets");

    step_until_stopped(&mut flow, 25.0, 4000, 1.0e-6);
    assert!(
        flow.state().max_speed() < 1.0e-6,
        "Bingham pile did not stop within budget: max_speed={:.3e} m/s at t={:.1} s",
        flow.state().max_speed(),
        flow.state().time()
    );

    let (cx, cz) = grid_centre(n, dx);
    let (slope_k, r_analytic, h0_analytic) = nye_equilibrium(VOLUME_M3, tau_y, RHO_BASALT);
    let r_sim = area_equiv_radius(&flow, WET_THRESHOLD_M);
    let h0_sim = flow.thickness_at(cx, cz);
    let max_profile_err = max_nye_profile_error(&flow, cx, cz, slope_k, r_analytic, 0.8);

    eprintln!(
        "Nye (1951) / Liu & Mei (1989) Bingham stopping profile (t={:.1} s):\n\
         R_sim={r_sim:.3} m, R_analytic={r_analytic:.3} m\n\
         h0_sim={h0_sim:.4} m, h0_analytic={h0_analytic:.4} m\n\
         max relative profile error (r <= 0.8 R) = {max_profile_err:.4}",
        flow.state().time()
    );

    let expected_r = 21.452;
    let expected_h0 = 1.2970;

    assert!(
        (r_sim - expected_r).abs() / expected_r <= 0.05,
        "final radius {r_sim:.3} m outside {expected_r:.3} m ± 5%"
    );
    assert!(
        (h0_sim - expected_h0).abs() / expected_h0 <= 0.05,
        "centre height {h0_sim:.4} m outside {expected_h0:.4} m ± 5%"
    );
    assert!(
        max_profile_err <= 0.05,
        "max relative profile error {max_profile_err:.4} for r <= 0.8 R exceeded 0.05"
    );
}
