//! Acceptance tests for `simbiguity-avalanche` pinning analytical Voellmy-Salm
//! terminal velocity, Coulomb stick-stop arrest on gentle runout slopes, exact
//! flux-form mass conservation without entrainment, basal snowpack entrainment
//! mass growth, bit-exact snapshot/replay determinism, and 128x128 real-time
//! step timing budget.

use std::time::Instant;

use simbiguity_avalanche::{
    slab_factor_of_safety, voellmy_terminal_velocity, will_arrest, AvalancheField, AvalancheInput,
    Boundary, VoellmyParams, DEG_TO_RAD,
};
use simbiguity_core::{Seconds, Simulation, Snapshot};

fn uniform_chute_bed(width: usize, height: usize, dx: f64, slope_deg: f64) -> Vec<f64> {
    let slope_tan = (slope_deg * DEG_TO_RAD).tan();
    let mut bed = Vec::with_capacity(width * height);
    for _iz in 0..height {
        for ix in 0..width {
            let x = (ix as f64 + 0.5) * dx;
            bed.push(1000.0 - slope_tan * x);
        }
    }
    bed
}

fn alpine_runout_bed(width: usize, height: usize, dx: f64) -> Vec<f64> {
    let half_z = 0.5 * (height as f64) * dx;
    let mut bed = Vec::with_capacity(width * height);
    for iz in 0..height {
        let wz = (iz as f64 + 0.5) * dx;
        let dz = (wz - half_z) / half_z;
        for ix in 0..width {
            let wx = (ix as f64 + 0.5) * dx;
            let steep = if wx < 140.0 {
                (140.0 - wx) * 0.72 + 45.0
            } else {
                45.0 * (-(wx - 140.0) / 70.0).exp()
            };
            let fan = ((width as f64 * dx) - wx) * 0.04;
            let walls = 28.0 * dz * dz;
            bed.push(2500.0 + steep + fan + walls);
        }
    }
    bed
}

/// Steady uniform chute flow converges to the analytical Voellmy-Salm terminal
/// velocity `sqrt(xi * h * (sin(theta) - mu * cos(theta)))` within `±2%`.
#[test]
fn voellmy_terminal_velocity_matches_analytic() {
    let width = 16;
    let height = 4;
    let dx = 5.0;
    let slope_deg = 30.0;
    let slope_rad = slope_deg * DEG_TO_RAD;
    let h0 = 2.0;

    let mut params = VoellmyParams::dry_snow();
    params.mu = 0.20;
    params.xi = 1000.0;
    params.entrainment_rate = 0.0;
    params.powder_entrainment = 0.0;

    let bed = uniform_chute_bed(width, height, dx, slope_deg);
    let mut field = AvalancheField::new(width, height, &bed, dx, params, 1).expect("valid field");
    field.set_boundary(Boundary::PeriodicX);
    field
        .set_depth(&vec![h0; width * height])
        .expect("valid depth");

    for _ in 0..700 {
        field.step(Seconds(0.05));
    }

    let expected = voellmy_terminal_velocity(params.mu, params.xi, h0, slope_rad);
    let actual = field.mean_active_speed();
    let rel_err = (actual - expected).abs() / expected;
    assert!(
        rel_err <= 0.02,
        "steady Voellmy speed {actual:.4} m/s differed from analytic {expected:.4} m/s by {:.3}% (> 2%)",
        rel_err * 100.0
    );
}

/// Coulomb stick-stop friction arrests flow completely (`<= 1e-3 m/s`) once the
/// slope satisfies `tan(theta) < mu`, with zero artificial creep.
#[test]
fn avalanche_stops_on_gentle_runout_slope() {
    let width = 16;
    let height = 4;
    let dx = 5.0;
    let slope_deg = 10.0;
    let slope_rad = slope_deg * DEG_TO_RAD;

    let mut params = VoellmyParams::wet_snow();
    params.mu = 0.30;
    params.xi = 800.0;
    params.entrainment_rate = 0.0;
    assert!(will_arrest(params.mu, slope_rad));

    let bed = uniform_chute_bed(width, height, dx, slope_deg);
    let mut field = AvalancheField::new(width, height, &bed, dx, params, 2).expect("valid field");
    field.set_boundary(Boundary::PeriodicX);
    field
        .set_depth(&vec![1.5; width * height])
        .expect("valid depth");
    field
        .set_uniform_velocity(18.0, 0.0)
        .expect("valid velocity");

    for _ in 0..300 {
        field.step(Seconds(0.05));
    }

    let peak = field.state().peak_speed_mps;
    assert!(
        peak <= 1.0e-3,
        "expected gentle-slope runout flow to arrest <= 1e-3 m/s, got {peak:.6} m/s"
    );
    assert!(field.state().is_arrested);
}

/// Without basal entrainment, total mobile snow volume is conserved within
/// `±1e-5` ratio from initial slab release through full runout arrest.
#[test]
fn avalanche_conserves_mass_without_entrainment() {
    let width = 32;
    let height = 20;
    let dx = 10.0;
    // Crisp 38° launch chute meeting a flat 2° valley runout floor at x = 60 m
    // so the entire released slab shoots off the ramp and arrests cleanly on the fan.
    let mut bed = Vec::with_capacity(width * height);
    for _iz in 0..height {
        for ix in 0..width {
            let wx = (ix as f64 + 0.5) * dx;
            let ramp = if wx < 60.0 { (60.0 - wx) * 0.78 } else { 0.0 };
            let fan = ((width as f64 * dx) - wx) * 0.03;
            bed.push(2500.0 + ramp + fan);
        }
    }

    let mut params = VoellmyParams::wet_snow();
    params.mu = 0.42;
    params.xi = 950.0;
    params.entrainment_rate = 0.0;

    let mut field = AvalancheField::new(width, height, &bed, dx, params, 3).expect("valid field");
    field.set_boundary(Boundary::Closed);
    field.apply(AvalancheInput::ReleaseSlab {
        center_x: 45.0,
        center_z: 100.0,
        radius_x: 16.0,
        radius_z: 28.0,
        depth_m: 2.4,
    });

    let v0 = field.state().total_volume_m3;
    assert!(
        v0 > 100.0,
        "expected substantial initial slab volume, got {v0}"
    );

    for _ in 0..600 {
        field.step(Seconds(0.1));
    }

    let v_end = field.state().total_volume_m3;
    let ratio = v_end / v0;
    assert!(
        (ratio - 1.0).abs() <= 1.0e-5,
        "mass ratio {ratio:.9} drifted outside 1.0 ± 1e-5 (v0={v0:.3}, v_end={v_end:.3})"
    );
    assert!(
        field.state().front_x_m > 80.0,
        "expected slab to travel downslope before arresting, front_x={:.1} m",
        field.state().front_x_m
    );
    assert!(
        field.state().is_arrested,
        "expected closed runout lobe to arrest cleanly, peak_speed={:.4} m/s",
        field.state().peak_speed_mps
    );
}

/// Enabling basal snowpack entrainment erodes snowpack along the track and
/// strictly grows total mobile avalanche mass plus powder-cloud density.
#[test]
fn avalanche_entrainment_grows_mass_and_powder_cloud() {
    let width = 32;
    let height = 24;
    let dx = 10.0;
    let bed = alpine_runout_bed(width, height, dx);

    let params = VoellmyParams::dry_snow();
    let mut field = AvalancheField::new(width, height, &bed, dx, params, 4).expect("valid field");
    field.set_boundary(Boundary::Closed);
    field
        .set_snowpack(&vec![1.5; width * height])
        .expect("valid snowpack");
    field.apply(AvalancheInput::ReleaseSlab {
        center_x: 65.0,
        center_z: 120.0,
        radius_x: 28.0,
        radius_z: 36.0,
        depth_m: 2.6,
    });

    let v0 = field.state().total_volume_m3;
    let total_snow_0: f64 = field.state().snowpack.iter().sum::<f64>() * dx * dx;

    for _ in 0..80 {
        field.step(Seconds(0.15));
    }

    let v1 = field.state().total_volume_m3;
    let total_snow_1: f64 = field.state().snowpack.iter().sum::<f64>() * dx * dx;
    let entrained = field.state().entrained_volume_m3;

    assert!(
        v1 > v0 * 1.05,
        "expected entrainment to grow mobile volume > 5%: v0={v0:.1}, v1={v1:.1}"
    );
    assert!(
        entrained > 50.0,
        "expected positive entrained volume, got {entrained:.2}"
    );
    // Total snow (mobile + basal snowpack) is conserved on closed boundaries.
    let combined_ratio = (v1 + total_snow_1) / (v0 + total_snow_0);
    assert!(
        (combined_ratio - 1.0).abs() <= 1.0e-5,
        "mobile + snowpack combined mass ratio {combined_ratio:.9} drifted from 1.0"
    );

    let peak_powder = field
        .state()
        .powder_density
        .iter()
        .copied()
        .fold(0.0_f64, f64::max);
    assert!(
        peak_powder > 0.05,
        "expected supercritical dry-snow front to suspend powder cloud, peak_rho={peak_powder:.4}"
    );
}

/// Identical seeds and `snapshot()` / `restore()` replays produce bit-exact
/// identical 64-bit state fingerprints (difference = 0).
#[test]
fn avalanche_deterministic() {
    let width = 24;
    let height = 20;
    let dx = 12.0;
    let bed = alpine_runout_bed(width, height, dx);
    let params = VoellmyParams::dry_snow();

    let mut sim_a =
        AvalancheField::new(width, height, &bed, dx, params, 0xA7A1_0042).expect("sim A");
    let mut sim_b =
        AvalancheField::new(width, height, &bed, dx, params, 0xA7A1_0042).expect("sim B");
    let snow = vec![1.2; width * height];
    sim_a.set_snowpack(&snow).expect("snow A");
    sim_b.set_snowpack(&snow).expect("snow B");

    let slab = AvalancheInput::ReleaseSlab {
        center_x: 60.0,
        center_z: 120.0,
        radius_x: 26.0,
        radius_z: 32.0,
        depth_m: 2.5,
    };
    sim_a.apply(slab);
    sim_b.apply(slab);
    assert_eq!(sim_a.fingerprint(), sim_b.fingerprint());

    for _ in 0..25 {
        sim_a.step(Seconds(0.12));
        sim_b.step(Seconds(0.12));
    }
    assert_eq!(sim_a.fingerprint(), sim_b.fingerprint());

    let snap = sim_a.snapshot();
    let berm = AvalancheInput::AddBerm {
        apex_x: 165.0,
        apex_z: 120.0,
        height_m: 20.0,
        arm_length_m: 55.0,
        half_angle_rad: 0.55,
        width_m: 10.0,
    };
    let crown = AvalancheInput::TriggerCrown {
        x: 75.0,
        z: 105.0,
        radius_m: 22.0,
    };
    sim_a.apply(berm);
    sim_a.apply(crown);
    for _ in 0..20 {
        sim_a.step(Seconds(0.12));
    }
    let after_a = sim_a.fingerprint();
    assert_ne!(after_a, sim_b.fingerprint());

    sim_a.restore(&snap);
    assert_eq!(sim_a.fingerprint(), sim_b.fingerprint());
    sim_a.apply(berm);
    sim_a.apply(crown);
    for _ in 0..20 {
        sim_a.step(Seconds(0.12));
    }
    assert_eq!(sim_a.fingerprint(), after_a);

    // Slab factor of safety sanity check on 38° dry snowpack.
    let fs = slab_factor_of_safety(650.0, 280.0, 2.6, 38.0 * DEG_TO_RAD, 26.0);
    assert!(
        fs < 1.0,
        "expected steep 2.6 m dry slab to have Fs < 1.0, got {fs:.3}"
    );
}

/// Advisory real-time budget: stepping a `128 × 128` alpine avalanche grid
/// with active dense core + powder cloud takes `<= 3.0 ms` per step in release.
#[test]
#[ignore = "realtime_budget"]
fn avalanche_128x128_step() {
    let width = 128;
    let height = 128;
    let dx = 4.0;
    let bed = alpine_runout_bed(width, height, dx);
    let params = VoellmyParams::dry_snow();
    let mut field = AvalancheField::new(width, height, &bed, dx, params, 0x1280_A7A1)
        .expect("valid 128x128 field");
    field.set_boundary(Boundary::Closed);
    field
        .set_snowpack(&vec![1.4; width * height])
        .expect("valid snowpack");
    field.apply(AvalancheInput::ReleaseSlab {
        center_x: 92.0,
        center_z: 256.0,
        radius_x: 38.0,
        radius_z: 56.0,
        depth_m: 2.6,
    });

    // Warm up caches and develop active flow + powder cloud.
    for _ in 0..20 {
        field.step(Seconds(1.0 / 60.0));
    }

    let mut samples_ms = Vec::with_capacity(60);
    for _ in 0..60 {
        let t0 = Instant::now();
        field.step(Seconds(1.0 / 60.0));
        samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let median_ms = samples_ms[samples_ms.len() / 2];
    assert!(
        median_ms <= 3.0,
        "128x128 avalanche step median took {median_ms:.3} ms (budget <= 3.0 ms)"
    );
}
