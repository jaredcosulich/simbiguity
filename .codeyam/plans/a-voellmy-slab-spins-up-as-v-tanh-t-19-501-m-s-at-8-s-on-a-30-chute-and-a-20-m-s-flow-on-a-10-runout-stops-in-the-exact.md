---
title: "A Voellmy slab spins up as v∞·tanh(t/τ) = 19.501 m/s at 8 s on a 30° chute, and a 20 m/s flow on a 10° runout stops in the exact (w/D)·atan(u₀/w) = 11.867 s after 99.07 m"
mode: backend
createdAt: "2027-01-02T04:59:31Z"
source: manual
---

## Summary

The Voellmy-Salm solver (`AvalancheField` in `crates/simbiguity-avalanche/src/sim.rs`, friction in `apply_voellmy_friction` in `crates/simbiguity-avalanche/src/voellmy.rs`) is checked for its **end states** only. `voellmy_terminal_velocity_matches_analytic` runs a uniform 30° chute for 35 s and compares the speed it settles at with √(ξh(sin θ − μ cos θ)), within ±2%. `avalanche_stops_on_gentle_runout_slope` checks that flow on a slope with tan θ < μ comes to rest, with no creep. No test checks **how fast** a slab reaches terminal speed, or **how long and how far** a running avalanche takes to stop on a runout. Those times and distances are what the demo shows and what hazard maps are built from. A friction impulse applied twice per substep, a drag term scaled by the wrong depth power, or a Coulomb impulse missing cos θ would all leave both end-state tests green.

A uniform slab of depth h on an infinite plane obeys du/dt = g(sin θ − μ cos θ) − g u²/(ξh) exactly (the Voellmy ODE, with no spatial gradients). It has two closed-form solutions:

**Acceleration (tan θ > μ).** With A = g(sin θ − μ cos θ), v∞ = √(ξh(sin θ − μ cos θ)) and τ = v∞/A, a slab released from rest follows **u(t) = v∞·tanh(t/τ)** and travels **x(t) = v∞τ·ln cosh(t/τ)**. At θ = 30°, μ = 0.20, ξ = 1000 m/s², h = 2 m and g = 9.80665: v∞ = 25.5654 m/s and τ = 7.97731 s, so

- u(2 s) = **6.27853 m/s**, u(8 s) = **19.5009 m/s**, u(16 s) = **24.6560 m/s**
- x(8 s) = **88.909 m**

**Deceleration (tan θ < μ).** With D = g(μ cos θ − sin θ) and w = √(ξh(μ cos θ − sin θ)), the slab decelerates as u(t) = w·tan(atan(u₀/w) − Dt/w). It stops at **t_stop = (w/D)·atan(u₀/w)** after **x_stop = (w²/2D)·ln(1 + u₀²/w²)**. Launched at u₀ = 20 m/s on a 10° runout with μ = 0.30 (same ξ and h): D = 1.19439 m/s², w = 15.6073 m/s, so

- u(5 s) = **9.05058 m/s**
- t_stop = **11.8668 s**
- x_stop = **99.074 m**

The Coulomb-only estimate (ξ → ∞), u₀/D = 16.7 s and u₀²/2D = 167 m, overshoots both by about 40%. The rows therefore also show that the turbulent drag term is doing real work.

## Investigation

- **Values** come from a scratch python3 check of the closed forms. It also transcribed `apply_voellmy_friction` (gravity impulse, then Coulomb stick-stop, then the rationalised implicit quadratic drag root) as a scalar recursion. At dt = 0.02 s the recursion gives u(8 s) = 19.4893 (−0.06%), u(16 s) = 24.6500 (−0.02%), and stops at 11.88 s after 98.99 m. At dt = 0.05 s it gives u(8 s) = 19.4718 (−0.15%), and stops at 11.90 s after 98.86 m. The tolerances below sit well above this first-order splitting error and well below any real defect.
- **The bed-parallel gravity is g sin θ.** `compute_bed_geometry` (`crates/simbiguity-avalanche/src/earth_pressure.rs`) sets `gx = −g·(∂b/∂x)·cos θ = g tan θ cos θ`. A linear bed from the existing `uniform_chute_bed` helper has an exact gradient even at the clamped halo.
- **Uniform depth keeps the ODE exact.** With `Boundary::PeriodicX` and uniform depth and velocity, the hydrostatic fluxes 0.5·k·g·h²·cos θ cancel cell by cell. Depth stays h, and every cell follows the scalar recursion. `set_uniform_velocity(u₀, 0.0)` sets qx = h·u₀.
- **One substep per frame.** `TARGET_CFL = 0.42` with dx = 5 m and the fastest wave speed u + √(3gh cos θ) ≈ 33 m/s allows 0.064 s, so a 0.02 s step never substeps.
- **Not already covered.** No test or plan under `.codeyam/plans/` or `.codeyam/plans/completed/` mentions tanh spin-up, a stopping time, or a Voellmy stopping distance. The completed Coulomb-pile plan checks ξ = 1e9 (pure Coulomb) centre-of-mass travel on a spreading pile, not a uniform slab.

## Key Decisions

- **The continuous closed form is the target.** The engine is meant to integrate the Voellmy ODE. Its first-order time-splitting error at dt = 0.02 s is at most 0.1% of speed and 0.02 s of stopping time, and it is noted in the test comments only.
- **Stopping time is read on the step grid.** The test records the first step at which `mean_active_speed()` is 0. Distance is the sum of `mean_active_speed() · dt` over the run.
- **The engine changes, not the expected value.** If a row misses, check the order of the gravity, Coulomb and drag updates in `apply_voellmy_friction` (and `apply_voellmy_friction_x2`), the `a = g·dt/(ξh²)` factor, and `gx` in `compute_bed_geometry` before touching a tolerance.
- **No existing check loosens.** The terminal-velocity and arrest tests keep their limits.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-avalanche/tests/voellmy_transients.rs` (new)

Setup: a 16 × 4 field with dx = 5 m on a linear chute bed (the same shape as `uniform_chute_bed` in `tests/acceptance.rs`, copied locally), `Boundary::PeriodicX`, uniform depth 2 m, and `VoellmyParams { mu, xi: 1000.0, entrainment_rate: 0.0, powder_entrainment: 0.0, ..VoellmyParams::dry_snow() }`, stepped at 0.02 s.

- `released_slab_speed_at_2_s_follows_tanh`: 30° slope, μ = 0.20, released from rest, speed at t = 2 s.
- `released_slab_speed_at_8_s_follows_tanh`: the same, at t = 8 s.
- `released_slab_speed_at_16_s_follows_tanh`: the same, at t = 16 s.
- `released_slab_travel_at_8_s_follows_log_cosh`: the integrated travel at t = 8 s.
- `runout_slab_speed_at_5_s_follows_tangent_law`: 10° slope, μ = 0.30, `set_uniform_velocity(20.0, 0.0)`, speed at t = 5 s.
- `runout_slab_stops_at_voellmy_stopping_time`: the first t with `mean_active_speed() == 0.0`.
- `runout_slab_stops_after_voellmy_stopping_distance`: the integrated travel to rest.
- `voellmy_closed_forms_satisfy_the_ode`: the helper's u(t) from both closed forms, differentiated by central difference, matches A − g u²/(ξh) (and −D − g u²/(ξh)) to 1e-8. This guards the test's own formulas.

### 2. Fix, if the tests fail

**Files**: `crates/simbiguity-avalanche/src/voellmy.rs` (`apply_voellmy_friction`, `apply_voellmy_friction_x2`), `crates/simbiguity-avalanche/src/earth_pressure.rs` (`compute_bed_geometry`), `crates/simbiguity-avalanche/src/savage_hutter.rs`

### 3. Capability text

**File**: `crates/simbiguity-avalanche/capabilities/voellmy-salm-rheology-and-runout.toml`

Add the spin-up law u = v∞·tanh(t/τ) and the stopping time and distance (w/D)·atan(u₀/w) and (w²/2D)·ln(1 + u₀²/w²) to `description`, and the new tests to `proves`.

## Reused existing code

- `AvalancheField::{new, set_boundary, set_depth, set_uniform_velocity, mean_active_speed, step}` (`crates/simbiguity-avalanche/src/sim.rs`)
- `VoellmyParams::dry_snow`, `voellmy_terminal_velocity`, `GRAVITY`, `DEG_TO_RAD` (`crates/simbiguity-avalanche/src/voellmy.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `released_slab_speed_at_2_s_follows_tanh` | 6.27853 m/s | ±0.5% | required | v∞·tanh(t/τ), v∞ = 25.5654 m/s, τ = 7.97731 s |
| `released_slab_speed_at_8_s_follows_tanh` | 19.5009 m/s | ±0.5% | required | same, t = 8 s |
| `released_slab_speed_at_16_s_follows_tanh` | 24.6560 m/s | ±0.5% | required | same, t = 16 s |
| `released_slab_travel_at_8_s_follows_log_cosh` | 88.909 m | ±0.5% | required | v∞τ·ln cosh(t/τ) |
| `runout_slab_speed_at_5_s_follows_tangent_law` | 9.05058 m/s | ±0.5% | required | w·tan(atan(u₀/w) − Dt/w), 10°, μ = 0.30, u₀ = 20 m/s |
| `runout_slab_stops_at_voellmy_stopping_time` | 11.8668 s | ±0.06 s | required | (w/D)·atan(u₀/w); Coulomb-only 16.7 s |
| `runout_slab_stops_after_voellmy_stopping_distance` | 99.074 m | ±0.5 m | required | (w²/2D)·ln(1 + u₀²/w²); Coulomb-only 167 m |
| `voellmy_closed_forms_satisfy_the_ode` | 0 | ≤ 1e-8 residual | required | guards the test's own formulas |

## Scenarios to Demonstrate

- The avalanche demo on a uniform chute: a released slab reaches 76% of its terminal speed after one time constant τ = 7.98 s, and a 20 m/s flow onto a 10° runout stops in about 12 s after about 99 m