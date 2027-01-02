---
title: "A branch mode driven by gusts at its own frequency sways the exact 1/(2ζ) = 10.000 times its static lean at ζ = 0.05, 1.33038 at half the frequency and 0.332595 at twice it"
mode: backend
createdAt: "2027-01-02T06:08:22Z"
source: manual
---

## Summary

Every swaying branch and trunk in the plants engine is a `ModalOscillator` (`crates/simbiguity-plants/src/oscillator.rs`) driven by wind drag, inside `BranchModes` (`crates/simbiguity-plants/src/sway.rs`). Its tests in `crates/simbiguity-plants/src/lib.rs` check undamped energy conservation (`exact_oscillator_update_conserves_energy_undamped`), settling onto a **constant** load, and the static tip deflection under steady wind. None drives the oscillator with a **periodic** load. Gusts and vortex shedding are periodic, and a tree's danger in wind is resonance: a gust train at the trunk's own frequency. A wrong damping term in the underdamped branch of `step`, or an update that mishandles a load that changes every step, would pass every current test.

The forced damped oscillator ẍ + 2ζω₀ẋ + ω₀²x = a₀·sin(Ωt) has an exact steady state. With r = Ω/ω₀ and static deflection x_s = a₀/ω₀², the amplitude is

  **X/x_s = 1/√((1 − r²)² + (2ζr)²)**,  with phase lag **φ = atan2(2ζr, 1 − r²)**.

For ζ = 0.05 (a lightly damped branch):

| r | X/x_s | lag |
|---|---|---|
| 1 (resonance) | **10.0000** (= 1/(2ζ)) | 90° |
| 0.5 | **1.33038** | 3.81° |
| 2 | **0.332595** | 176.19° |

## Investigation

- **Values** come from a scratch python3 check. It evaluated the closed form and stepped a copy of `ModalOscillator::step`'s underdamped update for 100 s at f₀ = 1 Hz, ζ = 0.05, sampling the load at each step's **midpoint**. At dt = 1/600 s the steady amplitude was 9.99995, 1.330377 and 0.332587 of x_s, all within 3e-5 relative. At dt = 1/60 s it was 9.99543, 1.330094 and 0.331744 (up to 0.3% low). Sampling the load at the step's **start** instead gave 9.98173 at resonance.
- **Why midpoint sampling.** `step(dt, accel)` solves exactly for a load held constant over the step. Holding the step-start value delays the load by dt/2, which loses amplitude at first order. The midpoint value is second-order. The tests use it and say so.
- **Read the amplitude from the state, not from sample peaks.** In steady state x = X·sin(Ωt − φ), so X = √(x² + (ẋ/Ω)²) at any instant. That avoids the sampling error of taking a maximum over discrete steps.
- **Transient decay.** The free transient decays as e^{−ζω₀t}; after 80 s at ζ = 0.05, f₀ = 1 Hz it is e^{−25} ≈ 1e-11 of its start, so the steady state is clean by the time it is measured.
- **Not already covered.** No test in `crates/simbiguity-plants` and no plan under `.codeyam/plans/` or `.codeyam/plans/completed/` drives `ModalOscillator` or `BranchModes` periodically or pins an amplification factor. `.codeyam/plans/completed/branches-and-grass-that-sway-in-the-wind.md` set the frequency, energy and static-deflection values only.

## Key Decisions

- **The closed-form steady state is the target.** Each test computes X/x_s and φ from the formula above.
- **The oscillator changes, not the expected value.** If a row misses, check the underdamped branch of `ModalOscillator::step` before touching a tolerance.
- **No existing check loosens.** The energy, settling and static-deflection tests keep their limits.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-plants/tests/modal_resonance.rs` (new)

Helper `steady_amplitude(r, zeta, dt) -> (x_over_xs, lag_rad)`: `ModalOscillator::new(1.0, zeta)`, stepped for 100 s with `step(dt, sin(Ω·(t + dt/2)))`, then reads X = √(x² + (v/Ω)²)/x_s and the lag from the phase of (x, v) against the load at the final time.

- `resonant_gusts_amplify_a_branch_by_one_over_two_zeta`: r = 1, ζ = 0.05, dt = 1/600 s.
- `resonant_response_lags_the_load_by_a_quarter_cycle`: the lag at r = 1.
- `slow_gusts_amplify_by_the_exact_factor_below_resonance`: r = 0.5.
- `fast_gusts_are_filtered_above_resonance`: r = 2.
- `heavier_damping_lowers_the_resonant_peak`: r = 1 at ζ = 0.2 gives 2.5.
- `resonance_holds_at_a_sixty_hertz_frame_rate`: r = 1, dt = 1/60 s.

### 2. Fix, if the tests fail

**File**: `crates/simbiguity-plants/src/oscillator.rs` (`ModalOscillator::step`)

### 3. Capability text

**File**: `crates/simbiguity-plants/capabilities/modal-branch-wind-sway-euler-bernoulli-cantilevers.toml`

Add the forced-response amplification 1/√((1 − r²)² + (2ζr)²) to `description`, and the new tests to `proves`.

## Reused existing code

- `ModalOscillator::{new, step}` and its public `x`, `v`, `omega`, `damping_ratio` fields (`crates/simbiguity-plants/src/oscillator.rs`, re-exported from `crates/simbiguity-plants/src/lib.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `resonant_gusts_amplify_a_branch_by_one_over_two_zeta` | 10.0000 | ±0.1% | required | 1/(2ζ), ζ = 0.05, dt = 1/600 s |
| `resonant_response_lags_the_load_by_a_quarter_cycle` | 90.00° | ±0.2° | required | atan2(2ζ, 0) |
| `slow_gusts_amplify_by_the_exact_factor_below_resonance` | 1.33038 | ±0.1% | required | r = 0.5 |
| `fast_gusts_are_filtered_above_resonance` | 0.332595 | ±0.1% | required | r = 2 |
| `heavier_damping_lowers_the_resonant_peak` | 2.50000 | ±0.1% | required | ζ = 0.2 |
| `resonance_holds_at_a_sixty_hertz_frame_rate` | 10.0000 | ±0.5% | target | dt = 1/60 s measured 9.9954 |

## Scenarios to Demonstrate

- The wind demo's tree under a gust train tuned to its trunk frequency: the trunk sway builds to about ten times its steady-wind lean, and the same gusts at twice the frequency barely move it.