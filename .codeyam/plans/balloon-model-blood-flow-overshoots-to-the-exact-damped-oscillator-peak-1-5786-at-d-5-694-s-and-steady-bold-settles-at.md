---
title: "Balloon-model blood flow overshoots to the exact damped-oscillator peak 1.5786 at π/ω_d = 5.694 s, and steady BOLD settles at Stephan's 0.025536 for sustained 1.5× flow"
mode: backend
createdAt: "2027-01-02T04:28:47Z"
source: manual
---

## Summary

The Balloon–Windkessel BOLD model (`crates/simbiguity-hemodynamics/src/balloon.rs`) is checked for rest (`balloon_rests_at_zero_bold`), for the steady venous volume under sustained flow (`balloon_steady_volume_follows_grubb`, v = f^α) and for field-strength and replay behaviour, all in `crates/simbiguity-hemodynamics/src/tests.rs`. Two exact results are not checked: how blood **flow** rises after a sustained stimulus switches on, and the steady **deoxyhaemoglobin and BOLD signal** that the fMRI demo plots.

1. **The flow subsystem is linear and closed-form.** ds/dt = ε·u − κ·s − γ(f − 1), df/dt = s is a damped oscillator in f − 1. For a step of ε·u = γ·X starting at rest:

   f(t) − 1 = X·[1 − e^{−κt/2}(cos ω_d t + (κ/2ω_d)·sin ω_d t)],  ω_d = √(γ − κ²/4)

   With the Friston (2000) priors κ = 0.65 s⁻¹, γ = 0.41 s⁻¹ and X = 0.5: **ω_d = 0.551702 rad/s**. Flow peaks at **t = π/ω_d = 5.69437 s** at **f = 1 + X(1 + e^{−κπ/2ω_d}) = 1.578566**, a 15.7% overshoot, the flow undershoot/overshoot the model is known for. At t = 2 s, **f = 1.245120**.

2. **The steady state is closed-form.** At sustained f, dv/dt = 0 gives v = f^α. Then dq/dt = 0 gives **q = f^α·E(f)/E₀** with E(f) = 1 − (1 − E₀)^{1/f}. At f = 1.5, α = 0.32, E₀ = 0.34: v = 1.138542, E = 0.241953, **q = 0.810218**. Put into Stephan et al. (2007) at 3 T (k₁ = 3.535116, k₂ = 0.1275, k₃ = 0.5, V₀ = 0.04), this gives **BOLD = 0.0255359**, a 2.55% signal rise.

## Investigation

- **Values** come from a scratch python3 check of the closed forms. A 1 ms RK4 integration of the full four-state ODE reproduced f(2 s) = 1.2451204, the peak 1.5785660 at t = 5.694 s, and the steady (v, q) = (1.1385424, 0.8102179).
- **The engine's equations match.** `Balloon::derivatives` is exactly the four ODEs above. `BalloonParams::bold_coefficients` gives ν₀ = 40.3·(B₀/1.5), k₁ = 4.3·ν₀·E₀·TE, k₂ = ε_iv·r₀·E₀·TE and k₃ = 1 − ε_iv, which are (3.535116, 0.1275, 0.5) at the 3 T defaults. `Balloon::bold_signal(v, q)` applies V₀[k₁(1 − q) + k₂(1 − q/v) + k₃(1 − v)].
- **Step size.** `max_stable_dt` is ~0.078 s for the defaults. The existing Grubb test steps at 0.05 s, and the tests here do too. RK4 at dt = 0.05 s with |λ|·dt ≲ 0.05 leaves a global error of ~1e-7 on f, well inside the bands.
- **The flow peak needs sub-step timing.** The test samples f every 0.05 s and fits a parabola through the three samples around the maximum to locate t_peak and f_peak. The sampling error of the raw maximum alone would be ~f″·dt²/8 ≈ 5e-5.

## Key Decisions

- **The model changes, not the expected value.** The flow trajectory, q_ss and BOLD_ss are computed in the test from the closed forms. If a required row misses, check `derivatives`, the RK4 stages in `rk4_step` and `bold_coefficients` before touching a band.
- **The flow rows isolate the linear subsystem.** They fail only if s or f is integrated wrongly, independent of the nonlinear v and q equations. The steady rows then check the nonlinear part.
- **No existing check loosens.** `balloon_steady_volume_follows_grubb`, `balloon_rests_at_zero_bold` and the HRF tests keep their limits.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-hemodynamics/src/balloon_exact_tests.rs` (new; registered as `#[cfg(test)] mod balloon_exact_tests;` in `crates/simbiguity-hemodynamics/src/lib.rs`, the same way `windkessel_exact_tests` is)

Helper `step_response(u: f64, t_end: f64) -> Vec<BalloonState>` runs `Balloon::new()` with `BalloonInput::SetNeuralActivity(u)` at dt = 0.05 s, using u = 0.5·γ/ε (f_ss = 1.5).

- `balloon_flow_at_two_seconds_matches_damped_oscillator`: f at t = 2.0 s.
- `balloon_flow_peaks_at_pi_over_omega_d`: parabolic-fit time of the first flow maximum.
- `balloon_flow_peak_overshoots_by_exp_minus_kappa_pi_over_two_omega_d`: parabolic-fit f at the first maximum.
- `balloon_steady_deoxyhaemoglobin_matches_closed_form`: q after 120 s.
- `balloon_steady_bold_at_3t_matches_stephan`: `state().bold` after 120 s, compared against V₀[k₁(1 − q) + k₂(1 − q/v) + k₃(1 − v)] evaluated at the closed-form v and q.

### 2. Fix, if the tests fail

**File**: `crates/simbiguity-hemodynamics/src/balloon.rs`

### 3. Capability text

**File**: `crates/simbiguity-hemodynamics/capabilities/four-state-balloon-windkessel-bold-model.toml`

Add the closed-form flow step response (ω_d = √(γ − κ²/4), overshoot e^{−κπ/2ω_d}) and the steady q = f^α·E(f)/E₀ to `description`, and the new tests to `proves`.

## Reused existing code

- `Balloon::{new, apply, try_step, state, params, bold_signal}`, `BalloonParams::{friston_3t, bold_coefficients}`, `BalloonInput::SetNeuralActivity` (`crates/simbiguity-hemodynamics/src/balloon.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `balloon_flow_at_two_seconds_matches_damped_oscillator` | 1.245120 | ±1e-5 | required | 1 + X[1 − e^{−κt/2}(cos ω_d t + (κ/2ω_d) sin ω_d t)], X = 0.5, t = 2 s |
| `balloon_flow_peaks_at_pi_over_omega_d` | 5.69437 s | ±0.01 s | required | π/√(γ − κ²/4), κ = 0.65, γ = 0.41 |
| `balloon_flow_peak_overshoots_by_exp_minus_kappa_pi_over_two_omega_d` | 1.578566 | ±1e-4 | required | 1 + X(1 + e^{−κπ/2ω_d}) |
| `balloon_steady_deoxyhaemoglobin_matches_closed_form` | 0.810218 | ±1e-5 | required | f^α(1 − (1 − E₀)^{1/f})/E₀ at f = 1.5 |
| `balloon_steady_bold_at_3t_matches_stephan` | 0.0255359 | ±1e-6 | required | V₀[k₁(1 − q) + k₂(1 − q/v) + k₃(1 − v)] at 3 T, TE = 30 ms |

## Scenarios to Demonstrate

- The hemodynamics demo with a sustained stimulus switched on: blood flow overshoots to 1.58× baseline at 5.7 s before settling at 1.5×, and the BOLD trace levels off at a 2.55% rise