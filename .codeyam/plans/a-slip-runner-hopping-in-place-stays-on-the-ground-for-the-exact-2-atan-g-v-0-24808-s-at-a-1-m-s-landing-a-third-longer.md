---
title: "A SLIP runner hopping in place stays on the ground for the exact (π + 2·atan(g/ωv₀))/ω = 0.24808 s at a 1 m/s landing, a third longer than the spring's half period, at any frame rate"
mode: backend
createdAt: "2027-01-02T04:28:47Z"
source: manual
---

## Summary

The SLIP running model (`crates/simbiguity-locomotion/src/slip.rs`) is checked only for energy conservation during stance (`slip_stance_conserves_energy` in `crates/simbiguity-locomotion/tests/acceptance.rs`). Nothing checks **how long the foot stays on the ground** or **how far the leg compresses**. Those are the numbers that set duty factor, peak leg force and hop height in every gait built on it.

A vertical hop has an exact answer. With the foot directly below the mass, stance is m·ÿ = k(L₀ − y) − m·g while y < L₀. That is simple harmonic motion about y_e = L₀ − g/ω², with ω = √(k/m). For a touchdown at y = L₀ moving down at v₀:

- contact time **t_c = (π + 2·atan(g/(ω·v₀)))/ω**
- peak compression **δ_max = g/ω² + √((g/ω²)² + (v₀/ω)²)**
- lift-off at y = L₀ moving up at exactly v₀ (energy)

For m = 70 kg, k = 20,000 N/m, L₀ = 1.0 m, g = 9.81 m/s² (ω = 16.9031 rad/s):

- v₀ = 1.0 m/s: **t_c = 0.248080 s**, **δ_max = 0.102737 m**, peak leg force 2,054.7 N = 2.992 body weights
- v₀ = 2.0 m/s: **t_c = 0.219276 s**, **δ_max = 0.157538 m**

Without gravity in stance, t_c would be the half period π/ω = 0.185859 s. Gravity lengthens ground contact by a third at a 1 m/s landing. That is the teaching point.

**The gap.** `SlipModel::step` interpolates the touchdown inside a substep, but it only notices lift-off at the *end* of a 0.5 ms RK4 substep (`r >= rest_length_m && radial_vel > 0.0`). So the stance it reports can run up to 0.5 ms long, 0.2% of t_c. The model also keeps no record of when stance began or ended. A caller stepping at 1/60 s cannot measure contact time at all.

## Investigation

- **Values** come from a scratch python3 check. It evaluated the closed forms, and a 1 µs explicit integration of the same ODE gave t_c = 0.248080 s and lift-off speed 1.000003 m/s.
- **RK4 itself is not the problem.** With h = 0.5 ms and ωh = 0.0085, the RK4 phase error per stance is ~(ωh)⁴/120·(ωt_c) ≈ 1e-10. The whole error budget is the lift-off event detection.
- **Vertical hops are reachable through the public API, though not through `SlipModel::new`.** `new` refuses touchdown angles outside (0.1, π/2), so a flight-phase drop lands the foot ahead of the mass. The fields `x, y, vx, vy` are public and `start_stance(foot_x, foot_y)` plants the foot. So the test sets `x = 0, y = L₀, vx = 0, vy = −v₀` and calls `start_stance(0.0, 0.0)`. `stance_accel` then has r̂ = (0, 1), and the problem is exactly one-dimensional.
- **`stance_accel` returns free fall at r ≥ L₀.** The first evaluation at exact touchdown (r = L₀) is therefore −g, which matches the spring force of zero there. No start-up artefact.

## Key Decisions

- **Interpolate lift-off the way touchdown already is.** When a stance substep ends with r ≥ L₀ and radial velocity > 0, locate the crossing of r = L₀ inside that substep. Use the cubic Hermite interpolant of the substep's start and end (y, ẏ), or one secant step on r(t) − L₀. Then record the lift-off time, set the state at that instant, and fly ballistically for the rest of the substep. A linear interpolation of r is not enough: at lift-off r is changing at v₀ but curving at ~g, which leaves an error of ~g·h²/(8v₀), about 3e-7 s.
- **Expose what was measured.** Add `last_stance_duration_s(&self) -> Option<f64>` (touchdown to lift-off, both interpolated) and `last_peak_compression_m(&self) -> Option<f64>`, recorded as the stance ends. Track elapsed model time internally so both are independent of the caller's `dt`.
- **The model changes, not the expected value.** t_c and δ_max are computed in the test from the closed forms. If a required row misses, fix the event handling in `step` before touching a band.
- **No existing check loosens.** `slip_stance_conserves_energy` and every gait/duty-factor test keep their limits.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-locomotion/tests/slip_vertical_hop.rs` (new)

Helper `vertical_hop(v0: f64, dt: f64) -> SlipModel`: builds `SlipModel::new(70.0, 1.0, 20_000.0, 9.81, 1.2, 1.0, 0.0)`, sets `x = 0, vx = 0, y = 1.0, vy = −v0`, calls `start_stance(0.0, 0.0)`, then steps at `dt` until the phase returns to `Flight`.

- `vertical_hop_contact_time_at_1_m_s_matches_closed_form`: v₀ = 1.0, dt = 1/60 s. Read `last_stance_duration_s()`.
- `vertical_hop_contact_time_at_2_m_s_matches_closed_form`: v₀ = 2.0.
- `vertical_hop_peak_compression_matches_closed_form`: v₀ = 1.0. Read `last_peak_compression_m()`.
- `vertical_hop_lifts_off_at_the_touchdown_speed`: v₀ = 1.0. `vy` right after lift-off, with the state rewound to the interpolated instant.
- `vertical_hop_contact_time_does_not_depend_on_caller_dt`: t_c at dt = 1/60 s against dt = 0.37 ms. This fails today, because the lift-off overshoot depends on where substep boundaries fall.
- `gravity_lengthens_contact_beyond_the_spring_half_period`: t_c(v₀ = 1.0) / (π/ω).

### 2. Lift-off event interpolation and stance bookkeeping

**File**: `crates/simbiguity-locomotion/src/slip.rs`

Add the lift-off interpolation to the `SlipPhase::Stance` arm of `step`, plus model-time and peak-compression tracking and the two accessors. If `slip.rs` passes ~300 lines, move the event helpers into `crates/simbiguity-locomotion/src/slip_events.rs`.

### 3. Capability text

**File**: `crates/simbiguity-locomotion/capabilities/spring-loaded-inverted-pendulum-slip-running-and-energy.toml`

Add the vertical-hop contact time (π + 2·atan(g/(ωv₀)))/ω and peak compression to `description`, and the new tests to `proves`.

## Reused existing code

- `SlipModel::{new, start_stance, step, leg_length, compression, total_energy}`, `SlipPhase` (`crates/simbiguity-locomotion/src/slip.rs`)
- The touchdown interpolation already in `SlipModel::step`, as the pattern for lift-off

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `vertical_hop_contact_time_at_1_m_s_matches_closed_form` | 0.248080 s | ±1e-5 s | required | (π + 2·atan(g/(ωv₀)))/ω, m = 70 kg, k = 20,000 N/m, v₀ = 1 m/s |
| `vertical_hop_contact_time_at_2_m_s_matches_closed_form` | 0.219276 s | ±1e-5 s | required | v₀ = 2 m/s |
| `vertical_hop_peak_compression_matches_closed_form` | 0.102737 m | ±1e-5 m | required | g/ω² + √((g/ω²)² + (v₀/ω)²) |
| `vertical_hop_lifts_off_at_the_touchdown_speed` | 1.00000 m/s | ±1e-5 m/s | required | energy conservation through stance |
| `vertical_hop_contact_time_does_not_depend_on_caller_dt` | 0.0 s | ±2e-6 s | required | \|t_c(1/60 s) − t_c(0.37 ms)\| |
| `gravity_lengthens_contact_beyond_the_spring_half_period` | 1.33477 | ±1e-4 | required | t_c / (π/ω) at v₀ = 1 m/s |

## Scenarios to Demonstrate

- The gaits demo's SLIP readout for a runner hopping in place at 1 m/s landing speed: ground contact 0.248 s, leg compressed 10.3 cm, peak leg force about 3 body weights, with the foot's contact bar the same length at any frame rate