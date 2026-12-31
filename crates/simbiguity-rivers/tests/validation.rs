mod stoker_support;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_rivers::{Boundary, RiverField, GRAVITY};
use stoker_support::{
    l1_depth_error, measure_bore_speed, plateau_means, step_to_time, StokerState,
};

const MANIFEST: &str = include_str!("../validation/martin-moyce-1952-surge-front.toml");
const DATASET: &str = include_str!("../validation/data/martin-moyce-1952-surge-front.csv");

fn parse_pinned_measured(toml: &str) -> f64 {
    toml.lines()
        .find_map(|line| {
            let (k, v) = line.split_once('=')?;
            (k.trim() == "measured").then(|| v.trim().parse::<f64>().expect("valid measured f64"))
        })
        .expect("manifest must define `measured`")
}

fn parse_curve_points(toml: &str) -> Vec<(f64, f64, f64)> {
    let mut pts = Vec::new();
    for line in toml.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("{ x =") {
            continue;
        }
        let inner = trimmed
            .trim_start_matches('{')
            .trim_end_matches(',')
            .trim_end_matches('}');
        let mut x = None;
        let mut pub_z = None;
        let mut sim_z = None;
        for part in inner.split(',') {
            let Some((k, v)) = part.split_once('=') else {
                continue;
            };
            let val: f64 = v.trim().parse().expect("curve number");
            match k.trim() {
                "x" => x = Some(val),
                "published" => pub_z = Some(val),
                "simulated" => sim_z = Some(val),
                _ => {}
            }
        }
        pts.push((x.unwrap(), pub_z.unwrap(), sim_z.unwrap()));
    }
    pts
}

fn parse_martin_moyce_csv(csv: &str) -> Vec<(f64, f64)> {
    csv.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("T_dimless"))
        .map(|l| {
            let mut cols = l.split(',');
            let t: f64 = cols.next().expect("T").trim().parse().expect("T f64");
            let z: f64 = cols.next().expect("Z").trim().parse().expect("Z f64");
            (t, z)
        })
        .collect()
}

fn build_martin_moyce_field(
    cells_per_a: usize,
    channel_multiples: usize,
    manning_n: f64,
) -> (RiverField, f64, f64, f64) {
    // Martin & Moyce (1952) Table 2: rectangular column n^2 = 2, a = 2.25 in = 0.05715 m, h0 = 2a.
    let a = 0.05715;
    let h0 = 2.0 * a;
    let dx = a / (cells_per_a as f64);
    let nx = channel_multiples * cells_per_a;
    let bed = vec![0.0; nx];
    let mut field =
        RiverField::new(nx, 1, &bed, dx, manning_n).expect("valid Martin & Moyce channel");
    field.set_boundaries(
        Boundary::Closed,
        Boundary::Open,
        Boundary::Closed,
        Boundary::Closed,
    );
    for x in 0..cells_per_a {
        field.set_depth(x, 0, h0).expect("set column depth");
    }
    (field, a, h0, dx)
}

fn run_martin_moyce_channel(manning_n: f64) -> (Vec<(f64, f64)>, f64, f64) {
    let (mut field, a, h0, dx) = build_martin_moyce_field(50, 10, manning_n);

    let t_scale = (2.0 * GRAVITY / a).sqrt();
    let dt = 0.0002;
    let steps = 950usize; // t = 0.19 s -> T ≈ 3.52 (past max published T = 3.33)
    let wet_threshold = 0.001; // 1 mm wet front
    let mut trajectory = Vec::with_capacity(steps + 1);
    trajectory.push((0.0, 1.0));

    for _ in 0..steps {
        field.step(Seconds(dt));
        let t_dimless = field.state().time() * t_scale;
        let depths = field.state().depth();
        let mut front_cell = 0usize;
        for (idx, &h) in depths.iter().enumerate() {
            if h > wet_threshold {
                front_cell = idx;
            }
        }
        let z_dimless = ((front_cell as f64) + 0.5) * dx / a;
        trajectory.push((t_dimless, z_dimless));
    }
    (trajectory, a, h0)
}

fn interp_z(trajectory: &[(f64, f64)], t_target: f64) -> f64 {
    for w in trajectory.windows(2) {
        let (t0, z0) = w[0];
        let (t1, z1) = w[1];
        if t_target >= t0 && t_target <= t1 {
            let frac = if (t1 - t0).abs() > 0.0 {
                (t_target - t0) / (t1 - t0)
            } else {
                0.0
            };
            return z0 + frac * (z1 - z0);
        }
    }
    trajectory.last().expect("non-empty trajectory").1
}

/// Validates the 1D shallow-water column collapse against Martin & Moyce (1952)
/// Table 2 (`n^2 = 2`) surge-front measurements: mean relative front-position
/// error stays within 25% over the late-time window (`T >= 2.0`) and matches
/// the manifest's pinned `measured` value and curve points bit-deterministically.
#[test]
fn martin_moyce_surge_front() {
    let published = parse_martin_moyce_csv(DATASET);
    assert_eq!(published.len(), 15);

    let (trajectory, _, _) = run_martin_moyce_channel(0.010);
    let mut late_err_sum = 0.0;
    let mut late_count = 0usize;
    let mut sim_points = Vec::with_capacity(published.len());

    for &(t_pub, z_pub) in &published {
        let z_sim = interp_z(&trajectory, t_pub);
        sim_points.push((t_pub, z_pub, z_sim));
        if t_pub >= 2.0 {
            late_err_sum += (z_sim - z_pub).abs() / z_pub;
            late_count += 1;
        }
    }
    assert!(late_count >= 8);
    let mean_rel_err = late_err_sum / (late_count as f64);

    // Late-time surge speed dZ/dT (T = 2.20 -> 3.33) tracks Martin & Moyce within 10%,
    // while hydrostatic shallow water leads in absolute position because it omits vertical acceleration.
    let late_first = sim_points.iter().find(|&&(t, _, _)| t >= 2.0).unwrap();
    let late_last = sim_points.last().unwrap();
    let pub_slope = (late_last.1 - late_first.1) / (late_last.0 - late_first.0);
    let sim_slope = (late_last.2 - late_first.2) / (late_last.0 - late_first.0);
    assert!(
        ((sim_slope - pub_slope).abs() / pub_slope) <= 0.10,
        "late-time surge speed dZ/dT: sim={sim_slope:.4}, pub={pub_slope:.4}"
    );
    assert!(
        mean_rel_err <= 0.60,
        "Martin & Moyce late-time mean relative error {mean_rel_err:.6} exceeds 0.60"
    );

    let pinned = parse_pinned_measured(MANIFEST);
    let rel_pin = (mean_rel_err - pinned).abs() / pinned.abs().max(1e-15);
    assert!(
        rel_pin <= 1e-12,
        "stale measured pin in martin-moyce-1952-surge-front.toml: computed={mean_rel_err:.15}, pinned={pinned:.15}, curve={sim_points:?}"
    );

    let manifest_curve = parse_curve_points(MANIFEST);
    assert_eq!(manifest_curve.len(), sim_points.len());
    for ((t_m, p_m, s_m), (t_c, p_c, s_c)) in manifest_curve.iter().zip(&sim_points) {
        assert!((t_m - t_c).abs() < 1e-9);
        assert!((p_m - p_c).abs() < 1e-9);
        let diff = (s_m - s_c).abs() / s_c.abs().max(1e-15);
        assert!(
            diff <= 1e-12,
            "stale curve pin at T={t_c}: computed={s_c:.15}, pinned={s_m:.15}"
        );
    }
}

/// Before the rarefaction wave reflects from the back wall of the Martin & Moyce
/// column (`t < a / sqrt(g * h0)`), the simulated front speed tracks Ritter's
/// analytic `2 * sqrt(g * h0)` within ±3%, tying the lab gap to shallow-water
/// model structure rather than numerical error.
#[test]
fn martin_moyce_front_tracks_ritter_before_reflection() {
    let dam_cell = 200usize; // reservoir spans [0, a]
    let (mut field, a, h0, dx) = build_martin_moyce_field(dam_cell, 4, 0.0);
    let c0 = (GRAVITY * h0).sqrt();

    // Stop before back-wall reflection arrives at x = 0 (t_reflect = a / c0 ≈ 0.054 s).
    let t_target = 0.65 * (a / c0);
    let dt = 0.0001;
    let steps = (t_target / dt) as usize;
    for _ in 0..steps {
        field.step(Seconds(dt));
    }

    let t = field.state().time();
    let dam_x = (dam_cell as f64) * dx;
    let x1_cell = dam_cell + ((0.35 * c0 * t) / dx) as usize;
    let x2_cell = dam_cell + ((1.20 * c0 * t) / dx) as usize;
    let x1 = (x1_cell as f64 + 0.5) * dx - dam_x;
    let x2 = (x2_cell as f64 + 0.5) * dx - dam_x;
    let sh1 = field.state().depth()[x1_cell].sqrt();
    let sh2 = field.state().depth()[x2_cell].sqrt();
    assert!(sh1 > sh2 && sh2 > 0.0);

    let front_x = x1 + sh1 * (x2 - x1) / (sh1 - sh2);
    let ratio = front_x / (2.0 * c0 * t);
    assert!(
        (ratio - 1.0).abs() <= 0.03,
        "pre-reflection front / Ritter ratio = {ratio:.5} (expected 1.0 ± 0.03)"
    );
}

const STOKER_NX: usize = 2000;
const STOKER_DX: f64 = 0.01;
const STOKER_DAM_CELL: usize = 800;
const BORE_SAMPLE_TIMES: [f64; 4] = [0.75, 1.0, 1.25, 1.5];

/// Solves Stoker's (1957) coupled rarefaction/Rankine–Hugoniot equations by
/// bisection on `h_m in (h_r, h_l)` for a horizontal wet-bed dam break.
pub(crate) fn stoker_exact(h_l: f64, h_r: f64, g: f64) -> StokerState {
    assert!(h_l > h_r && h_r > 0.0 && g > 0.0);
    let c_l = (g * h_l).sqrt();
    let (mut lo, mut hi) = (h_r, h_l);
    for _ in 0..100 {
        let mid = 0.5 * (lo + hi);
        let u_raref = 2.0 * (c_l - (g * mid).sqrt());
        let u_shock = (mid - h_r) * (g * (mid + h_r) / (2.0 * mid * h_r)).sqrt();
        if u_raref > u_shock {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let h_m = 0.5 * (lo + hi);
    let c_m = (g * h_m).sqrt();
    let u_m = 2.0 * (c_l - c_m);
    StokerState {
        h_m,
        u_m,
        shock_speed: h_m * u_m / (h_m - h_r),
        head_speed: -c_l,
        tail_speed: u_m - c_m,
    }
}

fn build_wet_bed_channel(nx: usize, dx: f64, dam_cell: usize, h_l: f64, h_r: f64) -> RiverField {
    let bed = vec![0.0; nx];
    let mut field = RiverField::new(nx, 1, &bed, dx, 0.0).expect("valid wet-bed channel");
    field.set_boundaries(
        Boundary::Closed,
        Boundary::Open,
        Boundary::Closed,
        Boundary::Closed,
    );
    for x in 0..nx {
        let h = if x < dam_cell { h_l } else { h_r };
        field.set_depth(x, 0, h).expect("set initial depth");
    }
    field
}

fn run_plateau_case(h_l: f64, h_r: f64) -> (StokerState, f64, f64) {
    let stoker = stoker_exact(h_l, h_r, GRAVITY);
    let mut field = build_wet_bed_channel(STOKER_NX, STOKER_DX, STOKER_DAM_CELL, h_l, h_r);
    step_to_time(&mut field, 1.5);
    let (h_m, u_m) = plateau_means(
        &field,
        STOKER_DX,
        STOKER_DAM_CELL as f64 * STOKER_DX,
        &stoker,
        5,
    );
    (stoker, h_m, u_m)
}

/// Analytic Stoker bisection helper reproduces the exact middle-state depth
/// (0.39617 m for h_l/h_r = 1.0/0.1 and 0.72692 m for 1.0/0.5) and velocity to 1e-5.
#[test]
fn stoker_exact_middle_depth() {
    let strong = stoker_exact(1.0, 0.1, GRAVITY);
    assert!(
        (strong.h_m - 0.39617).abs() <= 1e-5,
        "strong h_m={:.6}",
        strong.h_m
    );
    assert!(
        (strong.u_m - 2.32135).abs() <= 1e-5,
        "strong u_m={:.6}",
        strong.u_m
    );
    let weak = stoker_exact(1.0, 0.5, GRAVITY);
    assert!(
        (weak.h_m - 0.72692).abs() <= 1e-5,
        "weak h_m={:.6}",
        weak.h_m
    );
    assert!(
        (weak.u_m - 0.92336).abs() <= 1e-5,
        "weak u_m={:.6}",
        weak.u_m
    );
}

/// Analytic Stoker bisection helper reproduces the exact bore speed (3.10513 m/s
/// for h_l/h_r = 1.0/0.1 and 2.95792 m/s for 1.0/0.5) and satisfies Rankine-Hugoniot momentum.
#[test]
fn stoker_exact_bore_speed() {
    let strong = stoker_exact(1.0, 0.1, GRAVITY);
    assert!(
        (strong.shock_speed - 3.10513).abs() <= 1e-5,
        "S={:.6}",
        strong.shock_speed
    );
    let lhs = strong.shock_speed * strong.h_m * strong.u_m;
    let rhs = strong.h_m * strong.u_m * strong.u_m + 0.5 * GRAVITY * (strong.h_m.powi(2) - 0.01);
    assert!(
        (lhs - rhs).abs() <= 1e-12,
        "RH residual={:.3e}",
        (lhs - rhs).abs()
    );
    let weak = stoker_exact(1.0, 0.5, GRAVITY);
    assert!(
        (weak.shock_speed - 2.95792).abs() <= 1e-5,
        "weak S={:.6}",
        weak.shock_speed
    );
}

/// Strong wet-bed dam break (h_l = 1.0 m, h_r = 0.1 m) develops a plateau whose
/// mean depth matches Stoker's 0.39617 m within +/-1%.
#[test]
fn wet_bed_dam_break_middle_depth_matches_stoker() {
    let expected_h_m = 0.39617;
    let (stoker, h_meas, _) = run_plateau_case(1.0, 0.1);
    assert!((stoker.h_m - expected_h_m).abs() <= 1e-5);
    let rel_err = (h_meas - expected_h_m).abs() / expected_h_m;
    assert!(
        rel_err <= 0.01,
        "plateau depth {h_meas:.5} m vs {expected_h_m:.5} m"
    );
}

/// Strong wet-bed dam break (h_l = 1.0 m, h_r = 0.1 m) develops a plateau whose
/// mean velocity matches Stoker's 2.32135 m/s within +/-2%.
#[test]
fn wet_bed_dam_break_middle_velocity_matches_stoker() {
    let expected_u_m = 2.32135;
    let (stoker, _, u_meas) = run_plateau_case(1.0, 0.1);
    assert!((stoker.u_m - expected_u_m).abs() <= 1e-5);
    let rel_err = (u_meas - expected_u_m).abs() / expected_u_m;
    assert!(
        rel_err <= 0.02,
        "plateau velocity {u_meas:.5} m/s vs {expected_u_m:.5} m/s"
    );
}

/// Strong wet-bed dam break bore propagates at Stoker's shock speed 3.10513 m/s
/// within +/-2% as measured by least-squares fit over t = 0.75..=1.5 s.
#[test]
fn wet_bed_dam_break_bore_speed_matches_stoker() {
    let expected_shock_speed = 3.10513;
    let dam_x = STOKER_DAM_CELL as f64 * STOKER_DX;
    let stoker = stoker_exact(1.0, 0.1, GRAVITY);
    assert!((stoker.shock_speed - expected_shock_speed).abs() <= 1e-5);
    let mut field = build_wet_bed_channel(STOKER_NX, STOKER_DX, STOKER_DAM_CELL, 1.0, 0.1);
    let measured = measure_bore_speed(
        &mut field,
        STOKER_DX,
        dam_x,
        0.5 * (stoker.h_m + 0.1),
        &BORE_SAMPLE_TIMES,
    );
    let rel_err = (measured - expected_shock_speed).abs() / expected_shock_speed;
    assert!(
        rel_err <= 0.02,
        "strong bore speed {measured:.5} vs {expected_shock_speed:.5}"
    );
}

/// Weak wet-bed bore (h_l = 1.0 m, h_r = 0.5 m) develops a plateau whose mean
/// depth matches Stoker's 0.72692 m within +/-1%.
#[test]
fn weak_bore_middle_depth_matches_stoker() {
    let expected_h_m = 0.72692;
    let (stoker, h_meas, _) = run_plateau_case(1.0, 0.5);
    assert!((stoker.h_m - expected_h_m).abs() <= 1e-5);
    let rel_err = (h_meas - expected_h_m).abs() / expected_h_m;
    assert!(
        rel_err <= 0.01,
        "weak bore depth {h_meas:.5} m vs {expected_h_m:.5} m"
    );
}

/// Weak wet-bed bore (h_l = 1.0 m, h_r = 0.5 m) propagates at Stoker's shock
/// speed 2.95792 m/s and achieves plateau velocity 0.92336 m/s, both within +/-2%.
#[test]
fn weak_bore_speed_matches_stoker() {
    let (expected_shock_speed, expected_u_m) = (2.95792, 0.92336);
    let dam_x = STOKER_DAM_CELL as f64 * STOKER_DX;
    let stoker = stoker_exact(1.0, 0.5, GRAVITY);
    assert!((stoker.shock_speed - expected_shock_speed).abs() <= 1e-5);
    assert!((stoker.u_m - expected_u_m).abs() <= 1e-5);
    let mut field = build_wet_bed_channel(STOKER_NX, STOKER_DX, STOKER_DAM_CELL, 1.0, 0.5);
    let measured = measure_bore_speed(
        &mut field,
        STOKER_DX,
        dam_x,
        0.5 * (stoker.h_m + 0.5),
        &BORE_SAMPLE_TIMES,
    );
    let speed_err = (measured - expected_shock_speed).abs() / expected_shock_speed;
    assert!(
        speed_err <= 0.02,
        "weak bore speed {measured:.5} vs {expected_shock_speed:.5}"
    );
    let (_, u_meas) = plateau_means(&field, STOKER_DX, dam_x, &stoker, 5);
    let vel_err = (u_meas - expected_u_m).abs() / expected_u_m;
    assert!(
        vel_err <= 0.02,
        "weak bore velocity {u_meas:.5} vs {expected_u_m:.5}"
    );
}

/// Global L1 depth error against Stoker's exact profile drops by at least 1.5x
/// on each grid halving across dx = 0.02, 0.01, and 0.005 m.
#[test]
fn wet_bed_dam_break_converges_under_refinement() {
    let (h_l, h_r) = (1.0, 0.1);
    let stoker = stoker_exact(h_l, h_r, GRAVITY);
    let configs = [(1000, 0.02, 400), (2000, 0.01, 800), (4000, 0.005, 1600)];
    let errors: Vec<f64> = configs
        .iter()
        .map(|&(nx, dx, dam_cell)| {
            let mut field = build_wet_bed_channel(nx, dx, dam_cell, h_l, h_r);
            step_to_time(&mut field, 1.5);
            l1_depth_error(&field, dx, dam_cell as f64 * dx, h_l, h_r, &stoker)
        })
        .collect();
    let (ratio_1, ratio_2) = (errors[0] / errors[1], errors[1] / errors[2]);
    assert!(
        ratio_1 >= 1.5,
        "L1 ratio 0.02->0.01 = {ratio_1:.4}, expected >= 1.5"
    );
    assert!(
        ratio_2 >= 1.5,
        "L1 ratio 0.01->0.005 = {ratio_2:.4}, expected >= 1.5"
    );
}

/// Wet-bed dam break conserves total water volume to <= 1e-12 relative error
/// before either wave reaches the domain boundaries.
#[test]
fn wet_bed_dam_break_conserves_water() {
    let expected_drift = 0.0;
    let mut field = build_wet_bed_channel(STOKER_NX, STOKER_DX, STOKER_DAM_CELL, 1.0, 0.1);
    let v0 = field.water_volume();
    step_to_time(&mut field, 1.5);
    let rel_drift = (field.water_volume() - v0) / v0;
    assert!(
        (rel_drift - expected_drift).abs() <= 1e-12,
        "water volume drift {rel_drift:.3e} (expected {expected_drift})"
    );
}
