//! Acceptance tests for `simbiguity-glaciers` pinning the physical laws,
//! conservation invariants, analytical steady-state profile, climate response,
//! and game-scale performance budget.

use std::time::Instant;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_glaciers::{
    halfar_t0, halfar_thickness, slab_surface_velocity as sia_slab_surface_velocity,
    vialov_thickness, Boundary, Glacier, GlacierParams, MassBalanceParams, SlidingParams, H_DRY,
    SECONDS_PER_YEAR, TEMPERATE_A,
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

/// Summary metrics for one 2D Halfar (1983) spreading-dome benchmark run.
struct HalfarRunResult {
    dx: f64,
    t0_years: f64,
    center_sim_16: f64,
    center_exact_16: f64,
    central_rel_err: f64,
    interior_max_rel_err: f64,
    volume_rel_change: f64,
    margin_radius_sim_m: f64,
    margin_radius_exact_m: f64,
    margin_radius_err_cells: f64,
    profile_t0: Vec<(f64, f64, f64)>,
    profile_4t0: Vec<(f64, f64, f64)>,
    profile_16t0: Vec<(f64, f64, f64)>,
}

/// Runs the 2D axisymmetric Halfar (1983) spreading-dome benchmark from `t = t0`
/// to `t = 16 * t0` on a square flat-bed grid of spacing `dx` and half-width
/// `half_width_m`, returning accuracy, volume-conservation, and profile metrics.
fn run_halfar_dome(dx: f64, half_width_m: f64, r0_m: f64, h0_m: f64) -> HalfarRunResult {
    let half_idx = (half_width_m / dx).round() as usize;
    let n = 2 * half_idx + 1;
    let t0_s = halfar_t0(r0_m, h0_m, TEMPERATE_A);
    let t0_years = t0_s / SECONDS_PER_YEAR;

    let bed = vec![0.0; n * n];
    let mut params = GlacierParams::pure_sia();
    params.balance = MassBalanceParams {
        uniform_balance_m_per_yr: Some(0.0),
        ..MassBalanceParams::default()
    };

    let mut glacier = Glacier::with_params(n, n, &bed, dx, params).expect("halfar grid");
    glacier.set_boundary(Boundary::OpenEnds);

    let mut seed = vec![0.0; n * n];
    for iz in 0..n {
        let dz = (iz as f64 - half_idx as f64) * dx;
        for ix in 0..n {
            let dx_c = (ix as f64 - half_idx as f64) * dx;
            let r = dx_c.hypot(dz);
            seed[iz * n + ix] = halfar_thickness(r, t0_s, r0_m, h0_m, TEMPERATE_A);
        }
    }
    glacier.set_thickness(&seed).expect("seed halfar dome");
    let v_init = glacier.total_volume();
    assert!(v_init > 0.0, "seeded Halfar dome must have positive volume");

    let sample_profile = |g: &Glacier, t_s: f64| -> Vec<(f64, f64, f64)> {
        let mut pts = Vec::new();
        for ix in half_idx..n {
            let r = (ix - half_idx) as f64 * dx;
            let sim_h = g.thickness()[half_idx * n + ix];
            let exact_h = halfar_thickness(r, t_s, r0_m, h0_m, TEMPERATE_A);
            pts.push((r, sim_h, exact_h));
        }
        pts
    };

    let profile_t0 = sample_profile(&glacier, t0_s);

    // Step in small chunks so adaptive CFL substeps stay far below MAX_SUBSTEPS_PER_STEP.
    let step_to_factor = |g: &mut Glacier, from_factor: f64, to_factor: f64| {
        let delta_years = (to_factor - from_factor) * t0_years;
        let chunks = ((delta_years / 20.0).ceil() as usize).max(1);
        let chunk_years = delta_years / chunks as f64;
        for _ in 0..chunks {
            g.step_years(chunk_years);
        }
    };

    step_to_factor(&mut glacier, 1.0, 4.0);
    let profile_4t0 = sample_profile(&glacier, 4.0 * t0_s);

    step_to_factor(&mut glacier, 4.0, 16.0);
    let t_end = 16.0 * t0_s;
    let profile_16t0 = sample_profile(&glacier, t_end);

    let expected_elapsed_s = 15.0 * t0_s;
    assert!(
        (glacier.elapsed_seconds() - expected_elapsed_s).abs() / expected_elapsed_s < 1e-9,
        "elapsed time clipped (substep cap hit?): got {} s, expected {} s",
        glacier.elapsed_seconds(),
        expected_elapsed_s
    );
    assert_eq!(
        glacier.calving_outflow_volume(),
        0.0,
        "Halfar dome reached an open boundary; widen the domain"
    );

    let center_sim_16 = glacier.thickness()[half_idx * n + half_idx];
    let center_exact_16 = halfar_thickness(0.0, t_end, r0_m, h0_m, TEMPERATE_A);
    let central_rel_err = (center_sim_16 - center_exact_16).abs() / center_exact_16;

    let r_end = r0_m * 16.0_f64.powf(1.0 / 18.0);
    let r_interior = 0.75 * r_end;
    let mut interior_max_rel_err = 0.0_f64;
    let mut wet_cells = 0usize;
    for iz in 0..n {
        let dz = (iz as f64 - half_idx as f64) * dx;
        for ix in 0..n {
            let dx_c = (ix as f64 - half_idx as f64) * dx;
            let r = dx_c.hypot(dz);
            let sim_h = glacier.thickness()[iz * n + ix];
            if sim_h > H_DRY {
                wet_cells += 1;
            }
            if r <= r_interior {
                let exact_h = halfar_thickness(r, t_end, r0_m, h0_m, TEMPERATE_A);
                let rel = (sim_h - exact_h).abs() / exact_h;
                if rel > interior_max_rel_err {
                    interior_max_rel_err = rel;
                }
            }
        }
    }

    let v_end = glacier.total_volume();
    let volume_rel_change = (v_end - v_init).abs() / v_init;

    let wet_area = wet_cells as f64 * dx * dx;
    let margin_radius_sim_m = (wet_area / std::f64::consts::PI).sqrt();
    let margin_radius_err_cells = (margin_radius_sim_m - r_end).abs() / dx;

    HalfarRunResult {
        dx,
        t0_years,
        center_sim_16,
        center_exact_16,
        central_rel_err,
        interior_max_rel_err,
        volume_rel_change,
        margin_radius_sim_m,
        margin_radius_exact_m: r_end,
        margin_radius_err_cells,
        profile_t0,
        profile_4t0,
        profile_16t0,
    }
}

/// Time-dependent 2D Halfar (1983) spreading-dome benchmark (Bueler et al. 2005,
/// Test B): an isothermal flat-bed ice dome with zero mass balance and zero basal
/// sliding evolves from `t0` to `16 * t0`, matching the analytic central thickness
/// within 2%, interior thickness (`r <= 0.75 R(t)`) within 5%, and conserving ice
/// volume to `1e-9`.
#[test]
fn halfar_dome_spreads_at_the_analytic_rate() {
    let r0_m = 20_000.0;
    let h0_m = 500.0;
    let res = run_halfar_dome(1000.0, 32_000.0, r0_m, h0_m);

    println!(
        "Halfar dx={:.0} m, t0={:.2} yr | center(16*t0): sim={:.2} m, exact={:.2} m (rel err {:.3}%) | interior max rel err (r<=0.75 R): {:.3}% | vol rel change: {:.3e} | margin R: sim={:.0} m, exact={:.0} m (err {:.2} cells)",
        res.dx,
        res.t0_years,
        res.center_sim_16,
        res.center_exact_16,
        res.central_rel_err * 100.0,
        res.interior_max_rel_err * 100.0,
        res.volume_rel_change,
        res.margin_radius_sim_m,
        res.margin_radius_exact_m,
        res.margin_radius_err_cells
    );
    for (label, prof) in [
        ("t0", &res.profile_t0),
        ("4*t0", &res.profile_4t0),
        ("16*t0", &res.profile_16t0),
    ] {
        let samples: Vec<String> = prof
            .iter()
            .step_by(4)
            .map(|(r, sim, exact)| format!("r={:.0}km:{:.1}/{:.1}m", r / 1000.0, sim, exact))
            .collect();
        println!("  [{label}] {}", samples.join("  "));
    }

    assert!(
        (res.central_rel_err - 0.0).abs() <= 0.02,
        "Halfar central thickness rel err {:.4}% > 2% (sim={:.2} m, exact={:.2} m)",
        res.central_rel_err * 100.0,
        res.center_sim_16,
        res.center_exact_16
    );
    assert!(
        (res.interior_max_rel_err - 0.0).abs() <= 0.05,
        "Halfar interior max rel err {:.4}% > 5%",
        res.interior_max_rel_err * 100.0
    );
    assert!(
        (res.volume_rel_change - 0.0).abs() <= 1.0e-9,
        "Halfar relative ice-volume change {:.3e} > 1e-9",
        res.volume_rel_change
    );
    assert!(
        res.margin_radius_err_cells <= 1.5,
        "Halfar margin radius error {:.2} cells > 1.5 cells (sim={:.0} m, exact={:.0} m)",
        res.margin_radius_err_cells,
        res.margin_radius_sim_m,
        res.margin_radius_exact_m
    );
}

/// Grid-refinement convergence on the 2D Halfar (1983) dome: halving the cell
/// spacing from `dx = 2000 m` to `dx = 1000 m` reduces the interior (`r <= 0.75 R`)
/// relative thickness error by at least a factor of `1.5`.
#[test]
fn halfar_error_shrinks_with_grid_refinement() {
    let r0_m = 20_000.0;
    let h0_m = 500.0;
    let coarse = run_halfar_dome(2000.0, 32_000.0, r0_m, h0_m);
    let fine = run_halfar_dome(1000.0, 32_000.0, r0_m, h0_m);

    let ratio = coarse.interior_max_rel_err / fine.interior_max_rel_err;
    println!(
        "Halfar grid refinement: coarse(dx={:.0} m) interior err={:.4}% (center={:.4}%) vs fine(dx={:.0} m) interior err={:.4}% (center={:.4}%) => ratio={:.3}",
        coarse.dx,
        coarse.interior_max_rel_err * 100.0,
        coarse.central_rel_err * 100.0,
        fine.dx,
        fine.interior_max_rel_err * 100.0,
        fine.central_rel_err * 100.0,
        ratio
    );

    assert!(
        fine.interior_max_rel_err < coarse.interior_max_rel_err,
        "fine grid error ({:.4}%) did not shrink below coarse grid error ({:.4}%)",
        fine.interior_max_rel_err * 100.0,
        coarse.interior_max_rel_err * 100.0
    );
    assert!(
        ratio >= 1.5,
        "Halfar grid-refinement error ratio {:.3} < 1.5 (coarse={:.4}%, fine={:.4}%)",
        ratio,
        coarse.interior_max_rel_err * 100.0,
        fine.interior_max_rel_err * 100.0
    );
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
