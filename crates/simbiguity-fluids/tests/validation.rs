use simbiguity_fluids::{Liquid, LiquidParams, GRAVITY};

const MANIFEST: &str = include_str!("../validation/martin-moyce-1952-flip.toml");
const DATASET: &str = include_str!("../validation/data/martin-moyce-1952-surge-front.csv");

/// Martin & Moyce (1952) Table 2 column width: 2.25 in = 0.05715 m (`h0 = 2a`).
const COLUMN_WIDTH_A: f64 = 0.05715;
/// 99th-percentile particle x-coordinate, excluding isolated splashed droplets.
const FRONT_PERCENTILE: f64 = 0.99;

fn parse_pinned_measured(toml: &str) -> f64 {
    toml.lines()
        .find_map(|line| {
            let (k, v) = line.split_once('=')?;
            (k.trim() == "measured").then(|| v.trim().parse::<f64>().expect("valid measured f64"))
        })
        .expect("manifest must define `measured`")
}

fn parse_curve_line(line: &str) -> Option<(f64, f64, f64)> {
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

fn parse_curve_points(toml: &str) -> Vec<(f64, f64, f64)> {
    toml.lines().filter_map(parse_curve_line).collect()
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

fn front_percentile_x(liquid: &Liquid, percentile: f64) -> f64 {
    let mut xs: Vec<f64> = liquid.particles().iter().map(|p| p.position[0]).collect();
    assert!(!xs.is_empty(), "liquid must contain particles");
    xs.sort_by(f64::total_cmp);
    let idx = (((xs.len() - 1) as f64) * percentile).round() as usize;
    xs[idx.min(xs.len() - 1)]
}

struct DamBreakRun {
    trajectory: Vec<(f64, f64)>,
    max_ritter_ratio: f64,
    surface_vol_rel_change: f64,
    particle_vol_rel_change: f64,
    occupied_vol_ratio: f64,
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

fn run_flip_dam_break(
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

fn evaluate_surge_front_error(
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

fn assert_manifest_pins(manifest: &str, mean_rel_err: f64, sim_points: &[(f64, f64, f64)]) {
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
