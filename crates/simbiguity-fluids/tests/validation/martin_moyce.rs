use simbiguity_fluids::{Liquid, LiquidParams, GRAVITY};

pub const MANIFEST: &str = include_str!("../../validation/martin-moyce-1952-flip.toml");
pub const DATASET: &str = include_str!("../../validation/data/martin-moyce-1952-surge-front.csv");

/// Martin & Moyce (1952) Table 2 column width: 2.25 in = 0.05715 m (`h0 = 2a`).
const COLUMN_WIDTH_A: f64 = 0.05715;
/// 99th-percentile particle x-coordinate, excluding isolated splashed droplets.
const FRONT_PERCENTILE: f64 = 0.99;

pub fn parse_pinned_measured(toml: &str) -> f64 {
    toml.lines()
        .find_map(|line| {
            let (k, v) = line.split_once('=')?;
            (k.trim() == "measured").then(|| v.trim().parse::<f64>().expect("valid measured f64"))
        })
        .expect("manifest must define `measured`")
}

pub fn parse_curve_line(line: &str) -> Option<(f64, f64, f64)> {
    let trimmed = line.trim();
    if !trimmed.starts_with("{ x =") {
        return None;
    }
    let inner = trimmed
        .trim_start_matches('{')
        .trim_end_matches(',')
        .trim_end_matches('}');
    let (mut x, mut pub_z, mut sim_z) = (None, None, None);
    for part in inner.split(',') {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        let val: f64 = v.trim().parse().ok()?;
        match k.trim() {
            "x" => x = Some(val),
            "published" => pub_z = Some(val),
            "simulated" => sim_z = Some(val),
            _ => {}
        }
    }
    Some((x?, pub_z?, sim_z?))
}

pub fn parse_curve_points(toml: &str) -> Vec<(f64, f64, f64)> {
    toml.lines().filter_map(parse_curve_line).collect()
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

fn front_percentile_x(liquid: &Liquid, percentile: f64) -> f64 {
    let mut xs: Vec<f64> = liquid.particles().iter().map(|p| p.position[0]).collect();
    assert!(!xs.is_empty(), "liquid must contain particles");
    xs.sort_by(f64::total_cmp);
    let idx = (((xs.len() - 1) as f64) * percentile).round() as usize;
    xs[idx.min(xs.len() - 1)]
}

pub struct DamBreakRun {
    pub trajectory: Vec<(f64, f64)>,
    pub max_ritter_ratio: f64,
    pub surface_vol_rel_change: f64,
    pub particle_vol_rel_change: f64,
    pub occupied_vol_ratio: f64,
}

fn build_dam_break_liquid(
    cells_per_a: usize,
    channel_multiples: usize,
    dt: f64,
    particles_per_axis: usize,
) -> Liquid {
    let a = COLUMN_WIDTH_A;
    let h0 = 2.0 * a;
    let h = a / (cells_per_a as f64);
    let nx = channel_multiples * cells_per_a;
    let ny = 3 * cells_per_a;
    let mut params = LiquidParams::water(nx, ny, 1, h, dt);
    params.particles_per_axis = particles_per_axis;
    let mut liquid = Liquid::new(params).expect("valid Martin & Moyce FLIP parameters");
    liquid.fill_box([0.0; 3], [a, h0, 1.0]);
    liquid
}

pub fn run_flip_dam_break(
    cells_per_a: usize,
    channel_multiples: usize,
    dt: f64,
    particles_per_axis: usize,
) -> DamBreakRun {
    let a = COLUMN_WIDTH_A;
    let h0 = 2.0 * a;
    let mut liquid = build_dam_break_liquid(cells_per_a, channel_multiples, dt, particles_per_axis);

    let initial_surface_vol = liquid.surface_volume();
    let initial_particle_vol = liquid.volume();
    let initial_occupied_vol = liquid.occupied_volume();

    let t_scale = (2.0 * GRAVITY / a).sqrt();
    let c0 = (GRAVITY * h0).sqrt();
    let t_end = 3.4 / t_scale;
    let steps = (t_end / dt).ceil() as usize;

    let mut trajectory = Vec::with_capacity(steps + 1);
    let init_front = front_percentile_x(&liquid, FRONT_PERCENTILE);
    trajectory.push((0.0, init_front / a));
    let mut max_ritter_ratio = init_front / a;

    for step_idx in 1..=steps {
        let stats = liquid.advance();
        assert!(
            stats.converged,
            "pressure solve failed to converge at step {step_idx}"
        );
        let t = liquid.fields().time;
        let t_dimless = t * t_scale;
        let front_x = front_percentile_x(&liquid, FRONT_PERCENTILE);
        trajectory.push((t_dimless, front_x / a));

        let ritter_front = a + 2.0 * c0 * t;
        max_ritter_ratio = max_ritter_ratio.max(front_x / ritter_front);
    }

    let surface_vol_rel_change =
        (liquid.surface_volume() - initial_surface_vol).abs() / initial_surface_vol;
    let particle_vol_rel_change =
        (liquid.volume() - initial_particle_vol).abs() / initial_particle_vol;
    let occupied_vol_ratio = liquid.occupied_volume() / initial_occupied_vol;

    DamBreakRun {
        trajectory,
        max_ritter_ratio,
        surface_vol_rel_change,
        particle_vol_rel_change,
        occupied_vol_ratio,
    }
}

pub fn evaluate_surge_front_error(
    trajectory: &[(f64, f64)],
    published: &[(f64, f64)],
    min_t: f64,
) -> (f64, Vec<(f64, f64, f64)>) {
    let mut err_sum = 0.0;
    let mut err_count = 0usize;
    let mut sim_points = Vec::with_capacity(published.len());

    for &(t_pub, z_pub) in published {
        let z_sim = interp_z(trajectory, t_pub);
        sim_points.push((t_pub, z_pub, z_sim));
        if t_pub >= min_t {
            err_sum += (z_sim - z_pub).abs() / z_pub;
            err_count += 1;
        }
    }
    assert!(
        err_count > 0,
        "at least one point must satisfy T >= {min_t}"
    );
    (err_sum / (err_count as f64), sim_points)
}

pub fn assert_manifest_pins(manifest: &str, mean_rel_err: f64, sim_points: &[(f64, f64, f64)]) {
    let pinned = parse_pinned_measured(manifest);
    let rel_pin = (mean_rel_err - pinned).abs() / pinned.abs().max(1e-15);
    assert!(
        rel_pin <= 1e-12,
        "stale measured pin in martin-moyce-1952-flip.toml: computed={mean_rel_err:.15}, pinned={pinned:.15}, curve={sim_points:?}"
    );

    let manifest_curve = parse_curve_points(manifest);
    assert_eq!(manifest_curve.len(), sim_points.len());
    for ((t_m, p_m, s_m), (t_c, p_c, s_c)) in manifest_curve.iter().zip(sim_points) {
        assert!((t_m - t_c).abs() < 1e-9);
        assert!((p_m - p_c).abs() < 1e-9);
        let diff = (s_m - s_c).abs() / s_c.abs().max(1e-15);
        assert!(
            diff <= 1e-12,
            "stale curve pin at T={t_c}: computed={s_c:.15}, pinned={s_m:.15}"
        );
    }
}
