//! WebAssembly browser bridge for `simbiguity-rhythms`.
//!
//! Exports a flat C ABI (`rhythms_*`) with zero external dependencies,
//! consumed by `site/js/engines/rhythms.js`.
#![deny(missing_docs)]
#![allow(static_mut_refs)]
#![allow(clippy::missing_safety_doc)]

use simbiguity_core::{Seconds, Simulation};
use simbiguity_rhythms::{
    FrequencyDistribution, Pair, PairInput, PairMode, PhaseNetwork, PhaseNetworkInput, RhythmsError,
};

mod cortex;
mod determinism;
mod fireflies;
pub use cortex::{rhythms_cortex_eval, rhythms_wilson_cowan_eval};
pub use fireflies::{
    rhythms_fireflies_eval, rhythms_fireflies_live_init, rhythms_fireflies_live_step,
    rhythms_fireflies_torch_pulse,
};

struct LiveKuramoto {
    net: PhaseNetwork,
    dist: FrequencyDistribution,
    history: Vec<(f64, f64)>,
}

struct LivePair {
    pair: Pair,
    history: Vec<[f64; 4]>,
}

static mut OUT_BUF: Vec<f64> = Vec::new();
static mut LAST_ERROR: String = String::new();
static mut LIVE_KURAMOTO: Option<LiveKuramoto> = None;
static mut LIVE_PAIR: Option<LivePair> = None;

fn write_rhythms_error(out: &mut String, err: &RhythmsError) {
    out.clear();
    match err {
        RhythmsError::EmptyNetwork => out.push_str("oscillator network must not be empty"),
        RhythmsError::MatrixDimensionMismatch { .. } => {
            out.push_str("matrix or vector dimension mismatch")
        }
        RhythmsError::NonPositiveStep(_) => out.push_str("time step must be finite and positive"),
        RhythmsError::InvalidParameter { name, .. } => {
            out.push_str("invalid parameter `");
            out.push_str(name);
            out.push('`');
        }
        RhythmsError::IndexOutOfRange { .. } => out.push_str("oscillator index out of range"),
    }
}

pub(crate) fn set_error(err: RhythmsError) -> i32 {
    unsafe {
        write_rhythms_error(&mut LAST_ERROR, &err);
    }
    -1
}

pub(crate) fn write_out_buf(out: Vec<f64>) -> i32 {
    let len = out.len() as i32;
    unsafe {
        OUT_BUF = out;
    }
    len
}

pub(crate) fn set_error_msg(msg: &str) -> i32 {
    unsafe {
        LAST_ERROR = msg.to_string();
    }
    -1
}

/// Browser ABI version spoken by this bridge (`rhythms_abi_version`).
pub const ABI_VERSION: u32 = 1;

/// Browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn rhythms_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn rhythms_last_error_ptr() -> *const u8 {
    LAST_ERROR.as_ptr()
}

/// Byte length of the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn rhythms_last_error_len() -> usize {
    LAST_ERROR.len()
}

/// Pointer to the most recent output `f64` buffer written by a rhythms call.
#[no_mangle]
pub unsafe extern "C" fn rhythms_out_ptr() -> *const f64 {
    OUT_BUF.as_ptr()
}

/// Number of `f64` elements currently in the output buffer.
#[no_mangle]
pub unsafe extern "C" fn rhythms_out_len() -> usize {
    OUT_BUF.len()
}

fn pack_kuramoto(
    net: &PhaseNetwork,
    dist: FrequencyDistribution,
    coupling: f64,
    history: &[(f64, f64)],
) -> i32 {
    let st = net.state();
    let n = st.phases.len();
    let kc = dist.critical_coupling();
    let r_theory = dist.theoretical_order(coupling).unwrap_or(f64::NAN);
    let mut out = Vec::with_capacity(6 + 2 * n + 2 * history.len());
    out.push(st.order.r);
    out.push(st.order.psi);
    out.push(kc);
    out.push(r_theory);
    out.push(n as f64);
    out.extend_from_slice(&st.phases);
    out.extend_from_slice(&st.frequencies);
    out.push(history.len() as f64);
    for &(t, r) in history {
        out.push(t);
        out.push(r);
    }
    write_out_buf(out)
}

/// Simulates a Lorentzian Kuramoto network from `t = 0` to `duration` seconds
/// at step `dt`, returning `[r, psi, k_c, r_theory, n, phases..., omegas...,
/// hist_len, (t, r)...]` in `OUT_BUF`.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn rhythms_kuramoto_eval(
    n: usize,
    center_omega: f64,
    gamma: f64,
    coupling: f64,
    noise: f64,
    duration: f64,
    dt: f64,
    seed: u64,
) -> i32 {
    if !duration.is_finite() || duration < 0.0 {
        return set_error(RhythmsError::InvalidParameter {
            name: "duration",
            value: duration,
        });
    }
    if !dt.is_finite() || dt <= 0.0 {
        return set_error(RhythmsError::NonPositiveStep(dt));
    }
    let dist = FrequencyDistribution::Lorentzian {
        center: center_omega,
        gamma,
    };
    let mut net = match PhaseNetwork::from_distribution(n, dist, coupling, seed)
        .and_then(|net| net.with_noise(noise))
    {
        Ok(net) => net,
        Err(e) => return set_error(e),
    };

    let total_steps = ((duration / dt).round().max(0.0) as usize).min(20_000);
    let stride = (total_steps / 160).max(1);
    let mut history = Vec::with_capacity(162);
    history.push((0.0, net.state().order.r));
    for step in 1..=total_steps {
        net.step(Seconds(dt));
        if step % stride == 0 || step == total_steps {
            history.push((net.state().time, net.state().order.r));
        }
    }
    pack_kuramoto(&net, dist, coupling, &history)
}

/// Initialises the live-playing Kuramoto network and writes its initial snapshot.
#[no_mangle]
pub unsafe extern "C" fn rhythms_kuramoto_live_init(
    n: usize,
    center_omega: f64,
    gamma: f64,
    coupling: f64,
    noise: f64,
    seed: u64,
) -> i32 {
    let dist = FrequencyDistribution::Lorentzian {
        center: center_omega,
        gamma,
    };
    let net = match PhaseNetwork::from_distribution(n, dist, coupling, seed)
        .and_then(|net| net.with_noise(noise))
    {
        Ok(net) => net,
        Err(e) => return set_error(e),
    };
    let history = vec![(0.0, net.state().order.r)];
    let len = pack_kuramoto(&net, dist, coupling, &history);
    LIVE_KURAMOTO = Some(LiveKuramoto { net, dist, history });
    len
}

/// Steps the live Kuramoto network forward by `steps` ticks of `dt` seconds.
#[no_mangle]
pub unsafe extern "C" fn rhythms_kuramoto_live_step(
    coupling: f64,
    noise: f64,
    steps: usize,
    dt: f64,
) -> i32 {
    if !dt.is_finite() || dt <= 0.0 {
        return set_error(RhythmsError::NonPositiveStep(dt));
    }
    let Some(live) = LIVE_KURAMOTO.as_mut() else {
        return set_error_msg("live kuramoto network not initialised");
    };
    live.net
        .apply(PhaseNetworkInput::SetUniformCoupling(coupling));
    live.net.apply(PhaseNetworkInput::SetNoise(noise));
    let clamped = steps.min(1000);
    for _ in 0..clamped {
        live.net.step(Seconds(dt));
    }
    live.history
        .push((live.net.state().time, live.net.state().order.r));
    if live.history.len() > 240 {
        let excess = live.history.len() - 240;
        live.history.drain(0..excess);
    }
    pack_kuramoto(&live.net, live.dist, coupling, &live.history)
}

fn pack_pair(pair: &Pair, history: &[[f64; 4]]) -> i32 {
    let st = pair.state();
    let mut out = Vec::with_capacity(7 + 4 * history.len());
    out.push(if st.is_locked() { 1.0 } else { 0.0 });
    out.push(st.locked_phase().unwrap_or(f64::NAN));
    out.push(st.beat_period().unwrap_or(f64::NAN));
    out.push(st.theta1);
    out.push(st.theta2);
    out.push(st.phase_difference());
    out.push(history.len() as f64);
    for row in history {
        out.extend_from_slice(row);
    }
    write_out_buf(out)
}

/// Simulates a two-oscillator Adler [`Pair`] from `t = 0` to `duration` seconds
/// at step `dt`, returning `[is_locked, locked_phase, beat_period, theta1,
/// theta2, phi, samples_len, (t, theta1, theta2, phi)...]` in `OUT_BUF`.
#[no_mangle]
pub unsafe extern "C" fn rhythms_pair_eval(
    omega1: f64,
    omega2: f64,
    coupling: f64,
    anti_phase: i32,
    phi0: f64,
    duration: f64,
    dt: f64,
) -> i32 {
    if !duration.is_finite() || duration < 0.0 {
        return set_error(RhythmsError::InvalidParameter {
            name: "duration",
            value: duration,
        });
    }
    if !dt.is_finite() || dt <= 0.0 {
        return set_error(RhythmsError::NonPositiveStep(dt));
    }
    let mode = if anti_phase != 0 {
        PairMode::AntiPhase
    } else {
        PairMode::InPhase
    };
    let mut pair = match Pair::with_mode(omega1, omega2, coupling, mode, phi0, 0.0, 1) {
        Ok(p) => p,
        Err(e) => return set_error(e),
    };
    let total_steps = ((duration / dt).round().max(0.0) as usize).min(20_000);
    let stride = (total_steps / 240).max(1);
    let mut history = Vec::with_capacity(242);
    let s0 = pair.state();
    history.push([s0.time, s0.theta1, s0.theta2, s0.phase_difference()]);
    for step in 1..=total_steps {
        pair.step(Seconds(dt));
        if step % stride == 0 || step == total_steps {
            let s = pair.state();
            history.push([s.time, s.theta1, s.theta2, s.phase_difference()]);
        }
    }
    pack_pair(&pair, &history)
}

/// Initialises the live-playing two-oscillator pair and writes its initial snapshot.
#[no_mangle]
pub unsafe extern "C" fn rhythms_pair_live_init(
    omega1: f64,
    omega2: f64,
    coupling: f64,
    anti_phase: i32,
    phi0: f64,
) -> i32 {
    let mode = if anti_phase != 0 {
        PairMode::AntiPhase
    } else {
        PairMode::InPhase
    };
    let pair = match Pair::with_mode(omega1, omega2, coupling, mode, phi0, 0.0, 1) {
        Ok(p) => p,
        Err(e) => return set_error(e),
    };
    let s0 = pair.state();
    let history = vec![[s0.time, s0.theta1, s0.theta2, s0.phase_difference()]];
    let len = pack_pair(&pair, &history);
    LIVE_PAIR = Some(LivePair { pair, history });
    len
}

/// Steps the live two-oscillator pair forward by `steps` ticks of `dt` seconds.
#[no_mangle]
pub unsafe extern "C" fn rhythms_pair_live_step(
    omega1: f64,
    omega2: f64,
    coupling: f64,
    anti_phase: i32,
    steps: usize,
    dt: f64,
) -> i32 {
    if !dt.is_finite() || dt <= 0.0 {
        return set_error(RhythmsError::NonPositiveStep(dt));
    }
    let Some(live) = LIVE_PAIR.as_mut() else {
        return set_error_msg("live pair not initialised");
    };
    let mode = if anti_phase != 0 {
        PairMode::AntiPhase
    } else {
        PairMode::InPhase
    };
    live.pair
        .apply(PairInput::SetFrequencies { omega1, omega2 });
    live.pair.apply(PairInput::SetCoupling(coupling));
    live.pair.apply(PairInput::SetMode(mode));
    let clamped = steps.min(1000);
    for _ in 0..clamped {
        live.pair.step(Seconds(dt));
    }
    let s = live.pair.state();
    live.history
        .push([s.time, s.theta1, s.theta2, s.phase_difference()]);
    if live.history.len() > 260 {
        let excess = live.history.len() - 260;
        live.history.drain(0..excess);
    }
    pack_pair(&live.pair, &live.history)
}

/// Deterministic probe: builds scenario `scenario` from `seed`, steps it
/// `steps` times, and returns the 64-bit FNV-1a state fingerprint.
#[no_mangle]
pub extern "C" fn rhythms_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Deterministic snapshot-replay check: builds scenario `scenario` from `seed`,
/// steps it `steps` times, snapshots, steps `k` times, restores, steps `k`
/// times again, and returns the matching fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn rhythms_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Deterministic 64-bit FNV-1a fingerprint of the current rhythms output
/// buffer, falling back to `rhythms_det_probe(0, 1, 1)` when empty.
#[no_mangle]
pub extern "C" fn rhythms_fingerprint() -> u64 {
    unsafe {
        if OUT_BUF.is_empty() {
            return determinism::probe(0, 1, 1);
        }
        let mut fp = simbiguity_core::Fingerprint::new();
        fp.usize(OUT_BUF.len()).f64s(&OUT_BUF);
        fp.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bridge keeps its output buffer, last error and live simulations in
    /// process-wide `static mut` slots, exactly as the single-threaded WASM
    /// page uses them. `cargo test` runs tests on parallel threads, so every
    /// test that calls the ABI holds this lock; without it two tests could
    /// grow and free `OUT_BUF` at the same time and corrupt the heap.
    static ABI_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn abi_lock() -> std::sync::MutexGuard<'static, ()> {
        ABI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn read_out() -> Vec<f64> {
        unsafe {
            let len = rhythms_out_len();
            if len == 0 {
                return Vec::new();
            }
            core::slice::from_raw_parts(rhythms_out_ptr(), len).to_vec()
        }
    }

    fn read_error() -> String {
        unsafe {
            let len = rhythms_last_error_len();
            let bytes = core::slice::from_raw_parts(rhythms_last_error_ptr(), len);
            String::from_utf8_lossy(bytes).into_owned()
        }
    }

    /// The rhythms WASM bridge exports ABI version 1, runs batch and live
    /// Kuramoto evaluations, and rejects invalid oscillator counts or step
    /// sizes with a diagnostic error.
    #[test]
    fn abi_version_and_kuramoto_eval_and_live() {
        let _guard = abi_lock();
        assert_eq!(rhythms_abi_version(), 1);
        unsafe {
            assert!(rhythms_kuramoto_eval(0, 3.0, 0.5, 2.0, 0.0, 1.0, 0.02, 1) < 0);
            assert!(!read_error().is_empty());
            assert!(rhythms_kuramoto_eval(16, 3.0, 0.5, 2.0, 0.0, -1.0, 0.02, 1) < 0);
            assert!(rhythms_kuramoto_eval(16, 3.0, 0.5, 2.0, 0.0, 1.0, 0.0, 1) < 0);

            let len = rhythms_kuramoto_eval(24, 3.2, 0.5, 2.4, 0.0, 4.0, 0.02, 42);
            assert!(len > 0);
            let out = read_out();
            assert_eq!(out.len(), len as usize);
            assert!(out[0] >= 0.0 && out[0] <= 1.0);
            assert!((out[2] - 1.0).abs() < 1e-12);

            LIVE_KURAMOTO = None;
            assert!(rhythms_kuramoto_live_step(2.0, 0.0, 2, 0.02) < 0);
            assert!(rhythms_kuramoto_live_init(0, 3.2, 0.5, 2.0, 0.0, 42) < 0);
            assert!(rhythms_kuramoto_live_init(16, 3.2, 0.5, 2.0, 0.0, 42) > 0);
            assert!(rhythms_kuramoto_live_step(2.0, 0.0, 2, 0.0) < 0);
            assert!(rhythms_kuramoto_live_step(2.0, 0.0, 3, 0.02) > 0);
        }
    }

    /// The rhythms WASM bridge computes Adler in-phase locking (`pi/6` at
    /// `K = 1, detuning = 0.5`), supports anti-phase mode, and rejects invalid
    /// live or batch inputs.
    #[test]
    fn pair_eval_and_live_in_phase_and_anti_phase() {
        let _guard = abi_lock();
        unsafe {
            assert!(rhythms_pair_eval(3.25, 2.75, 1.0, 0, 1.0, -1.0, 0.02) < 0);
            assert!(rhythms_pair_eval(3.25, 2.75, 1.0, 0, 1.0, 2.0, 0.0) < 0);
            assert!(rhythms_pair_eval(3.25, 2.75, -1.0, 0, 1.0, 2.0, 0.02) < 0);

            let len = rhythms_pair_eval(3.25, 2.75, 1.0, 0, 1.0, 16.0, 0.02);
            assert!(len > 0);
            let out = read_out();
            assert_eq!(out[0], 1.0);
            assert!((out[1] - core::f64::consts::FRAC_PI_6).abs() < 1e-6);

            assert!(rhythms_pair_eval(3.1, 2.9, 1.2, 1, 0.5, 10.0, 0.02) > 0);

            LIVE_PAIR = None;
            assert!(rhythms_pair_live_step(3.25, 2.75, 1.0, 0, 2, 0.02) < 0);
            assert!(rhythms_pair_live_init(3.25, 2.75, -1.0, 0, 0.5) < 0);
            assert!(rhythms_pair_live_init(3.25, 2.75, 1.0, 1, 0.5) > 0);
            assert!(rhythms_pair_live_step(3.25, 2.75, 1.0, 1, 2, 0.0) < 0);
            assert!(rhythms_pair_live_step(3.25, 2.75, 1.0, 0, 4, 0.02) > 0);
        }
    }

    /// The rhythms WASM bridge reproduces the ~10 Hz Jansen-Rit alpha peak and
    /// sustained Wilson-Cowan oscillations while rejecting invalid parameters.
    #[test]
    fn cortex_and_wilson_cowan_eval_and_validation() {
        let _guard = abi_lock();
        unsafe {
            assert!(rhythms_cortex_eval(220.0, 1.5, -1.0, 2.0, 250.0, 42) < 0);
            assert!(rhythms_cortex_eval(220.0, 1.5, 1.0, 0.0, 250.0, 42) < 0);
            assert!(rhythms_cortex_eval(220.0, 1.5, 1.0, 2.0, 0.0, 42) < 0);
            assert!(rhythms_cortex_eval(220.0, -1.0, 1.0, 2.0, 250.0, 42) < 0);

            let len = rhythms_cortex_eval(220.0, 1.5, 1.5, 2.048, 250.0, 42);
            assert!(len > 0);
            let out = read_out();
            assert!(out[0] >= 8.0 && out[0] <= 12.5, "peak {}", out[0]);
            assert!(out[1] > 0.5, "alpha share {}", out[1]);

            assert!(rhythms_wilson_cowan_eval(1.25, 0.0, 0.0, 0.001, 42) < 0);
            assert!(rhythms_wilson_cowan_eval(1.25, 0.0, 0.3, 0.0, 42) < 0);
            assert!(rhythms_wilson_cowan_eval(f64::NAN, 0.0, 0.3, 0.001, 42) < 0);
            let wc_len = rhythms_wilson_cowan_eval(1.25, 0.0, 0.3, 0.001, 42);
            assert!(wc_len > 0);
            let wc_out = read_out();
            assert!(wc_out[3] - wc_out[2] > 0.1);
        }
    }

    /// The rhythms WASM bridge evaluates batch and live firefly swarms,
    /// handles manual torch pulses and occluders, and rejects invalid inputs.
    #[test]
    fn fireflies_eval_live_and_torch_pulse_validation() {
        let _guard = abi_lock();
        unsafe {
            assert!(rhythms_fireflies_eval(0, 60.0, 0.02, 90.0, 0.0, 0, 1.0, 0, 5.0, 0.02, 1) < 0);
            assert!(rhythms_fireflies_eval(20, 0.0, 0.02, 90.0, 0.0, 0, 1.0, 0, 5.0, 0.02, 1) < 0);
            assert!(
                rhythms_fireflies_eval(20, 60.0, 0.02, 90.0, 0.0, 0, 1.0, 0, -1.0, 0.02, 1) < 0
            );
            assert!(rhythms_fireflies_eval(20, 60.0, 0.02, 90.0, 0.0, 0, 1.0, 0, 5.0, 0.0, 1) < 0);

            let len = rhythms_fireflies_eval(24, 60.0, 0.03, 90.0, 0.05, 1, 1.15, 1, 4.0, 0.02, 42);
            assert!(len > 0);
            let out = read_out();
            assert_eq!(out.len(), len as usize);
            assert!(out[0] > 3.9);
            assert!(out[1] >= 0.0 && out[1] <= 1.0);
            assert_eq!(out[7] as usize, 24);

            assert!(rhythms_fireflies_live_init(0, 60.0, 0.02, 90.0, 0.0, 0, 1.0, 0, 42) < 0);
            assert!(rhythms_fireflies_live_init(16, 60.0, 0.02, 10.0, 0.05, 0, 1.2, 0, 42) > 0);
            assert!(rhythms_fireflies_live_step(0.02, 10.0, 0.05, 1, 1.2, 1, 2, 0.0) < 0);
            assert!(rhythms_fireflies_live_step(0.02, 15.0, 0.05, 1, 1.2, 1, 3, 0.02) > 0);
            assert!(rhythms_fireflies_live_step(0.02, 15.0, 0.05, 0, 1.2, 0, 2, 0.02) > 0);
            assert!(rhythms_fireflies_torch_pulse(0.14, 0.0) < 0);
            assert!(rhythms_fireflies_torch_pulse(0.14, 0.02) > 0);
        }
    }

    /// The rhythms WASM binary size budgets stay within 79,500 B (scalar) and 78,500 B (SIMD) and built artifacts fit under them.
    #[test]
    fn wasm_size_rhythms() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..");
        let per_bundle = root.join("site/pkg-budget/simbiguity_rhythms_wasm.txt");
        let budget_text = if per_bundle.is_file() {
            std::fs::read_to_string(&per_bundle).expect("read simbiguity_rhythms_wasm.txt")
        } else {
            std::fs::read_to_string(root.join("site/pkg-budget.txt")).expect("read pkg-budget.txt")
        };
        let find_budget = |artifact: &str| -> u64 {
            budget_text
                .lines()
                .map(str::trim)
                .find_map(|line| {
                    if line.is_empty() || line.starts_with('#') {
                        return None;
                    }
                    let mut parts = line.split_whitespace();
                    let name = parts.next()?;
                    let bytes = parts.next()?;
                    (name == artifact).then(|| bytes.parse::<u64>().expect("numeric budget"))
                })
                .unwrap_or_else(|| panic!("missing budget entry for {artifact}"))
        };

        let scalar_limit: u64 = 79_500;
        let simd_limit: u64 = 78_500;
        let scalar_budget = find_budget("simbiguity_rhythms_wasm.wasm");
        let simd_budget = find_budget("simbiguity_rhythms_wasm.simd.wasm");
        assert!(
            scalar_budget <= scalar_limit,
            "simbiguity_rhythms_wasm.wasm budget {scalar_budget} exceeds {scalar_limit}"
        );
        assert!(
            simd_budget <= simd_limit,
            "simbiguity_rhythms_wasm.simd.wasm budget {simd_budget} exceeds {simd_limit}"
        );

        for (artifact, budget) in [
            ("simbiguity_rhythms_wasm.wasm", scalar_budget),
            ("simbiguity_rhythms_wasm.simd.wasm", simd_budget),
        ] {
            let wasm_path = root.join("site/pkg").join(artifact);
            if wasm_path.exists() {
                let actual = std::fs::metadata(&wasm_path).unwrap().len();
                assert!(
                    actual <= budget,
                    "{artifact} actual size {actual} exceeds budget {budget}"
                );
            }
        }
    }
}
