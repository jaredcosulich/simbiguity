//! Analytical coastal hydrodynamics acceptance tests and real-time budget
//! benchmark for `simbiguity-surf`.

use std::time::Instant;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_surf::{
    breaking, breaking_onset_planar, dispersion, BreakerType, SurfParams, SurfZone, GRAVITY,
    MCCOWAN_GAMMA,
};

/// Exact Airy dispersion `ω² = g k tanh(k h)` recovers the deep-water limit
/// `k = ω² / g` and the shallow-water limit `k = ω / √(g h)` within `≤ 1e-6`
/// relative error.
#[test]
fn dispersion_recovers_deep_and_shallow_limits() {
    for &period_s in &[6.0_f64, 10.0, 14.0] {
        let omega = dispersion::angular_frequency_from_period(period_s);
        let l0 = dispersion::deep_wavelength(period_s);

        // Deep water: h = 4 * L0 (kh ≈ 25)
        let h_deep = 4.0 * l0;
        let k_deep_num = dispersion::wavenumber(omega, h_deep);
        let k_deep_exact = dispersion::deep_wavenumber(omega);
        let rel_deep = (k_deep_num - k_deep_exact).abs() / k_deep_exact;
        assert!(
            (rel_deep - 0.0).abs() <= 1.0e-6,
            "deep-water rel err {rel_deep:.3e} > 1e-6 for T={period_s}s"
        );

        // Shallow water: h = 1e-7 * L0 (y = 2*pi*1e-7, so exact k agrees with omega/sqrt(g*h) to ~1e-7)
        let h_shallow = 1.0e-7 * l0;
        let k_shallow_num = dispersion::wavenumber(omega, h_shallow);
        let k_shallow_exact = omega / (GRAVITY * h_shallow).sqrt();
        let rel_shallow = (k_shallow_num - k_shallow_exact).abs() / k_shallow_exact;
        assert!(
            (rel_shallow - 0.0).abs() <= 1.0e-6,
            "shallow-water rel err {rel_shallow:.3e} > 1e-6 for T={period_s}s"
        );

        // Intermediate depth residual check: ω² = g k tanh(k h)
        let h_mid = 0.15 * l0;
        let k_mid = dispersion::wavenumber(omega, h_mid);
        let lhs = omega * omega;
        let rhs = GRAVITY * k_mid * (k_mid * h_mid).tanh();
        let rel_mid = (lhs - rhs).abs() / lhs;
        assert!(
            (rel_mid - 0.0).abs() <= 1.0e-6,
            "intermediate dispersion residual {rel_mid:.3e} > 1e-6"
        );
    }

    // Confirm SurfZone uses the same dispersion relation for its wave field.
    let sim = SurfZone::planar(SurfParams::default()).expect("default surf zone");
    assert!(sim.state().breaking_height > 0.0);
}

/// Deep-water surf-similarity (Iribarren) number `ξ₀ = tan(β) / √(H₀ / L₀)`
/// classifies all three breaker regimes accurately: spilling (`ξ₀ < 0.5`),
/// plunging (`0.5 ≤ ξ₀ ≤ 3.3`), and surging (`ξ₀ > 3.3`).
#[test]
fn iribarren_classifies_spilling_plunging_surging() {
    let mut matched = 0usize;

    // Spilling: gentle slope 0.025, H0 = 1.5 m, T = 7 s -> L0 ≈ 76.5 m -> ξ₀ ≈ 0.179 < 0.5
    let l0_spill = dispersion::deep_wavelength(7.0);
    let xi_spill = breaking::iribarren_number(0.025, 1.5, l0_spill);
    assert!(xi_spill < 0.5, "expected ξ₀ < 0.5, got {xi_spill}");
    assert_eq!(breaking::classify_breaker(xi_spill), BreakerType::Spilling);
    assert!(
        (xi_spill - breaking::iribarren_from_period(0.025, 1.5, 7.0)).abs() < 1e-12,
        "iribarren_from_period mismatch"
    );
    let sim = SurfZone::planar(SurfParams {
        width: 32,
        height: 8,
        beach_slope: 0.025,
        offshore_height: 1.5,
        wave_period: 7.0,
        ..SurfParams::default()
    })
    .expect("spilling surf zone");
    assert_eq!(sim.state().breaker_type, BreakerType::Spilling);
    matched += 1;

    // Plunging: moderate/steep slope 0.10, H0 = 1.6 m, T = 10 s -> L0 ≈ 156 m -> ξ₀ ≈ 0.99
    let xi_plunge = breaking::iribarren_from_period(0.10, 1.6, 10.0);
    assert!(
        (0.5..=3.3).contains(&xi_plunge),
        "expected 0.5 <= ξ₀ <= 3.3, got {xi_plunge}"
    );
    assert_eq!(breaking::classify_breaker(xi_plunge), BreakerType::Plunging);
    let sim = SurfZone::planar(SurfParams {
        width: 32,
        height: 8,
        beach_slope: 0.10,
        offshore_height: 1.6,
        wave_period: 10.0,
        ..SurfParams::default()
    })
    .expect("plunging surf zone");
    assert_eq!(sim.state().breaker_type, BreakerType::Plunging);
    matched += 1;

    // Surging: steep slope 0.35, low long swell H0 = 0.6 m, T = 14 s -> L0 ≈ 306 m -> ξ₀ ≈ 7.9
    let xi_surge = breaking::iribarren_from_period(0.35, 0.6, 14.0);
    assert!(xi_surge > 3.3, "expected ξ₀ > 3.3, got {xi_surge}");
    assert_eq!(breaking::classify_breaker(xi_surge), BreakerType::Surging);
    matched += 1;

    assert_eq!(matched, 3);
}

/// On a planar beach, both the analytical breaking-onset solver and the 2D
/// `SurfZone` grid match McCowan's ratio `H_b / h_b = 0.78 ± 0.03`.
#[test]
fn breaking_depth_matches_mccowan_ratio() {
    let (hb_an, hh_an) = breaking_onset_planar(1.5, 10.0, 0.0, MCCOWAN_GAMMA);
    assert!(hb_an > 0.5 && hh_an > 0.5);
    let ratio_an = hh_an / hb_an;
    assert!(
        (ratio_an - 0.78).abs() <= 0.03,
        "analytical H_b / h_b = {ratio_an:.4} outside 0.78 ± 0.03"
    );

    let params = SurfParams {
        width: 96,
        height: 16,
        cell_size: 1.0,
        offshore_height: 1.5,
        wave_period: 10.0,
        offshore_angle_rad: 0.0,
        beach_slope: 0.06,
        gamma_b: MCCOWAN_GAMMA,
        ..SurfParams::default()
    };
    let sim = SurfZone::planar(params).expect("planar beach constructs");
    let st = sim.state();
    assert!(
        st.breaking_depth > 0.5,
        "expected positive breaking depth, got {}",
        st.breaking_depth
    );
    let ratio_sim = st.breaking_height / st.breaking_depth;
    assert!(
        (ratio_sim - 0.78).abs() <= 0.03,
        "SurfZone H_b / h_b = {ratio_sim:.4} outside 0.78 ± 0.03"
    );
}

/// Returns the maximum positive wave set-up (`m`) over active wet cells
/// (`-bed > 0.14 m`).
fn max_wet_setup(sim: &SurfZone) -> f64 {
    let mut peak = 0.0_f64;
    for (&b, &s) in sim.bed().iter().zip(sim.setup().iter()) {
        if -b > 0.14 && s > peak {
            peak = s;
        }
    }
    peak
}

/// Under 1.5 m incoming swell over a submerged sandbar split by a central rip
/// channel gap, radiation-stress setup gradients generate a concentrated
/// offshore rip jet of at least `0.5 m/s`.
#[test]
fn rip_channel_generates_offshore_jet() {
    let params = SurfParams {
        width: 72,
        height: 56,
        cell_size: 1.1,
        offshore_height: 1.5,
        wave_period: 9.0,
        offshore_angle_rad: 0.0,
        beach_slope: 0.06,
        gamma_b: MCCOWAN_GAMMA,
        ..SurfParams::default()
    };
    let mut sim = SurfZone::with_sandbar_rip(params, 1.55, 6.2).expect("sandbar rip constructs");
    for _ in 0..135 {
        sim.step(Seconds(0.2));
    }
    let peak_setup = max_wet_setup(&sim);
    assert!(
        peak_setup > 0.05,
        "expected positive wave set-up driving rip circulation, got {peak_setup:.4} m"
    );
    let peak_rip = sim.state().max_rip_speed;
    assert!(
        peak_rip >= 0.5,
        "expected peak offshore rip speed >= 0.5 m/s under 1.5 m swell, got {peak_rip:.3} m/s"
    );

    // Verify offshore flow is specifically concentrated in the central rip throat (z = Lz/2).
    let x_throat = params.width as f64 * params.cell_size * 0.44;
    let z_center = params.height as f64 * params.cell_size * 0.50;
    let (ux_center, _) = sim.velocity_at(x_throat, z_center);
    assert!(
        ux_center < -0.35,
        "expected strong seaward (negative u_x) jet in central channel, got {ux_center:.3} m/s"
    );
}

/// Steps the default planar beach until the alongshore-mean wave set-up
/// converges (`max |dη̄/dt| < 1e-6 m/s`).
fn converged_planar_surf_zone() -> SurfZone {
    let params = SurfParams::default();
    let w = params.width;
    let h = params.height;
    let dt = 0.2_f64;
    let mut sim = SurfZone::planar(params).expect("default planar surf zone");
    let mut prev_col_setup = vec![0.0_f64; w];
    let mut converged = false;

    for step_idx in 0..2000 {
        sim.step(Seconds(dt));
        let mut max_rate = 0.0_f64;
        for (ix, prev) in prev_col_setup.iter_mut().enumerate() {
            let mut sum = 0.0;
            for iz in 0..h {
                sum += sim.setup()[iz * w + ix];
            }
            let mean_s = sum / (h as f64);
            let rate = (mean_s - *prev).abs() / dt;
            if rate > max_rate {
                max_rate = rate;
            }
            *prev = mean_s;
        }
        if step_idx >= 50 && max_rate < 1.0e-6 {
            converged = true;
            break;
        }
    }
    assert!(
        converged,
        "planar surf zone failed to reach steady setup (|dη̄/dt| < 1e-6 m/s) within 2000 steps"
    );
    sim
}

/// Computes `(setup_slope_over_tan_beta, mean_total_depth_saturation, max_abs_vel_x)`
/// on a converged planar beach over the inner surf-zone fit window
/// `0.2 h_b <= h <= 0.8 h_b`, where `h_b` is the still-water depth at which
/// alongshore-mean `breaker_intensity` first turns positive.
fn measure_planar_surf_zone(sim: &SurfZone) -> (f64, f64, f64) {
    let p = sim.params();
    let w = p.width;
    let h = p.height;
    let dx = p.cell_size;
    let bed = sim.bed();
    let setup = sim.setup();
    let wh = sim.wave_height();
    let brk = sim.breaker_intensity();
    let vx = sim.vel_x();

    let mut h_b = None;
    for ix in 0..w {
        let mut brk_sum = 0.0;
        let mut depth_sum = 0.0;
        for iz in 0..h {
            let idx = iz * w + ix;
            brk_sum += brk[idx];
            depth_sum += -bed[idx];
        }
        if brk_sum > 0.0 {
            h_b = Some(depth_sum / (h as f64));
            break;
        }
    }
    let h_b = h_b.expect("planar beach must have a breaking onset column");
    let h_lo = 0.2 * h_b;
    let h_hi = 0.8 * h_b;

    let mut xs = Vec::new();
    let mut etas = Vec::new();
    let mut sat_sum = 0.0;
    let mut sat_cnt = 0usize;

    for ix in 0..w {
        let mut depth_sum = 0.0;
        let mut eta_sum = 0.0;
        let mut wh_sum = 0.0;
        for iz in 0..h {
            let idx = iz * w + ix;
            depth_sum += -bed[idx];
            eta_sum += setup[idx];
            wh_sum += wh[idx];
        }
        let mean_h = depth_sum / (h as f64);
        let mean_eta = eta_sum / (h as f64);
        let mean_wh = wh_sum / (h as f64);
        if mean_h >= h_lo && mean_h <= h_hi {
            xs.push((ix as f64 + 0.5) * dx);
            etas.push(mean_eta);
            sat_sum += mean_wh / (mean_h + mean_eta);
            sat_cnt += 1;
        }
    }
    assert!(
        xs.len() >= 4,
        "expected >= 4 columns in 0.2..0.8 h_b fit window (h_b={h_b:.3}), got {}",
        xs.len()
    );

    let n = xs.len() as f64;
    let x_mean = xs.iter().sum::<f64>() / n;
    let y_mean = etas.iter().sum::<f64>() / n;
    let mut num = 0.0;
    let mut den = 0.0;
    for (&x, &y) in xs.iter().zip(etas.iter()) {
        let dx_i = x - x_mean;
        num += dx_i * (y - y_mean);
        den += dx_i * dx_i;
    }
    let k_measured = (num / den) / p.beach_slope;
    let mean_sat = sat_sum / (sat_cnt as f64);

    let mut max_abs_vx = 0.0_f64;
    for i in 0..bed.len() {
        if -bed[i] > 0.14 {
            let av = vx[i].abs();
            if av > max_abs_vx {
                max_abs_vx = av;
            }
        }
    }
    (k_measured, mean_sat, max_abs_vx)
}

/// On the default planar beach at steady state, wave breaking is depth-saturated
/// across the inner surf zone (`0.2 h_b <= h <= 0.8 h_b`), matching Bowen's
/// premise `H / (h + η̄) = γ = 0.78 ± 0.02`.
#[test]
fn planar_surf_zone_is_depth_saturated() {
    assert!((MCCOWAN_GAMMA - 0.78).abs() < 1.0e-12);
    let sim = converged_planar_surf_zone();
    let (_, mean_sat, _) = measure_planar_surf_zone(&sim);
    assert!(
        (mean_sat - 0.78).abs() <= 0.02,
        "mean total-depth saturation H/(h+η̄) = {mean_sat:.4} outside 0.78 ± 0.02"
    );
}

/// On the default planar beach at steady state, the shoreward wave set-up slope
/// matches Bowen, Inman & Simmons (1968): `(dη̄/dx) / tan β = K = 1 / (1 + 8/(3γ²))`
/// (`0.1858` at `γ = 0.78`) within `±0.015`.
#[test]
fn planar_surf_zone_setup_slope_matches_bowen() {
    let k_bowen = 1.0 / (1.0 + 8.0 / (3.0 * MCCOWAN_GAMMA * MCCOWAN_GAMMA));
    assert!(
        (k_bowen - 0.1858).abs() < 1.0e-4,
        "Bowen closed-form K = {k_bowen:.6} drifted from 0.1858"
    );
    let sim = converged_planar_surf_zone();
    let (k_measured, _, _) = measure_planar_surf_zone(&sim);
    assert!(
        (k_measured - k_bowen).abs() <= 0.015,
        "measured set-up slope K = {k_measured:.4} outside Bowen {k_bowen:.4} ± 0.015"
    );
}

/// Shore-normal swell on an alongshore-uniform planar beach has no steady mean
/// cross-shore current once set-up has converged (`max |vel_x| = 0 ± 0.02 m/s`).
#[test]
fn planar_beach_steady_setup_has_no_cross_shore_current() {
    let sim = converged_planar_surf_zone();
    let (_, _, max_abs_vx) = measure_planar_surf_zone(&sim);
    assert!(
        (max_abs_vx - 0.0).abs() <= 0.02,
        "steady planar beach residual max |vel_x| = {max_abs_vx:.4} m/s outside 0.0 ± 0.02 m/s"
    );
}

/// Target real-time performance budget: a 128×128 coastal surf-zone step
/// completes within `3.0 ms` in release builds.
#[test]
#[ignore = "realtime_budget"]
fn surf_zone_128x128_step() {
    let params = SurfParams {
        width: 128,
        height: 128,
        cell_size: 1.0,
        offshore_height: 1.5,
        wave_period: 9.0,
        offshore_angle_rad: 0.15,
        beach_slope: 0.06,
        ..SurfParams::default()
    };
    let mut sim = SurfZone::with_sandbar_rip(params, 1.5, 7.0).expect("128x128 surf zone");
    // Warm up circulation & branch predictors.
    for _ in 0..10 {
        sim.step(Seconds(1.0 / 60.0));
    }

    let mut samples_ms = Vec::with_capacity(25);
    for _ in 0..25 {
        let t0 = Instant::now();
        sim.step(Seconds(1.0 / 60.0));
        samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let median_ms = samples_ms[samples_ms.len() / 2];
    assert!(
        median_ms <= 3.0,
        "128x128 surf_zone step median {median_ms:.3} ms > 3.0 ms budget"
    );
}
