//! Analytical membrane-mode formulas, mode-seeding helpers, zero-crossing and
//! spectral frequency estimators, and exact discrete leapfrog energy for closed
//! [`Tank`] tests.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::PI;

use crate::tank::{Tank, TankParams};

pub(super) const WAVE_SPEED: f64 = 1.0;
pub(super) const SPACING: f64 = 0.01;
pub(super) const COURANT: f64 = 0.5;
pub(super) const DT: f64 = COURANT * SPACING / WAVE_SPEED;
pub(super) const MODE_PERIODS: usize = 100;

/// Builds a closed reflecting tank (`absorbing_width = 0`) with the standard
/// test wave speed, spacing, and Courant number (`c = 1 m/s`, `h = 0.01 m`,
/// `C = 0.5`).
pub(super) fn closed_tank(width: f64, height: f64) -> Tank {
    Tank::new(TankParams {
        width,
        height,
        spacing: SPACING,
        wave_speed: WAVE_SPEED,
        dt: DT,
        absorbing_width: 0.0,
    })
    .unwrap_or_else(|e| panic!("{e}"))
}

/// Effective Dirichlet cavity lengths `(Lx, Ly)` read from the tank's grid
/// dimensions (border cells `i = 0, nx - 1` and `j = 0, ny - 1` hold `u = 0`).
pub(super) fn effective_extents(tank: &Tank) -> (f64, f64) {
    let h = tank.params().spacing;
    ((tank.nx() - 1) as f64 * h, (tank.ny() - 1) as f64 * h)
}

/// Eigenvalue `h²λ_mn` of the tank's nine-point isotropic Laplacian acting on
/// `sin(m·π·x/Lx)·sin(n·π·y/Ly)`.
pub(super) fn nine_point_eigenvalue(m: usize, n: usize, h: f64, lx: f64, ly: f64) -> f64 {
    let a = m as f64 * PI * h / lx;
    let b = n as f64 * PI * h / ly;
    let ca = a.cos();
    let cb = b.cos();
    (2.0 / 3.0) * (2.0 * ca + 2.0 * cb) + (1.0 / 6.0) * (4.0 * ca * cb) - 10.0 / 3.0
}

/// Discrete mode shape `φ_mn(i, j) = sin(m·π·i/(nx-1))·sin(n·π·j/(ny-1))`,
/// identically zero on the Dirichlet border.
pub(super) fn mode_shape(nx: usize, ny: usize, m: usize, n: usize) -> Vec<f64> {
    let mut phi = vec![0.0_f64; nx * ny];
    let kx = m as f64 * PI / (nx - 1) as f64;
    let ky = n as f64 * PI / (ny - 1) as f64;
    for j in 1..ny - 1 {
        let sy = (j as f64 * ky).sin();
        let row = j * nx;
        for i in 1..nx - 1 {
            phi[row + i] = (i as f64 * kx).sin() * sy;
        }
    }
    phi
}

/// Inner product `Σ field[k] · shape[k]` projecting a tank field onto a mode.
pub(super) fn project_mode(field: &[f64], shape: &[f64]) -> f64 {
    field.iter().zip(shape).map(|(u, s)| u * s).sum()
}

/// Evaluates the Hann-windowed DFT magnitude of `samples` (sampled every `dt`)
/// at frequency `freq_hz`.
pub(super) fn windowed_dft_magnitude(samples: &[f64], dt: f64, freq_hz: f64) -> f64 {
    let n = samples.len();
    let denom = (n - 1).max(1) as f64;
    let omega_dt = 2.0 * PI * freq_hz * dt;
    let mut re = 0.0_f64;
    let mut im = 0.0_f64;
    for (k, &x) in samples.iter().enumerate() {
        let w = 0.5 * (1.0 - (2.0 * PI * k as f64 / denom).cos());
        let wx = w * x;
        let phase = omega_dt * k as f64;
        re += wx * phase.cos();
        im -= wx * phase.sin();
    }
    (re * re + im * im).sqrt()
}

/// Evaluates `windowed_dft_magnitude` on a uniform `bins`-interval grid over
/// `[f_min, f_max]`, returning `(best_frequency_hz, bin_step_hz)`.
fn coarse_peak_frequency(
    samples: &[f64],
    dt: f64,
    f_min: f64,
    f_max: f64,
    bins: usize,
) -> (f64, f64) {
    let df = (f_max - f_min) / bins as f64;
    let mut best_f = f_min;
    let mut best_mag = -1.0_f64;
    for b in 0..=bins {
        let f = f_min + b as f64 * df;
        let mag = windowed_dft_magnitude(samples, dt, f);
        if mag > best_mag {
            best_mag = mag;
            best_f = f;
        }
    }
    (best_f, df)
}

/// Refines a spectral peak bracket `[lo, hi]` (Hz) via 32 iterations of
/// golden-section search on `windowed_dft_magnitude`.
fn golden_section_peak(samples: &[f64], dt: f64, mut lo: f64, mut hi: f64) -> f64 {
    let inv_phi = 0.5 * (5.0_f64.sqrt() - 1.0);
    let mut x1 = hi - inv_phi * (hi - lo);
    let mut x2 = lo + inv_phi * (hi - lo);
    let mut f1 = windowed_dft_magnitude(samples, dt, x1);
    let mut f2 = windowed_dft_magnitude(samples, dt, x2);
    for _ in 0..32 {
        if f1 < f2 {
            lo = x1;
            x1 = x2;
            f1 = f2;
            x2 = lo + inv_phi * (hi - lo);
            f2 = windowed_dft_magnitude(samples, dt, x2);
        } else {
            hi = x2;
            x2 = x1;
            f2 = f1;
            x1 = hi - inv_phi * (hi - lo);
            f1 = windowed_dft_magnitude(samples, dt, x1);
        }
    }
    0.5 * (lo + hi)
}

/// Locates the dominant spectral peak frequency of `samples` in
/// `[f_min, f_max]` (Hz) via a coarse grid scan followed by golden-section
/// refinement.
pub(super) fn spectral_peak_hz(samples: &[f64], dt: f64, f_min: f64, f_max: f64) -> f64 {
    let (best_f, df) = coarse_peak_frequency(samples, dt, f_min, f_max, 280);
    let lo = (best_f - df).max(f_min);
    let hi = (best_f + df).min(f_max);
    golden_section_peak(samples, dt, lo, hi)
}
