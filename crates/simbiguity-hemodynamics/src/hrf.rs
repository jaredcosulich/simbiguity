//! Canonical hemodynamic response function (HRF), gamma-variate variant,
//! linear convolution for event/block designs, and ridge-regularised
//! least-squares deconvolution.
//!
//! All transcendentals use [`simbiguity_math::float`] so outputs are
//! bit-identical across x86, ARM and WebAssembly.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_math::float;
use simbiguity_math::linsolve::lu_solve;
use simbiguity_math::mat::DenseMatrix;

use crate::error::{
    check_non_negative, check_positive_param, check_positive_step, check_positive_tc,
    HemodynamicsError,
};

/// Lanczos coefficients (`g = 7`, `n = 9`) for `ln Γ(z)` with `Re(z) > 0`.
const LANCZOS_G: f64 = 7.0;
const LANCZOS_COEFFS: [f64; 9] = [
    0.999_999_999_999_809_9,
    676.520_368_121_885_1,
    -1_259.139_216_722_402_8,
    771.323_428_777_653_1,
    -176.615_029_162_140_6,
    12.507_343_278_686_905,
    -0.138_571_095_265_720_12,
    9.984_369_578_019_572e-6,
    1.505_632_735_149_311_6e-7,
];

/// Natural logarithm of the Gamma function `ln Γ(x)` for positive finite `x`.
///
/// Uses the deterministic Lanczos approximation (`g = 7`) built solely on
/// [`simbiguity_math::float`]. Returns `f64::NAN` for `x <= 0` or non-finite inputs.
pub fn ln_gamma(x: f64) -> f64 {
    if !x.is_finite() || x <= 0.0 {
        return f64::NAN;
    }
    if x < 0.5 {
        let sin_pi_x = float::sin(PI * x);
        return float::ln(PI / sin_pi_x) - ln_gamma(1.0 - x);
    }
    let z = x - 1.0;
    let mut acc = LANCZOS_COEFFS[0];
    for (i, &c) in LANCZOS_COEFFS.iter().enumerate().skip(1) {
        acc += c / (z + i as f64);
    }
    let t = z + LANCZOS_G + 0.5;
    0.5 * float::ln(2.0 * PI) + (z + 0.5) * float::ln(t) - t + float::ln(acc)
}

/// Probability density of the Gamma distribution `g(t; shape, dispersion)`:
///
/// `g(t) = t^(shape - 1) * exp(-t / dispersion) / (dispersion^shape * Γ(shape))`
///
/// Returns `0.0` for `t <= 0.0`, or if `shape <= 0.0` or `dispersion <= 0.0`.
pub fn gamma_pdf(t: f64, shape: f64, dispersion: f64) -> f64 {
    if !t.is_finite() || t <= 0.0 || shape <= 0.0 || dispersion <= 0.0 {
        return 0.0;
    }
    let log_val = (shape - 1.0) * float::ln(t)
        - t / dispersion
        - shape * float::ln(dispersion)
        - ln_gamma(shape);
    float::exp(log_val)
}

/// Parameters for the SPM canonical double-gamma HRF:
///
/// `h(t) = g(t - onset; peak_shape, peak_dispersion) - g(t - onset; undershoot_shape, undershoot_dispersion) / ratio`
///
/// With the SPM defaults (`peak_shape = 6`, `undershoot_shape = 16`,
/// `peak_dispersion = 1 s`, `undershoot_dispersion = 1 s`, `ratio = 6`),
/// the kernel peaks near 5 s, reaches its undershoot minimum near 15.5 s, and
/// integrates to `1 - 1/6 = 5/6 ≈ 0.8333`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanonicalHrfParams {
    /// Shape parameter of the positive response gamma (default `6.0`).
    pub peak_shape: f64,
    /// Shape parameter of the post-stimulus undershoot gamma (default `16.0`).
    pub undershoot_shape: f64,
    /// Dispersion (scale time constant in seconds) of the response gamma (default `1.0` s).
    pub peak_dispersion_s: f64,
    /// Dispersion (scale time constant in seconds) of the undershoot gamma (default `1.0` s).
    pub undershoot_dispersion_s: f64,
    /// Ratio of response amplitude to undershoot amplitude (default `6.0`, i.e. undershoot weight `1/6`).
    pub ratio: f64,
    /// Onset delay before the response begins, in seconds (default `0.0` s).
    pub onset_s: f64,
}

impl Default for CanonicalHrfParams {
    fn default() -> Self {
        Self::spm()
    }
}

impl CanonicalHrfParams {
    /// Standard SPM canonical double-gamma parameters (peak shape 6, undershoot 16, ratio 6).
    pub const fn spm() -> Self {
        Self {
            peak_shape: 6.0,
            undershoot_shape: 16.0,
            peak_dispersion_s: 1.0,
            undershoot_dispersion_s: 1.0,
            ratio: 6.0,
            onset_s: 0.0,
        }
    }

    /// Validates and constructs custom canonical double-gamma parameters.
    pub fn try_new(
        peak_shape: f64,
        undershoot_shape: f64,
        peak_dispersion_s: f64,
        undershoot_dispersion_s: f64,
        ratio: f64,
        onset_s: f64,
    ) -> Result<Self, HemodynamicsError> {
        Ok(Self {
            peak_shape: check_positive_param("peak_shape", peak_shape)?,
            undershoot_shape: check_positive_param("undershoot_shape", undershoot_shape)?,
            peak_dispersion_s: check_positive_tc("peak_dispersion_s", peak_dispersion_s)?,
            undershoot_dispersion_s: check_positive_tc(
                "undershoot_dispersion_s",
                undershoot_dispersion_s,
            )?,
            ratio: check_positive_param("ratio", ratio)?,
            onset_s: check_non_negative("onset_s", onset_s)?,
        })
    }
}

/// Parameters for a single-gamma (gamma-variate) hemodynamic response function:
///
/// `h(t) = scale * g(t - onset; shape, dispersion)`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GammaVariateParams {
    /// Gamma shape parameter (default `8.6`, Cohen 1997).
    pub shape: f64,
    /// Gamma dispersion time constant in seconds (default `0.547` s, Cohen 1997).
    pub dispersion_s: f64,
    /// Onset delay in seconds (default `0.0` s).
    pub onset_s: f64,
    /// Overall gain multiplier (default `1.0`).
    pub scale: f64,
}

impl Default for GammaVariateParams {
    fn default() -> Self {
        Self::cohen()
    }
}

impl GammaVariateParams {
    /// Cohen (1997) gamma-variate HRF parameters (`shape = 8.6`, `dispersion = 0.547 s`).
    pub const fn cohen() -> Self {
        Self {
            shape: 8.6,
            dispersion_s: 0.547,
            onset_s: 0.0,
            scale: 1.0,
        }
    }

    /// Validates and constructs custom gamma-variate parameters.
    pub fn try_new(
        shape: f64,
        dispersion_s: f64,
        onset_s: f64,
        scale: f64,
    ) -> Result<Self, HemodynamicsError> {
        Ok(Self {
            shape: check_positive_param("shape", shape)?,
            dispersion_s: check_positive_tc("dispersion_s", dispersion_s)?,
            onset_s: check_non_negative("onset_s", onset_s)?,
            scale: check_positive_param("scale", scale)?,
        })
    }
}

/// A brief neural event (impulse) at time `onset_s` with integrated strength `amplitude`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NeuralEvent {
    /// Event onset time in seconds (`>= 0`).
    pub onset_s: f64,
    /// Integrated impulse strength (area under the delta spike).
    pub amplitude: f64,
}

/// A sustained neural block (boxcar) over `[onset_s, onset_s + duration_s)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NeuralBlock {
    /// Block start time in seconds (`>= 0`).
    pub onset_s: f64,
    /// Block duration in seconds (`> 0`).
    pub duration_s: f64,
    /// Neural activity level during the block.
    pub amplitude: f64,
}

/// Linear hemodynamic response function kernel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hrf {
    /// SPM canonical double-gamma HRF (positive peak plus post-stimulus undershoot).
    Canonical(CanonicalHrfParams),
    /// Single-lobe gamma-variate HRF (no undershoot).
    GammaVariate(GammaVariateParams),
}

impl Default for Hrf {
    fn default() -> Self {
        Self::canonical()
    }
}

impl Hrf {
    /// The SPM canonical double-gamma HRF (peak 6, undershoot 16, ratio 1/6).
    pub const fn canonical() -> Self {
        Self::Canonical(CanonicalHrfParams::spm())
    }

    /// The Cohen (1997) gamma-variate HRF.
    pub const fn gamma_variate() -> Self {
        Self::GammaVariate(GammaVariateParams::cohen())
    }

    /// Evaluates the HRF impulse response at time `t_s` seconds after a stimulus.
    pub fn eval(&self, t_s: f64) -> f64 {
        match *self {
            Self::Canonical(p) => {
                let dt = t_s - p.onset_s;
                if dt <= 0.0 {
                    return 0.0;
                }
                let peak = gamma_pdf(dt, p.peak_shape, p.peak_dispersion_s);
                let under = gamma_pdf(dt, p.undershoot_shape, p.undershoot_dispersion_s);
                peak - under / p.ratio
            }
            Self::GammaVariate(p) => {
                let dt = t_s - p.onset_s;
                if dt <= 0.0 {
                    return 0.0;
                }
                p.scale * gamma_pdf(dt, p.shape, p.dispersion_s)
            }
        }
    }

    /// Samples the HRF on `[0, duration_s]` at uniform step `dt_s` seconds.
    pub fn sample(&self, dt_s: f64, duration_s: f64) -> Result<Vec<f64>, HemodynamicsError> {
        let dt = check_positive_step(dt_s)?;
        let dur = check_positive_param("duration_s", duration_s)?;
        let n = (float::floor(dur / dt) as usize) + 1;
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            out.push(self.eval(i as f64 * dt));
        }
        Ok(out)
    }

    /// Convolves a set of brief neural events with this HRF over `[0, duration_s]`.
    pub fn convolve_events(
        &self,
        events: &[NeuralEvent],
        dt_s: f64,
        duration_s: f64,
    ) -> Result<Vec<f64>, HemodynamicsError> {
        let stimulus = build_event_train(events, dt_s, duration_s)?;
        let kernel = self.sample(dt_s, duration_s)?;
        convolve(&stimulus, &kernel, dt_s)
    }

    /// Convolves a set of sustained neural blocks with this HRF over `[0, duration_s]`.
    pub fn convolve_blocks(
        &self,
        blocks: &[NeuralBlock],
        dt_s: f64,
        duration_s: f64,
    ) -> Result<Vec<f64>, HemodynamicsError> {
        let stimulus = build_block_design(blocks, dt_s, duration_s)?;
        let kernel = self.sample(dt_s, duration_s)?;
        convolve(&stimulus, &kernel, dt_s)
    }
}

/// Rasterises discrete neural events onto a uniform time grid `[0, duration_s]`.
///
/// Each event adds `amplitude / dt_s` to its nearest sample so that discrete
/// convolution `dt_s * sum(u * h)` preserves the event's integrated area `amplitude`.
pub fn build_event_train(
    events: &[NeuralEvent],
    dt_s: f64,
    duration_s: f64,
) -> Result<Vec<f64>, HemodynamicsError> {
    let dt = check_positive_step(dt_s)?;
    let dur = check_positive_param("duration_s", duration_s)?;
    let n = (float::floor(dur / dt) as usize) + 1;
    let mut train = vec![0.0; n];
    for ev in events {
        if !ev.onset_s.is_finite() || !ev.amplitude.is_finite() {
            return Err(HemodynamicsError::NonFiniteInput);
        }
        if ev.onset_s < 0.0 {
            return Err(HemodynamicsError::NegativeParameter {
                name: "onset_s",
                value: ev.onset_s,
            });
        }
        let idx = float::round(ev.onset_s / dt) as usize;
        if idx < n {
            train[idx] += ev.amplitude / dt;
        }
    }
    Ok(train)
}

/// Rasterises sustained boxcar blocks onto a uniform time grid `[0, duration_s]`.
pub fn build_block_design(
    blocks: &[NeuralBlock],
    dt_s: f64,
    duration_s: f64,
) -> Result<Vec<f64>, HemodynamicsError> {
    let dt = check_positive_step(dt_s)?;
    let dur = check_positive_param("duration_s", duration_s)?;
    let n = (float::floor(dur / dt) as usize) + 1;
    let mut signal = vec![0.0; n];
    for b in blocks {
        if !b.onset_s.is_finite() || !b.duration_s.is_finite() || !b.amplitude.is_finite() {
            return Err(HemodynamicsError::NonFiniteInput);
        }
        check_non_negative("onset_s", b.onset_s)?;
        check_positive_param("duration_s", b.duration_s)?;
        let end = b.onset_s + b.duration_s;
        for (i, slot) in signal.iter_mut().enumerate() {
            let t = i as f64 * dt;
            if t >= b.onset_s && t < end {
                *slot += b.amplitude;
            }
        }
    }
    Ok(signal)
}

/// Causal linear convolution `y[n] = dt_s * sum_{k=0..min(n, M-1)} stimulus[n - k] * kernel[k]`.
///
/// The output has the same length as `stimulus`.
pub fn convolve(
    stimulus: &[f64],
    kernel: &[f64],
    dt_s: f64,
) -> Result<Vec<f64>, HemodynamicsError> {
    let dt = check_positive_step(dt_s)?;
    if stimulus.is_empty() || kernel.is_empty() {
        return Err(HemodynamicsError::EmptySignal);
    }
    if stimulus.iter().any(|x| !x.is_finite()) || kernel.iter().any(|x| !x.is_finite()) {
        return Err(HemodynamicsError::NonFiniteInput);
    }
    let n = stimulus.len();
    let m = kernel.len();
    let mut out = vec![0.0; n];
    for i in 0..n {
        let mut sum = 0.0;
        let max_k = (i + 1).min(m);
        for k in 0..max_k {
            sum += stimulus[i - k] * kernel[k];
        }
        out[i] = sum * dt;
    }
    Ok(out)
}

/// Deconvolves an observed hemodynamic response `observed` given `kernel` by
/// Tikhonov-regularised least squares:
///
/// `(H^T H + lambda * I) u = H^T y`
///
/// where `H` is the lower-triangular causal convolution matrix with step `dt_s`
/// and `lambda >= 0` is the ridge regularisation weight. Solved via
/// [`simbiguity_math::linsolve::lu_solve`].
pub fn deconvolve(
    observed: &[f64],
    kernel: &[f64],
    dt_s: f64,
    lambda: f64,
) -> Result<Vec<f64>, HemodynamicsError> {
    let dt = check_positive_step(dt_s)?;
    let reg = check_non_negative("lambda", lambda)?;
    if observed.is_empty() || kernel.is_empty() {
        return Err(HemodynamicsError::EmptySignal);
    }
    if observed.iter().any(|x| !x.is_finite()) || kernel.iter().any(|x| !x.is_finite()) {
        return Err(HemodynamicsError::NonFiniteInput);
    }
    let n = observed.len();
    let m = kernel.len();

    // Build normal equations A = H^T H + lambda I and rhs = H^T y directly.
    let mut normal = DenseMatrix::zeros(n, n);
    let mut rhs = vec![0.0; n];

    for i in 0..n {
        // Row i of H has H[i, j] = dt * kernel[i - j] for max(0, i+1-m) <= j <= i.
        let j_start = (i + 1).saturating_sub(m);
        let y_i = observed[i];
        for j in j_start..=i {
            let h_ij = dt * kernel[i - j];
            rhs[j] += h_ij * y_i;
            for k in j..=i {
                let h_ik = dt * kernel[i - k];
                let prod = h_ij * h_ik;
                normal[(j, k)] += prod;
                if k != j {
                    normal[(k, j)] += prod;
                }
            }
        }
    }
    for j in 0..n {
        normal[(j, j)] += reg;
    }

    lu_solve(&normal, &rhs).map_err(|_| HemodynamicsError::SingularSystem)
}
