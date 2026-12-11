//! WASM bridge exports for Levitt staircases, ex-Gaussian reaction times and Donders subtraction.

use core::slice;
use simbiguity_core::{Seconds, Simulation};
use simbiguity_perception::{
    donders_subtraction, hick_rt, ExGaussian, PerceptionError, PsychometricFunction, ReactionSim,
    Staircase, StaircaseRule, StaircaseStepMode,
};

use crate::{set_error, set_out};

/// Runs a seeded Levitt staircase on a cumulative-normal model observer for `trials` steps.
///
/// Output layout in `OUT_BUF`:
/// - `[0..6]`: `[target_prop, true_stimulus_at_target, est_threshold, obs_eval_at_est, reversal_count, trials]`
/// - next `trials * 3`: interleaved `[stimulus, correct (0/1), reversal (0/1)]`
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn perception_staircase_run(
    down: u32,
    up: u32,
    initial: f64,
    step_delta: f64,
    min_stim: f64,
    max_stim: f64,
    obs_threshold: f64,
    obs_sigma: f64,
    guess: f64,
    trials: usize,
    seed: u32,
) -> i32 {
    let rule = match StaircaseRule::try_new(down, up) {
        Ok(r) => r,
        Err(e) => return set_error(e),
    };
    let observer =
        match PsychometricFunction::try_cumulative_normal(obs_threshold, obs_sigma, guess, 0.0) {
            Ok(o) => o,
            Err(e) => return set_error(e),
        };
    let mut sim = match Staircase::try_new(
        rule,
        initial,
        StaircaseStepMode::Linear(step_delta),
        min_stim,
        max_stim,
        u64::from(seed),
    ) {
        Ok(s) => s.with_model_observer(observer),
        Err(e) => return set_error(e),
    };

    for _ in 0..trials {
        sim.step(Seconds(1.0));
    }

    let st = sim.state();
    let target_prop = rule.target_proportion();
    let true_x = observer.inverse(target_prop).unwrap_or(obs_threshold);
    let est = st.estimated_threshold().unwrap_or(st.current_stimulus);
    let est_p = observer.eval(est);

    let mut out = Vec::with_capacity(6 + st.history.len() * 3);
    out.extend_from_slice(&[
        target_prop,
        true_x,
        est,
        est_p,
        st.reversals.len() as f64,
        st.history.len() as f64,
    ]);
    for t in &st.history {
        out.push(t.stimulus);
        out.push(if t.correct { 1.0 } else { 0.0 });
        out.push(if t.reversal { 1.0 } else { 0.0 });
    }
    let count = st.history.len() as i32;
    set_out(out);
    count
}

/// Replays a visitor's own responses (`1.0` = correct, `0.0` = incorrect)
/// through a Levitt staircase.
///
/// Output layout in `OUT_BUF`:
/// - `[0..4]`: `[next_stimulus, est_threshold_or_nan, reversal_count, trials]`
/// - next `count * 3`: interleaved `[stimulus, correct, reversal]`
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn perception_staircase_replay(
    responses_ptr: *const f64,
    count: usize,
    down: u32,
    up: u32,
    initial: f64,
    step_delta: f64,
    min_stim: f64,
    max_stim: f64,
) -> i32 {
    let rule = match StaircaseRule::try_new(down, up) {
        Ok(r) => r,
        Err(e) => return set_error(e),
    };
    let mut sim = match Staircase::try_new(
        rule,
        initial,
        StaircaseStepMode::Linear(step_delta),
        min_stim,
        max_stim,
        0,
    ) {
        Ok(s) => s,
        Err(e) => return set_error(e),
    };
    let responses = if count == 0 {
        &[]
    } else {
        slice::from_raw_parts(responses_ptr, count)
    };
    for &r in responses {
        sim.record_response(r >= 0.5);
    }
    let st = sim.state();
    let est = st.estimated_threshold().unwrap_or(f64::NAN);
    let mut out = Vec::with_capacity(4 + st.history.len() * 3);
    out.extend_from_slice(&[
        st.current_stimulus,
        est,
        st.reversals.len() as f64,
        st.history.len() as f64,
    ]);
    for t in &st.history {
        out.push(t.stimulus);
        out.push(if t.correct { 1.0 } else { 0.0 });
        out.push(if t.reversal { 1.0 } else { 0.0 });
    }
    let len = st.history.len() as i32;
    set_out(out);
    len
}

/// Evaluates seeded simple & choice ex-Gaussian reaction times, Donders
/// subtraction, theoretical ex-Gaussian PDFs and Hick's law for `n = 1..=8`.
///
/// Output layout in `OUT_BUF`:
/// - `[0..6]`: `[simple_mean_s, choice_mean_s, decision_time_s, std_error_s, simple_theo_mean_s, choice_theo_mean_s]`
/// - `[6..14]`: Hick's law RT (s) for `n = 1..=8`
/// - `[14]`: `pdf_points` (`66` over `0.05..=0.70` s)
/// - next `66 * 3`: interleaved `[t_s, simple_pdf, choice_pdf]`
/// - next `1`: `trials`
/// - next `trials * 2`: interleaved `[simple_sample_s, choice_sample_s]`
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn perception_reaction_eval(
    simple_mu: f64,
    simple_sigma: f64,
    simple_tau: f64,
    choice_mu: f64,
    choice_sigma: f64,
    choice_tau: f64,
    trials: usize,
    seed: u32,
    hick_a: f64,
    hick_b: f64,
) -> i32 {
    if trials == 0 {
        return set_error(PerceptionError::EmptySample);
    }
    let simple_dist = match ExGaussian::try_new(simple_mu, simple_sigma, simple_tau) {
        Ok(d) => d,
        Err(e) => return set_error(e),
    };
    let choice_dist = match ExGaussian::try_new(choice_mu, choice_sigma, choice_tau) {
        Ok(d) => d,
        Err(e) => return set_error(e),
    };

    let mut s_sim = ReactionSim::new(simple_dist, u64::from(seed));
    let mut c_sim = ReactionSim::new(choice_dist, u64::from(seed).wrapping_add(10_007));
    for _ in 0..trials {
        s_sim.step(Seconds(1.0));
        c_sim.step(Seconds(1.0));
    }

    let donders = match donders_subtraction(&s_sim.state().samples_s, &c_sim.state().samples_s) {
        Ok(d) => d,
        Err(e) => return set_error(e),
    };

    let mut hick_vals = [0.0_f64; 8];
    for (idx, slot) in hick_vals.iter_mut().enumerate() {
        *slot = match hick_rt(hick_a, hick_b, idx + 1) {
            Ok(v) => v,
            Err(e) => return set_error(e),
        };
    }

    let pdf_n = 66usize;
    let mut out = Vec::with_capacity(16 + pdf_n * 3 + trials * 2);
    out.extend_from_slice(&[
        donders.simple_mean_s,
        donders.choice_mean_s,
        donders.decision_time_s,
        donders.std_error_s,
        simple_dist.mean(),
        choice_dist.mean(),
    ]);
    out.extend_from_slice(&hick_vals);
    out.push(pdf_n as f64);
    for i in 0..pdf_n {
        let t = 0.05 + 0.65 * (i as f64 / (pdf_n - 1) as f64);
        out.push(t);
        out.push(simple_dist.pdf(t));
        out.push(choice_dist.pdf(t));
    }
    out.push(trials as f64);
    for i in 0..trials {
        out.push(s_sim.state().samples_s[i]);
        out.push(c_sim.state().samples_s[i]);
    }
    let len = out.len() as i32;
    set_out(out);
    len
}

/// Runs Donders subtraction on visitor-recorded simple and choice reaction times (in seconds).
///
/// Writes `[simple_mean_s, choice_mean_s, decision_time_s, std_error_s]` to `OUT_BUF`.
#[no_mangle]
pub unsafe extern "C" fn perception_donders_from_samples(
    simple_ptr: *const f64,
    simple_len: usize,
    choice_ptr: *const f64,
    choice_len: usize,
) -> i32 {
    let simple = if simple_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(simple_ptr, simple_len)
    };
    let choice = if choice_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(choice_ptr, choice_len)
    };
    match donders_subtraction(simple, choice) {
        Ok(est) => {
            set_out(vec![
                est.simple_mean_s,
                est.choice_mean_s,
                est.decision_time_s,
                est.std_error_s,
            ]);
            4
        }
        Err(e) => set_error(e),
    }
}
