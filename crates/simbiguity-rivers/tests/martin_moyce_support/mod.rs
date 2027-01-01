//! Parsing and channel-runner helpers for the Martin & Moyce (1952) dam-break
//! surge-front validation suite.

use simbiguity_core::{Seconds, Simulation};
use simbiguity_rivers::{Boundary, RiverField, GRAVITY};

pub fn parse_pinned_measured(toml: &str) -> f64 {
    toml.lines()
        .find_map(|line| {
            let (k, v) = line.split_once('=')?;
            (k.trim() == "measured").then(|| v.trim().parse::<f64>().expect("valid measured f64"))
        })
        .expect("manifest must define `measured`")
}

pub fn parse_curve_points(toml: &str) -> Vec<(f64, f64, f64)> {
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

pub fn parse_martin_moyce_csv(csv: &str) -> Vec<(f64, f64)> {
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

pub fn build_martin_moyce_field(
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

pub fn run_martin_moyce_channel(manning_n: f64) -> (Vec<(f64, f64)>, f64, f64) {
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

pub fn interp_z(trajectory: &[(f64, f64)], t_target: f64) -> f64 {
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
