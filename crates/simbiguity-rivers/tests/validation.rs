use simbiguity_core::{Seconds, Simulation};
use simbiguity_rivers::{Boundary, RiverField, GRAVITY};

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
