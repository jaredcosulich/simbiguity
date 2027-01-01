#[path = "validation/ghia.rs"]
mod ghia;
#[path = "validation/karman.rs"]
mod karman;
#[path = "validation/martin_moyce.rs"]
mod martin_moyce;

use ghia::{
    evaluate_ghia_metrics, print_ghia_table, run_lid_driven_cavity, sample_centreline_u,
    sample_centreline_v,
};
use karman::{
    cached_re100_run, cached_re150_run, pressure_and_shear_force, run_cylinder, solid_disc,
    strouhal, upward_zero_crossings, williamson_strouhal,
};
use martin_moyce::{
    assert_manifest_pins, evaluate_surge_front_error, interp_z, parse_curve_line,
    parse_curve_points, parse_martin_moyce_csv, parse_pinned_measured, run_flip_dam_break, DATASET,
    MANIFEST,
};
use simbiguity_fluids::{Advection, Boundaries, Boundary, Grid};

/// Ghia, Ghia & Shin (1982), *J. Comput. Phys.* 48, 387–411, Table I:
/// `u`-velocity along the vertical geometric centreline (`x = 0.5`) at `Re = 100`.
/// Pairs are `(y, u)` from top lid (`y = 1.0`, row 1) to bottom wall (`y = 0.0`, row 17).
const GHIA_RE100_U: [(f64, f64); 17] = [
    (1.0000, 1.00000),  // Table I, grid point 129
    (0.9766, 0.84123),  // Table I, grid point 126
    (0.9688, 0.78871),  // Table I, grid point 125
    (0.9609, 0.73722),  // Table I, grid point 124
    (0.9531, 0.68717),  // Table I, grid point 123
    (0.8516, 0.23151),  // Table I, grid point 110
    (0.7344, 0.00332),  // Table I, grid point 95
    (0.6172, -0.13641), // Table I, grid point 80
    (0.5000, -0.20581), // Table I, grid point 65
    (0.4531, -0.21090), // Table I, grid point 59 (minimum u)
    (0.2813, -0.15662), // Table I, grid point 37
    (0.1719, -0.10150), // Table I, grid point 23
    (0.1016, -0.06434), // Table I, grid point 14
    (0.0703, -0.04775), // Table I, grid point 10
    (0.0625, -0.04192), // Table I, grid point 9
    (0.0547, -0.03717), // Table I, grid point 8
    (0.0000, 0.00000),  // Table I, grid point 1
];

/// Ghia, Ghia & Shin (1982), *J. Comput. Phys.* 48, 387–411, Table II:
/// `v`-velocity along the horizontal geometric centreline (`y = 0.5`) at `Re = 100`.
/// Pairs are `(x, v)` from right wall (`x = 1.0`, row 1) to left wall (`x = 0.0`, row 17).
const GHIA_RE100_V: [(f64, f64); 17] = [
    (1.0000, 0.00000),  // Table II, grid point 129
    (0.9688, -0.05906), // Table II, grid point 125
    (0.9609, -0.07391), // Table II, grid point 124
    (0.9531, -0.08864), // Table II, grid point 123
    (0.9453, -0.10313), // Table II, grid point 122
    (0.9063, -0.16914), // Table II, grid point 117
    (0.8594, -0.22445), // Table II, grid point 111
    (0.8047, -0.24533), // Table II, grid point 104 (minimum v)
    (0.5000, 0.05454),  // Table II, grid point 65
    (0.2344, 0.17527),  // Table II, grid point 31 (maximum v)
    (0.2266, 0.17507),  // Table II, grid point 30
    (0.1563, 0.16077),  // Table II, grid point 21
    (0.0938, 0.12317),  // Table II, grid point 13
    (0.0781, 0.10890),  // Table II, grid point 11
    (0.0703, 0.10091),  // Table II, grid point 10
    (0.0625, 0.09233),  // Table II, grid point 9
    (0.0000, 0.00000),  // Table II, grid point 1
];

/// Validates the 2D FLIP liquid column collapse against Martin & Moyce (1952)
/// Table 2 (`n^2 = 2`, `a = 0.05715 m`, `h0 = 2a`): the 99th-percentile surge
/// front never outruns Ritter's `a + 2*sqrt(g*h0)*t` bound (`<= 1.02`), stays
/// within 10% mean relative position error of the lab curve for `T >= 0.5`,
/// conserves both drawn surface volume and particle volume within 2%, and
/// reproduces the pinned `measured` value and curve points in
/// `validation/martin-moyce-1952-flip.toml` bit-deterministically.
#[test]
fn flip_martin_moyce_surge_front() {
    let published = parse_martin_moyce_csv(DATASET);
    assert_eq!(published.len(), 15);

    let run = run_flip_dam_break(12, 6, 0.00075, 3);

    assert!(
        run.max_ritter_ratio <= 1.02,
        "FLIP front outran Ritter bound: max ratio = {:.6} (> 1.02)",
        run.max_ritter_ratio
    );
    assert!(
        run.surface_vol_rel_change <= 0.02,
        "FLIP surface volume drifted by {:.6} (> 0.02)",
        run.surface_vol_rel_change
    );
    assert!(
        run.particle_vol_rel_change <= 0.02,
        "FLIP particle volume drifted by {:.6} (> 0.02)",
        run.particle_vol_rel_change
    );

    let (mean_rel_err, sim_points) = evaluate_surge_front_error(&run.trajectory, &published, 0.5);
    assert!(
        mean_rel_err <= 0.10,
        "Martin & Moyce FLIP mean relative error {mean_rel_err:.6} exceeds 0.10"
    );
    assert_manifest_pins(MANIFEST, mean_rel_err, &sim_points);
}

/// Demonstrates why the resolution floor (`>= 8` cells across `a`) matters:
/// at 4 cells across `a` (`h ≈ 14.3 mm`), the thin advancing surge tongue is
/// barely one cell high, inflating occupied-cell volume bloat (`> 15%`) and
/// degrading surface-volume conservation compared with the resolved 12-cell
/// validation grid even while remaining below the Ritter bound.
#[test]
fn flip_martin_moyce_coarse_grid_resolution_floor() {
    let coarse = run_flip_dam_break(4, 7, 0.002, 2);
    assert!(
        coarse.max_ritter_ratio <= 1.02,
        "coarse FLIP front outran Ritter bound: {:.6}",
        coarse.max_ritter_ratio
    );
    assert!(
        coarse.occupied_vol_ratio > 1.15,
        "expected >15% occupied-cell bloat on 4-cell coarse grid, got {:.4}",
        coarse.occupied_vol_ratio
    );
}

/// Verifies the validation manifest and CSV parsers skip comments/headers,
/// extract `measured` and `curve` rows accurately, and reject malformed curve
/// lines so manifest pin checks cannot silently miss entries.
#[test]
fn validation_parsers_handle_headers_comments_and_curve_rows() {
    let sample_csv = "# source: test\n\nT_dimless,Z_dimless\n0.50,1.20\n1.00,1.60\n";
    assert_eq!(
        parse_martin_moyce_csv(sample_csv),
        vec![(0.50, 1.20), (1.00, 1.60)]
    );
    assert_eq!(
        parse_curve_line("  { x = 0.84, published = 1.22, simulated = 1.20 },"),
        Some((0.84, 1.22, 1.20))
    );
    assert_eq!(parse_curve_line("measured = 0.05"), None);
    assert_eq!(parse_curve_line("{ x = 0.84, published = 1.22 }"), None);

    let sample_toml = "measured = 0.025\ncurve = [\n  { x = 0.5, published = 1.2, simulated = 1.23 },\n  { x = 1.0, published = 1.6, simulated = 1.56 },\n]\n";
    assert!((parse_pinned_measured(sample_toml) - 0.025).abs() < 1e-15);
    assert_eq!(
        parse_curve_points(sample_toml),
        vec![(0.5, 1.2, 1.23), (1.0, 1.6, 1.56)]
    );
}

/// Verifies piecewise-linear trajectory interpolation, surge-front error
/// windowing (`T >= min_t`), and manifest pin validation across exact,
/// interpolated, degenerate-interval, and clamped-tail inputs.
#[test]
fn validation_interp_error_and_pin_helpers_match_expected() {
    let traj = [(0.0, 1.0), (1.0, 2.0), (1.0, 2.0), (3.0, 4.0)];
    assert!((interp_z(&traj, 0.5) - 1.5).abs() < 1e-12);
    assert!((interp_z(&traj, 1.0) - 2.0).abs() < 1e-12);
    assert!((interp_z(&traj, 2.0) - 3.0).abs() < 1e-12);
    assert!((interp_z(&traj, 5.0) - 4.0).abs() < 1e-12);

    let published = [(0.2, 9.9), (0.5, 1.0), (2.0, 2.5)];
    let (mean_err, pts) = evaluate_surge_front_error(&traj, &published, 0.5);
    // T=0.2 is excluded (< 0.5); T=0.5 has |1.5-1.0|/1.0 = 0.5; T=2.0 has |3.0-2.5|/2.5 = 0.2.
    assert!((mean_err - 0.35).abs() < 1e-12);
    assert_eq!(pts.len(), 3);

    let manifest = "measured = 0.35\ncurve = [\n  { x = 0.2, published = 9.9, simulated = 1.2 },\n  { x = 0.5, published = 1.0, simulated = 1.5 },\n  { x = 2.0, published = 2.5, simulated = 3.0 },\n]\n";
    assert_manifest_pins(manifest, mean_err, &pts);
}

/// Verifies bilinear MAC centreline sampling on linear velocity fields and
/// wall-strip linear interpolation to `u(0)=0`, `u(1)=1`, `v(0)=0`, `v(1)=0`,
/// and checks the embedded Ghia (1982) tables have 17 rows each.
#[test]
fn ghia_centreline_sampling_is_exact_on_linear_fields() {
    assert_eq!(GHIA_RE100_U.len(), 17);
    assert_eq!(GHIA_RE100_V.len(), 17);

    let g = Grid::new(8, 8, 1, 0.125, Boundaries::closed()).expect("valid 8x8 grid");
    let u: Vec<f64> = (0..g.face_dims(0).iter().product())
        .map(|f| (g.face_ijk(0, f)[1] as f64 + 0.5) * g.spacing())
        .collect();
    for y in [0.0, 0.03, 0.25, 0.5, 0.97, 1.0] {
        let got = sample_centreline_u(&g, &u, y);
        assert!((got - y).abs() < 1e-12, "linear u(y)=y at y={y}: got {got}");
    }

    let v: Vec<f64> = (0..g.face_dims(1).iter().product())
        .map(|f| {
            let x = (g.face_ijk(1, f)[0] as f64 + 0.5) * g.spacing();
            if x <= 0.5 {
                x
            } else {
                1.0 - x
            }
        })
        .collect();
    assert!((sample_centreline_v(&g, &v, 0.0)).abs() < 1e-12);
    assert!((sample_centreline_v(&g, &v, 0.03) - 0.03).abs() < 1e-12);
    assert!((sample_centreline_v(&g, &v, 0.25) - 0.25).abs() < 1e-12);
    assert!((sample_centreline_v(&g, &v, 0.97) - 0.03).abs() < 1e-12);
    assert!((sample_centreline_v(&g, &v, 1.0)).abs() < 1e-12);
}

/// Validates the 64 × 64 2D lid-driven cavity at `Re = 100` (`U = 1`, `L = 1`,
/// `ν = 0.01`, MacCormack advection) against Ghia, Ghia & Shin (1982) Tables I
/// and II: runs to steady state (`max |Δu|/dt < 1e-5` over 1 s), checks the
/// three centreline velocity extrema within 5%, the `u`-minimum height within
/// one cell (`0.016`), and the 15-point interior `u` RMS error `<= 0.015`, and
/// prints both MacCormack and first-order semi-Lagrangian profiles side by side.
#[test]
fn lid_driven_cavity_re100_matches_ghia_1982() {
    let mc_run = run_lid_driven_cavity(64, Advection::MacCormack);
    assert_eq!(
        mc_run.fluid.params().boundaries.y[1],
        Boundary::Sliding([1.0, 0.0, 0.0])
    );
    assert!(mc_run.fluid.params().validate().is_ok());
    assert!(
        mc_run.settled,
        "64x64 MacCormack cavity did not reach steady state by t={:.2}s (max |du|/dt={:.3e})",
        mc_run.final_time, mc_run.max_du_dt
    );
    let mc = evaluate_ghia_metrics(&mc_run.fluid, &GHIA_RE100_U, &GHIA_RE100_V);
    print_ghia_table("64x64 MacCormack", &mc_run, &mc);

    let sl_run = run_lid_driven_cavity(64, Advection::SemiLagrangian);
    let sl = evaluate_ghia_metrics(&sl_run.fluid, &GHIA_RE100_U, &GHIA_RE100_V);
    print_ghia_table("64x64 SemiLagrangian (baseline)", &sl_run, &sl);

    let u_min_err = (mc.u_min - (-0.21090)).abs() / 0.21090;
    assert!(
        u_min_err <= 0.05,
        "vertical centreline u_min={:.5} differs from Ghia -0.21090 by {:.2}% (> 5%)",
        mc.u_min,
        u_min_err * 100.0
    );

    let v_max_err = (mc.v_max - 0.17527).abs() / 0.17527;
    assert!(
        v_max_err <= 0.05,
        "horizontal centreline v_max={:.5} differs from Ghia 0.17527 by {:.2}% (> 5%)",
        mc.v_max,
        v_max_err * 100.0
    );

    let v_min_err = (mc.v_min - (-0.24533)).abs() / 0.24533;
    assert!(
        v_min_err <= 0.05,
        "horizontal centreline v_min={:.5} differs from Ghia -0.24533 by {:.2}% (> 5%)",
        mc.v_min,
        v_min_err * 100.0
    );

    assert!(
        (mc.y_of_u_min - 0.4531).abs() <= 0.016,
        "y of u_min={:.4} differs from Ghia 0.4531 by {:.4} (> 0.016)",
        mc.y_of_u_min,
        (mc.y_of_u_min - 0.4531).abs()
    );

    assert!(
        mc.u_rms_interior <= 0.015,
        "interior u RMS error {:.5} exceeds 0.015",
        mc.u_rms_interior
    );
}

/// Verifies grid-refinement convergence of the Re = 100 lid-driven cavity:
/// refining from 32 × 32 to 64 × 64 shrinks the interior vertical-centreline
/// `u` RMS error against Ghia (1982) Table I by at least 1.5×.
#[test]
fn lid_driven_cavity_error_shrinks_with_refinement() {
    let run_32 = run_lid_driven_cavity(32, Advection::MacCormack);
    let m32 = evaluate_ghia_metrics(&run_32.fluid, &GHIA_RE100_U, &GHIA_RE100_V);
    assert!(
        run_32.settled,
        "32x32 cavity did not settle (max |du|/dt={:.3e}, u_rms={:.5})",
        run_32.max_du_dt, m32.u_rms_interior
    );

    let run_64 = run_lid_driven_cavity(64, Advection::MacCormack);
    let m64 = evaluate_ghia_metrics(&run_64.fluid, &GHIA_RE100_U, &GHIA_RE100_V);
    assert!(
        run_64.settled,
        "64x64 cavity did not settle (max |du|/dt={:.3e})",
        run_64.max_du_dt
    );

    let ratio = m32.u_rms_interior / m64.u_rms_interior;
    println!(
        "Refinement convergence: u_rms(32x32)={:.5}, u_rms(64x64)={:.5}, ratio={:.2}x",
        m32.u_rms_interior, m64.u_rms_interior, ratio
    );
    assert!(
        ratio >= 1.5,
        "expected >= 1.5x RMS u error reduction from 32x32 ({:.5}) to 64x64 ({:.5}), got {:.2}x",
        m32.u_rms_interior,
        m64.u_rms_interior,
        ratio
    );
}

/// High-resolution 128 × 128 refinement check for the Re = 100 lid-driven
/// cavity (ignored by default due to runtime): confirms error continues to
/// decrease past 64 × 64.
#[test]
#[ignore = "validation_slow"]
fn lid_driven_cavity_128_refinement() {
    let run_64 = run_lid_driven_cavity(64, Advection::MacCormack);
    let m64 = evaluate_ghia_metrics(&run_64.fluid, &GHIA_RE100_U, &GHIA_RE100_V);

    let run_128 = run_lid_driven_cavity(128, Advection::MacCormack);
    assert!(
        run_128.settled,
        "128x128 cavity did not settle (max |du|/dt={:.3e})",
        run_128.max_du_dt
    );
    let m128 = evaluate_ghia_metrics(&run_128.fluid, &GHIA_RE100_U, &GHIA_RE100_V);
    print_ghia_table("128x128 MacCormack", &run_128, &m128);
    assert!(
        m128.u_rms_interior < m64.u_rms_interior,
        "expected 128x128 u RMS ({:.5}) < 64x64 ({:.5})",
        m128.u_rms_interior,
        m64.u_rms_interior
    );
}

/// Verifies the Kármán cylinder harness helpers (`solid_disc`,
/// `pressure_and_shear_force`, `upward_zero_crossings`, `strouhal`, and
/// `williamson_strouhal`), including pure-sine period recovery to `1e-9`.
#[test]
fn karman_harness_helpers_recover_disc_sine_period_and_williamson_fit() {
    let mut params = simbiguity_fluids::FluidParams::air(48, 48, 1, 1.0 / 24.0, 0.02);
    params.boundaries = Boundaries {
        x: [Boundary::Periodic, Boundary::Periodic],
        y: [Boundary::Periodic, Boundary::Periodic],
        z: [Boundary::Wall, Boundary::Wall],
    };
    let mut fluid = simbiguity_fluids::Fluid::new(params).expect("valid fluid");
    let (cells, d_eff) = solid_disc(&mut fluid, [1.0, 1.0], 0.5);
    assert!(
        cells > 400 && cells < 500,
        "unexpected 24-cell disc count: {cells}"
    );
    assert!((d_eff - 1.0).abs() < 0.03, "unexpected D_eff={d_eff}");
    assert_eq!(pressure_and_shear_force(&fluid), [0.0, 0.0]);

    let period = 6.086_427_1;
    let n = 5000usize;
    let dt = period / (n as f64);
    let times: Vec<f64> = (0..n * 9).map(|k| k as f64 * dt).collect();
    let values: Vec<f64> = times
        .iter()
        .map(|&t| (2.0 * std::f64::consts::PI * t / period + 0.4).sin())
        .collect();
    let crossings = upward_zero_crossings(&times, &values);
    assert!(crossings.len() >= 8);
    let (st, spread) = strouhal(&crossings, 1.0, 1.0).expect("pure sine strouhal");
    assert!((1.0 / st - period).abs() < 1e-9);
    assert!(spread < 1e-9);
    assert!((williamson_strouhal(100.0) - 0.164335).abs() < 1e-5);
    assert!((williamson_strouhal(150.0) - 0.183423).abs() < 1e-5);
}

/// Below the laminar onset (`Re ≈ 47`), the 2D circular-cylinder wake at
/// `Re = 40` stays steady after `60 D/U` with lift amplitude `C_L' <= 0.01`.
#[test]
#[ignore = "validation"]
fn cylinder_wake_re40_stays_steady() {
    let run = run_cylinder(40.0, 24, Advection::MacCormack);
    println!(
        "Karman Re=40 (D=24, D_eff={:.4}, Re_eff={:.2}): mean_cd={:.4}, cl_amp={:.5}, samples={}, max_div={:.3e}",
        run.d_eff,
        run.re_eff,
        run.mean_cd,
        run.cl_amplitude,
        run.times.len(),
        run.fluid.max_divergence()
    );
    assert!(run.settled && !run.times.is_empty() && run.cl.len() == run.cd.len());
    assert!(
        run.cl_amplitude <= 0.01,
        "Re=40 wake was not steady: C_L amplitude = {:.5} (> 0.01)",
        run.cl_amplitude
    );
}

/// At `Re = 100` (`D = 24`, MacCormack advection), the circular-cylinder
/// shedding Strouhal number matches Williamson's (1996) universal laminar fit
/// (`0.1643`) within ±4%.
#[test]
#[ignore = "validation"]
fn cylinder_wake_re100_strouhal_matches_williamson() {
    let run = cached_re100_run();
    assert!(run.d_eff > 0.0 && (run.re_eff - 100.0).abs() < 1e-6);
    let st = run.strouhal.expect("Re=100 cylinder must shed vortices");
    let target = 0.1643;
    assert!((williamson_strouhal(100.0) - target).abs() < 1e-4);
    let rel_err = (st - target).abs() / target;
    assert!(
        rel_err <= 0.04,
        "Re=100 St={st:.4} differs from Williamson {target:.4} by {:.2}% (> 4%)",
        rel_err * 100.0
    );
}

/// At `Re = 150` (`D = 24`, MacCormack advection), the circular-cylinder
/// shedding Strouhal number matches Williamson's (1996) universal laminar fit
/// (`0.1834`) within ±4%.
#[test]
#[ignore = "validation"]
fn cylinder_wake_re150_strouhal_matches_williamson() {
    let run = cached_re150_run();
    let st = run.strouhal.expect("Re=150 cylinder must shed vortices");
    let target = 0.1834;
    assert!((williamson_strouhal(150.0) - target).abs() < 1e-4);
    let rel_err = (st - target).abs() / target;
    assert!(
        rel_err <= 0.04,
        "Re=150 St={st:.4} differs from Williamson {target:.4} by {:.2}% (> 4%)",
        rel_err * 100.0
    );
}

/// Shedding frequency rises with Reynolds number across the laminar Kármán
/// regime: `St(150) - St(100) > 0`.
#[test]
#[ignore = "validation"]
fn cylinder_wake_strouhal_rises_with_re() {
    let st100 = cached_re100_run()
        .strouhal
        .expect("Re=100 cylinder must shed vortices");
    let st150 = cached_re150_run()
        .strouhal
        .expect("Re=150 cylinder must shed vortices");
    assert!(
        st150 - st100 > 0.0,
        "expected St(150) - St(100) > 0, got {st150:.4} - {st100:.4}"
    );
}

/// At `Re = 100`, the mean drag coefficient `C_D` over the measured shedding
/// cycles matches Park, Kwon & Choi (1998) (`1.33`) within ±10%.
#[test]
#[ignore = "validation"]
fn cylinder_wake_re100_mean_drag_matches_park_1998() {
    let run = cached_re100_run();
    let target = 1.33;
    let rel_err = (run.mean_cd - target).abs() / target;
    assert!(
        rel_err <= 0.10,
        "Re=100 mean C_D={:.4} differs from Park (1998) {target:.2} by {:.2}% (> 10%)",
        run.mean_cd,
        rel_err * 100.0
    );
}

/// At `Re = 100`, the peak lift-coefficient amplitude `C_L'` over the
/// measured shedding cycles matches Park, Kwon & Choi (1998) (`0.332`)
/// within ±15%.
#[test]
#[ignore = "validation"]
fn cylinder_wake_re100_lift_amplitude_matches_park_1998() {
    let run = cached_re100_run();
    let target = 0.332;
    let rel_err = (run.cl_amplitude - target).abs() / target;
    assert!(
        rel_err <= 0.15,
        "Re=100 C_L'={:.4} differs from Park (1998) {target:.3} by {:.2}% (> 15%)",
        run.cl_amplitude,
        rel_err * 100.0
    );
}

/// Periodic-state check at `Re = 100`: cycle-to-cycle shedding period spread
/// across 8 consecutive upward lift zero crossings is `<= 1%`.
#[test]
#[ignore = "validation"]
fn cylinder_wake_shedding_is_periodic() {
    let run = cached_re100_run();
    assert!(
        run.settled,
        "Re=100 cylinder wake did not settle to periodic shedding"
    );
    assert!(
        run.cycles >= 8,
        "expected >= 8 shedding cycles at Re=100, measured {}",
        run.cycles
    );
    let spread_pct = run.period_spread * 100.0;
    assert!(
        spread_pct <= 1.0,
        "Re=100 shedding period spread {spread_pct:.3}% exceeded 1%"
    );
}
