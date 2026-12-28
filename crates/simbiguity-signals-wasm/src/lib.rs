//! WebAssembly bridge for `simbiguity-signals`.
//!
//! Exposes four flat evaluation entry points (`signals_filter_eval`,
//! `signals_alias_eval`, `signals_epochs_eval`, `signals_sync_eval`) writing
//! into a reusable `f64` output buffer that JavaScript reads with a single
//! `Float64Array` view over linear memory.

#![deny(missing_docs)]
#![allow(static_mut_refs)]
#![allow(clippy::missing_safety_doc)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

mod determinism;
mod eval_epochs_sync;
mod eval_filter_alias;

use eval_epochs_sync::{eval_epochs, eval_sync};
use eval_filter_alias::{eval_alias, eval_filter};

/// Reusable flat `f64` output buffer read by JS via `signals_out_ptr`.
static mut OUT_F64: Vec<f64> = Vec::new();
/// Last error message bytes read by JS via `signals_last_error_ptr`.
static mut LAST_ERR: String = String::new();

unsafe fn fail(msg: impl Into<String>) -> u32 {
    LAST_ERR = msg.into();
    OUT_F64.clear();
    0
}

unsafe fn clear_err() {
    LAST_ERR.clear();
}

/// Browser ABI version spoken by this bridge (`signals_abi_version`).
pub const ABI_VERSION: u32 = 1;

/// Bridge ABI version checked by `site/js/engines/signals.js` on load.
#[no_mangle]
pub extern "C" fn signals_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the flat `f64` output buffer from the most recent evaluation.
#[no_mangle]
pub unsafe extern "C" fn signals_out_ptr() -> *const f64 {
    OUT_F64.as_ptr()
}

/// Number of `f64` values currently stored in the output buffer.
#[no_mangle]
pub unsafe extern "C" fn signals_out_len() -> usize {
    OUT_F64.len()
}

/// Pointer to the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn signals_last_error_ptr() -> *const u8 {
    LAST_ERR.as_ptr()
}

/// Byte length of the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn signals_last_error_len() -> usize {
    LAST_ERR.len()
}

fn signal_error_str(err: &simbiguity_signals::SignalError) -> &'static str {
    use simbiguity_signals::SignalError;
    match err {
        SignalError::EmptySignal => "signal must contain at least one sample",
        SignalError::InvalidSampleRate(_) => "sampling rate must be positive and finite",
        SignalError::InvalidCutoff { .. } => "filter cutoff must lie strictly inside (0, nyquist)",
        SignalError::InvalidBand { .. } => "invalid frequency band",
        SignalError::InvalidQ(_) => "quality factor Q must be positive and finite",
        SignalError::InvalidOrder(_) => "invalid filter order",
        SignalError::InvalidWindowSize(_) => "invalid window or segment length",
        SignalError::LengthMismatch { .. } => "input slice length mismatch",
        SignalError::InvalidEpoch { reason } => reason,
        SignalError::InvalidParameter(msg) => msg,
    }
}

unsafe fn store_result(res: Result<Vec<f64>, simbiguity_signals::SignalError>) -> u32 {
    match res {
        Ok(out) => {
            OUT_F64 = out;
            1
        }
        Err(e) => fail(signal_error_str(&e)),
    }
}

/// Evaluates the synthetic 10 Hz alpha + 50 Hz mains hum + white noise
/// preprocessing pipeline (notch, band-pass, optional zero-phase `filtfilt`,
/// optional Universal Brain Model robust scaling) and Welch PSDs.
///
/// Output layout in `OUT_F64`:
/// - `[0..14]`: `[n_trace, n_bins, rate_hz, raw_peak_hz, filt_peak_hz, raw_alpha_pwr, filt_alpha_pwr, raw_hum_pwr, filt_hum_pwr, corr_raw, corr_filt, raw_total_pwr, filt_total_pwr, notch_50_gain]`
/// - `n_trace`: clean 10 Hz trace window
/// - `n_trace`: raw noisy trace window
/// - `n_trace`: filtered trace window
/// - `n_bins`: Welch PSD frequency axis (Hz)
/// - `n_bins`: raw Welch PSD (units²/Hz)
/// - `n_bins`: filtered Welch PSD (units²/Hz)
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn signals_filter_eval(
    rate_hz: f64,
    hum_amp: f64,
    noise_amp: f64,
    notch_on: u32,
    notch_q: f64,
    bandpass_on: u32,
    bp_low_hz: f64,
    bp_high_hz: f64,
    zero_phase: u32,
    robust_scale_on: u32,
) -> u32 {
    clear_err();
    store_result(eval_filter(
        rate_hz,
        hum_amp,
        noise_amp,
        notch_on != 0,
        notch_q,
        bandpass_on != 0,
        bp_low_hz,
        bp_high_hz,
        zero_phase != 0,
        robust_scale_on != 0,
    ))
}

/// Evaluates sampling and aliasing of a pure `tone_hz` sinusoid sampled at
/// `rate_hz`, returning the continuous true wave, the continuous aliased
/// "ghost" wave, the discrete sample points, and the Welch PSD.
///
/// Output layout in `OUT_F64`:
/// - `[0..8]`: `[n_dense, n_dots, n_bins, tone_hz, rate_hz, nyq_hz, alias_hz, psd_peak_hz]`
/// - `n_dense`: continuous true wave over `0..0.10 s`
/// - `n_dense`: continuous aliased ghost wave over `0..0.10 s` (passes through every sample dot)
/// - `n_dots * 2`: interleaved `[t_s, sample_value]` over `0..0.10 s`
/// - `n_bins`: Welch PSD frequency axis (Hz)
/// - `n_bins`: Welch PSD power (units²/Hz)
#[no_mangle]
pub unsafe extern "C" fn signals_alias_eval(tone_hz: f64, rate_hz: f64) -> u32 {
    clear_err();
    store_result(eval_alias(tone_hz, rate_hz))
}

/// Evaluates event-locked trial averaging of an evoked bump buried in white
/// noise, returning 1-trial, 10-trial, and N-trial averages plus the empirical
/// `1 / √N` noise-shrinkage curve.
///
/// Output layout in `OUT_F64`:
/// - `[0..10]`: `[epoch_len, baseline_len, num_trials, noise_amp, single_rms, ten_rms, avg_rms, theoretical_rms, single_snr, avg_snr]`
/// - `epoch_len`: true evoked waveform (`-0.2 s .. +0.6 s` at 200 Hz)
/// - `epoch_len`: single baseline-corrected trial
/// - `epoch_len`: 10-trial average
/// - `epoch_len`: N-trial average
/// - `8 * 3`: `[k, measured_noise_rms, theoretical_noise_rms]` for `k ∈ [1, 2, 5, 10, 20, 50, 100, 200]`
#[no_mangle]
pub unsafe extern "C" fn signals_epochs_eval(num_trials: u32, noise_amp: f64, seed: u32) -> u32 {
    clear_err();
    store_result(eval_epochs(num_trials, noise_amp, seed))
}

/// Evaluates synchrony between two 10 Hz oscillations with configurable
/// frequency detune, static phase offset, slow phase drift, and independent
/// noise: PLV, instantaneous phase differences, Welch coherence, and
/// cross-correlation.
///
/// Output layout in `OUT_F64`:
/// - `[0..10]`: `[n_trace, n_phase, n_coh, n_xcorr, plv, coh_at_10hz, max_xcorr, max_xcorr_lag_ms, mean_dphi_deg, rate_hz]`
/// - `n_trace`: signal A (1.0 s window)
/// - `n_trace`: signal B (1.0 s window)
/// - `n_phase`: interior instantaneous phase differences `Δφ(t)` in radians
/// - `n_coh`: coherence frequency axis (Hz)
/// - `n_coh`: coherence values `C_xy(f)` in `[0, 1]`
/// - `n_xcorr * 2`: interleaved `[lag_ms, cross_correlation]`
#[no_mangle]
pub unsafe extern "C" fn signals_sync_eval(
    detune_hz: f64,
    phase_offset_deg: f64,
    noise_amp: f64,
    drift_strength: f64,
) -> u32 {
    clear_err();
    store_result(eval_sync(
        detune_hz,
        phase_offset_deg,
        noise_amp,
        drift_strength,
    ))
}

/// Bit-exact 64-bit FNV-1a fingerprint of the last `f64` output buffer, or of
/// the default determinism probe when the buffer is empty.
#[no_mangle]
pub extern "C" fn signals_fingerprint() -> u64 {
    // SAFETY: WASM execution is single-threaded and no mutable borrow of
    // `OUT_F64` is live while hashing this slice.
    let out: &[f64] = unsafe { &OUT_F64 };
    if out.is_empty() {
        determinism::probe(0, 1, 1)
    } else {
        let mut fp = simbiguity_core::Fingerprint::new();
        fp.usize(out.len());
        fp.f64s(out);
        fp.finish()
    }
}

/// Runs a fixed seeded signal-processing evaluation and returns the canonical
/// 64-bit FNV-1a fingerprint of its output samples.
#[no_mangle]
pub extern "C" fn signals_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Verifies deterministic repeatability of the signals probe at `steps + k`
/// and returns its canonical 64-bit FNV-1a fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn signals_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each signals error reaches the page as a fixed sentence with no number
    /// formatting: an empty recording asks for at least one sample, and a
    /// notch filter with Q = 0 (an infinitely wide notch) is refused with
    /// the rule Q must follow.
    #[test]
    fn signal_errors_read_as_plain_sentences() {
        use simbiguity_signals::SignalError;
        assert_eq!(
            signal_error_str(&SignalError::EmptySignal),
            "signal must contain at least one sample"
        );
        assert_eq!(
            signal_error_str(&SignalError::InvalidQ(0.0)),
            "quality factor Q must be positive and finite"
        );
    }

    /// The signals WASM filter evaluator attenuates 50 Hz mains hum by over
    /// 98% and restores strong correlation (`> 0.85`) with the 10 Hz alpha
    /// rhythm.
    #[test]
    fn wasm_filter_eval_recovers_10hz_and_attenuates_50hz_hum() {
        let out = eval_filter(200.0, 1.8, 1.2, true, 30.0, true, 6.0, 18.0, true, false)
            .expect("filter eval succeeds");
        let raw_hum = out[7];
        let filt_hum = out[8];
        let corr_raw = out[9];
        let corr_filt = out[10];
        assert!(
            filt_hum < raw_hum * 0.02,
            "hum should drop sharply: {raw_hum} -> {filt_hum}"
        );
        assert!(
            corr_filt > corr_raw + 0.3,
            "correlation should improve: {corr_raw} -> {corr_filt}"
        );
        assert!(
            corr_filt > 0.85,
            "recovered correlation should exceed 0.85, got {corr_filt}"
        );
    }

    /// The signals WASM alias evaluator folds a 130 Hz tone sampled at 200 Hz
    /// to a 70 Hz ghost frequency matching the Welch spectrum peak.
    #[test]
    fn wasm_alias_eval_folds_130hz_at_200hz_to_70hz() {
        let out = eval_alias(130.0, 200.0).expect("alias eval succeeds");
        assert_eq!(out[5], 100.0); // nyquist
        assert_eq!(out[6], 70.0); // exact alias
        assert!(
            (out[7] - 70.0).abs() <= 2.0,
            "welch peak near 70 Hz, got {}",
            out[7]
        );
    }

    /// The signals WASM epochs evaluator reduces white-noise RMS by
    /// `1 / sqrt(100)` across 100 averaged trials, matching the analytical
    /// `sigma / sqrt(N)` bound.
    #[test]
    fn wasm_epochs_eval_shrinks_noise_with_100_trials() {
        let out = eval_epochs(100, 2.0, 42).expect("epochs eval succeeds");
        let single_rms = out[4];
        let avg_rms = out[6];
        let theory = out[7];
        assert!((theory - 0.2).abs() < 1e-12);
        assert!(
            avg_rms < single_rms * 0.2,
            "100-trial RMS {avg_rms} vs single {single_rms}"
        );
        assert!((avg_rms - theory).abs() < 0.05);
    }

    /// The signals WASM synchrony evaluator reports PLV near 1 for
    /// phase-locked oscillators and below 0.5 for frequency-drifting ones.
    #[test]
    fn wasm_sync_eval_distinguishes_locked_and_drifting() {
        let locked = eval_sync(0.0, 45.0, 0.0, 0.0).expect("locked sync eval");
        let drifting = eval_sync(0.6, 0.0, 0.2, 2.0).expect("drifting sync eval");
        assert!(locked[4] > 0.99, "locked PLV {}", locked[4]);
        assert!(drifting[4] < 0.5, "drifting PLV {}", drifting[4]);
    }

    /// Confirms the exported signals WASM ABI version equals 1 so the
    /// JavaScript bridge contract stays in lockstep.
    #[test]
    fn abi_version_is_one() {
        assert_eq!(signals_abi_version(), 1);
    }
}
