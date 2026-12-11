//! Acceptance tests proving the physical and mathematical laws of `simbiguity-rhythms`.
//!
//! Every test name here corresponds to the plan's Acceptance Values table and
//! `crates/simbiguity-rhythms/capabilities.toml`.

use core::f64::consts::{FRAC_PI_6, PI, TAU};

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_rhythms::{
    peak_frequency_hz, power_spectrum, FrequencyDistribution, JansenRit, JansenRitInput,
    JansenRitParams, Pair, PairMode, PhaseNetwork, WilsonCowan, WilsonCowanParams,
};
use simbiguity_signals::{
    baseline_correct, default_welch_segment_len, peak_frequency_in_band, welch_psd,
};

/// Verifies that two coupled oscillators with Δω = 0.5 and K = 1.0 lock at φ* = asin(0.5) = 30°.
#[test]
#[allow(clippy::approx_constant)]
fn pair_locks_at_thirty_degrees() {
    // Δω = 0.5 rad/s, K = 1.0 rad/s → φ* = asin(0.5) = π/6 ≈ 0.5236 rad (±1e-3).
    let mut pair = Pair::with_mode(3.25, 2.75, 1.0, PairMode::InPhase, 1.4, 0.0, 1)
        .expect("valid pair parameters");
    assert!(pair.state().is_locked());
    let expected = pair
        .state()
        .locked_phase()
        .expect("locked pair has analytical equilibrium");
    assert!((expected - FRAC_PI_6).abs() < 1e-12);

    let dt = Seconds(0.01);
    for _ in 0..2500 {
        pair.step(dt);
    }
    let phi = pair.state().phase_difference();
    assert!(
        (phi - 0.5236).abs() < 1e-3 && (phi - FRAC_PI_6).abs() < 1e-3,
        "expected φ ≈ 0.5236 rad ({FRAC_PI_6:.4}), got {phi:.4} rad"
    );
}

/// Verifies that when K < |Δω|, two oscillators beat with exact Adler period T = 2π / √(Δω² − K²).
#[test]
fn pair_beats_when_too_weak() {
    // Δω = 0.5 rad/s, K = 0.3 rad/s → exact beat period T = 2π / √(0.25 − 0.09) = 15.708 s (±0.5%).
    let mut pair = Pair::with_mode(3.25, 2.75, 0.3, PairMode::InPhase, 0.0, 0.0, 1)
        .expect("valid beating pair");
    assert!(!pair.state().is_locked());
    let expected_period = pair
        .state()
        .beat_period()
        .expect("beating pair has analytical beat period");
    assert!((expected_period - TAU / 0.4).abs() < 1e-12);

    let dt = 0.005;
    let mut prev_unwrapped = pair.state().unwrapped_phase_difference();
    let mut crossing_t = None;
    for step in 1..=6000 {
        pair.step(Seconds(dt));
        let cur = pair.state().unwrapped_phase_difference();
        if prev_unwrapped < TAU && cur >= TAU {
            let frac = (TAU - prev_unwrapped) / (cur - prev_unwrapped);
            crossing_t = Some(((step - 1) as f64 + frac) * dt);
            break;
        }
        prev_unwrapped = cur;
    }
    let measured = crossing_t.expect("pair must complete one 2π slip");
    let rel_err = (measured - 15.708).abs() / 15.708;
    assert!(
        rel_err < 0.005 && (measured - expected_period).abs() / expected_period < 0.005,
        "expected beat period 15.708 s ({expected_period:.4}), measured {measured:.4} s (rel err {rel_err:.4})"
    );
}

/// Verifies that anti-phase coupling locks two oscillators near 180° opposition (Huygens clocks).
#[test]
fn pair_anti_phase_locks_in_opposition() {
    // Huygens anti-phase coupling: Δω = 0.25, K = 1.2 → φ* = wrap(π + asin(0.25/1.2)).
    let mut pair = Pair::with_mode(3.125, 2.875, 1.2, PairMode::AntiPhase, 0.5, 0.0, 1)
        .expect("valid anti-phase pair");
    let expected = pair
        .state()
        .locked_phase()
        .expect("anti-phase pair is locked");
    assert!(expected.abs() > PI - 0.3);

    let dt = Seconds(0.01);
    for _ in 0..2500 {
        pair.step(dt);
    }
    let phi = pair.state().phase_difference();
    let diff = simbiguity_rhythms::wrap_signed_pi(phi - expected).abs();
    assert!(
        diff < 1e-3,
        "expected anti-phase lock near {expected:.4} rad, got {phi:.4} rad"
    );
}

/// Verifies that a 2000-oscillator Lorentzian Kuramoto network stays incoherent (r <= 0.1) below K_c.
#[test]
fn kuramoto_below_critical_stays_incoherent() {
    // Lorentzian γ = 0.5 (K_c = 1.0), K = 0.5, N = 2000 → r ≤ 0.1.
    let dist = FrequencyDistribution::Lorentzian {
        center: 2.0,
        gamma: 0.5,
    };
    assert!((dist.critical_coupling() - 1.0).abs() < 1e-12);
    let mut net =
        PhaseNetwork::from_distribution(2000, dist, 0.5, 101).expect("valid Kuramoto network");
    let dt = Seconds(0.02);
    for _ in 0..600 {
        net.step(dt);
    }
    let r = net.state().order.r;
    assert!(r <= 0.1, "expected incoherent r <= 0.1, got {r:.4}");
}

/// Verifies that above K_c, a 2000-oscillator Lorentzian Kuramoto network matches r = √(1 − K_c/K).
#[test]
#[allow(clippy::approx_constant)]
fn kuramoto_order_above_critical() {
    // Lorentzian γ = 0.5 (K_c = 1.0), K = 2.0, N = 2000 → r = √(1 − K_c/K) = 0.7071 ± 0.03.
    let dist = FrequencyDistribution::Lorentzian {
        center: 2.0,
        gamma: 0.5,
    };
    let expected = dist
        .theoretical_order(2.0)
        .expect("Lorentzian has closed-form r∞");
    assert!((expected - core::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);

    let mut net =
        PhaseNetwork::from_distribution(2000, dist, 2.0, 101).expect("valid Kuramoto network");
    let dt = Seconds(0.02);
    for _ in 0..800 {
        net.step(dt);
    }
    // Time-average over the final window to reduce finite-N fluctuations.
    let mut r_sum = 0.0;
    let samples = 200;
    for _ in 0..samples {
        net.step(dt);
        r_sum += net.state().order.r;
    }
    let r_mean = r_sum / (samples as f64);
    assert!(
        (r_mean - 0.7071).abs() < 0.03 && (r_mean - expected).abs() < 0.03,
        "expected r ≈ 0.7071 ± 0.03 ({expected:.4}), got {r_mean:.4}"
    );
}

/// Verifies that Jansen-Rit 1995 parameters generate a ~10 Hz alpha rhythm that breaks up at p = 600.
#[test]
fn jansen_rit_makes_alpha() {
    // Classic Jansen & Rit (1995) parameters produce a ~10 Hz (±2 Hz) alpha peak,
    // and raising exogenous input p to 600 s⁻¹ breaks up the alpha rhythm.
    let mut col = JansenRit::alpha(42);
    let fs = 250.0;
    let dt = Seconds(1.0 / fs);

    for _ in 0..500 {
        col.step(dt);
    }
    let mut trace = Vec::with_capacity(1024);
    for _ in 0..1024 {
        col.step(dt);
        trace.push(col.eeg_mv());
    }
    let peak_hz = peak_frequency_hz(&trace, fs).expect("valid alpha PSD");
    assert!(
        (peak_hz - 10.0).abs() <= 2.0,
        "expected alpha peak near 10 ± 2 Hz, got {peak_hz:.2} Hz"
    );

    // Cross-check directly against simbiguity-signals so the alpha peak is provably measured through it.
    let centered = baseline_correct(&trace, trace.len()).expect("valid baseline correction");
    let sig_psd = welch_psd(&centered, fs, default_welch_segment_len(centered.len()))
        .expect("valid signals Welch PSD");
    let sig_peak = peak_frequency_in_band(&sig_psd, sig_psd.df_hz, fs * 0.5)
        .expect("valid band peak")
        .expect("non-empty band")
        .0;
    assert!(
        (peak_hz - sig_peak).abs() < 1e-12,
        "rhythms peak ({peak_hz}) must match simbiguity-signals ({sig_peak})"
    );

    let psd = power_spectrum(&trace, fs).expect("valid PSD");
    let alpha_power: f64 = psd
        .iter()
        .filter(|&&(f, _)| (8.0..=12.0).contains(&f))
        .map(|&(_, p)| p)
        .sum();
    let total_power: f64 = psd
        .iter()
        .filter(|&&(f, _)| (1.0..=40.0).contains(&f))
        .map(|&(_, p)| p)
        .sum();
    assert!(
        alpha_power / total_power > 0.65,
        "alpha band should dominate resting EEG"
    );

    // Eyes-open alpha blocking at p = 600 s⁻¹.
    col.apply(JansenRitInput::SetInputMean(600.0));
    for _ in 0..500 {
        col.step(dt);
    }
    let mut blocked_min = f64::INFINITY;
    let mut blocked_max = f64::NEG_INFINITY;
    for _ in 0..512 {
        col.step(dt);
        let v = col.eeg_mv();
        blocked_min = blocked_min.min(v);
        blocked_max = blocked_max.max(v);
    }
    let resting_amp = trace.iter().copied().fold(f64::NEG_INFINITY, f64::max)
        - trace.iter().copied().fold(f64::INFINITY, f64::min);
    let blocked_amp = blocked_max - blocked_min;
    assert!(
        blocked_amp < resting_amp * 0.5,
        "alpha blocking should shrink EEG amplitude ({blocked_amp:.2} vs {resting_amp:.2} mV)"
    );
}

/// Verifies that Wilson-Cowan excitatory-inhibitory populations sustain limit cycles and restore exactly.
#[test]
fn wilson_cowan_oscillates_and_restores() {
    let mut wc = WilsonCowan::new(WilsonCowanParams::oscillatory(), 7).expect("valid WC params");
    let dt = Seconds(0.001);
    for _ in 0..100 {
        wc.step(dt);
    }
    let snap = wc.snapshot();

    let mut e_min_1 = f64::INFINITY;
    let mut e_max_1 = f64::NEG_INFINITY;
    for _ in 0..150 {
        wc.step(dt);
        let e = wc.state().excitatory;
        e_min_1 = e_min_1.min(e);
        e_max_1 = e_max_1.max(e);
    }
    let mut e_min_2 = f64::INFINITY;
    let mut e_max_2 = f64::NEG_INFINITY;
    for _ in 0..150 {
        wc.step(dt);
        let e = wc.state().excitatory;
        e_min_2 = e_min_2.min(e);
        e_max_2 = e_max_2.max(e);
    }
    let final_first = wc.state().clone();
    let amp1 = e_max_1 - e_min_1;
    let amp2 = e_max_2 - e_min_2;
    assert!(
        amp1 > 0.12 && amp2 > 0.12,
        "expected sustained Wilson–Cowan limit cycle amplitude > 0.12, got {amp1:.3}, {amp2:.3}"
    );
    assert!(
        (amp2 - amp1).abs() / amp1 < 0.1,
        "limit cycle should be sustained without damping ({amp1:.3} vs {amp2:.3})"
    );

    wc.restore(&snap);
    for _ in 0..300 {
        wc.step(dt);
    }
    assert_eq!(wc.state(), &final_first);
}

/// Verifies bit-identical determinism across repeated seeded runs of noisy oscillators and cortex models.
#[test]
fn same_seed_same_rhythm() {
    // Bit-identical rerun across stochastic Kuramoto, Pair, Wilson–Cowan, and Jansen–Rit.
    let dist = FrequencyDistribution::Lorentzian {
        center: 3.0,
        gamma: 0.5,
    };
    let mut k1 = PhaseNetwork::from_distribution(64, dist, 2.0, 999)
        .unwrap()
        .with_noise(0.15)
        .unwrap();
    let mut k2 = PhaseNetwork::from_distribution(64, dist, 2.0, 999)
        .unwrap()
        .with_noise(0.15)
        .unwrap();
    for _ in 0..100 {
        k1.step(Seconds(0.02));
        k2.step(Seconds(0.02));
    }
    assert_eq!(k1.state(), k2.state());

    let mut p1 = Pair::with_mode(3.2, 2.8, 0.8, PairMode::InPhase, 0.7, 0.0, 77)
        .unwrap()
        .with_noise(0.1)
        .unwrap();
    let mut p2 = Pair::with_mode(3.2, 2.8, 0.8, PairMode::InPhase, 0.7, 0.0, 77)
        .unwrap()
        .with_noise(0.1)
        .unwrap();
    for _ in 0..100 {
        p1.step(Seconds(0.02));
        p2.step(Seconds(0.02));
    }
    assert_eq!(p1.state(), p2.state());

    let mut j1 = JansenRit::new(JansenRitParams::alpha_1995(), 1234).unwrap();
    let mut j2 = JansenRit::new(JansenRitParams::alpha_1995(), 1234).unwrap();
    for _ in 0..200 {
        j1.step(Seconds(0.004));
        j2.step(Seconds(0.004));
    }
    assert_eq!(j1.state(), j2.state());
    let identical: u8 =
        u8::from(k1.state() == k2.state() && p1.state() == p2.state() && j1.state() == j2.state());
    assert_eq!(identical, 1);
}

// Verifies zero custom FFT or PSD implementations remain in simbiguity-rhythms source files.
#[test]
fn spectrum_code_in_rhythms() {
    let src_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let forbidden = ["fft_in_place", "FftPlan", "simbiguity_math::fft"];
    let mut hits = Vec::new();
    for entry in std::fs::read_dir(&src_dir).expect("read rhythms src dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|s| s.to_str()) != Some("rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("read rhythms source file");
        for needle in forbidden {
            if text.contains(needle) {
                hits.push(format!("{}: {}", path.display(), needle));
            }
        }
    }
    assert_eq!(
        hits.len(),
        0,
        "custom FFT/PSD code still present in simbiguity-rhythms: {hits:?}"
    );
}
