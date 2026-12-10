//! RBJ Audio EQ Cookbook biquad filters, Butterworth cascades, and zero-phase
//! forward-backward filtering (`filtfilt`).
//!
//! Every coefficient is computed from [`simbiguity_math::float`] so filter
//! responses are bit-identical across native targets and WebAssembly.

use alloc::vec::Vec;
use core::f64::consts::{FRAC_1_SQRT_2, PI, TAU};

use simbiguity_math::{float, Complex};

use crate::error::{validate_rate, validate_samples, SignalError};

/// Quality factor `Q = 1 / √2` for a maximally flat 2nd-order Butterworth
/// biquad section.
pub const BUTTERWORTH_Q: f64 = FRAC_1_SQRT_2;

/// A second-order IIR (biquad) filter implemented in Direct Form II Transposed:
///
/// ```text
/// y[n] = b0 * x[n] + b1 * x[n-1] + b2 * x[n-2] - a1 * y[n-1] - a2 * y[n-2]
/// ```
///
/// Coefficients are normalised so `a0 = 1`.
#[derive(Debug, Clone, PartialEq)]
pub struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    /// Builds a biquad directly from normalised coefficients (`a0 = 1`).
    pub fn from_coefficients(
        b0: f64,
        b1: f64,
        b2: f64,
        a1: f64,
        a2: f64,
    ) -> Result<Self, SignalError> {
        if !(b0.is_finite() && b1.is_finite() && b2.is_finite() && a1.is_finite() && a2.is_finite())
        {
            return Err(SignalError::InvalidParameter(
                "biquad coefficients must be finite",
            ));
        }
        Ok(Self {
            b0,
            b1,
            b2,
            a1,
            a2,
            z1: 0.0,
            z2: 0.0,
        })
    }

    /// 2nd-order RBJ low-pass filter at `cutoff_hz` with quality factor `q`.
    ///
    /// Pass [`BUTTERWORTH_Q`] (`1 / √2`) for a maximally flat Butterworth
    /// response whose gain at `cutoff_hz` is `1 / √2 ≈ 0.7071` (−3.01 dB).
    pub fn low_pass(rate_hz: f64, cutoff_hz: f64, q: f64) -> Result<Self, SignalError> {
        let (cos_w0, alpha) = validate_biquad_params(rate_hz, cutoff_hz, q)?;
        let one_minus_cos = 1.0 - cos_w0;
        let b0 = 0.5 * one_minus_cos;
        let b1 = one_minus_cos;
        let b2 = 0.5 * one_minus_cos;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha;
        Ok(Self::normalised(b0, b1, b2, a0, a1, a2))
    }

    /// 2nd-order RBJ high-pass filter at `cutoff_hz` with quality factor `q`.
    pub fn high_pass(rate_hz: f64, cutoff_hz: f64, q: f64) -> Result<Self, SignalError> {
        let (cos_w0, alpha) = validate_biquad_params(rate_hz, cutoff_hz, q)?;
        let one_plus_cos = 1.0 + cos_w0;
        let b0 = 0.5 * one_plus_cos;
        let b1 = -one_plus_cos;
        let b2 = 0.5 * one_plus_cos;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha;
        Ok(Self::normalised(b0, b1, b2, a0, a1, a2))
    }

    /// 2nd-order RBJ constant-0-dB-peak band-pass filter centred at `center_hz`
    /// with quality factor `q` (`Q = center_hz / bandwidth_hz`).
    pub fn band_pass(rate_hz: f64, center_hz: f64, q: f64) -> Result<Self, SignalError> {
        let (cos_w0, alpha) = validate_biquad_params(rate_hz, center_hz, q)?;
        let b0 = alpha;
        let b1 = 0.0;
        let b2 = -alpha;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha;
        Ok(Self::normalised(b0, b1, b2, a0, a1, a2))
    }

    /// 2nd-order RBJ notch (band-stop) filter rejecting `center_hz` with
    /// quality factor `q` (e.g. `center_hz = 50.0, q = 30.0` for mains hum).
    pub fn notch(rate_hz: f64, center_hz: f64, q: f64) -> Result<Self, SignalError> {
        let (cos_w0, alpha) = validate_biquad_params(rate_hz, center_hz, q)?;
        let b0 = 1.0;
        let b1 = -2.0 * cos_w0;
        let b2 = 1.0;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha;
        Ok(Self::normalised(b0, b1, b2, a0, a1, a2))
    }

    fn normalised(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Self {
        let inv_a0 = 1.0 / a0;
        Self {
            b0: b0 * inv_a0,
            b1: b1 * inv_a0,
            b2: b2 * inv_a0,
            a1: a1 * inv_a0,
            a2: a2 * inv_a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    /// Returns the normalised coefficients `(b0, b1, b2, a1, a2)`.
    pub fn coefficients(&self) -> (f64, f64, f64, f64, f64) {
        (self.b0, self.b1, self.b2, self.a1, self.a2)
    }

    /// Clears the internal delay registers to zero.
    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    /// Sets internal delay registers to the DC steady state for constant input `x0`,
    /// minimising start-up transients when filtering finite signals.
    pub(crate) fn set_steady_state(&mut self, x0: f64) {
        let denom = 1.0 + self.a1 + self.a2;
        if float::abs(denom) <= 1e-12 {
            self.reset();
            return;
        }
        let y0 = ((self.b0 + self.b1 + self.b2) / denom) * x0;
        self.z2 = self.b2 * x0 - self.a2 * y0;
        self.z1 = self.b1 * x0 - self.a1 * y0 + self.z2;
    }

    /// Processes a single sample, updating the filter's internal state.
    #[inline]
    pub fn process_sample(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    /// Filters a slice of samples, advancing internal state across the call.
    pub fn process(&mut self, samples: &[f64]) -> Result<Vec<f64>, SignalError> {
        validate_samples(samples)?;
        let mut out = Vec::with_capacity(samples.len());
        for &x in samples {
            out.push(self.process_sample(x));
        }
        Ok(out)
    }

    /// Filters a slice of samples starting from a fresh zeroed copy of this biquad.
    pub fn apply(&self, samples: &[f64]) -> Result<Vec<f64>, SignalError> {
        let mut copy = self.clone();
        copy.reset();
        copy.process(samples)
    }

    /// Evaluates the complex frequency response `H(e^{j 2π f / fs})` at `freq_hz`.
    pub fn frequency_response(&self, freq_hz: f64, rate_hz: f64) -> Result<Complex, SignalError> {
        let nyq = validate_rate(rate_hz)?;
        if !freq_hz.is_finite() || freq_hz < 0.0 || freq_hz > nyq {
            return Err(SignalError::InvalidCutoff {
                freq_hz,
                nyquist_hz: nyq,
            });
        }
        let w = TAU * freq_hz / rate_hz;
        let (s1, c1) = float::sin_cos(w);
        let (s2, c2) = float::sin_cos(2.0 * w);
        // z^-1 = c1 - j s1, z^-2 = c2 - j s2
        let num = Complex::new(
            self.b0 + self.b1 * c1 + self.b2 * c2,
            -(self.b1 * s1 + self.b2 * s2),
        );
        let den = Complex::new(
            1.0 + self.a1 * c1 + self.a2 * c2,
            -(self.a1 * s1 + self.a2 * s2),
        );
        let den_sq = den.norm_sq();
        if den_sq <= 1e-30 {
            return Ok(Complex::ZERO);
        }
        let prod = num * den.conj();
        Ok(prod.scale(1.0 / den_sq))
    }

    /// Magnitude gain `|H(f)|` at `freq_hz`.
    pub fn gain_at(&self, freq_hz: f64, rate_hz: f64) -> Result<f64, SignalError> {
        Ok(self.frequency_response(freq_hz, rate_hz)?.norm())
    }

    /// Phase response `arg(H(f))` in radians (`[-π, π]`) at `freq_hz`.
    pub fn phase_at(&self, freq_hz: f64, rate_hz: f64) -> Result<f64, SignalError> {
        let h = self.frequency_response(freq_hz, rate_hz)?;
        Ok(float::atan2(h.im, h.re))
    }
}

/// A series cascade of [`Biquad`] sections for higher-order or composite
/// filtering (e.g. a 4th-order Butterworth band-pass or notch + band-pass).
#[derive(Debug, Clone, PartialEq)]
pub struct Cascade {
    stages: Vec<Biquad>,
}

impl Cascade {
    /// Builds a cascade from an ordered list of biquad stages.
    pub fn new(stages: Vec<Biquad>) -> Self {
        Self { stages }
    }

    /// Appends a biquad stage to the end of the cascade.
    pub fn push(&mut self, stage: Biquad) {
        self.stages.push(stage);
    }

    /// Returns the constituent biquad stages in processing order.
    pub fn stages(&self) -> &[Biquad] {
        &self.stages
    }

    /// Even-order (`2, 4, 6, …`) Butterworth low-pass cascade at `cutoff_hz`.
    pub fn butterworth_low_pass(
        rate_hz: f64,
        cutoff_hz: f64,
        order: usize,
    ) -> Result<Self, SignalError> {
        let qs = butterworth_section_qs(order)?;
        let mut stages = Vec::with_capacity(qs.len());
        for q in qs {
            stages.push(Biquad::low_pass(rate_hz, cutoff_hz, q)?);
        }
        Ok(Self { stages })
    }

    /// Even-order (`2, 4, 6, …`) Butterworth high-pass cascade at `cutoff_hz`.
    pub fn butterworth_high_pass(
        rate_hz: f64,
        cutoff_hz: f64,
        order: usize,
    ) -> Result<Self, SignalError> {
        let qs = butterworth_section_qs(order)?;
        let mut stages = Vec::with_capacity(qs.len());
        for q in qs {
            stages.push(Biquad::high_pass(rate_hz, cutoff_hz, q)?);
        }
        Ok(Self { stages })
    }

    /// Band-pass cascade composed of an even-order Butterworth high-pass at
    /// `low_hz` followed by an even-order Butterworth low-pass at `high_hz`.
    pub fn butterworth_band_pass(
        rate_hz: f64,
        low_hz: f64,
        high_hz: f64,
        order: usize,
    ) -> Result<Self, SignalError> {
        let nyq = validate_rate(rate_hz)?;
        if !low_hz.is_finite()
            || !high_hz.is_finite()
            || low_hz <= 0.0
            || low_hz >= high_hz
            || high_hz >= nyq
        {
            return Err(SignalError::InvalidBand {
                low_hz,
                high_hz,
                nyquist_hz: nyq,
            });
        }
        let mut hp = Self::butterworth_high_pass(rate_hz, low_hz, order)?;
        let lp = Self::butterworth_low_pass(rate_hz, high_hz, order)?;
        hp.stages.extend(lp.stages);
        Ok(hp)
    }

    /// Resets all stage delay registers to zero.
    pub fn reset(&mut self) {
        for stage in &mut self.stages {
            stage.reset();
        }
    }

    /// Processes a single sample through every stage in order.
    #[inline]
    pub fn process_sample(&mut self, mut x: f64) -> f64 {
        for stage in &mut self.stages {
            x = stage.process_sample(x);
        }
        x
    }

    /// Filters a slice of samples, advancing stage state across the call.
    pub fn process(&mut self, samples: &[f64]) -> Result<Vec<f64>, SignalError> {
        validate_samples(samples)?;
        let mut out = Vec::with_capacity(samples.len());
        for &x in samples {
            out.push(self.process_sample(x));
        }
        Ok(out)
    }

    /// Filters a slice of samples starting from a fresh zeroed copy of the cascade.
    pub fn apply(&self, samples: &[f64]) -> Result<Vec<f64>, SignalError> {
        let mut copy = self.clone();
        copy.reset();
        copy.process(samples)
    }

    /// Evaluates the product of all stage frequency responses at `freq_hz`.
    pub fn frequency_response(&self, freq_hz: f64, rate_hz: f64) -> Result<Complex, SignalError> {
        let _nyq = validate_rate(rate_hz)?;
        let mut total = Complex::ONE;
        for stage in &self.stages {
            total *= stage.frequency_response(freq_hz, rate_hz)?;
        }
        Ok(total)
    }

    /// Magnitude gain `|H(f)|` of the full cascade at `freq_hz`.
    pub fn gain_at(&self, freq_hz: f64, rate_hz: f64) -> Result<f64, SignalError> {
        Ok(self.frequency_response(freq_hz, rate_hz)?.norm())
    }

    /// Phase response `arg(H(f))` in radians (`[-π, π]`) at `freq_hz`.
    pub fn phase_at(&self, freq_hz: f64, rate_hz: f64) -> Result<f64, SignalError> {
        let h = self.frequency_response(freq_hz, rate_hz)?;
        Ok(float::atan2(h.im, h.re))
    }
}

/// Applies a [`Cascade`] forward and then backward to achieve zero phase
/// distortion (`H_eff(f) = |H(f)|²`).
///
/// Uses odd-reflection edge padding and per-stage DC steady-state
/// initialisation so start and end transients are suppressed.
pub fn filtfilt(cascade: &Cascade, samples: &[f64]) -> Result<Vec<f64>, SignalError> {
    validate_samples(samples)?;
    if cascade.stages.is_empty() {
        return Ok(samples.to_vec());
    }

    let n = samples.len();
    let max_pad = n.saturating_sub(1);
    let desired_pad = 3 * (2 * cascade.stages.len() + 1);
    let pad = desired_pad.min(max_pad);

    let mut padded = Vec::with_capacity(n + 2 * pad);
    // Odd reflection at the left edge: 2*x[0] - x[pad], ..., 2*x[0] - x[1].
    let x0 = samples[0];
    for k in (1..=pad).rev() {
        padded.push(2.0 * x0 - samples[k]);
    }
    padded.extend_from_slice(samples);
    // Odd reflection at the right edge: 2*x[n-1] - x[n-2], ..., 2*x[n-1] - x[n-1-pad].
    let xn = samples[n - 1];
    for k in 1..=pad {
        padded.push(2.0 * xn - samples[n - 1 - k]);
    }

    // Forward pass, stage by stage, each initialised to the edge DC steady state.
    let mut forward = padded;
    for stage in &cascade.stages {
        let mut s = stage.clone();
        s.set_steady_state(forward[0]);
        for v in &mut forward {
            *v = s.process_sample(*v);
        }
    }

    // Reverse, run backward pass, then reverse back.
    forward.reverse();
    let mut backward = forward;
    for stage in &cascade.stages {
        let mut s = stage.clone();
        s.set_steady_state(backward[0]);
        for v in &mut backward {
            *v = s.process_sample(*v);
        }
    }
    backward.reverse();

    Ok(backward[pad..pad + n].to_vec())
}

/// Convenience wrapper for zero-phase forward-backward filtering with a single
/// [`Biquad`].
pub fn filtfilt_biquad(biquad: &Biquad, samples: &[f64]) -> Result<Vec<f64>, SignalError> {
    let cascade = Cascade::new(alloc::vec![biquad.clone()]);
    filtfilt(&cascade, samples)
}

fn validate_biquad_params(rate_hz: f64, freq_hz: f64, q: f64) -> Result<(f64, f64), SignalError> {
    let nyq = validate_rate(rate_hz)?;
    if !freq_hz.is_finite() || freq_hz <= 0.0 || freq_hz >= nyq {
        return Err(SignalError::InvalidCutoff {
            freq_hz,
            nyquist_hz: nyq,
        });
    }
    if !q.is_finite() || q <= 0.0 {
        return Err(SignalError::InvalidQ(q));
    }
    let w0 = TAU * freq_hz / rate_hz;
    let (sin_w0, cos_w0) = float::sin_cos(w0);
    let alpha = sin_w0 / (2.0 * q);
    Ok((cos_w0, alpha))
}

fn butterworth_section_qs(order: usize) -> Result<Vec<f64>, SignalError> {
    if order == 0 || order % 2 != 0 {
        return Err(SignalError::InvalidOrder(order));
    }
    let sections = order / 2;
    let mut qs = Vec::with_capacity(sections);
    for k in 0..sections {
        let angle = PI * ((2 * k + 1) as f64) / ((2 * order) as f64);
        let q = 1.0 / (2.0 * float::cos(angle));
        qs.push(q);
    }
    Ok(qs)
}
