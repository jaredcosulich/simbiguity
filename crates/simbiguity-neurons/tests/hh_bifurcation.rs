//! Quasi-static current-ramp bifurcation tests for the Hodgkin–Huxley (1952)
//! squid giant axon membrane at 6.3 °C (Rinzel 1978; Rinzel & Miller 1980).
//!
//! Pins the subcritical Hopf onset of repetitive firing near `9.78 µA/cm²`,
//! the saddle-node of periodic orbits (cessation of repetitive firing) near
//! `6.26 µA/cm²`, bistability between them at `8.0 µA/cm²`, and the non-zero
//! class-II onset firing rate just above cessation.

use simbiguity_core::Simulation;
use simbiguity_neurons::{HhInput, HhParams, HodgkinHuxley};

/// Fixed integration step (ms), safely below `HhParams::squid_1952().max_stable_dt_ms()` (0.05 ms).
const DT_MS: f64 = 0.025;

/// Quasi-static linear current ramp rate (µA/cm² per ms).
const RAMP_RATE_UA_PER_MS: f64 = 0.005;

/// Hold duration (ms) used to verify steady rest or sustained repetitive firing.
const HOLD_MS: f64 = 500.0;

/// Escape settle duration (ms) at `10.1 µA/cm²` after a slow up-ramp through the
/// subcritical Hopf point (`9.78 µA/cm²`). Because slow passage keeps the
/// trajectory close to the weakly unstable equilibrium (`Re(λ) ≈ 0.005 ms⁻¹`),
/// natural deterministic escape onto the limit cycle takes ~817 ms before the
/// 500 ms steady-firing measurement hold begins.
const HOPF_ESCAPE_SETTLE_MS: f64 = 1000.0;

/// Spike timestamps collected across a linear current ramp and subsequent hold.
struct RampResult {
    /// `(spike_time_ms, current_ua_per_cm2)` for each spike detected during the ramp.
    ramp_spikes: Vec<(f64, f64)>,
    /// Spike times (ms) detected during the constant-current hold.
    hold_spikes: Vec<f64>,
}

/// Drives `hh` linearly from `i_start` to `i_end` (µA/cm²) at `rate_ua_per_ms`
/// (magnitude > 0), stepping at `dt_ms`, and returns `(spike_time_ms, current_ua_per_cm2)`
/// for every spike detected during the ramp.
fn run_linear_ramp(
    hh: &mut HodgkinHuxley,
    i_start: f64,
    i_end: f64,
    rate_ua_per_ms: f64,
    dt_ms: f64,
) -> Vec<(f64, f64)> {
    assert!(
        dt_ms > 0.0 && dt_ms <= HhParams::squid_1952().max_stable_dt_ms(),
        "dt_ms {dt_ms} must be in (0, max_stable_dt_ms()]"
    );
    assert!(rate_ua_per_ms > 0.0, "ramp rate must be positive");

    let delta_i = i_end - i_start;
    let ramp_ms = delta_i.abs() / rate_ua_per_ms;
    let ramp_steps = (ramp_ms / dt_ms).round() as usize;
    if ramp_steps == 0 {
        return Vec::new();
    }

    let t_ramp_start = hh.state().time_ms;
    let mut ramp_spikes = Vec::new();
    let mut prev_count = hh.state().spike_count;

    for step in 0..ramp_steps {
        let frac = (step as f64) / (ramp_steps as f64);
        let current = i_start + delta_i * frac;
        hh.apply(HhInput::SetCurrent(current));
        hh.try_step_ms(dt_ms).expect("stable step");
        if hh.state().spike_count > prev_count {
            prev_count = hh.state().spike_count;
            let t_spike = hh.state().last_spike_ms.expect("spike timestamp recorded");
            let spike_frac = ((t_spike - t_ramp_start) / ramp_ms).clamp(0.0, 1.0);
            let i_at_spike = i_start + delta_i * spike_frac;
            ramp_spikes.push((t_spike, i_at_spike));
        }
    }

    ramp_spikes
}

/// Holds `hh` at a constant `current_ua_per_cm2` for `hold_ms`, stepping at `dt_ms`,
/// and returns the spike timestamps detected during the hold.
fn run_constant_hold(
    hh: &mut HodgkinHuxley,
    current_ua_per_cm2: f64,
    hold_ms: f64,
    dt_ms: f64,
) -> Vec<f64> {
    assert!(
        dt_ms > 0.0 && dt_ms <= HhParams::squid_1952().max_stable_dt_ms(),
        "dt_ms {dt_ms} must be in (0, max_stable_dt_ms()]"
    );
    assert!(hold_ms >= 0.0, "hold_ms must be non-negative");

    hh.apply(HhInput::SetCurrent(current_ua_per_cm2));
    let hold_steps = (hold_ms / dt_ms).round() as usize;
    let mut hold_spikes = Vec::new();
    let mut prev_count = hh.state().spike_count;

    for _ in 0..hold_steps {
        hh.try_step_ms(dt_ms).expect("stable step");
        if hh.state().spike_count > prev_count {
            prev_count = hh.state().spike_count;
            let t_spike = hh.state().last_spike_ms.expect("spike timestamp recorded");
            hold_spikes.push(t_spike);
        }
    }

    hold_spikes
}

/// Drives `hh` linearly from `i_start` to `i_end` (µA/cm²) at `rate_ua_per_ms`
/// (magnitude > 0), then holds at `i_end` for `hold_ms`, stepping at `dt_ms`.
fn run_current_ramp_and_hold(
    hh: &mut HodgkinHuxley,
    i_start: f64,
    i_end: f64,
    rate_ua_per_ms: f64,
    hold_ms: f64,
    dt_ms: f64,
) -> RampResult {
    let ramp_spikes = run_linear_ramp(hh, i_start, i_end, rate_ua_per_ms, dt_ms);
    let hold_spikes = run_constant_hold(hh, i_end, hold_ms, dt_ms);
    RampResult {
        ramp_spikes,
        hold_spikes,
    }
}

/// Creates a standard 1952 membrane and drives it onto the repetitive-firing
/// limit cycle by holding at `i_init` (µA/cm², above the Hopf point) for `prime_ms`.
fn primed_firing_membrane(i_init: f64, prime_ms: f64, dt_ms: f64) -> HodgkinHuxley {
    let mut hh = HodgkinHuxley::new();
    let spikes = run_constant_hold(&mut hh, i_init, prime_ms, dt_ms);
    assert!(
        spikes.len() >= 5,
        "priming at {i_init} uA/cm2 for {prime_ms} ms must establish firing (got {} spikes)",
        spikes.len()
    );
    hh
}

/// Primes a firing membrane at `12.0 µA/cm²` for `150.0 ms`, ramps down to
/// `4.0 µA/cm²` at `rate_ua_per_ms`, and holds for `100.0 ms` to verify silence.
fn run_down_ramp_to_cessation(rate_ua_per_ms: f64) -> RampResult {
    let mut hh = primed_firing_membrane(12.0, 150.0, DT_MS);
    run_current_ramp_and_hold(&mut hh, 12.0, 4.0, rate_ua_per_ms, 100.0, DT_MS)
}

/// Returns the relative drift `|last_isi - prev_isi| / prev_isi` between the
/// final two inter-spike intervals, or `None` if fewer than 3 spikes exist or
/// `prev_isi <= 0.0`.
fn last_isi_relative_drift(spike_times_ms: &[f64]) -> Option<f64> {
    let n = spike_times_ms.len();
    if n < 3 {
        return None;
    }
    let last_isi = spike_times_ms[n - 1] - spike_times_ms[n - 2];
    let prev_isi = spike_times_ms[n - 2] - spike_times_ms[n - 3];
    if prev_isi <= 0.0 || !last_isi.is_finite() || !prev_isi.is_finite() {
        return None;
    }
    Some((last_isi - prev_isi).abs() / prev_isi)
}

/// Returns the mean firing rate (Hz) over the final `num_intervals` inter-spike
/// intervals, or `None` if `num_intervals == 0`, fewer than `num_intervals + 1`
/// spikes exist, or the elapsed span is non-positive.
fn mean_firing_rate_hz(spike_times_ms: &[f64], num_intervals: usize) -> Option<f64> {
    if num_intervals == 0 || spike_times_ms.len() <= num_intervals {
        return None;
    }
    let start = spike_times_ms.len() - 1 - num_intervals;
    let span_ms = spike_times_ms[spike_times_ms.len() - 1] - spike_times_ms[start];
    if span_ms <= 0.0 || !span_ms.is_finite() {
        return None;
    }
    let mean_isi_ms = span_ms / (num_intervals as f64);
    Some(1000.0 / mean_isi_ms)
}

/// Slowly ramping current from 0 to 9.5 µA/cm² (below the 9.78 µA/cm² Hopf point)
/// keeps the Hodgkin–Huxley membrane on its stable equilibrium branch with zero
/// spikes during a 500 ms hold.
#[test]
fn hh_rest_survives_slow_ramp_to_9_5() {
    let mut hh = HodgkinHuxley::new();
    let res = run_current_ramp_and_hold(&mut hh, 0.0, 9.5, RAMP_RATE_UA_PER_MS, HOLD_MS, DT_MS);
    assert_eq!(
        res.hold_spikes.len(),
        0,
        "expected 0 spikes during 500 ms hold at 9.5 uA/cm2, got {} (ramp spikes: {})",
        res.hold_spikes.len(),
        res.ramp_spikes.len()
    );
}

/// Slowly ramping current from 0 to 10.1 µA/cm² (above the 9.78 µA/cm² Hopf point)
/// destabilizes rest into sustained repetitive firing with >= 20 spikes in a
/// 500 ms hold (after slow-passage escape from the weakly unstable equilibrium)
/// and steady inter-spike intervals within 2%.
#[test]
fn hh_fires_repetitively_above_hopf_at_10_1() {
    let mut hh = HodgkinHuxley::new();
    let _ramp = run_linear_ramp(&mut hh, 0.0, 10.1, RAMP_RATE_UA_PER_MS, DT_MS);
    let _settle = run_constant_hold(&mut hh, 10.1, HOPF_ESCAPE_SETTLE_MS, DT_MS);
    let hold_spikes = run_constant_hold(&mut hh, 10.1, HOLD_MS, DT_MS);
    let n = hold_spikes.len();
    assert!(
        n >= 20,
        "expected >= 20 spikes during 500 ms hold at 10.1 uA/cm2, got {n}"
    );
    let drift = last_isi_relative_drift(&hold_spikes).expect("steady hold spikes");
    assert!(
        drift <= 0.02,
        "expected steady firing at 10.1 uA/cm2 (relative ISI drift {drift:.4} > 0.02)"
    );
}

/// At 8.0 µA/cm² (inside the 6.26–9.78 µA/cm² bistable band), a membrane reached
/// by slow up-ramp from 0 remains silent (0 spikes in 500 ms) while a twin
/// reached by slow down-ramp from 12 µA/cm² sustains repetitive firing (>= 20 spikes).
#[test]
fn hh_bistable_at_8_0() {
    let mut up_hh = HodgkinHuxley::new();
    let up = run_current_ramp_and_hold(&mut up_hh, 0.0, 8.0, RAMP_RATE_UA_PER_MS, HOLD_MS, DT_MS);
    assert_eq!(
        up.hold_spikes.len(),
        0,
        "up-ramp membrane at 8.0 uA/cm2 must remain silent, got {} hold spikes",
        up.hold_spikes.len()
    );

    let mut down_hh = primed_firing_membrane(12.0, 150.0, DT_MS);
    let down =
        run_current_ramp_and_hold(&mut down_hh, 12.0, 8.0, RAMP_RATE_UA_PER_MS, HOLD_MS, DT_MS);
    assert!(
        down.hold_spikes.len() >= 20,
        "down-ramp membrane at 8.0 uA/cm2 must fire >= 20 spikes in 500 ms, got {}",
        down.hold_spikes.len()
    );
}

/// Ramping current slowly down from 12 to 4 µA/cm² ceases repetitive firing near
/// Rinzel's (1978) saddle-node of periodic orbits at 6.26 ± 0.25 µA/cm².
#[test]
fn hh_repetitive_firing_stops_near_6_26() {
    let res = run_down_ramp_to_cessation(RAMP_RATE_UA_PER_MS);
    assert_eq!(
        res.hold_spikes.len(),
        0,
        "membrane must be silent at 4.0 uA/cm2 after down-ramp, got {} spikes",
        res.hold_spikes.len()
    );
    let (_, cessation_current) = *res
        .ramp_spikes
        .last()
        .expect("down-ramp from 12 to 4 uA/cm2 must produce spikes");
    assert!(
        (cessation_current - 6.26).abs() <= 0.25,
        "expected cessation current 6.26 ± 0.25 uA/cm2, got {cessation_current:.4} uA/cm2"
    );
}

/// Just above the cessation current, the Hodgkin–Huxley membrane fires at a
/// non-zero Hodgkin class-II frequency (>= 40 Hz; typically 50–70 Hz at 6.3 °C),
/// measured from the mean of the last five inter-spike intervals before firing stops.
#[test]
fn hh_onset_frequency_at_cessation() {
    let res = run_down_ramp_to_cessation(RAMP_RATE_UA_PER_MS);
    let spike_times: Vec<f64> = res.ramp_spikes.iter().map(|(t, _)| *t).collect();
    let freq_hz = mean_firing_rate_hz(&spike_times, 5)
        .expect("expected at least 6 spikes on down-ramp to measure 5 ISIs");
    assert!(
        freq_hz >= 40.0,
        "expected class-II firing rate >= 40 Hz just above cessation, got {freq_hz:.2} Hz"
    );
}

/// Halving the quasi-static ramp rate moves the measured cessation current by
/// less than 0.05 µA/cm², confirming that `RAMP_RATE_UA_PER_MS` is converged in
/// the quasi-static limit.
#[test]
fn hh_cessation_current_converges_under_rate_halving() {
    let full = run_down_ramp_to_cessation(RAMP_RATE_UA_PER_MS);
    let half = run_down_ramp_to_cessation(RAMP_RATE_UA_PER_MS * 0.5);
    let (_, i_full) = *full.ramp_spikes.last().expect("full-rate spikes");
    let (_, i_half) = *half.ramp_spikes.last().expect("half-rate spikes");
    let delta = (i_full - i_half).abs();
    assert!(
        delta < 0.05,
        "ramp rate {RAMP_RATE_UA_PER_MS} not yet converged: cessation shifted from {i_full:.4} to {i_half:.4} uA/cm2 (delta {delta:.4} >= 0.05)"
    );
}

/// Verifies `last_isi_relative_drift` across steady, drifting, short, and
/// degenerate timestamp slices so ISI stability checks remain well-defined.
#[test]
fn last_isi_relative_drift_handles_steady_drift_and_short_inputs() {
    assert_eq!(last_isi_relative_drift(&[]), None);
    assert_eq!(last_isi_relative_drift(&[10.0, 20.0]), None);
    assert_eq!(last_isi_relative_drift(&[10.0, 10.0, 20.0]), None);
    let steady = last_isi_relative_drift(&[10.0, 25.0, 40.0]).expect("valid drift");
    assert!(steady < 1e-12, "expected 0 drift, got {steady}");
    let drift = last_isi_relative_drift(&[0.0, 10.0, 21.0]).expect("valid drift");
    assert!(
        (drift - 0.1).abs() < 1e-12,
        "expected 10% drift, got {drift}"
    );
}

/// Verifies `mean_firing_rate_hz` on steady trains, zero intervals, short slices,
/// and non-positive spans so class-II frequency calculations cannot divide by zero.
#[test]
fn mean_firing_rate_hz_handles_typical_and_edge_inputs() {
    assert_eq!(mean_firing_rate_hz(&[10.0, 20.0], 0), None);
    assert_eq!(mean_firing_rate_hz(&[10.0, 20.0], 2), None);
    assert_eq!(mean_firing_rate_hz(&[10.0, 10.0], 1), None);
    // 5 intervals of 20 ms each => 50 Hz.
    let rate = mean_firing_rate_hz(&[0.0, 20.0, 40.0, 60.0, 80.0, 100.0], 5).expect("valid rate");
    assert!((rate - 50.0).abs() < 1e-12, "expected 50 Hz, got {rate}");
}

/// Verifies `run_linear_ramp` and `run_constant_hold` edge cases (zero delta
/// current, zero hold duration) and active spike collection above Hopf.
#[test]
fn run_linear_ramp_and_constant_hold_handle_zero_span_and_collect_spikes() {
    let mut hh = HodgkinHuxley::new();
    assert!(run_linear_ramp(&mut hh, 0.0, 0.0, RAMP_RATE_UA_PER_MS, DT_MS).is_empty());
    assert!(run_constant_hold(&mut hh, 0.0, 0.0, DT_MS).is_empty());
    let spikes = run_constant_hold(&mut hh, 12.0, 150.0, DT_MS);
    assert!(
        spikes.len() >= 5,
        "expected >= 5 spikes at 12 uA/cm2 for 150 ms, got {}",
        spikes.len()
    );
}
