//! Acceptance tests for `simbiguity-glaciers` pinning the physical laws,
//! conservation invariants, analytical steady-state profile, climate response,
//! and game-scale performance budget.

use std::time::Instant;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_glaciers::{
    slab_surface_velocity as sia_slab_surface_velocity, vialov_thickness, Boundary, Glacier,
    GlacierParams, MassBalanceParams, SlidingParams, SECONDS_PER_YEAR, TEMPERATE_A,
};

/// Analytical inclined ice slab (`H = 100 m`, `α = 5°`, `n = 3`,
/// `A = 2.4e-24 Pa⁻³ s⁻¹`, zero basal sliding): both the analytical helper and
/// the `Glacier` diagnostic field match `2A/(n+1)·(ρg sin α)³·H⁴ ≈ 1.825 m/yr`
/// within `±1e-6` relative error.
#[test]
fn slab_surface_velocity() {
    let h = 100.0_f64;
    let alpha = 5.0_f64.to_radians();
    let sin_a = alpha.sin();
    let tan_a = alpha.tan();

    let rho_g_sin = 917.0_f64 * 9.81_f64 * sin_a;
    let expected_m_s = (2.0 * TEMPERATE_A / 4.0) * rho_g_sin.powi(3) * h.powi(4);
    let expected_m_yr = expected_m_s * SECONDS_PER_YEAR;
    assert!(
        (expected_m_yr - 1.825).abs() < 0.002,
        "reference slab velocity should be ~1.825 m/yr, got {expected_m_yr:.6}"
    );

    let analytical_m_yr = sia_slab_surface_velocity(h, sin_a, TEMPERATE_A) * SECONDS_PER_YEAR;
    let rel_err_fn = (analytical_m_yr - expected_m_yr).abs() / expected_m_yr;
    assert!(
        rel_err_fn <= 1.0e-6,
        "slab_surface_velocity rel err {rel_err_fn:.3e} > 1e-6 (got {analytical_m_yr:.8}, expected {expected_m_yr:.8})"
    );

    // Verify the full 2D Glacier solver reproduces the exact slab velocity on a 5° inclined plane.
    let nx = 17;
    let nz = 5;
    let dx = 100.0;
    let mut bed = vec![0.0; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            bed[iz * nx + ix] = 3000.0 - (ix as f64) * dx * tan_a;
        }
    }
    let mut glacier = Glacier::with_params(nx, nz, &bed, dx, GlacierParams::pure_sia())
        .expect("inclined slab constructs");
    glacier
        .set_thickness(&vec![h; nx * nz])
        .expect("uniform 100 m slab thickness");

    let mid_x = 8.0 * dx;
    let mid_z = 2.0 * dx;
    let vel = glacier.surface_velocity_at(mid_x, mid_z);
    let sim_m_yr = vel.x * SECONDS_PER_YEAR;
    let rel_err_sim = (sim_m_yr - expected_m_yr).abs() / expected_m_yr;
    assert!(
        rel_err_sim <= 1.0e-6,
        "Glacier surface_velocity_at rel err {rel_err_sim:.3e} > 1e-6 (got {sim_m_yr:.8}, expected {expected_m_yr:.8})"
    );
    assert!(
        vel.y.abs() <= 1.0e-15,
        "cross-slope velocity should be zero, got {}",
        vel.y
    );
}

/// Exact mass conservation under closed boundaries: after decades of nonlinear
/// Glen flow, Weertman sliding, accumulation, and ablation (including cells
/// melting completely dry), `Δvolume − ∫realized_balance == 0` within `≤ 1e-9`
/// relative error.
#[test]
fn ice_volume_matches_mass_balance() {
    let nx = 28;
    let nz = 14;
    let dx = 200.0;
    let mut bed = vec![0.0; nx * nz];
    for iz in 0..nz {
        let dz = (iz as f64 - 6.5) / 6.5;
        for ix in 0..nx {
            let ux = ix as f64 / (nx - 1) as f64;
            bed[iz * nx + ix] = 3250.0 - 1100.0 * ux + 260.0 * dz * dz;
        }
    }

    let mut glacier = Glacier::new(nx, nz, &bed, dx).expect("valley constructs");
    glacier.set_boundary(Boundary::Closed);
    glacier.set_ela(2750.0).expect("ela sets");

    let seed: Vec<f64> = bed
        .iter()
        .map(|&b| ((b - 2550.0) * 0.08).clamp(0.0, 45.0))
        .collect();
    glacier.set_thickness(&seed).expect("seed thickness");
    let v0 = glacier.initial_volume();
    assert!(v0 > 0.0);

    for _ in 0..25 {
        glacier.step_years(2.0);
    }

    let v_end = glacier.total_volume();
    let integral_balance = glacier.cumulative_mass_balance_volume();
    let residual = (v_end - v0) - integral_balance;
    let scale = v_end
        .abs()
        .max(v0.abs())
        .max(integral_balance.abs())
        .max(1.0);
    let rel_err = residual.abs() / scale;

    assert!(
        integral_balance.abs() > 1.0e6,
        "expected significant mass balance exchange, got {integral_balance}"
    );
    assert!(
        rel_err <= 1.0e-9,
        "mass conservation relative error {rel_err:.3e} > 1e-9 (v0={v0}, v_end={v_end}, int_b={integral_balance})"
    );
}

/// Analytical Vialov (1958) steady-state isothermal ice cap on a flat bed with
/// uniform accumulation: simulated interior profile matches the analytical
/// Vialov solution `H(x) = H_0 [1 - (|x|/L)^(4/3)]^(3/8)` within `±2%`.
#[test]
fn vialov_steady_profile() {
    let nx = 41;
    let nz = 3;
    let dx = 1000.0;
    let half_idx = (nx - 1) / 2;
    let half_span_m = half_idx as f64 * dx; // L = 20 km
    let accum_yr = 0.5_f64;
    let accum_s = accum_yr / SECONDS_PER_YEAR;

    let bed = vec![0.0; nx * nz];
    let mut params = GlacierParams::pure_sia();
    params.balance = MassBalanceParams {
        uniform_balance_m_per_yr: Some(accum_yr),
        ..MassBalanceParams::default()
    };

    let mut glacier = Glacier::with_params(nx, nz, &bed, dx, params).expect("vialov grid");
    glacier.set_boundary(Boundary::OpenEnds);

    // Seed from 85% of the analytical Vialov profile (non-equilibrium) and let
    // the nonlinear SIA solver evolve to its true numerical steady state.
    let mut seed = vec![0.0; nx * nz];
    for iz in 0..nz {
        for ix in 1..(nx - 1) {
            let x_from_div = (ix as f64 - half_idx as f64) * dx;
            seed[iz * nx + ix] =
                0.85 * vialov_thickness(x_from_div, half_span_m, accum_s, TEMPERATE_A);
        }
    }
    glacier.set_thickness(&seed).expect("seed vialov");

    // Step 1,500 simulated years (several characteristic ice-cap response times).
    for _ in 0..150 {
        glacier.step_years(10.0);
    }

    // Compare simulated / analytical thickness across the interior (|x| <= 0.75 L).
    let mid_row = (nz / 2) * nx;
    let mut max_rel_err = 0.0_f64;
    for ix in 6..(nx - 6) {
        let x_from_div = (ix as f64 - half_idx as f64) * dx;
        let expected = vialov_thickness(x_from_div, half_span_m, accum_s, TEMPERATE_A);
        let actual = glacier.thickness()[mid_row + ix];
        let ratio = actual / expected;
        let err = (ratio - 1.0).abs();
        if err > max_rel_err {
            max_rel_err = err;
        }
        assert!(
            err <= 0.02,
            "Vialov profile mismatch at ix={ix} (|x|/L={:.2}): actual={actual:.2} m, expected={expected:.2} m, ratio={ratio:.4}",
            x_from_div.abs() / half_span_m
        );
    }
    assert!(max_rel_err <= 0.02);
}

/// Raising the equilibrium-line altitude (ELA) causes a steady valley glacier's
/// terminus to retreat strictly up-valley (higher bed elevation and smaller `x`).
#[test]
fn raising_ela_retreats_terminus() {
    let nx = 36;
    let nz = 12;
    let dx = 200.0;
    let mut bed = vec![0.0; nx * nz];
    for iz in 0..nz {
        let dz = (iz as f64 - 5.5) / 5.5;
        for ix in 0..nx {
            let ux = ix as f64 / (nx - 1) as f64;
            bed[iz * nx + ix] = 3300.0 - 1300.0 * ux + 240.0 * dz * dz;
        }
    }

    let mut params = GlacierParams::default();
    params.balance.ela_m = 2650.0;
    params.terminus_min_thickness = 5.0;

    let mut glacier = Glacier::with_params(nx, nz, &bed, dx, params).expect("valley");
    glacier.set_boundary(Boundary::OpenEnds);
    let seed: Vec<f64> = bed
        .iter()
        .map(|&b| ((b - 2650.0) * 0.14).clamp(0.0, 50.0))
        .collect();
    glacier.set_thickness(&seed).expect("seed");

    for _ in 0..30 {
        glacier.step_years(4.0);
    }
    let before = glacier
        .terminus()
        .expect("glacier has terminus before warming");

    // Raise ELA by 400 m (equivalent to ~+2.6 °C warming) and step 100 years.
    glacier.set_ela(3050.0).expect("raise ela");
    for _ in 0..25 {
        glacier.step_years(4.0);
    }
    let after = glacier
        .terminus()
        .expect("glacier still exists after warming");

    let retreat_distance_m = before.x - after.x;
    let climb_m = after.bed_elevation - before.bed_elevation;
    assert!(
        retreat_distance_m > 0.0 && climb_m > 0.0,
        "expected terminus retreat up-valley: before=({:.0} m, elev {:.0} m), after=({:.0} m, elev {:.0} m)",
        before.x,
        before.bed_elevation,
        after.x,
        after.bed_elevation
    );
}

/// Advisory game-scale real-time budget: stepping a 256×256 glacier heightfield
/// by one simulated year completes within 8 ms when run serially.
#[test]
#[ignore = "realtime_budget"]
fn glacier_256x256_year() {
    let nx = 256;
    let nz = 256;
    let dx = 400.0;
    let mut bed = vec![0.0; nx * nz];
    for iz in 0..nz {
        let dz = (iz as f64 - 127.5) / 127.5;
        for ix in 0..nx {
            let ux = ix as f64 / (nx - 1) as f64;
            bed[iz * nx + ix] = 3200.0 - 1100.0 * ux + 260.0 * dz * dz;
        }
    }

    let params = GlacierParams {
        sliding: SlidingParams {
            sliding_coeff: 2.0e-17,
            weertman_m: 2.0,
            abrasion_coeff: 1.0e-4,
        },
        ..GlacierParams::default()
    };
    let mut glacier = Glacier::with_params(nx, nz, &bed, dx, params).expect("256x256 glacier");
    glacier.set_boundary(Boundary::OpenEnds);
    let seed: Vec<f64> = bed
        .iter()
        .map(|&b| ((b - 2700.0) * 0.14).clamp(0.0, 90.0))
        .collect();
    glacier.set_thickness(&seed).expect("seed");
    // Warm up one year so the tongue is actively flowing and sliding.
    glacier.step(Seconds(SECONDS_PER_YEAR));

    let mut samples_ms = Vec::with_capacity(15);
    for _ in 0..15 {
        let t0 = Instant::now();
        glacier.step(Seconds(SECONDS_PER_YEAR));
        samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let p99_idx = ((samples_ms.len() * 99) / 100).min(samples_ms.len() - 1);
    let p99_ms = samples_ms[p99_idx];
    assert!(
        p99_ms <= 8.0,
        "256x256 glacier 1-year step p99 took {p99_ms:.3} ms (budget <= 8.0 ms)"
    );
}
