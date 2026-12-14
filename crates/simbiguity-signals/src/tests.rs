use alloc::format;
use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::{FRAC_1_SQRT_2, TAU};

use simbiguity_math::float;

use crate::{
    alias_frequency, analytic_signal, average_epochs, band_power, baseline_correct, coherence,
    cross_correlation, default_welch_segment_len, extract_epochs, extract_epochs_samples, filtfilt,
    filtfilt_biquad, instantaneous_amplitude, instantaneous_phase, iqr, median, nyquist_hz,
    peak_frequency, peak_frequency_in_band, phase_locking_value, plv_from_phases, quantile,
    resample, rms, robust_scale, sample_sine, total_power, welch_psd, welch_psd_with_window,
    window_weights, Biquad, Cascade, Psd, Signal, SignalError, Window, BUTTERWORTH_Q,
};

/// Minimal deterministic PRNG (SplitMix64 + Box-Muller) so `simbiguity-signals`
/// stays a pure Layer-1 Foundation crate with zero dependency on `simbiguity-core`.
struct LocalRng {
    state: u64,
    spare: Option<f64>,
}

impl LocalRng {
    fn new(seed: u64) -> Self {
        Self {
            state: seed,
            spare: None,
        }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_f64(&mut self) -> f64 {
        // Uniform in (0, 1) excluding 0 for safe ln().
        let bits = (self.next_u64() >> 11) | 1;
        (bits as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    fn normal(&mut self) -> f64 {
        if let Some(z) = self.spare.take() {
            return z;
        }
        let u1 = self.next_f64();
        let u2 = self.next_f64();
        let r = float::sqrt(-2.0 * float::ln(u1));
        let (s, c) = float::sin_cos(TAU * u2);
        self.spare = Some(r * s);
        r * c
    }
}

// ── Plan Acceptance Values (all 9 rows) ──────────────────────────────────────

/// Acceptance value: a 130 Hz tone sampled at 200 Hz aliases exactly to 70 Hz and peaks at 70 Hz in Welch PSD.
#[test]
fn tone_above_nyquist_aliases() {
    let f_alias = alias_frequency(130.0, 200.0).expect("valid alias query");
    assert_eq!(f_alias, 70.0);

    // Confirm the discrete sampled sinusoid's Welch PSD also peaks at 70 Hz.
    let rate = 200.0;
    let sig = sample_sine(130.0, 1.0, 0.0, rate, 2000).expect("valid sine");
    let psd = welch_psd(&sig, rate, 256).expect("valid welch");
    let (peak_hz, _) = peak_frequency(&psd).expect("non-empty psd");
    assert!(
        float::abs(peak_hz - 70.0) <= psd.df_hz,
        "expected PSD peak near 70 Hz, got {peak_hz} Hz (df = {})",
        psd.df_hz
    );
}

/// Acceptance value: a 2nd-order Butterworth low-pass at 30 Hz (fs = 200 Hz) has gain 1/sqrt(2) (~0.7071) at cutoff.
#[test]
#[allow(clippy::approx_constant)]
fn butterworth_gain_at_cutoff() {
    let rate = 200.0;
    let cutoff = 30.0;
    let bq = Biquad::low_pass(rate, cutoff, BUTTERWORTH_Q).expect("valid butterworth lp");
    let gain = bq.gain_at(cutoff, rate).expect("valid gain");
    assert!(
        float::abs(gain - 0.7071) <= 0.005,
        "expected gain ~0.7071 at cutoff, got {gain}"
    );
    assert!(
        float::abs(gain - FRAC_1_SQRT_2) < 1e-12,
        "exact RBJ low-pass cutoff gain should equal 1/sqrt(2), got {gain}"
    );

    // Also verify steady-state time-domain amplitude of a 30 Hz unit sine.
    let sig = sample_sine(cutoff, 1.0, 0.0, rate, 1000).expect("valid sine");
    let out = bq.apply(&sig).expect("valid apply");
    let steady_rms = rms(&out[400..]).expect("valid rms");
    let steady_amp = steady_rms * float::sqrt(2.0);
    assert!(
        float::abs(steady_amp - 0.7071) <= 0.005,
        "expected steady-state amplitude ~0.7071, got {steady_amp}"
    );
}

/// Acceptance value: a 50 Hz Q=30 notch at 200 Hz attenuates a unit 50 Hz sine to <= 0.01 steady-state amplitude.
#[test]
fn notch_removes_mains_hum() {
    let rate = 200.0;
    let notch = Biquad::notch(rate, 50.0, 30.0).expect("valid 50 Hz notch");
    let hum = sample_sine(50.0, 1.0, 0.0, rate, 4000).expect("valid 50 Hz sine");
    let out = notch.apply(&hum).expect("valid apply");
    let steady_max = out[3000..]
        .iter()
        .fold(0.0_f64, |m, &x| m.max(float::abs(x)));
    assert!(
        steady_max <= 0.01,
        "expected 50 Hz steady-state amplitude <= 0.01, got {steady_max}"
    );
}

/// Acceptance value: the 50 Hz Q=30 notch leaves a 10 Hz alpha tone essentially untouched (gain 1.0 +- 0.01).
#[test]
fn notch_keeps_alpha() {
    let rate = 200.0;
    let notch = Biquad::notch(rate, 50.0, 30.0).expect("valid 50 Hz notch");
    let gain = notch.gain_at(10.0, rate).expect("valid gain");
    assert!(
        float::abs(gain - 1.0) <= 0.01,
        "expected 50 Hz notch gain at 10 Hz within 1.0 +- 0.01, got {gain}"
    );
}

/// Acceptance value: integrated Welch PSD of a unit 10 Hz sine equals its 0.5 mean square within 1% (Parseval).
#[test]
fn welch_power_matches_parseval() {
    let rate = 200.0;
    let sig = sample_sine(10.0, 1.0, 0.0, rate, 4096).expect("valid sine");
    let psd = welch_psd(&sig, rate, 256).expect("valid welch");
    let integrated = total_power(&psd);
    assert!(
        float::abs(integrated - 0.5) <= 0.005,
        "expected integrated PSD 0.5 +- 1%, got {integrated}"
    );
}

/// Acceptance value: averaging 100 seeded unit-variance white-noise trials shrinks RMS noise to 0.1 +- 0.01 (1/sqrt(N)).
#[test]
fn averaging_shrinks_noise_by_root_n() {
    let mut rng = LocalRng::new(0x516A_1001);
    let n_trials = 100usize;
    let trial_len = 500usize;
    let mut trials = Vec::with_capacity(n_trials);
    for _ in 0..n_trials {
        let mut trial = Vec::with_capacity(trial_len);
        for _ in 0..trial_len {
            trial.push(rng.normal());
        }
        trials.push(trial);
    }
    let avg = average_epochs(&trials).expect("valid average");
    let avg_rms = rms(&avg).expect("valid rms");
    assert!(
        float::abs(avg_rms - 0.1) <= 0.01,
        "expected 100-trial noise RMS 0.1 +- 0.01, got {avg_rms}"
    );
}

/// Acceptance value: phase-locking value of a sinusoid with itself is 1.0 +- 1e-6.
#[test]
fn identical_phases_lock_fully() {
    let sig = sample_sine(10.0, 1.0, 0.3, 200.0, 512).expect("valid sine");
    let plv = phase_locking_value(&sig, &sig).expect("valid plv");
    assert!(
        float::abs(plv - 1.0) <= 1e-6,
        "expected PLV = 1.0 +- 1e-6 for identical signals, got {plv}"
    );
}

/// Acceptance value: UBM robust scaling clips a 1e6 outlier spike to <= 20 while preserving bulk signal scale.
#[test]
fn robust_scaling_clips_a_spike() {
    let mut samples: Vec<f64> = (0..1000)
        .map(|i| float::sin(TAU * (i as f64) / 20.0))
        .collect();
    samples[500] = 1e6;
    let scaled = robust_scale(&samples, Some(20.0)).expect("valid robust_scale");
    let max_abs = scaled.iter().fold(0.0_f64, |m, &x| m.max(float::abs(x)));
    assert!(
        max_abs <= 20.0,
        "expected robust_scale max abs <= 20.0, got {max_abs}"
    );
    assert_eq!(scaled[500], 20.0);
    // Bulk signal remains well-scaled near unit amplitude, not crushed by the 1e6 spike.
    let bulk_rms = rms(&scaled[..400]).expect("valid bulk rms");
    assert!(
        bulk_rms > 0.3 && bulk_rms < 1.5,
        "bulk signal should remain order-unity, got RMS {bulk_rms}"
    );
}

/// Acceptance value: forward-backward filtfilt of a 10 Hz sine through a 30 Hz low-pass introduces zero phase shift (<= 1e-3 rad).
#[test]
fn filtfilt_has_zero_phase() {
    let rate = 200.0;
    let freq = 10.0;
    let n = 1024usize;
    let sig = sample_sine(freq, 1.0, 0.0, rate, n).expect("valid sine");
    let lp = Biquad::low_pass(rate, 30.0, BUTTERWORTH_Q).expect("valid low_pass");
    let out = filtfilt_biquad(&lp, &sig).expect("valid filtfilt");

    // Estimate phase shift on the settled interior [200..800] via quadrature projection.
    let mut sin_sum = 0.0;
    let mut cos_sum = 0.0;
    for (i, &y) in out.iter().enumerate().take(800).skip(200) {
        let w = TAU * freq * (i as f64) / rate;
        let (s, c) = float::sin_cos(w);
        sin_sum += y * s;
        cos_sum += y * c;
    }
    let phase_err = float::atan2(cos_sum, sin_sum);
    assert!(
        float::abs(phase_err) <= 1e-3,
        "expected filtfilt phase error <= 1e-3 rad, got {phase_err}"
    );
}

// ── Additional coverage across every module & error branch ───────────────────

/// Verifies Signal constructor validation, Nyquist/duration accessors, and rejection of bad rates or NaN samples.
#[test]
fn signal_struct_helpers_and_validation() {
    let sig = Signal::new(200.0, vec![0.0; 100]).expect("valid Signal");
    assert_eq!(sig.nyquist_hz(), 100.0);
    assert!((sig.duration_s() - 0.5).abs() < 1e-12);
    assert_eq!(sig.len(), 100);
    assert!(!sig.is_empty());

    assert_eq!(
        Signal::new(0.0, vec![1.0]),
        Err(SignalError::InvalidSampleRate(0.0))
    );
    assert_eq!(Signal::new(200.0, vec![]), Err(SignalError::EmptySignal));
    assert!(matches!(
        Signal::new(200.0, vec![f64::NAN]),
        Err(SignalError::InvalidParameter(_))
    ));
}

/// Verifies Nyquist, multi-fold aliasing, DC/tone preservation during windowed-sinc resampling, and invalid-input errors.
#[test]
fn sampling_nyquist_alias_and_resample() {
    assert_eq!(nyquist_hz(250.0), Ok(125.0));
    assert!(matches!(
        nyquist_hz(-10.0),
        Err(SignalError::InvalidSampleRate(_))
    ));
    assert_eq!(alias_frequency(40.0, 200.0), Ok(40.0));
    assert_eq!(alias_frequency(100.0, 200.0), Ok(100.0));
    assert_eq!(alias_frequency(-130.0, 200.0), Ok(70.0));
    assert_eq!(alias_frequency(370.0, 200.0), Ok(30.0));
    assert!(matches!(
        alias_frequency(f64::INFINITY, 200.0),
        Err(SignalError::InvalidParameter(_))
    ));

    // Constant DC signal preserved by upsampling and downsampling.
    let dc = vec![3.5; 64];
    let up = resample(&dc, 100.0, 200.0).expect("upsample dc");
    assert_eq!(up.len(), 128);
    assert!(up.iter().all(|&v| float::abs(v - 3.5) < 1e-9));

    let down = resample(&dc, 200.0, 100.0).expect("downsample dc");
    assert_eq!(down.len(), 32);
    assert!(down.iter().all(|&v| float::abs(v - 3.5) < 1e-9));

    // Same rate returns identical samples; single-sample signal repeats cleanly.
    assert_eq!(
        resample(&[1.0, 2.0, 3.0], 200.0, 200.0),
        Ok(vec![1.0, 2.0, 3.0])
    );
    assert_eq!(resample(&[4.2], 100.0, 300.0), Ok(vec![4.2, 4.2, 4.2]));

    // Downsampling preserves a 10 Hz tone well below the new Nyquist (50 Hz).
    let sig_200 = sample_sine(10.0, 1.0, 0.0, 200.0, 400).expect("200 Hz sine");
    let sig_100 = resample(&sig_200, 200.0, 100.0).expect("downsample 10 Hz");
    let expected_100 = sample_sine(10.0, 1.0, 0.0, 100.0, sig_100.len()).expect("100 Hz sine");
    let max_err = sig_100[25..sig_100.len() - 25]
        .iter()
        .zip(expected_100[25..expected_100.len() - 25].iter())
        .fold(0.0_f64, |m, (&a, &b)| m.max(float::abs(a - b)));
    assert!(
        max_err < 1e-2,
        "resampled 10 Hz interior max error {max_err}"
    );

    assert_eq!(
        sample_sine(10.0, 1.0, 0.0, 200.0, 0),
        Err(SignalError::EmptySignal)
    );
    assert!(matches!(
        sample_sine(f64::NAN, 1.0, 0.0, 200.0, 10),
        Err(SignalError::InvalidParameter(_))
    ));
}

/// Verifies high-pass, band-pass, coefficient round-trip, 4th-order Butterworth cascade, empty filtfilt, and filter errors.
#[test]
fn biquad_and_cascade_responses_and_errors() {
    let rate = 200.0;
    let mut hp = Biquad::high_pass(rate, 20.0, BUTTERWORTH_Q).expect("valid hp");
    assert!(hp.gain_at(2.0, rate).unwrap() < 0.05);
    assert!(float::abs(hp.gain_at(20.0, rate).unwrap() - FRAC_1_SQRT_2) < 1e-9);
    assert!(hp.gain_at(80.0, rate).unwrap() > 0.99);
    let h_hp = hp
        .frequency_response(20.0, rate)
        .expect("biquad freq response");
    assert!(float::abs(h_hp.norm() - FRAC_1_SQRT_2) < 1e-9);
    let y_step = hp.process_sample(1.0);
    assert!(y_step.is_finite());
    hp.reset();

    let hp_casc = Cascade::butterworth_high_pass(rate, 20.0, 4).expect("valid 4th-order hp");
    assert_eq!(hp_casc.stages().len(), 2);
    assert!(
        float::abs(hp_casc.frequency_response(20.0, rate).unwrap().norm() - FRAC_1_SQRT_2) < 1e-9
    );

    let bp = Biquad::band_pass(rate, 10.0, 5.0).expect("valid bp");
    assert!(float::abs(bp.gain_at(10.0, rate).unwrap() - 1.0) < 1e-9);
    assert!(bp.gain_at(50.0, rate).unwrap() < 0.05);
    let _phase = bp.phase_at(10.0, rate).expect("valid phase");

    let (b0, b1, b2, a1, a2) = hp.coefficients();
    let rebuilt = Biquad::from_coefficients(b0, b1, b2, a1, a2).expect("valid coeffs");
    assert_eq!(rebuilt.coefficients(), (b0, b1, b2, a1, a2));
    assert!(matches!(
        Biquad::from_coefficients(f64::NAN, 0.0, 0.0, 0.0, 0.0),
        Err(SignalError::InvalidParameter(_))
    ));

    // 4th-order Butterworth band-pass cascade.
    let mut casc = Cascade::butterworth_band_pass(rate, 6.0, 18.0, 4).expect("valid 4th-order bp");
    assert_eq!(casc.stages().len(), 4);
    assert!(casc.gain_at(10.0, rate).unwrap() > 0.9);
    assert!(casc.gain_at(60.0, rate).unwrap() < 0.01);
    let _cphase = casc.phase_at(10.0, rate).expect("valid cascade phase");
    casc.push(Biquad::notch(rate, 50.0, 30.0).unwrap());
    assert_eq!(casc.stages().len(), 5);
    casc.reset();
    let test_sig = sample_sine(10.0, 1.0, 0.0, rate, 200).unwrap();
    let y1 = casc.apply(&test_sig).unwrap();
    let y2 = casc.process(&test_sig).unwrap();
    assert_eq!(y1, y2);
    casc.reset();
    let first_sample = casc.process_sample(test_sig[0]);
    assert!(float::abs(first_sample - y1[0]) < 1e-12);

    // Empty cascade filtfilt returns input unchanged.
    let empty_casc = Cascade::new(vec![]);
    assert_eq!(
        filtfilt(&empty_casc, &[1.0, 2.0, 3.0]),
        Ok(vec![1.0, 2.0, 3.0])
    );

    // Error branches.
    assert!(matches!(
        Biquad::low_pass(rate, 100.0, BUTTERWORTH_Q),
        Err(SignalError::InvalidCutoff { .. })
    ));
    assert!(matches!(
        Biquad::low_pass(rate, 20.0, 0.0),
        Err(SignalError::InvalidQ(_))
    ));
    assert!(matches!(
        Cascade::butterworth_low_pass(rate, 20.0, 3),
        Err(SignalError::InvalidOrder(3))
    ));
    assert!(matches!(
        Cascade::butterworth_band_pass(rate, 30.0, 10.0, 2),
        Err(SignalError::InvalidBand { .. })
    ));
}

/// Verifies all four taper windows, Welch band power, in-band peak detection, and invalid window/band error paths.
#[test]
fn spectrum_windows_band_power_and_errors() {
    for kind in [
        Window::Rectangular,
        Window::Hann,
        Window::Hamming,
        Window::Blackman,
    ] {
        let w = window_weights(kind, 16).expect("valid window");
        assert_eq!(w.len(), 16);
    }
    assert_eq!(
        window_weights(Window::Hann, 0),
        Err(SignalError::InvalidWindowSize(0))
    );

    let rate = 200.0;
    let s10 = sample_sine(10.0, 1.0, 0.0, rate, 2048).unwrap();
    let s50 = sample_sine(50.0, 2.0, 0.0, rate, 2048).unwrap();
    let mix: Vec<f64> = s10.iter().zip(s50.iter()).map(|(a, b)| a + b).collect();

    let psd = welch_psd_with_window(&mix, rate, 256, 128, Window::Hamming).expect("valid psd");
    let p_alpha = band_power(&psd, 7.0, 13.0).expect("alpha band");
    let p_hum = band_power(&psd, 47.0, 53.0).expect("hum band");
    assert!(float::abs(p_alpha - 0.5) < 0.03, "alpha power {p_alpha}");
    assert!(float::abs(p_hum - 2.0) < 0.1, "hum power {p_hum}");

    let (alpha_pk, _) = peak_frequency_in_band(&psd, 5.0, 20.0)
        .expect("valid band query")
        .expect("peak in band");
    assert!(float::abs(alpha_pk - 10.0) <= psd.df_hz);

    // Error paths.
    assert!(matches!(
        welch_psd(&mix, rate, 100),
        Err(SignalError::InvalidWindowSize(100))
    ));
    assert!(matches!(
        welch_psd_with_window(&mix, rate, 256, 256, Window::Hann),
        Err(SignalError::InvalidParameter(_))
    ));
    assert!(matches!(
        band_power(&psd, 20.0, 10.0),
        Err(SignalError::InvalidBand { .. })
    ));
    let bad_psd = Psd {
        frequencies_hz: vec![0.0, 1.0],
        power: vec![1.0],
        df_hz: 1.0,
    };
    assert!(matches!(
        band_power(&bad_psd, 0.0, 1.0),
        Err(SignalError::LengthMismatch { .. })
    ));
}

/// Verifies time-locked epoch extraction, pre-event baseline subtraction, ensemble averaging, and invalid-epoch errors.
#[test]
fn epochs_extraction_baseline_and_errors() {
    let rate = 100.0;
    let mut continuous = vec![5.0; 500];
    // Inject identical pulse at t = 1.0 s (idx 100) and t = 3.0 s (idx 300).
    continuous[110] = 9.0;
    continuous[310] = 9.0;

    let epochs = extract_epochs(&continuous, rate, &[0.05, 1.0, 3.0, 4.95], 0.2, 0.3)
        .expect("two interior events fit");
    assert_eq!(epochs.len(), 2);
    assert_eq!(epochs[0].len(), 50);

    let corrected: Vec<Vec<f64>> = epochs
        .iter()
        .map(|e| baseline_correct(e, 20).expect("valid baseline"))
        .collect();
    let avg = average_epochs(&corrected).expect("valid avg");
    assert!(float::abs(avg[0]) < 1e-12);
    assert!(float::abs(avg[30] - 4.0) < 1e-12);

    assert!(matches!(
        extract_epochs_samples(&continuous, &[10], 20, 20),
        Err(SignalError::InvalidEpoch { .. })
    ));
    assert!(matches!(
        baseline_correct(&[1.0, 2.0], 0),
        Err(SignalError::InvalidEpoch { .. })
    ));
    assert!(matches!(
        average_epochs(&[vec![1.0, 2.0], vec![1.0]]),
        Err(SignalError::LengthMismatch { .. })
    ));
}

/// Verifies PLV with constant offset vs detune, non-pow2 Hilbert envelope, Welch coherence, cross-correlation, and pair errors.
#[test]
fn sync_xcorr_coherence_hilbert_and_plv() {
    let rate = 200.0;
    let a = sample_sine(10.0, 1.0, 0.0, rate, 512).unwrap();
    let b_shifted = sample_sine(10.0, 1.0, 0.8, rate, 512).unwrap();
    let b_detuned = sample_sine(11.5, 1.0, 0.0, rate, 512).unwrap();

    // Constant phase offset preserves PLV near 1.0; detuned frequency lowers PLV.
    let plv_shifted = phase_locking_value(&a, &b_shifted).expect("plv shifted");
    let plv_detuned = phase_locking_value(&a, &b_detuned).expect("plv detuned");
    assert!(
        plv_shifted > 0.98,
        "expected high PLV for constant offset, got {plv_shifted}"
    );
    assert!(
        plv_detuned < 0.3,
        "expected low PLV for detuned tones, got {plv_detuned}"
    );

    // Analytic envelope of a unit sine on interior samples is ~1.0 (also test non-pow2 length).
    let env = instantaneous_amplitude(&a[..300]).expect("non-pow2 envelope");
    assert!(
        float::abs(env[150] - 1.0) < 0.05,
        "interior envelope {}",
        env[150]
    );
    let z = analytic_signal(&a).expect("analytic signal");
    assert_eq!(z.len(), a.len());
    let ph = instantaneous_phase(&a).expect("instantaneous phase");
    assert_eq!(plv_from_phases(&ph, &ph).unwrap(), 1.0);

    // Coherence of identical sines at 10 Hz is 1.0.
    let coh = coherence(&a, &b_shifted, rate, 128).expect("valid coherence");
    let (_, c10) = coh
        .frequencies_hz
        .iter()
        .zip(coh.values.iter())
        .min_by(|(f1, _), (f2, _)| float::abs(**f1 - 10.0).total_cmp(&float::abs(**f2 - 10.0)))
        .unwrap();
    assert!(*c10 > 0.99, "expected ~1.0 coherence at 10 Hz, got {c10}");

    // Cross-correlation peaks at lag 0 with value 1.0 for identical signals.
    let xc = cross_correlation(&a, &a, 10).expect("valid xcorr");
    assert_eq!(xc.len(), 21);
    let lag0 = xc.iter().find(|&&(lag, _)| lag == 0).unwrap().1;
    assert!(float::abs(lag0 - 1.0) < 1e-12);

    // Constant signals yield 0 correlation without NaN.
    let zeros = vec![2.0; 32];
    let xc_const = cross_correlation(&zeros, &zeros, 4).expect("const xcorr");
    assert!(xc_const.iter().all(|&(_, r)| r == 0.0));

    // Error branches.
    assert!(matches!(
        cross_correlation(&a, &a[..100], 5),
        Err(SignalError::LengthMismatch { .. })
    ));
    assert!(matches!(
        cross_correlation(&a[..10], &a[..10], 10),
        Err(SignalError::InvalidParameter(_))
    ));
}

/// Verifies quantiles, median, IQR, constant-channel robust scaling safety, and Display formatting of every SignalError variant.
#[test]
fn scaling_quantiles_and_error_display() {
    let data = [10.0, 2.0, 8.0, 4.0, 6.0];
    assert_eq!(median(&data), Ok(6.0));
    assert_eq!(quantile(&data, 0.0), Ok(2.0));
    assert_eq!(quantile(&data, 1.0), Ok(10.0));
    assert_eq!(iqr(&data), Ok(4.0));

    // Constant signal maps safely to zeros.
    assert_eq!(
        robust_scale(&[7.0, 7.0, 7.0], Some(20.0)),
        Ok(vec![0.0, 0.0, 0.0])
    );
    assert!(matches!(
        robust_scale(&data, Some(0.0)),
        Err(SignalError::InvalidParameter(_))
    ));
    assert!(matches!(
        quantile(&data, 1.5),
        Err(SignalError::InvalidParameter(_))
    ));

    // Display coverage for every SignalError variant.
    let variants = [
        SignalError::EmptySignal,
        SignalError::InvalidSampleRate(-1.0),
        SignalError::InvalidCutoff {
            freq_hz: 120.0,
            nyquist_hz: 100.0,
        },
        SignalError::InvalidBand {
            low_hz: 40.0,
            high_hz: 20.0,
            nyquist_hz: 100.0,
        },
        SignalError::InvalidQ(0.0),
        SignalError::InvalidOrder(3),
        SignalError::InvalidWindowSize(7),
        SignalError::LengthMismatch {
            expected: 8,
            got: 4,
        },
        SignalError::InvalidEpoch { reason: "test" },
        SignalError::InvalidParameter("bad"),
    ];
    for err in variants {
        assert!(!format!("{err}").is_empty());
    }
}

/// Default Welch segment lengths pick safe power-of-two window sizes across empty, short, boundary, and large inputs and round-trip cleanly through Welch PSD.
#[test]
fn default_welch_segment_len_boundaries_and_psd() {
    assert_eq!(default_welch_segment_len(0), 0);
    assert_eq!(default_welch_segment_len(1), 1);
    assert_eq!(default_welch_segment_len(2), 2);
    assert_eq!(default_welch_segment_len(3), 2);
    assert_eq!(default_welch_segment_len(4), 4);
    assert_eq!(default_welch_segment_len(256), 256);
    assert_eq!(default_welch_segment_len(511), 256);
    assert_eq!(default_welch_segment_len(512), 256);
    assert_eq!(default_welch_segment_len(1024), 512);
    assert_eq!(default_welch_segment_len(2048), 1024);
    assert_eq!(
        default_welch_segment_len(usize::MAX),
        1usize << (usize::BITS - 2)
    );

    let rate = 256.0;
    let sig = sample_sine(10.0, 1.0, 0.0, rate, 1024).expect("valid 10 Hz sine");
    let seg = default_welch_segment_len(sig.len());
    assert_eq!(seg, 512);
    let psd = welch_psd(&sig, rate, seg).expect("default segment length valid for welch_psd");
    let (peak_hz, _) = peak_frequency(&psd).expect("non-empty PSD");
    assert!(float::abs(peak_hz - 10.0) < 1e-9, "got {peak_hz}");
}
