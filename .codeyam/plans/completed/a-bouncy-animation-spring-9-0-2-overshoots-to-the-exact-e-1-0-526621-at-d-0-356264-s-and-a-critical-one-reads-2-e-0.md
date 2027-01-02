---
title: "A bouncy animation spring (ω = 9, ζ = 0.2) overshoots to the exact −e^(−πζ/√(1−ζ²)) = −0.526621 at π/ω_d = 0.356264 s, and a critical one reads 2/e = 0.735759 at 1/ω, in one step or a thousand"
mode: backend
createdAt: "2027-01-02T06:08:22Z"
source: manual
---

## Summary

`Spring` (`crates/simbiguity-anim/src/spring.rs`) is the damped follower behind bulbs warming and cooling, cameras easing onto a new view, and tour moves. Its doc promises "the exact closed-form solution, not numerical integration". Its tests check that promise only **qualitatively**: it settles by its `settling_time` bound, a critically damped spring never crosses its target, an under-damped one "does overshoot" past −0.1, and two steps of dt equal one of 2dt. No test pins a single value of the response. A wrong ω_d, a dropped ζω term in the velocity, or swapped roots in the over-damped branch would pass every one of them, because each would still settle, still overshoot, and still compose.

The spring x″ = −ω²(x − target) − 2ζωx′, released from rest with error e₀ = 1, has exact responses:

- **Under-damped** (ζ < 1): e(t) = e^{−ζωt}(cos ω_dt + (ζω/ω_d) sin ω_dt), ω_d = ω√(1 − ζ²). First overshoot **−e^{−πζ/√(1−ζ²)}** at **t = π/ω_d**; one full damped period later the error is back on the starting side, smaller by the logarithmic-decrement ratio **e^{−2πζ/√(1−ζ²)}**.
- **Critically damped** (ζ = 1): e(t) = (1 + ωt)e^{−ωt}, v(t) = −ω²t·e^{−ωt}. At t = 1/ω, **e = 2/e**, **v = −ω/e**.
- **Over-damped** (ζ > 1): e(t) = c₁e^{r₁t} + c₂e^{r₂t}, r₁,₂ = −ω(ζ ∓ √(ζ² − 1)), c₂ = −r₁/(r₂ − r₁), c₁ = 1 − c₂.

For ω = 9 rad/s (the stiffness the existing tests use):

| Case | Time | Exact value |
|---|---|---|
| ζ = 0.2, first overshoot | π/ω_d = 0.356264 s | **−0.526621** |
| ζ = 0.2, second peak | 2π/ω_d = 0.712528 s | **+0.277329** |
| ζ = 1, t = 1/ω | 0.111111 s | **0.735759**, v = **−3.31091 s⁻¹** |
| ζ = 2 | 0.5 s | **0.322624** |
| ζ = 2 | 1.0 s | **0.0966134** |

Because the update is closed-form, the same values must come out of **one** step of the full time and of many small steps.

The critically damped `settling_time(0.01)` solves (1 + x)e^{−x} = 0.01 by Newton. That is the exact crossing, x = 6.63835, so **t = 0.737595 s** at ω = 9. The spring's error there must equal 0.01 itself, not just be below it.

## Investigation

- **Values** come from a scratch python3 check of the closed forms above, including the Newton solve for the critical settling time (converged to x = 6.638352067994).
- **The API reaches every value.** `Spring::new(1.0, omega, zeta)`, set `target = 0.0`, then `step(dt)`, `value()`, `velocity()` and `settling_time(tol)` are all public (`Spring` is re-exported from `crates/simbiguity-anim/src/lib.rs`).
- **Sampling at 1/120 s would blur the peak.** The nearest 1/120 s sample to the first overshoot is 0.358333 s, where e = −0.526529. So the tests step exactly to each analytic time rather than scanning frames for a maximum.
- **The file has room only for a separate test file.** `spring.rs` is about 270 lines with its in-module tests, so the new tests go in an integration-test file.
- **Not already covered.** No test in `crates/simbiguity-anim` and no plan under `.codeyam/plans/` or `.codeyam/plans/completed/` pins a `Spring` response value. `.codeyam/plans/completed/3d-rendering-and-animation-simbiguity-anim-simbiguity-render-a-webgl2-executor-and-the-3d-circuit-view.md` introduced the crate without values.

## Key Decisions

- **The closed form is the target.** Each test computes its expected value from ω and ζ in the test, not from another integrator.
- **The spring changes, not the expected value.** If a row misses, fix `evolve` in `spring.rs` before touching a tolerance.
- **No existing check loosens.** The four qualitative tests stay as they are.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-anim/tests/spring_closed_form.rs` (new)

Helper `released(zeta) -> Spring`: `Spring::new(1.0, 9.0, zeta)` with `target = 0.0`.

- `under_damped_spring_first_overshoot_is_exact`: one `step(π/ω_d)`.
- `under_damped_overshoot_is_the_same_in_small_steps`: 1000 steps of π/(1000ω_d) agree with the single step.
- `under_damped_peaks_shrink_by_the_logarithmic_decrement`: e(2π/ω_d) against the released error 1.
- `critical_spring_reads_two_over_e_at_one_over_omega`: value and velocity after `step(1/9)`.
- `critical_settling_time_is_the_exact_crossing`: |e| after `step(settling_time(0.01))`.
- `over_damped_spring_matches_the_two_exponentials`: values at 0.5 s and 1.0 s.
- `over_damped_small_steps_match_one_step`: 600 steps of 1/600 s against one step of 1 s.

### 2. Fix, if the tests fail

**File**: `crates/simbiguity-anim/src/spring.rs` (`evolve`, `settling_time`)

### 3. Capability text

**File**: `crates/simbiguity-anim/capabilities/springs.toml`

Add the exact response values to `description`, and the new test file to `proves`.

## Reused existing code

- `Spring::{new, step, value, velocity, settling_time}` and the public `target` field (`crates/simbiguity-anim/src/spring.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `under_damped_spring_first_overshoot_is_exact` | −0.526621 | ±1e-9 | required | −e^{−πζ/√(1−ζ²)}, ζ = 0.2, ω = 9 |
| `under_damped_overshoot_is_the_same_in_small_steps` | −0.526621 | ±1e-9 | required | 1000 steps |
| `under_damped_peaks_shrink_by_the_logarithmic_decrement` | 0.277329 | ±1e-9 | required | e(2π/ω_d)/e(0) = e^{−2πζ/√(1−ζ²)}, at 0.712528 s |
| `critical_spring_reads_two_over_e_at_one_over_omega` | 0.735759, v = −3.31091 | ±1e-9, ±1e-8 | required | (1 + ωt)e^{−ωt}, −ω²t·e^{−ωt} |
| `critical_settling_time_is_the_exact_crossing` | 0.737595 s, error 0.0100000 | ±1e-6 s, ±1e-9 | required | (1 + x)e^{−x} = 0.01, x = 6.63835 |
| `over_damped_spring_matches_the_two_exponentials` | 0.322624 at 0.5 s, 0.0966134 at 1.0 s | ±1e-9 | required | ζ = 2, r₁ = −2.41154 s⁻¹ |
| `over_damped_small_steps_match_one_step` | 0.0966134 | ±1e-9 | required | 600 steps of 1/600 s |

## Scenarios to Demonstrate

- A tour camera easing to a new angle with a bouncy spring (ζ = 0.2): it swings 53% past the target at 0.36 s, swings back to 28% of its original distance short of it at 0.71 s, and the same motion plays identically at 30 fps and 120 fps.