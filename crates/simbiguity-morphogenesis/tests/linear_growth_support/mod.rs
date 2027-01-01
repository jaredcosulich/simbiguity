//! Reference amplification-factor and modal-projection helpers for
//! `tests/linear_growth.rs`.
//!
//! Computes the exact `2 × 2` Fourier amplification matrix `G(k_x, k_y, dx, dy, dt)`
//! of the doubly-periodic plane delta-form ADI stepper in `src/stepper.rs` and
//! provides single-mode seeding, cosine projection, and log-linear regression.

pub mod oscillation;
pub mod spectral;

use core::f64::consts::TAU;

use simbiguity_morphogenesis::{Domain, Model, Pattern};

pub use oscillation::{find_zero_crossings, half_cycle_peak_envelope, record_x_mode_u_trace};
pub use spectral::{discrete_amplification, DiscreteMode};

/// Returns the homogeneous steady state `(u*, v*)` around which
/// [`Model::jacobian`] is evaluated.
///
/// For Gray–Scott, `Model::jacobian` linearises about the non-trivial upper
/// branch when it exists (falling back to `(1, 0)` otherwise).
pub fn linearization_steady_state(model: &Model) -> (f64, f64) {
    match model {
        Model::GrayScott(gs) => gs
            .nontrivial_steady_state()
            .unwrap_or_else(|| gs.trivial_steady_state()),
        Model::Schnakenberg(m) => m.steady_state(),
        Model::GiererMeinhardt(m) => m.steady_state(),
    }
}

/// Seeds `pat` with `(u*, v*) + eps * eig * cos(2π m x / width)` uniformly
/// across all rows `y`.
pub fn seed_x_mode(pat: &mut Pattern, mode_m: usize, eps: f64, eig: (f64, f64)) {
    let w = pat.width();
    let h = pat.height();
    let (u_star, v_star) = linearization_steady_state(&pat.model());
    let mut u = vec![0.0; w * h];
    let mut v = vec![0.0; w * h];
    for x in 0..w {
        let c = (TAU * (mode_m as f64) * (x as f64) / (w as f64)).cos();
        let ux = u_star + eps * eig.0 * c;
        let vx = v_star + eps * eig.1 * c;
        for y in 0..h {
            u[y * w + x] = ux;
            v[y * w + x] = vx;
        }
    }
    pat.set_fields(&u, &v)
        .expect("seeded slices match pattern dimensions");
}

/// Projects `(u - u*, v - v*)` onto `cos(2π m x / width)`, returning the
/// modal amplitudes `(δu_m, δv_m)`.
pub fn project_x_mode(pat: &Pattern, mode_m: usize) -> (f64, f64) {
    let w = pat.width();
    let h = pat.height();
    let (u_star, v_star) = linearization_steady_state(&pat.model());
    let u = pat.u_field();
    let v = pat.v_field();
    let mut sum_u = 0.0;
    let mut sum_v = 0.0;
    for x in 0..w {
        let c = (TAU * (mode_m as f64) * (x as f64) / (w as f64)).cos();
        let mut col_u = 0.0;
        let mut col_v = 0.0;
        for y in 0..h {
            let idx = y * w + x;
            col_u += u[idx] - u_star;
            col_v += v[idx] - v_star;
        }
        sum_u += col_u * c;
        sum_v += col_v * c;
    }
    let norm = 2.0 / ((w * h) as f64);
    (sum_u * norm, sum_v * norm)
}

/// Ordinary least-squares slope of `ys` against `xs`.
pub fn ols_slope(xs: &[f64], ys: &[f64]) -> f64 {
    assert_eq!(xs.len(), ys.len());
    assert!(xs.len() >= 2);
    let n = xs.len() as f64;
    let mean_x = xs.iter().sum::<f64>() / n;
    let mean_y = ys.iter().sum::<f64>() / n;
    let mut num = 0.0;
    let mut den = 0.0;
    for (&x, &y) in xs.iter().zip(ys) {
        let dx = x - mean_x;
        num += dx * (y - mean_y);
        den += dx * dx;
    }
    num / den
}

/// Relative error `|measured - reference| / |reference|`.
pub fn rel_err(measured: f64, reference: f64) -> f64 {
    (measured - reference).abs() / reference.abs()
}

/// Observed convergence orders `log2(e_i / e_{i+1})` for a refinement ladder
/// whose grid spacing or time step halves at each step.
pub fn observed_orders(errors: &[f64]) -> Vec<f64> {
    errors.windows(2).map(|w| (w[0] / w[1]).log2()).collect()
}

/// Configuration for a single-mode linear growth probe on a periodic plane.
#[derive(Debug, Clone, Copy)]
pub struct ModeProbe {
    /// Grid columns `W`.
    pub width: usize,
    /// Grid rows `H`.
    pub height: usize,
    /// Uniform grid spacing `dx = dy`.
    pub dx: f64,
    /// Step size `dt`.
    pub dt: f64,
    /// Integer Fourier mode index along `x` (`k = 2π m / (W dx)`).
    pub mode_m: usize,
    /// Number of ADI steps to evolve.
    pub steps: usize,
    /// Initial perturbation amplitude `eps`.
    pub eps: f64,
}

impl ModeProbe {
    /// Standard `64 × 64` demo-grid probe (`dx = 1`, 40 steps, `eps = 1e-7`).
    pub const fn demo(mode_m: usize, dt: f64) -> Self {
        Self {
            width: 64,
            height: 64,
            dx: 1.0,
            dt,
            mode_m,
            steps: 40,
            eps: 1e-7,
        }
    }
}

/// Result of measuring one single-mode linear evolution on a periodic plane.
#[derive(Debug, Clone, Copy)]
pub struct ModeGrowthMeasurement {
    /// Measured per-step amplification factor `exp(slope_per_step)`.
    pub measured_rho: f64,
    /// Measured effective continuous growth rate `ln(measured_rho) / dt`.
    pub measured_rate: f64,
    /// Analytic discrete amplification mode `G(k, dx, dt)`.
    pub discrete: DiscreteMode,
    /// Spatial wavenumber `k = 2π m / (width * dx)`.
    pub wavenumber: f64,
}

/// Seeds the dominant eigenmode of `model` according to `probe`, evolves the
/// plane ADI stepper, and fits the log-amplitude growth rate via OLS.
pub fn measure_mode_growth(model: Model, probe: ModeProbe) -> ModeGrowthMeasurement {
    let domain = Domain::plane(probe.width, probe.height, probe.dx).expect("valid plane");
    let mut pat = Pattern::new(model, domain, 42).expect("valid pattern");
    let kx = TAU * (probe.mode_m as f64) / ((probe.width as f64) * probe.dx);
    let discrete = discrete_amplification(&model, kx, 0.0, probe.dx, probe.dx, probe.dt);
    seed_x_mode(&mut pat, probe.mode_m, probe.eps, discrete.eig_re);

    let mut step_xs = Vec::with_capacity(probe.steps + 1);
    let mut log_amps = Vec::with_capacity(probe.steps + 1);

    let (du0, dv0) = project_x_mode(&pat, probe.mode_m);
    step_xs.push(0.0);
    log_amps.push(discrete.modal_norm(du0, dv0).ln());

    for s in 1..=probe.steps {
        pat.step_dt(probe.dt).expect("valid ADI step");
        let (du, dv) = project_x_mode(&pat, probe.mode_m);
        step_xs.push(s as f64);
        log_amps.push(discrete.modal_norm(du, dv).ln());
    }

    let slope_per_step = ols_slope(&step_xs, &log_amps);
    ModeGrowthMeasurement {
        measured_rho: slope_per_step.exp(),
        measured_rate: slope_per_step / probe.dt,
        discrete,
        wavenumber: kx,
    }
}
