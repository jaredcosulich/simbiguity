//! Acceptance tests for `simbiguity-films`, pinned to the quantitative values
//! in `capabilities/*.toml` and the soap-films plan.

use std::time::Instant;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_films::{
    bubble_pressure, catenoid_area, catenoid_neck_radius as analytic_catenoid_neck_radius,
    critical_separation_ratio, film_colour_d65, film_reflectance_nm, first_order_peak_thickness,
    goldschmidt_ratio, gravity_similarity_thickness, newton_sequence, two_discs_area,
    von_neumann_rate, DrainageParams, DrainingFilm, Foam2d, Foam2dParams, SoapMesh,
    PLATEAU_BORDER_ANGLE_DEG, PLATEAU_FILM_ANGLE_DEG, SOAP_FILM_IOR,
};

/// Verifies first-order constructive interference peak thickness λ / (4 n) =
/// 103.38 nm (±0.01 nm) for λ = 550 nm and soap refractive index n = 1.33.
#[test]
fn first_order_peak_thickness_550nm() {
    let d = first_order_peak_thickness(550.0, SOAP_FILM_IOR);
    assert!(
        (d - 103.38).abs() <= 0.01,
        "expected 103.38 nm ± 0.01, got {d}"
    );
    let params = DrainageParams::vertical_gravity(0.04, d, 16);
    let film = DrainingFilm::new(params, 1).expect("valid drainage params");
    assert!(
        (film.cap_thickness_nm() - 103.38).abs() <= 0.01,
        "film cap thickness should match peak 103.38 nm, got {}",
        film.cap_thickness_nm()
    );
}

/// Verifies Airy peak reflectance of a free-standing soap film at normal
/// incidence: R_max = 4 r² / (1 + r²)² ≈ 0.07711 (±1e-5) for n = 1.33.
#[test]
fn peak_reflectance_free_film() {
    let d_peak = first_order_peak_thickness(550.0, SOAP_FILM_IOR);
    let r_peak = film_reflectance_nm(550.0, SOAP_FILM_IOR, d_peak, 1.0);
    let r = (SOAP_FILM_IOR - 1.0) / (SOAP_FILM_IOR + 1.0);
    let expected = 4.0 * r * r / ((1.0 + r * r) * (1.0 + r * r));
    assert!(
        (expected - 0.07711).abs() < 1e-4,
        "analytic check expected ≈ 0.07711, got {expected}"
    );
    assert!(
        (r_peak - 0.07711).abs() <= 1e-5,
        "expected 0.07711 ± 1e-5, got {r_peak}"
    );
    let film = DrainingFilm::new(DrainageParams::vertical_gravity(0.04, d_peak, 16), 2)
        .expect("valid drainage params");
    let peak_rgb = film.colour_at(0.0, 1.0);
    assert!(
        peak_rgb[1] > 0.05,
        "film at first-order peak should reflect strongly in green: {peak_rgb:?}"
    );
}

/// Verifies destructive π phase-flip interference makes a 10 nm black film
/// reflect almost zero light at λ = 550 nm (0.00191 ± 1e-5).
#[test]
fn black_film_reflects_almost_nothing() {
    let r_black = film_reflectance_nm(550.0, SOAP_FILM_IOR, 10.0, 1.0);
    assert!(
        (r_black - 0.00191).abs() <= 1e-5,
        "expected 0.00191 ± 1e-5, got {r_black}"
    );
    let mut params = DrainageParams::vertical_gravity(0.04, 10.0, 16);
    params.black_film_nm = 10.0;
    let film = DrainingFilm::new(params, 3).expect("valid black-film params");
    let black_rgb = film.colour_at(0.0, 1.0);
    assert!(
        film.time_to_black() == Some(0.0) && black_rgb[1] < 0.005,
        "10 nm film should be black with near-zero luminance: {black_rgb:?}"
    );
}

/// Verifies first-order Newton colour sequence order under CIE D65 as
/// thickness rises 0 → 350 nm: black → silver-white → yellow → red/magenta →
/// blue with zero order inversions.
#[test]
fn newton_colour_sequence_order() {
    let table = newton_sequence(350.0, 5.0);
    assert_eq!(table.len(), 71);

    let luminance = |rgb: [f64; 3]| 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
    let dominant_idx = |rgb: [f64; 3]| {
        if rgb[0] >= rgb[1] && rgb[0] >= rgb[2] {
            0
        } else if rgb[1] >= rgb[0] && rgb[1] >= rgb[2] {
            1
        } else {
            2
        }
    };

    // Sample representative thicknesses across the first-order sequence for
    // soap film (n = 1.33, optical path 2 n d):
    //   10 nm  (black: 2nd ≈ 27 nm << λ, π phase flip destroys reflection),
    //   105 nm (silver-white: 2nd ≈ 279 nm, peak visible luminance),
    //   155 nm (straw/gold yellow: 2nd ≈ 412 nm, blue suppressed),
    //   215 nm (red/magenta: 2nd ≈ 572 nm, green suppressed),
    //   275 nm (first-order blue: 2nd ≈ 732 nm, red suppressed & blue bright).
    let c_black = film_colour_d65(10.0, 1.0);
    let c_silver = film_colour_d65(105.0, 1.0);
    let c_yellow = film_colour_d65(155.0, 1.0);
    let c_magenta = film_colour_d65(215.0, 1.0);
    let c_blue = film_colour_d65(275.0, 1.0);

    let mut inversions = 0usize;
    // 1. Black is much darker than silver-white.
    if luminance(c_black) >= 0.05 * luminance(c_silver) {
        inversions += 1;
    }
    // 2. Silver-white is nearly achromatic (max/min channel ratio < 1.35).
    let s_max = c_silver[0].max(c_silver[1]).max(c_silver[2]);
    let s_min = c_silver[0].min(c_silver[1]).min(c_silver[2]);
    if !(s_min > 0.0 && s_max / s_min < 1.35) {
        inversions += 1;
    }
    // 3. Yellow suppresses blue relative to red & green.
    if !(c_yellow[0] > 1.3 * c_yellow[2] && c_yellow[1] > 1.3 * c_yellow[2]) {
        inversions += 1;
    }
    // 4. Red/magenta has green minimum (destructive in mid-spectrum).
    if !(c_magenta[0] > c_magenta[1] && c_magenta[2] > c_magenta[1]) {
        inversions += 1;
    }
    // 5. Blue has blue channel strictly dominant.
    if dominant_idx(c_blue) != 2 {
        inversions += 1;
    }

    // Verify monotonic stage ordering along the sampled table:
    // d_black < d_silver < d_yellow < d_magenta < d_blue.
    let d_black = table
        .iter()
        .find(|(_, rgb)| luminance(*rgb) < 0.005)
        .map(|(d, _)| *d);
    let d_silver = table
        .iter()
        .filter(|(d, _)| *d <= 150.0)
        .max_by(|(_, a), (_, b)| luminance(*a).total_cmp(&luminance(*b)))
        .map(|(d, _)| *d);
    let d_yellow = table
        .iter()
        .filter(|(d, _)| *d >= 120.0 && *d <= 195.0)
        .max_by(|(_, a), (_, b)| (a[0] + a[1] - 2.0 * a[2]).total_cmp(&(b[0] + b[1] - 2.0 * b[2])))
        .map(|(d, _)| *d);
    let d_magenta = table
        .iter()
        .filter(|(d, _)| *d >= 185.0 && *d <= 250.0)
        .max_by(|(_, a), (_, b)| (a[0] + a[2] - 2.0 * a[1]).total_cmp(&(b[0] + b[2] - 2.0 * b[1])))
        .map(|(d, _)| *d);
    let d_blue = table
        .iter()
        .filter(|(d, _)| *d >= 240.0 && *d <= 330.0)
        .max_by(|(_, a), (_, b)| (a[2] - a[0]).total_cmp(&(b[2] - b[0])))
        .map(|(d, _)| *d);

    let stages = [d_black, d_silver, d_yellow, d_magenta, d_blue];
    for w in stages.windows(2) {
        match (w[0], w[1]) {
            (Some(a), Some(b)) if a < b => {}
            _ => inversions += 1,
        }
    }

    assert_eq!(
        inversions, 0,
        "Newton colour sequence had {inversions} inversions; stages={stages:?}"
    );
    let sample_film = DrainingFilm::new(DrainageParams::vertical_gravity(0.04, 275.0, 16), 4)
        .expect("valid drainage params");
    assert_eq!(sample_film.colour_at(0.0, 1.0), c_blue);
}

/// Verifies bubble Laplace excess pressure Δp = 4 γ / r = 5.0 Pa (±1e-9) for
/// γ = 0.025 N/m and r = 2 cm.
#[test]
fn bubble_laplace_pressure() {
    let dp = bubble_pressure(0.025, 0.02).expect("valid bubble parameters");
    assert!((dp - 5.0).abs() <= 1e-9, "expected 5.0 Pa, got {dp}");
    let mut params = DrainageParams::studio_bubble(0.02);
    params.surface_tension_n_m = 0.025;
    let film = DrainingFilm::new(params, 5).expect("valid bubble params");
    assert!(
        (film.pressure_jump() - 5.0).abs() <= 1e-9,
        "expected DrainingFilm::pressure_jump = 5.0 Pa, got {}",
        film.pressure_jump()
    );
}

/// Verifies pure-gravity vertical film drainage matches the exact similarity
/// solution h(z, t) = √(4 μ z / (ρ g t)) within ±2% at μ = 1e-3 Pa·s, z = 1 cm,
/// t = 10 s (20.19 µm).
#[test]
fn gravity_drainage_similarity() {
    // Start thick (120 µm) so the rarefaction wave reaches z = 1 cm well before t = 10 s.
    let mut params = DrainageParams::vertical_gravity(0.04, 120_000.0, 200);
    params.black_film_nm = 5.0;
    let mut film = DrainingFilm::new(params, 7).expect("valid drainage params");
    for _ in 0..100 {
        film.step(Seconds(0.1));
    }

    let z = 0.01;
    let t = film.state().time_s;
    let expected = gravity_similarity_thickness(1.0e-3, 1000.0, 9.81, z, t);
    assert!(
        (expected * 1.0e6 - 20.193).abs() < 0.05,
        "expected analytic ≈ 20.19 µm, got {} µm",
        expected * 1.0e6
    );
    let simulated = film.thickness_at(z);
    let ratio = simulated / expected;
    assert!(
        (ratio - 1.0).abs() <= 0.02,
        "simulated/analytic = {ratio:.4} (sim={} µm, exact={} µm)",
        simulated * 1.0e6,
        expected * 1.0e6
    );
}

/// Verifies the thinnest cell settles at the 30 nm common-black-film floor
/// parameter (±1 nm) and never drops below it even under strong drainage and
/// evaporation.
#[test]
fn film_stops_at_black_floor() {
    let mut params = DrainageParams::studio_bubble(0.03);
    params.black_film_nm = 30.0;
    params.evaporation_nm_s = 25.0;
    params.rupture_hazard_per_s = 0.0;
    let mut film = DrainingFilm::new(params, 11).expect("valid params");
    for _ in 0..160 {
        film.step(Seconds(0.5));
    }
    let min_nm = film.min_thickness_nm();
    assert!(
        min_nm >= 30.0 - 1e-6 && (min_nm - 30.0).abs() <= 1.0,
        "expected thinnest cell at 30 nm ± 1 nm, got {min_nm} nm"
    );
    assert!(film.time_to_black().is_some());
}

/// Verifies a relaxed catenoid mesh between rings of radius R = 1 and
/// separation h = 1 converges to the stable analytic neck radius a = 0.84834
/// within ±0.5%.
#[test]
fn catenoid_neck_radius() {
    let analytic =
        analytic_catenoid_neck_radius(1.0, 1.0).expect("stable catenoid exists at h/R=1");
    assert!(
        (analytic - 0.848_338_8).abs() < 1e-5,
        "analytic neck radius expected 0.84834, got {analytic}"
    );

    let mut mesh = SoapMesh::catenoid_between_rings(1.0, 1.0, (64, 32)).expect("valid catenoid");
    mesh.relax(900);
    assert!(!mesh.pinched());
    let measured = mesh.neck_radius();
    let rel_err = (measured - 0.84834).abs() / 0.84834;
    assert!(
        rel_err <= 0.005,
        "catenoid neck radius {measured:.5} vs 0.84834 (rel err {:.4}%)",
        rel_err * 100.0
    );
}

/// Verifies the relaxed catenoid area for R = h = 1 matches 5.9918 (±0.5%) and
/// strictly beats the Goldschmidt two-discs area 2π ≈ 6.2832.
#[test]
fn catenoid_area_beats_two_discs() {
    let analytic = catenoid_area(1.0, 1.0).expect("analytic catenoid area");
    let discs = two_discs_area(1.0);
    assert!((analytic - 5.9918).abs() < 1e-3);
    assert!((discs - 2.0 * core::f64::consts::PI).abs() < 1e-9);
    assert!(goldschmidt_ratio() > 1.05 && goldschmidt_ratio() < 1.06);

    let mut mesh = SoapMesh::catenoid_between_rings(1.0, 1.0, (64, 32)).expect("valid catenoid");
    mesh.relax(900);
    let area = mesh.area();
    let rel_err = (area - 5.9918).abs() / 5.9918;
    assert!(
        rel_err <= 0.005,
        "catenoid area {area:.5} vs 5.9918 (rel err {:.4}%)",
        rel_err * 100.0
    );
    assert!(
        area < discs,
        "catenoid area {area} must beat two discs {discs}"
    );
}

/// Verifies the relaxed catenoid remains intact just below h/R = 1.3255 and
/// pinches off to two flat discs just above h/R = 1.3255 (within ±0.01).
#[test]
fn catenoid_critical_separation() {
    let crit = critical_separation_ratio();
    assert!(
        (crit - 1.3255).abs() <= 0.01,
        "analytic critical separation expected 1.3255 ± 0.01, got {crit}"
    );

    // Just below critical: stays a valid catenoid.
    let mut below = SoapMesh::catenoid_between_rings(1.0, 1.315, (48, 24)).expect("valid");
    below.relax(1200);
    assert!(
        !below.pinched(),
        "catenoid at h/R=1.315 should not pinch off (neck={})",
        below.neck_radius()
    );

    // Just above critical: collapses and switches to two flat discs.
    let mut above = SoapMesh::catenoid_between_rings(1.0, 1.335, (48, 24)).expect("valid");
    above.relax(1500);
    assert!(
        above.pinched(),
        "catenoid at h/R=1.335 must pinch off (neck={})",
        above.neck_radius()
    );
    assert!((above.area() - two_discs_area(1.0)).abs() / two_discs_area(1.0) < 0.02);
}

/// Verifies the six soap films spanning a regular tetrahedral wire frame relax
/// so every internal Plateau border meets at 120° (±1°).
#[test]
fn plateau_films_meet_at_120() {
    let mut frame = SoapMesh::tetrahedral_frame(1.0).expect("valid tetrahedral frame");
    frame.relax(800);
    let angles = frame.plateau_angles().expect("tetrahedral angles");
    assert!(!angles.film_dihedral_deg.is_empty());
    let mean = angles.mean_film_angle_deg();
    assert!(
        (mean - 120.0).abs() <= 1.0 && (mean - PLATEAU_FILM_ANGLE_DEG).abs() <= 1.0,
        "mean film dihedral {mean:.2}° vs 120.0°"
    );
    for &deg in &angles.film_dihedral_deg {
        assert!(
            (deg - 120.0).abs() <= 1.0,
            "border dihedral {deg:.2}° outside 120° ± 1°"
        );
    }
}

/// Verifies the four internal Plateau borders of the tetrahedral frame meet at
/// the central vertex at the Maraldi/tetrahedral angle arccos(−1/3) ≈ 109.47°
/// (±1°).
#[test]
fn plateau_borders_meet_at_tetrahedral_angle() {
    let mut frame = SoapMesh::tetrahedral_frame(1.0).expect("valid tetrahedral frame");
    frame.relax(800);
    let angles = frame.plateau_angles().expect("tetrahedral angles");
    assert_eq!(angles.border_junction_deg.len(), 6);
    let mean = angles.mean_border_angle_deg();
    assert!(
        (mean - 109.47).abs() <= 1.0 && (mean - PLATEAU_BORDER_ANGLE_DEG).abs() <= 1.0,
        "mean border angle {mean:.2}° vs 109.47°"
    );
    for &deg in &angles.border_junction_deg {
        assert!(
            (deg - 109.47).abs() <= 1.0,
            "central border angle {deg:.2}° outside 109.47° ± 1°"
        );
    }
}

/// Verifies per-cell area growth rate in a relaxed 2D circular-arc foam matches
/// von Neumann's law dA/dt = (π/3) κ (n − 6) within ±3% for every non-hexagonal
/// cell over a short topology-preserving window.
#[test]
fn von_neumann_rate_per_cell() {
    let params = Foam2dParams {
        kappa: 0.12,
        relax_iters: 40,
        ..Foam2dParams::default()
    };
    let mut foam = Foam2d::voronoi_with_params(36, 42, params).expect("valid foam");
    // Extra initial equilibration with κ = 0 so every vertex sits sharply at 120°.
    foam.apply(simbiguity_films::Foam2dInput::SetKappa(0.0));
    foam.step(Seconds(0.01));
    foam.apply(simbiguity_films::Foam2dInput::SetKappa(params.kappa));

    let before: Vec<(usize, usize, f64)> = foam
        .cells()
        .iter()
        .filter(|c| c.alive)
        .map(|c| (c.id, c.sides, c.area))
        .collect();
    let t1_before = foam.t1_count();
    let t2_before = foam.t2_count();

    let dt = 0.04;
    foam.step(Seconds(dt));

    assert_eq!(
        foam.t1_count(),
        t1_before,
        "short window should stay topology-preserving"
    );
    assert_eq!(
        foam.t2_count(),
        t2_before,
        "short window should stay topology-preserving"
    );

    let mut checked = 0usize;
    for (cid, sides, area0) in before {
        if sides == 6 {
            continue;
        }
        let cell = &foam.cells()[cid];
        assert!(cell.alive && cell.sides == sides);
        let measured_rate = (cell.area - area0) / dt;
        let expected_rate = von_neumann_rate(sides, params.kappa);
        let ratio = measured_rate / expected_rate;
        assert!(
            (ratio - 1.0).abs() <= 0.03,
            "cell {cid} (n={sides}): measured/von_neumann = {ratio:.4} (meas={measured_rate:.5}, exp={expected_rate:.5})"
        );
        checked += 1;
    }
    assert!(
        checked >= 12,
        "expected at least 12 non-hexagonal cells, checked {checked}"
    );
}

/// Verifies 6-sided cells hold their area under gas diffusion (relative area
/// change per unit κt <= 1e-3).
#[test]
fn hexagons_hold_area() {
    let params = Foam2dParams {
        kappa: 0.12,
        relax_iters: 80,
        ..Foam2dParams::default()
    };
    let mut foam = Foam2d::voronoi_with_params(36, 42, params).expect("valid foam");
    foam.apply(simbiguity_films::Foam2dInput::SetKappa(0.0));
    for _ in 0..4 {
        foam.step(Seconds(0.01));
    }
    foam.apply(simbiguity_films::Foam2dInput::SetKappa(params.kappa));

    let hex_before: Vec<(usize, f64)> = foam
        .cells()
        .iter()
        .filter(|c| c.alive && c.sides == 6)
        .map(|c| (c.id, c.area))
        .collect();
    assert!(
        !hex_before.is_empty(),
        "expected hexagonal cells in Voronoi foam"
    );

    let dt = 0.04;
    foam.step(Seconds(dt));

    let kappa_t = params.kappa * dt;
    for (cid, area0) in hex_before {
        let cell = &foam.cells()[cid];
        if cell.alive && cell.sides == 6 {
            let rel_rate = (cell.area - area0).abs() / (area0 * kappa_t);
            assert!(
                rel_rate <= 1e-3,
                "hexagon {cid} drifted by rel_rate={rel_rate:.6} > 1e-3"
            );
        }
    }
}

/// Verifies mean bubble area ⟨A⟩(t) grows linearly in the scaling regime of a
/// coarsening 2D foam (linear fit R² >= 0.98).
#[test]
fn foam_mean_area_grows_linearly() {
    let params = Foam2dParams {
        kappa: 0.25,
        relax_iters: 14,
        ..Foam2dParams::default()
    };
    let n0 = 144usize;
    let mut foam = Foam2d::voronoi_with_params(n0, 101, params).expect("valid 144-cell foam");

    // Advance past the initial stratified-Voronoi transient into the
    // self-similar scaling regime (once ~35% of initial cells have vanished
    // via T2) and fit ⟨A⟩(t) while cell count stays above the finite-size floor.
    let mut samples: Vec<(f64, f64)> = Vec::new();
    for _ in 0..60 {
        foam.step(Seconds(0.4));
        let alive = foam.alive_cell_count();
        if (30..=94).contains(&alive) {
            samples.push((foam.state().time_s, foam.mean_area()));
        }
    }
    assert!(
        samples.len() >= 12,
        "expected >= 12 scaling-regime samples, got {}",
        samples.len()
    );
    assert!(foam.t1_count() > 0 && foam.t2_count() > 0);

    let n = samples.len() as f64;
    let mean_t = samples.iter().map(|(t, _)| *t).sum::<f64>() / n;
    let mean_a = samples.iter().map(|(_, a)| *a).sum::<f64>() / n;
    let mut s_tt = 0.0;
    let mut s_ta = 0.0;
    let mut s_aa = 0.0;
    for &(t, a) in &samples {
        let dt = t - mean_t;
        let da = a - mean_a;
        s_tt += dt * dt;
        s_ta += dt * da;
        s_aa += da * da;
    }
    let slope = s_ta / s_tt;
    let r2 = (s_ta * s_ta) / (s_tt * s_aa);
    assert!(slope > 0.0, "mean area must grow with time, slope={slope}");
    assert!(
        r2 >= 0.98,
        "linear fit R² = {r2:.4} < 0.98 over {} samples (alive={}, first={:?}, last={:?})",
        samples.len(),
        foam.alive_cell_count(),
        samples.first(),
        samples.last()
    );
}

/// Verifies bit-exact Snapshot::snapshot + Snapshot::restore replay across
/// DrainingFilm, SoapMesh, and Foam2d (0 bit differences).
#[test]
fn films_snapshot_bit_exact() {
    // 1. DrainingFilm
    let mut film = DrainingFilm::new(DrainageParams::studio_bubble(0.03), 99).expect("film");
    for _ in 0..8 {
        film.step(Seconds(0.5));
    }
    let film_snap = film.snapshot();
    for _ in 0..12 {
        film.step(Seconds(0.5));
    }
    let fp_film_a = film.fingerprint();
    let state_film_a = film.state().clone();

    film.restore(&film_snap);
    for _ in 0..12 {
        film.step(Seconds(0.5));
    }
    assert_eq!(film.fingerprint(), fp_film_a);
    assert_eq!(film.state(), &state_film_a);

    // 2. SoapMesh
    let mut mesh = SoapMesh::catenoid_between_rings(1.0, 1.0, (32, 16)).expect("mesh");
    mesh.step(Seconds(0.25));
    let mesh_snap = mesh.snapshot();
    for _ in 0..5 {
        mesh.step(Seconds(0.25));
    }
    let fp_mesh_a = mesh.fingerprint();
    let state_mesh_a = mesh.state().clone();

    mesh.restore(&mesh_snap);
    for _ in 0..5 {
        mesh.step(Seconds(0.25));
    }
    assert_eq!(mesh.fingerprint(), fp_mesh_a);
    assert_eq!(mesh.state(), &state_mesh_a);

    // 3. Foam2d
    let mut foam = Foam2d::voronoi(25, 77).expect("foam");
    foam.step(Seconds(0.2));
    let foam_snap = foam.snapshot();
    for _ in 0..4 {
        foam.step(Seconds(0.2));
    }
    let fp_foam_a = foam.fingerprint();
    let state_foam_a = foam.state().clone();

    foam.restore(&foam_snap);
    for _ in 0..4 {
        foam.step(Seconds(0.2));
    }
    assert_eq!(foam.fingerprint(), fp_foam_a);
    assert_eq!(foam.state(), &state_foam_a);
}

/// Real-time budget check: one relaxation step of a 64 × 32 SoapMesh catenoid
/// completes within the 2.0 ms target budget.
#[test]
#[ignore = "realtime_budget"]
fn soap_mesh_catenoid_relax_step() {
    let mut mesh = SoapMesh::catenoid_between_rings(1.0, 1.0, (64, 32)).expect("valid catenoid");
    // Warm up caches.
    mesh.relax(20);

    let iters = 200usize;
    let start = Instant::now();
    mesh.relax(iters);
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    let per_step_ms = elapsed_ms / iters as f64;
    assert!(
        per_step_ms <= 2.0,
        "64x32 SoapMesh catenoid relax step took {per_step_ms:.3} ms > 2.0 ms budget"
    );
}
