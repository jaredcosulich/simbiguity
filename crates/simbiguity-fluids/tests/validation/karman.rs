use std::sync::OnceLock;

use simbiguity_fluids::wake::{
    effective_diameter, pressure_and_shear_force as engine_pressure_and_shear_force,
    strouhal as engine_strouhal, upward_zero_crossings as engine_upward_zero_crossings,
    williamson_strouhal as engine_williamson_strouhal,
};
use simbiguity_fluids::{Advection, Boundaries, Boundary, Fluid, FluidParams, Preconditioner};

const INFLOW_SPEED: f64 = 1.0;
const DOMAIN_LENGTH_D: usize = 24;
/// Empirical blockage study (`D = 24`, MacCormack):
/// - `12 D` width (`576 × 288`, 8.3% blockage): `St(100) = 0.1720` (+4.64% vs Williamson 0.1643),
///   `C_D = 1.3012` (-2.17%), `C_L' = 0.3170` (-4.52%), spread `0.528%`.
/// - `16 D` width (`576 × 384`, 6.25% blockage): `St(100) = 0.1704` (+3.70%, inside ±4%),
///   `C_D = 1.2865` (-3.27%), `C_L' = 0.3151` (-5.09%), spread `0.695%`.
///
/// Using `16 D` brings blockage shift inside the unloosened ±4% Williamson band.
const DOMAIN_WIDTH_D: usize = 16;
const CYLINDER_X_D: f64 = 6.0;
const SETTLE_CONVECTIVE_TIMES: f64 = 60.0;
const STEADY_MEASURE_CONVECTIVE_TIMES: f64 = 20.0;
const MAX_SHEDDING_CONVECTIVE_TIMES: f64 = 160.0;
const SEMI_LAGRANGIAN_BASELINE_CONVECTIVE_TIMES: f64 = 90.0;
const REQUIRED_SHEDDING_CYCLES: usize = 8;
const SHEDDING_ONSET_RE: f64 = 47.0;

/// Result of running the 2D circular-cylinder wake harness at a chosen
/// Reynolds number, disc diameter (in cells), and advection scheme.
pub struct CylinderRun {
    pub fluid: Fluid,
    pub times: Vec<f64>,
    pub cl: Vec<f64>,
    pub cd: Vec<f64>,
    pub d_eff: f64,
    pub re_eff: f64,
    pub settled: bool,
    pub strouhal: Option<f64>,
    pub period_spread: f64,
    pub mean_cd: f64,
    pub cl_amplitude: f64,
    pub cycles: usize,
}

/// Williamson (1996) universal laminar vortex-shedding Strouhal–Reynolds fit
/// (`49 < Re < 178`).
pub fn williamson_strouhal(re: f64) -> f64 {
    engine_williamson_strouhal(re)
}

/// Places a solid staircase disc centred at `centre` with radius `radius`
/// (metres) into `fluid` and returns `(solid_cell_count, d_eff)`.
pub fn solid_disc(fluid: &mut Fluid, centre: [f64; 2], radius: f64) -> (usize, f64) {
    let count = fluid.add_solid_disc(centre, radius);
    let d_eff = effective_diameter(count, fluid.grid().spacing());
    (count, d_eff)
}

/// Surface integral of pressure and viscous shear `[F_x / ρ, F_y / ρ]` on all
/// solid cells in the 2D plane.
pub fn pressure_and_shear_force(fluid: &Fluid) -> [f64; 2] {
    engine_pressure_and_shear_force(fluid)
}

/// Upward zero crossings (`values[k] <= 0 && values[k+1] > 0`) with linear
/// interpolation between adjacent samples.
pub fn upward_zero_crossings(times: &[f64], values: &[f64]) -> Vec<f64> {
    engine_upward_zero_crossings(times, values)
}

/// `(St, relative_period_spread)` from upward zero crossings, effective
/// diameter `d_eff`, and free-stream speed `u_inf`.
pub fn strouhal(crossings: &[f64], d_eff: f64, u_inf: f64) -> Option<(f64, f64)> {
    engine_strouhal(crossings, d_eff, u_inf)
}

/// Runs the 2D circular-cylinder wake in a `24 D × 16 D` channel with uniform
/// inflow `U = 1` on the left, open outlet on the right, and periodic sides.
///
/// Marks a staircase disc of nominal diameter `d_cells` cells at `x = 6 D`,
/// sets viscosity `ν = U · D_eff / re`, trips shedding deterministically with a
/// 1% near-wake transverse velocity kick at `t = 0`, settles for `60 D / U`,
/// and measures over at least 8 shedding cycles (or `20 D / U` for steady
/// sub-critical runs below `Re = 47`).
pub fn run_cylinder(re: f64, d_cells: usize, advection: Advection) -> CylinderRun {
    run_cylinder_with_horizon(re, d_cells, advection, MAX_SHEDDING_CONVECTIVE_TIMES)
}

fn run_cylinder_with_horizon(
    re: f64,
    d_cells: usize,
    advection: Advection,
    max_convective_times: f64,
) -> CylinderRun {
    let nx = DOMAIN_LENGTH_D * d_cells;
    let ny = DOMAIN_WIDTH_D * d_cells;
    let h = 1.0 / (d_cells as f64);
    let dt = 0.5 * h;
    let u_inf = INFLOW_SPEED;

    let mut params = FluidParams::air(nx, ny, 1, h, dt);
    params.boundaries = Boundaries {
        x: [Boundary::Inflow(u_inf), Boundary::Open],
        y: [Boundary::Periodic, Boundary::Periodic],
        z: [Boundary::Wall, Boundary::Wall],
    };
    params.gravity = 0.0;
    params.vorticity = 0.0;
    params.viscosity = u_inf / re;
    params.advection = advection;
    params.pressure_tolerance = 1e-7;
    params.max_iterations = 400;
    params.preconditioner = Preconditioner::Multigrid;

    let mut fluid = Fluid::new(params).expect("valid cylinder wake parameters");
    let cx = CYLINDER_X_D;
    let cy = 0.5 * (ny as f64) * h;
    let (_, d_eff) = solid_disc(&mut fluid, [cx, cy], 0.5);
    let nu = u_inf * d_eff / re;
    fluid
        .set_viscosity(nu)
        .expect("positive cylinder wake viscosity");
    let re_eff = u_inf * d_eff / nu;

    // Uniform free stream plus a deterministic 1% transverse perturbation in
    // the near wake at t = 0 so shedding breaks symmetry promptly.
    fluid.set_velocity_field(|[x, y, _]| {
        let dx = x - (cx + 1.5);
        let dy = y - cy;
        let r2 = dx * dx + dy * dy;
        let vy = if r2 < 1.0 {
            let w = 1.0 - r2;
            0.01 * u_inf * w * w
        } else {
            0.0
        };
        [u_inf, vy, 0.0]
    });

    let dyn_scale = 0.5 * u_inf * u_inf * d_eff;
    let settle_t = SETTLE_CONVECTIVE_TIMES * d_eff / u_inf;
    let steady_end_t = (SETTLE_CONVECTIVE_TIMES + STEADY_MEASURE_CONVECTIVE_TIMES) * d_eff / u_inf;
    let max_t = max_convective_times * d_eff / u_inf;

    let mut times = Vec::new();
    let mut cl = Vec::new();
    let mut cd = Vec::new();
    let mut crossings = Vec::new();
    let mut prev_t = 0.0;
    let mut prev_cl = 0.0;
    let mut has_prev = false;

    while fluid.fields().time < max_t {
        let stats = fluid.advance();
        assert!(
            stats.converged,
            "cylinder pressure solve failed at step {} (residual = {:.3e})",
            fluid.fields().steps,
            stats.residual
        );
        let t = fluid.fields().time;
        if t < settle_t {
            continue;
        }
        let [fx, fy] = pressure_and_shear_force(&fluid);
        let c_d = fx / dyn_scale;
        let c_l = fy / dyn_scale;
        times.push(t);
        cd.push(c_d);
        cl.push(c_l);

        if has_prev && prev_cl <= 0.0 && c_l > 0.0 {
            let denom = c_l - prev_cl;
            let frac = if denom > 0.0 { -prev_cl / denom } else { 0.0 };
            crossings.push(prev_t + frac * (t - prev_t));
        }
        prev_t = t;
        prev_cl = c_l;
        has_prev = true;

        if re < SHEDDING_ONSET_RE {
            if t >= steady_end_t {
                break;
            }
        } else if crossings.len() > REQUIRED_SHEDDING_CYCLES {
            break;
        }
    }

    let (st_val, period_spread, cycles, settled, mean_cd, cl_amplitude) = if re < SHEDDING_ONSET_RE
    {
        let mean_cd = if cd.is_empty() {
            0.0
        } else {
            cd.iter().sum::<f64>() / (cd.len() as f64)
        };
        let cl_amp = cl.iter().fold(0.0_f64, |m, &v| m.max(v.abs()));
        (None, 0.0, 0, true, mean_cd, cl_amp)
    } else if crossings.len() > REQUIRED_SHEDDING_CYCLES {
        let start_idx = crossings.len() - (REQUIRED_SHEDDING_CYCLES + 1);
        let window = &crossings[start_idx..];
        let (st_num, spread) = strouhal(window, d_eff, u_inf).unwrap_or((0.0, f64::INFINITY));
        let t_start = window[0];
        let t_end = *window.last().unwrap_or(&t_start);
        let mut cd_sum = 0.0;
        let mut cd_count = 0usize;
        let mut cl_min = f64::INFINITY;
        let mut cl_max = f64::NEG_INFINITY;
        for ((&t, &d), &l) in times.iter().zip(&cd).zip(&cl) {
            if t >= t_start && t <= t_end {
                cd_sum += d;
                cd_count += 1;
                cl_min = cl_min.min(l);
                cl_max = cl_max.max(l);
            }
        }
        let mean_cd = if cd_count > 0 {
            cd_sum / (cd_count as f64)
        } else {
            0.0
        };
        let cl_amp = if cl_max >= cl_min {
            0.5 * (cl_max - cl_min)
        } else {
            0.0
        };
        (
            Some(st_num),
            spread,
            window.len() - 1,
            spread <= 0.01,
            mean_cd,
            cl_amp,
        )
    } else {
        let mean_cd = if cd.is_empty() {
            0.0
        } else {
            cd.iter().sum::<f64>() / (cd.len() as f64)
        };
        let cl_amp = cl.iter().fold(0.0_f64, |m, &v| m.max(v.abs()));
        let computed = strouhal(&crossings, d_eff, u_inf);
        (
            computed.map(|v| v.0),
            computed.map_or(f64::INFINITY, |v| v.1),
            crossings.len().saturating_sub(1),
            false,
            mean_cd,
            cl_amp,
        )
    };

    CylinderRun {
        fluid,
        times,
        cl,
        cd,
        d_eff,
        re_eff,
        settled,
        strouhal: st_val,
        period_spread,
        mean_cd,
        cl_amplitude,
        cycles,
    }
}

/// Thread-safe summary extracted from a [`CylinderRun`] for `OnceLock` caching
/// across multiple acceptance tests.
pub struct CylinderSummary {
    pub d_eff: f64,
    pub re_eff: f64,
    pub settled: bool,
    pub strouhal: Option<f64>,
    pub period_spread: f64,
    pub mean_cd: f64,
    pub cl_amplitude: f64,
    pub cycles: usize,
}

impl From<CylinderRun> for CylinderSummary {
    fn from(run: CylinderRun) -> Self {
        Self {
            d_eff: run.d_eff,
            re_eff: run.re_eff,
            settled: run.settled,
            strouhal: run.strouhal,
            period_spread: run.period_spread,
            mean_cd: run.mean_cd,
            cl_amplitude: run.cl_amplitude,
            cycles: run.cycles,
        }
    }
}

/// Shared cached Re = 100 MacCormack run (`D = 24`) reused across the Re = 100
/// Strouhal, drag, lift, periodicity, and trend acceptance tests.
pub fn cached_re100_run() -> &'static CylinderSummary {
    static RUN: OnceLock<CylinderSummary> = OnceLock::new();
    RUN.get_or_init(|| {
        let run = run_cylinder(100.0, 24, Advection::MacCormack);
        let sl = run_cylinder_with_horizon(
            100.0,
            24,
            Advection::SemiLagrangian,
            SEMI_LAGRANGIAN_BASELINE_CONVECTIVE_TIMES,
        );
        println!(
            "Karman Re=100 (D=24, D_eff={:.4}): MacCormack St={:?} (Williamson {:.4}), mean_cd={:.4}, cl_amp={:.4}, spread={:.4}%, cycles={} | SemiLagrangian baseline St={:?}, cl_amp={:.4}",
            run.d_eff,
            run.strouhal,
            williamson_strouhal(run.re_eff),
            run.mean_cd,
            run.cl_amplitude,
            run.period_spread * 100.0,
            run.cycles,
            sl.strouhal,
            sl.cl_amplitude
        );
        CylinderSummary::from(run)
    })
}

/// Shared cached Re = 150 MacCormack run (`D = 24`) reused across the Re = 150
/// Strouhal and St-vs-Re trend acceptance tests.
pub fn cached_re150_run() -> &'static CylinderSummary {
    static RUN: OnceLock<CylinderSummary> = OnceLock::new();
    RUN.get_or_init(|| {
        let run = run_cylinder(150.0, 24, Advection::MacCormack);
        println!(
            "Karman Re=150 (D=24, D_eff={:.4}): MacCormack St={:?} (Williamson {:.4}), mean_cd={:.4}, cl_amp={:.4}, spread={:.4}%, cycles={}",
            run.d_eff,
            run.strouhal,
            williamson_strouhal(run.re_eff),
            run.mean_cd,
            run.cl_amplitude,
            run.period_spread * 100.0,
            run.cycles
        );
        CylinderSummary::from(run)
    })
}
