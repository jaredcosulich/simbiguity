//! # simbiguity-signals
//!
//! A Layer-1 (`Foundation`) signal-processing toolkit shared across engines
//! and demos: sampling and aliasing, RBJ Audio EQ Cookbook biquad filters and
//! zero-phase `filtfilt`, Welch power spectra normalised by Parseval's
//! theorem, event-locked epoching and trial averaging, synchrony measures
//! (cross-correlation, coherence, Hilbert analytic signal and phase-locking
//! value), and Universal Brain Model robust scaling with spike clipping.
//!
//! Every function accepts plain `&[f64]` slices and an explicit sampling rate
//! in hertz (`rate_hz`), returning `Result<_, SignalError>` instead of
//! panicking on bad parameters. A lightweight [`Signal`] struct is provided
//! for convenience when carrying a trace together with its sampling rate.
//!
//! All trigonometric and transcendental operations go through
//! [`simbiguity_math::float`] and [`simbiguity_math::fft`], so results are
//! bit-identical across native x86/ARM and WebAssembly.

#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;

use alloc::vec::Vec;

pub mod epochs;
pub mod error;
pub mod filter;
pub mod sampling;
pub mod scaling;
pub mod spectrum;
pub mod sync;

pub use epochs::{average_epochs, baseline_correct, extract_epochs, extract_epochs_samples, rms};
pub use error::SignalError;
pub use filter::{filtfilt, filtfilt_biquad, Biquad, Cascade, BUTTERWORTH_Q};
pub use sampling::{alias_frequency, nyquist_hz, resample, sample_sine};
pub use scaling::{iqr, median, quantile, robust_scale};
pub use spectrum::{
    band_power, default_welch_segment_len, peak_frequency, peak_frequency_in_band, total_power,
    welch_psd, welch_psd_with_window, window_weights, Psd, Window,
};
pub use sync::{
    analytic_signal, coherence, cross_correlation, instantaneous_amplitude, instantaneous_phase,
    phase_locking_value, plv_from_phases, Coherence,
};

/// A uniformly sampled real-valued signal paired with its sampling rate in Hz.
#[derive(Debug, Clone, PartialEq)]
pub struct Signal {
    /// Uniform sampling rate in hertz (`> 0`).
    pub rate_hz: f64,
    /// Ordered finite sample values.
    pub samples: Vec<f64>,
}

impl Signal {
    /// Constructs a validated [`Signal`], rejecting non-positive rates, empty
    /// slices, or non-finite values.
    pub fn new(rate_hz: f64, samples: Vec<f64>) -> Result<Self, SignalError> {
        let _nyq = error::validate_rate(rate_hz)?;
        error::validate_samples(&samples)?;
        Ok(Self { rate_hz, samples })
    }

    /// Nyquist frequency (`rate_hz / 2`) in hertz.
    pub fn nyquist_hz(&self) -> f64 {
        self.rate_hz * 0.5
    }

    /// Total duration (`samples.len() / rate_hz`) in seconds.
    pub fn duration_s(&self) -> f64 {
        (self.samples.len() as f64) / self.rate_hz
    }

    /// Number of samples in the signal.
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    /// Returns `true` if `samples` is empty.
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }
}

#[cfg(test)]
mod butterworth_tests;
#[cfg(test)]
mod spectrum_tone_tests;
#[cfg(test)]
mod tests;
