//! Physical acceptance tests and real-time budget test for `simbiguity-lava`.

use std::time::Instant;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_lava::{
    jeffreys_velocity, yield_thickness, Boundary, LavaFlow, LavaKind, LavaParams,
};

/// Jeffreys (1925) Newtonian sheet velocity on a 5-degree slope (`H = 2 m`,
/// `μ = 1000 Pa·s`, `ρ = 2600 kg/m³`) matches `ρ g H² sin(α) / (3 μ) = 2.964 ± 0.005 m/s`
/// both analytically and inside a uniform inclined [`LavaFlow`] sheet.
#[test]
fn jeffreys_sheet_velocity() {
    let rho = 2600.0;
    let h = 2.0;
    let mu = 1000.0;
    let alpha = 5.0_f64.to_radians();
    let sin_a = alpha.sin();

    let u_analytic = jeffreys_velocity(rho, h, mu, sin_a);
    assert!(
        (u_analytic - 2.964).abs() <= 0.005,
        "analytic Jeffreys velocity {u_analytic:.6} m/s outside 2.964 ± 0.005"
    );

    // Uniform inclined plane sloping down along +X with exact slope tan(5 deg).
    let nx = 24;
    let nz = 8;
    let dx = 5.0;
    let tan_a = alpha.tan();
    let mut bed = vec![0.0; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            bed[iz * nx + ix] = (nx - 1 - ix) as f64 * dx * tan_a;
        }
    }
    let params = LavaParams::isothermal(rho, mu, 0.0);
    let mut flow = LavaFlow::new(nx, nz, &bed, dx, LavaKind::Custom(params))
        .expect("inclined plane constructs");
    let sheet = vec![h; nx * nz];
    flow.set_initial_sheet(&sheet, 1440.0)
        .expect("uniform sheet initializes");

    // Step briefly so interior face velocities populate before boundary reflections reach centre.
    flow.step(Seconds(0.05));
    let v_mid = flow.velocity_at((nx as f64 * 0.5) * dx, (nz as f64 * 0.5) * dx);
    assert!(
        (v_mid.x - 2.964).abs() <= 0.005,
        "2D solver interior sheet velocity {:.6} m/s outside 2.964 ± 0.005",
        v_mid.x
    );
    assert!(
        v_mid.y.abs() <= 1.0e-9,
        "transverse velocity should vanish on uniform x-slope, got {}",
        v_mid.y
    );
}

/// Bingham sheet flow stops when thickness drops to critical yield thickness
/// `h_c = τ_y / (ρ g sin α) ≈ 0.450 m ± 5%` (`τ_y = 1000 Pa`, `ρ = 2600`, `α = 5°`).
#[test]
fn flow_stops_at_yield_thickness() {
    let rho = 2600.0;
    let tau_y = 1000.0;
    let alpha = 5.0_f64.to_radians();
    let sin_a = alpha.sin();

    let hc = yield_thickness(tau_y, rho, sin_a);
    assert!(
        (hc - 0.450).abs() <= 0.450 * 0.05,
        "critical yield thickness {hc:.4} m outside 0.450 ± 5%"
    );

    // Construct an inclined open-bottom plane with an initial 1.2 m Bingham slab
    // and let it drain until it freezes near h_c.
    let nx = 20;
    let nz = 6;
    let dx = 4.0;
    let tan_a = alpha.tan();
    let mut bed = vec![0.0; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            bed[iz * nx + ix] = (nx - 1 - ix) as f64 * dx * tan_a;
        }
    }
    let params = LavaParams::isothermal(rho, 120.0, tau_y);
    let mut flow = LavaFlow::new(nx, nz, &bed, dx, LavaKind::Custom(params))
        .expect("Bingham plane constructs")
        .with_boundary(Boundary::Open);
    let sheet = vec![1.2; nx * nz];
    flow.set_initial_sheet(&sheet, 1400.0)
        .expect("initial slab sets");

    // Drain long enough for the slab to thin asymptotically down to its Bingham yield limit.
    for _ in 0..800 {
        flow.step(Seconds(3.0));
    }

    let mid_h = flow.thickness_at((nx as f64 * 0.5) * dx, (nz as f64 * 0.5) * dx);
    assert!(
        (mid_h - 0.450).abs() <= 0.450 * 0.05,
        "draining Bingham slab stopped at {mid_h:.4} m, expected 0.450 m ± 5%"
    );
    assert!(
        flow.state().max_speed() < 1.0e-3,
        "slab should be effectively stationary at yield thickness, max speed = {}",
        flow.state().max_speed()
    );

    // A slab initialized strictly below h_c must have exactly zero motion.
    let mut sub_yield = LavaFlow::new(nx, nz, &bed, dx, LavaKind::Custom(params))
        .expect("sub-yield plane constructs")
        .with_boundary(Boundary::Open);
    let thin = vec![0.40; nx * nz];
    sub_yield
        .set_initial_sheet(&thin, 1400.0)
        .expect("thin slab");
    sub_yield.step(Seconds(10.0));
    assert_eq!(
        sub_yield.state().max_speed(),
        0.0,
        "sheet thinner than h_c must remain completely stationary"
    );
}

/// Finite-volume advection and vent injection strictly conserve total lava
/// volume in a closed basin (`|stored - vent_input| / vent_input <= 1e-9`).
#[test]
fn lava_volume_conserved() {
    let nx = 32;
    let nz = 32;
    let dx = 4.0;
    let mut bed = vec![0.0; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            let x = ix as f64;
            let z = iz as f64 - 16.0;
            bed[iz * nx + ix] = 18.0 - 0.45 * x + 0.02 * z * z;
        }
    }
    let mut flow = LavaFlow::new(nx, nz, &bed, dx, LavaKind::Basalt)
        .expect("closed basin constructs")
        .with_boundary(Boundary::Closed);
    flow.set_vent(4, 16, 15.0, 1440.0).expect("vent sets");

    for _ in 0..40 {
        flow.step(Seconds(3.0));
    }
    // Shut off vent and continue cooling & spreading.
    flow.clear_vents();
    for _ in 0..30 {
        flow.step(Seconds(4.0));
    }

    let st = flow.state();
    let expected = st.initial_volume_m3() + st.vent_input_volume_m3();
    let stored = st.stored_volume_m3();
    let rel_err = (stored - expected).abs() / expected;
    assert!(
        expected > 1000.0,
        "vent should have injected substantial volume, got {expected}"
    );
    assert!(
        rel_err <= 1.0e-9,
        "relative volume error {rel_err:.3e} exceeded 1e-9 (stored={stored}, expected={expected})"
    );
}

/// Doubling vent effusion rate on an identical cooling volcanic slope produces
/// strictly longer lava runout (runout ratio `> 1.0`).
#[test]
fn higher_effusion_runs_farther() {
    let nx = 48;
    let nz = 20;
    let dx = 5.0;
    let mut bed = vec![0.0; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            let dz = iz as f64 - 10.0;
            bed[iz * nx + ix] = 28.0 - 0.55 * ix as f64 + 0.03 * dz * dz;
        }
    }

    let run_case = |effusion: f64| -> f64 {
        let mut flow = LavaFlow::new(nx, nz, &bed, dx, LavaKind::Basalt)
            .expect("slope constructs")
            .with_boundary(Boundary::Closed);
        flow.set_vent(4, 10, effusion, 1440.0).expect("vent sets");
        for _ in 0..35 {
            flow.step(Seconds(5.0));
        }
        flow.state().runout_distance_m(4.5 * dx, 10.5 * dx, 0.05)
    };

    let runout_1x = run_case(8.0);
    let runout_2x = run_case(16.0);
    let ratio = runout_2x / runout_1x.max(1.0e-9);
    assert!(
        ratio > 1.0,
        "2x effusion runout ({runout_2x:.2} m) should exceed 1x ({runout_1x:.2} m), ratio={ratio:.3}"
    );
}

/// At the same effusion rate on identical slopes, runny basalt outruns viscous
/// high-yield-stress andesite.
#[test]
fn basalt_runs_farther_than_andesite() {
    let nx = 48;
    let nz = 20;
    let dx = 5.0;
    let mut bed = vec![0.0; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            let dz = iz as f64 - 10.0;
            bed[iz * nx + ix] = 28.0 - 0.55 * ix as f64 + 0.03 * dz * dz;
        }
    }

    let mut basalt = LavaFlow::new(nx, nz, &bed, dx, LavaKind::Basalt).expect("basalt flow");
    basalt
        .set_vent(4, 10, 14.0, LavaParams::basalt().eruption_temp)
        .expect("basalt vent");

    let mut andesite = LavaFlow::new(nx, nz, &bed, dx, LavaKind::Andesite).expect("andesite flow");
    andesite
        .set_vent(4, 10, 14.0, LavaParams::andesite().eruption_temp)
        .expect("andesite vent");

    for _ in 0..36 {
        basalt.step(Seconds(5.0));
        andesite.step(Seconds(5.0));
    }

    let r_basalt = basalt.state().runout_distance_m(4.5 * dx, 10.5 * dx, 0.05);
    let r_andesite = andesite
        .state()
        .runout_distance_m(4.5 * dx, 10.5 * dx, 0.05);
    assert!(
        r_basalt > r_andesite * 1.5,
        "basalt runout ({r_basalt:.2} m) should far exceed andesite ({r_andesite:.2} m)"
    );
    assert!(
        andesite.state().max_thickness() > basalt.state().max_thickness(),
        "viscous andesite should pile thicker ({:.2} m) than runny basalt ({:.2} m)",
        andesite.state().max_thickness(),
        basalt.state().max_thickness()
    );
}

/// Advisory real-time budget: one 60 Hz step on a 256×256 lava heightfield
/// completes within 4 ms at p99 when run serially.
#[test]
#[ignore = "realtime_budget"]
fn lava_256x256_step() {
    let nx = 256;
    let nz = 256;
    let dx = 5.0;
    let mut bed = vec![0.0; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            let dz = (iz as f64 - 128.0) * 0.02;
            bed[iz * nx + ix] = 0.08 * (nx - ix) as f64 + 0.4 * dz * dz;
        }
    }
    let mut flow = LavaFlow::new(nx, nz, &bed, dx, LavaKind::Basalt).expect("256x256 grid");
    flow.set_vent(32, 128, 18.0, 1440.0).expect("vent");
    // Warm up an active multi-cell flow plume before timing 60 Hz steps.
    for _ in 0..10 {
        flow.step(Seconds(1.0));
    }

    let mut samples_ms = Vec::with_capacity(25);
    for _ in 0..25 {
        let t0 = Instant::now();
        flow.step(Seconds::from_hz(60.0));
        samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let p99_idx = ((samples_ms.len() * 99) / 100).min(samples_ms.len() - 1);
    let p99_ms = samples_ms[p99_idx];
    assert!(
        p99_ms <= 4.0,
        "256x256 lava step p99 took {p99_ms:.3} ms (budget <= 4.0 ms)"
    );
}
