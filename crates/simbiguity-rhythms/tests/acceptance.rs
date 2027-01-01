//! Acceptance tests proving the physical and mathematical laws of `simbiguity-rhythms`.
//!
//! Every test name here corresponds to the plan's Acceptance Values table and
//! `crates/simbiguity-rhythms/capabilities.toml`.

use core::f64::consts::{FRAC_PI_6, PI, TAU};

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::Vec3;
use simbiguity_rhythms::{
    peak_frequency_hz, power_spectrum, FireflyParams, FrequencyDistribution, JansenRit,
    JansenRitInput, JansenRitParams, Pair, PairMode, PhaseNetwork, Swarm, WilsonCowan,
    WilsonCowanParams,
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

/// Runs a 2,000-oscillator Gaussian quantile Kuramoto network (mean 2.0, σ = 0.5)
/// for 2,000 warm-up steps of dt = 0.02 s and returns the time-averaged order r
/// over the following 1,000 steps.
fn gaussian_mean_order(coupling: f64) -> f64 {
    let dist = FrequencyDistribution::Gaussian {
        mean: 2.0,
        std_dev: 0.5,
    };
    let mut net =
        PhaseNetwork::from_quantiles(2000, dist, coupling, 101).expect("valid Gaussian network");
    let dt = Seconds(0.02);
    for _ in 0..2000 {
        net.step(dt);
    }
    let mut r_sum = 0.0;
    let samples = 1000;
    for _ in 0..samples {
        net.step(dt);
        r_sum += net.state().order.r;
    }
    r_sum / (samples as f64)
}

/// Verifies that a 2,000-oscillator Gaussian Kuramoto network at K = 1.0 (σ = 0.5)
/// reaches Kuramoto's self-consistent order 0.715174 within ±0.03 (required) and ±0.01 (target).
#[test]
fn gaussian_kuramoto_order_at_k_1_0() {
    let dist = FrequencyDistribution::Gaussian {
        mean: 2.0,
        std_dev: 0.5,
    };
    let expected = dist
        .theoretical_order(1.0)
        .expect("Gaussian has self-consistent r∞");
    assert!((expected - 0.715_174).abs() < 1e-6);

    let r_mean = gaussian_mean_order(1.0);
    assert!(
        (r_mean - 0.715_174).abs() < 0.03 && (r_mean - expected).abs() < 0.01,
        "expected Gaussian r ≈ 0.715174 ± 0.01 ({expected:.6}), got {r_mean:.4}"
    );
}

/// Verifies that a 2,000-oscillator Gaussian Kuramoto network at K = 1.5 (σ = 0.5)
/// reaches Kuramoto's self-consistent order 0.925182 within ±0.01.
#[test]
fn gaussian_kuramoto_order_at_k_1_5() {
    let dist = FrequencyDistribution::Gaussian {
        mean: 2.0,
        std_dev: 0.5,
    };
    let expected = dist
        .theoretical_order(1.5)
        .expect("Gaussian has self-consistent r∞");
    assert!((expected - 0.925_182).abs() < 1e-6);

    let r_mean = gaussian_mean_order(1.5);
    assert!(
        (r_mean - 0.925_182).abs() < 0.01 && (r_mean - expected).abs() < 0.01,
        "expected Gaussian r ≈ 0.925182 ± 0.01 ({expected:.6}), got {r_mean:.4}"
    );
}

/// Verifies that a 2,000-oscillator Gaussian Kuramoto network below K_c (K = 0.6, σ = 0.5)
/// remains incoherent with time-averaged order r <= 0.1.
#[test]
fn gaussian_kuramoto_below_critical_stays_incoherent() {
    let dist = FrequencyDistribution::Gaussian {
        mean: 2.0,
        std_dev: 0.5,
    };
    assert!(0.6 < dist.critical_coupling());
    assert_eq!(dist.theoretical_order(0.6), Some(0.0));

    let r_mean = gaussian_mean_order(0.6);
    assert!(
        r_mean <= 0.1,
        "expected subcritical Gaussian r <= 0.1, got {r_mean:.4}"
    );
}

/// Verifies that `FrequencyDistribution::theoretical_order` solves Kuramoto's Gaussian
/// self-consistency equation to ±1e-6 at K = 2.0, σ = 0.5 (expected 0.964247).
#[test]
fn gaussian_theoretical_order_solves_self_consistency() {
    let dist = FrequencyDistribution::Gaussian {
        mean: 2.0,
        std_dev: 0.5,
    };
    let r = dist
        .theoretical_order(2.0)
        .expect("Gaussian has self-consistent r∞");
    assert!(
        (r - 0.964_247).abs() < 1e-6,
        "expected Gaussian theoretical_order(2.0) ≈ 0.964247 ± 1e-6, got {r:.9}"
    );
}

/// Verifies that `FrequencyDistribution::theoretical_order` vanishes identically
/// below the Gaussian critical coupling K_c = √(8/π) · σ.
#[test]
fn gaussian_theoretical_order_vanishes_below_critical() {
    let dist = FrequencyDistribution::Gaussian {
        mean: 2.0,
        std_dev: 0.5,
    };
    let kc = dist.critical_coupling();
    assert_eq!(dist.theoretical_order(0.99 * kc), Some(0.0));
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

/// No custom FFT or PSD implementation remains in simbiguity-rhythms source files.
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

/// Verifies Mirollo–Strogatz (1990) all-to-all pulse-coupled firefly synchrony:
/// N = 50 fireflies with ε = 0.05 reach order parameter r >= 0.99 within 50 cycles.
#[test]
fn all_to_all_swarm_synchronises() {
    let mut rng = Rng::new(2025);
    let positions: Vec<Vec3> = (0..50)
        .map(|_| {
            Vec3::new(
                rng.range(-20.0, 20.0),
                rng.range(0.5, 2.0),
                rng.range(-20.0, 20.0),
            )
        })
        .collect();
    let params = FireflyParams::mirollo_strogatz(0.05);
    let mut swarm = Swarm::new(positions, params, 42).expect("valid firefly swarm");
    let dt = Seconds(0.01);
    for _ in 0..5000 {
        swarm.step(dt);
    }
    let r = swarm.order().r;
    assert!(
        (1.0 - r).abs() <= 0.01 && r >= 0.99,
        "expected all-to-all swarm order parameter r = 1.0 (r >= 0.99) after 50 cycles, got {r:.4}"
    );
}

/// Verifies that an uncoupled (ε = 0) swarm of N = 200 fireflies with random
/// initial phases remains incoherent (r < 0.3).
#[test]
fn uncoupled_swarm_stays_incoherent() {
    let mut rng = Rng::new(77);
    let positions: Vec<Vec3> = (0..200)
        .map(|_| {
            Vec3::new(
                rng.range(-30.0, 30.0),
                rng.range(0.5, 2.0),
                rng.range(-30.0, 30.0),
            )
        })
        .collect();
    let params = FireflyParams::mirollo_strogatz(0.0);
    let mut swarm = Swarm::new(positions, params, 123).expect("valid uncoupled swarm");
    let dt = Seconds(0.02);
    for _ in 0..500 {
        swarm.step(dt);
    }
    let r = swarm.order().r;
    assert!(
        r < 0.3,
        "expected uncoupled swarm to stay incoherent (r < 0.3), got {r:.4}"
    );
}

/// Verifies Ermentrout (1991) frequency adaptation: a firefly entrains to an
/// external periodic LED whose period lies inside its adaptive frequency range.
#[test]
fn firefly_entrains_to_led() {
    let led_period = 1.22; // 0.8197 Hz, inside [0.65, 1.50] Hz range
    let target_hz = 1.0 / led_period;
    let params = FireflyParams::ermentrout(0.05, 0.14);
    let mut swarm =
        Swarm::with_phases(vec![Vec3::ZERO], vec![0.4], params, 9).expect("valid single firefly");
    swarm.add_led(led_period).expect("valid periodic LED");

    let dt = Seconds(0.01);
    for _ in 0..4000 {
        swarm.step(dt);
    }
    let freq_hz = swarm.mean_frequency_hz();
    let led_phase = swarm.leds()[0].phase;
    let ff_phase = swarm.phases()[0];
    let mut phase_diff = (ff_phase - led_phase).abs();
    if phase_diff > 0.5 {
        phase_diff = 1.0 - phase_diff;
    }
    assert!(
        (freq_hz - target_hz).abs() < 0.03,
        "expected firefly frequency near LED {target_hz:.4} Hz, got {freq_hz:.4} Hz"
    );
    assert!(
        phase_diff < 0.08,
        "expected firefly phase locked to LED within 0.08 cycles, got {phase_diff:.4}"
    );
}

/// Verifies bit-exact determinism across repeated seeded runs and Snapshot
/// save/restore of a spatially coupled firefly swarm with LED and occluder.
#[test]
fn fireflies_deterministic() {
    let make_swarm = || {
        let mut rng = Rng::new(555);
        let positions: Vec<Vec3> = (0..80)
            .map(|_| {
                Vec3::new(
                    rng.range(-25.0, 25.0),
                    rng.range(0.4, 2.2),
                    rng.range(-25.0, 25.0),
                )
            })
            .collect();
        let mut params = FireflyParams::ermentrout(0.02, 0.06);
        params.period_spread = 0.04;
        params.visibility_radius = 12.0;
        let mut s = Swarm::new(positions, params, 888).expect("valid swarm");
        s.add_led(1.15).expect("valid LED");
        s
    };

    let mut a = make_swarm();
    let mut b = make_swarm();
    let dt = Seconds(0.02);
    for _ in 0..100 {
        a.step(dt);
        b.step(dt);
    }
    let snap = a.snapshot();
    for _ in 0..150 {
        a.step(dt);
        b.step(dt);
    }
    assert_eq!(a.state(), b.state());

    let after = a.state().clone();
    a.restore(&snap);
    for _ in 0..150 {
        a.step(dt);
    }
    assert_eq!(a.state(), &after);
}

/// Real-time budget: one 60 Hz step of 10,000 spatially coupled fireflies
/// completes within 1 ms at p99.
#[test]
#[ignore = "realtime_budget"]
fn ten_thousand_fireflies_step() {
    let mut rng = Rng::new(42);
    let positions: Vec<Vec3> = (0..10_000)
        .map(|_| {
            Vec3::new(
                rng.range(-100.0, 100.0),
                rng.range(0.4, 2.2),
                rng.range(-100.0, 100.0),
            )
        })
        .collect();
    let mut params = FireflyParams::mirollo_strogatz(0.02);
    params.visibility_radius = 6.0;
    let mut swarm = Swarm::new(positions, params, 42).expect("valid 10k firefly swarm");
    let dt = Seconds::from_hz(60.0);

    // Warm up caches.
    for _ in 0..5 {
        swarm.step(dt);
    }

    let iterations = 60;
    let mut samples_ms = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        let start = std::time::Instant::now();
        swarm.step(dt);
        samples_ms.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let p99_idx = ((samples_ms.len() * 99) / 100).min(samples_ms.len() - 1);
    let p99_ms = samples_ms[p99_idx];
    assert!(
        p99_ms <= 1.0,
        "10,000 fireflies step p99 took {p99_ms:.3} ms (budget <= 1.0 ms)"
    );
}
