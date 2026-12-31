use simbiguity_fluids::{Advection, Boundaries, Boundary, Fluid, FluidParams, Grid};

const CAVITY_VISCOSITY: f64 = 0.01;
const LID_SPEED: f64 = 1.0;
const STEADY_WINDOW_S: f64 = 1.0;
const STEADY_RATE_TOL: f64 = 1e-5;
const MAX_TIME_S: f64 = 40.0;

pub struct CavityRun {
    pub fluid: Fluid,
    pub settled: bool,
    pub final_time: f64,
    pub steps: u64,
    pub max_du_dt: f64,
}

pub struct CavityMetrics {
    pub u_min: f64,
    pub y_of_u_min: f64,
    pub v_max: f64,
    pub v_min: f64,
    pub u_rms_interior: f64,
    pub v_rms_interior: f64,
    pub u_samples: [(f64, f64, f64); 17],
    pub v_samples: [(f64, f64, f64); 17],
}

/// Samples horizontal velocity `u` along the vertical centreline `x = 0.5` by
/// bilinear MAC face interpolation, linearly interpolating to the known
/// no-slip bottom (`0.0`) and sliding top (`1.0`) walls in the outer half-cells.
pub fn sample_centreline_u(grid: &Grid, u: &[f64], y: f64) -> f64 {
    let h = grid.spacing();
    let half = 0.5 * h;
    let z = half;
    if y <= 0.0 {
        0.0
    } else if y >= 1.0 {
        LID_SPEED
    } else if y < half {
        let u_bot = grid.sample_face(0, u, [0.5, half, z]);
        (y / half) * u_bot
    } else if y > 1.0 - half {
        let u_top = grid.sample_face(0, u, [0.5, 1.0 - half, z]);
        let t = (y - (1.0 - half)) / half;
        u_top + t * (LID_SPEED - u_top)
    } else {
        grid.sample_face(0, u, [0.5, y, z])
    }
}

/// Samples vertical velocity `v` along the horizontal centreline `y = 0.5` by
/// bilinear MAC face interpolation, linearly interpolating to the no-slip
/// left and right walls (`0.0`) in the outer half-cells.
pub fn sample_centreline_v(grid: &Grid, v: &[f64], x: f64) -> f64 {
    let h = grid.spacing();
    let half = 0.5 * h;
    let z = half;
    if x <= 0.0 || x >= 1.0 {
        0.0
    } else if x < half {
        let v_left = grid.sample_face(1, v, [half, 0.5, z]);
        (x / half) * v_left
    } else if x > 1.0 - half {
        let v_right = grid.sample_face(1, v, [1.0 - half, 0.5, z]);
        let t = (1.0 - x) / half;
        t * v_right
    } else {
        grid.sample_face(1, v, [x, 0.5, z])
    }
}

/// Runs the 2D `n × n` lid-driven square cavity at `Re = 100` (`L = 1`, `U = 1`,
/// `ν = 0.01`, `dt = 0.5·h`) until `max |Δu|/dt < 1e-5` over a 1 s window or
/// until `t = 40 s`.
pub fn run_lid_driven_cavity(n: usize, advection: Advection) -> CavityRun {
    let h = 1.0 / (n as f64);
    let dt = 0.5 * h;
    let mut params = FluidParams::air(n, n, 1, h, dt);
    let mut boundaries = Boundaries::closed();
    boundaries.y[1] = Boundary::Sliding([LID_SPEED, 0.0, 0.0]);
    params.boundaries = boundaries;
    params.viscosity = CAVITY_VISCOSITY;
    params.gravity = 0.0;
    params.advection = advection;
    params.pressure_tolerance = 1e-10;
    params.max_iterations = 400;

    let mut fluid = Fluid::new(params).expect("valid lid-driven cavity parameters");
    let window_steps = (STEADY_WINDOW_S / dt).round() as usize;
    let window_dt = (window_steps as f64) * dt;
    let max_windows = (MAX_TIME_S / window_dt).round() as usize;

    let mut prev_u = fluid.fields().u[0].clone();
    let mut prev_v = fluid.fields().u[1].clone();
    let mut max_du_dt = f64::INFINITY;
    let mut settled = false;

    for _window in 0..max_windows {
        for _ in 0..window_steps {
            let stats = fluid.advance();
            assert!(
                stats.converged,
                "pressure solve failed to converge at step {} (residual = {:.3e})",
                fluid.fields().steps,
                stats.residual
            );
        }
        let u_now = &fluid.fields().u[0];
        let v_now = &fluid.fields().u[1];
        let mut max_diff = 0.0f64;
        for (&a, &b) in u_now.iter().zip(&prev_u) {
            max_diff = max_diff.max((a - b).abs());
        }
        for (&a, &b) in v_now.iter().zip(&prev_v) {
            max_diff = max_diff.max((a - b).abs());
        }
        max_du_dt = max_diff / window_dt;
        prev_u.copy_from_slice(u_now);
        prev_v.copy_from_slice(v_now);

        if max_du_dt < STEADY_RATE_TOL {
            settled = true;
            break;
        }
    }

    let final_time = fluid.fields().time;
    let steps = fluid.fields().steps;
    CavityRun {
        fluid,
        settled,
        final_time,
        steps,
        max_du_dt,
    }
}

/// Evaluates centreline extrema and RMS errors against Ghia, Ghia & Shin (1982)
/// Tables I and II for a completed cavity run.
pub fn evaluate_ghia_metrics(
    fluid: &Fluid,
    ghia_u: &[(f64, f64); 17],
    ghia_v: &[(f64, f64); 17],
) -> CavityMetrics {
    let grid = fluid.grid();
    let [nx, ny, _] = grid.dims();
    let h = grid.spacing();
    let u = &fluid.fields().u[0];
    let v = &fluid.fields().u[1];

    let mut u_min = f64::INFINITY;
    let mut y_of_u_min = 0.0;
    for j in 0..ny {
        let y = (j as f64 + 0.5) * h;
        let val = sample_centreline_u(grid, u, y);
        if val < u_min {
            u_min = val;
            y_of_u_min = y;
        }
    }

    let mut v_max = f64::NEG_INFINITY;
    let mut v_min = f64::INFINITY;
    for i in 0..nx {
        let x = (i as f64 + 0.5) * h;
        let val = sample_centreline_v(grid, v, x);
        v_max = v_max.max(val);
        v_min = v_min.min(val);
    }

    let mut u_samples = [(0.0, 0.0, 0.0); 17];
    let mut u_sq_sum = 0.0;
    let mut u_interior_count = 0usize;
    for (idx, &(y, u_pub)) in ghia_u.iter().enumerate() {
        let u_sim = sample_centreline_u(grid, u, y);
        u_samples[idx] = (y, u_pub, u_sim);
        if y > 0.0 && y < 1.0 {
            u_sq_sum += (u_sim - u_pub) * (u_sim - u_pub);
            u_interior_count += 1;
        }
    }

    let mut v_samples = [(0.0, 0.0, 0.0); 17];
    let mut v_sq_sum = 0.0;
    let mut v_interior_count = 0usize;
    for (idx, &(x, v_pub)) in ghia_v.iter().enumerate() {
        let v_sim = sample_centreline_v(grid, v, x);
        v_samples[idx] = (x, v_pub, v_sim);
        if x > 0.0 && x < 1.0 {
            v_sq_sum += (v_sim - v_pub) * (v_sim - v_pub);
            v_interior_count += 1;
        }
    }

    CavityMetrics {
        u_min,
        y_of_u_min,
        v_max,
        v_min,
        u_rms_interior: (u_sq_sum / (u_interior_count as f64)).sqrt(),
        v_rms_interior: (v_sq_sum / (v_interior_count as f64)).sqrt(),
        u_samples,
        v_samples,
    }
}

/// Prints simulated and published Ghia (1982) centreline profiles side by side.
pub fn print_ghia_table(label: &str, run: &CavityRun, metrics: &CavityMetrics) {
    println!(
        "\n=== Lid-driven cavity Re=100 ({label}) t={:.2}s steps={} max|du|/dt={:.2e} ===",
        run.final_time, run.steps, run.max_du_dt
    );
    println!(
        "Extrema: u_min={:.5} (Ghia -0.21090) at y={:.4} (Ghia 0.4531) | v_max={:.5} (Ghia 0.17527) | v_min={:.5} (Ghia -0.24533)",
        metrics.u_min, metrics.y_of_u_min, metrics.v_max, metrics.v_min
    );
    println!(
        "Interior RMS error (15 pts): u_rms={:.5}, v_rms={:.5}",
        metrics.u_rms_interior, metrics.v_rms_interior
    );
    println!("  y        u_ghia    u_sim     diff    |   x        v_ghia    v_sim     diff");
    for ((y, ug, us), (x, vg, vs)) in metrics.u_samples.iter().zip(&metrics.v_samples) {
        println!(
            "  {y:6.4}  {ug:8.5}  {us:8.5}  {:+.5} |   {x:6.4}  {vg:8.5}  {vs:8.5}  {:+.5}",
            us - ug,
            vs - vg
        );
    }
}
