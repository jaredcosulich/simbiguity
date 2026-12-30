---
title: "The double pendulum swings at its two textbook normal-mode frequencies and keeps its energy while chaotic"
mode: backend
createdAt: "2026-12-30T02:33:11Z"
source: manual
---

## Summary

The physics page's double pendulum demo is meant to teach chaos, but nothing checks that the engine gets the double pendulum's physics right. The existing tests check that the two twins diverge and that the camera frames them. They never compare the motion with the textbook result. This plan adds three checks against analytic answers for two 1 kg bobs on two equal rods. First, the slow normal mode has frequency `ω² = (2 − √2)·g/l`. Second, the fast normal mode has `ω² = (2 + √2)·g/l`, with the bob amplitudes in the ratios `+√2` and `−√2`. Third, total energy stays constant through a minute of chaotic swinging. If any check fails, the integrator or the rod constraint is fixed.

## Key Decisions

- **Normal modes are the analytic anchor.** For small angles with equal masses and equal lengths, the linearised equations give exact frequencies and mode shapes. With `l = 1 m` and `g = 9.81`, the slow mode has `T = 2.6211 s` and the fast mode has `T = 1.0857 s`. A pure-mode start (`θ₂ = ±√2·θ₁`, `θ₁ = 0.02 rad`) must keep its period and stay pure. If the solver couples the two rods wrongly, energy leaks into the other mode, and a period test alone would miss that.
- **Energy over a chaotic run is the large-amplitude check.** This is the demo's own pose, released 135° from straight down, run for 60 s at the demo's `dt = 1/240`. It pins the drift of `World::compute_energy().total()`. Divergence of the twins tests sensitivity, and energy conservation tests that the chaos is the physics rather than an integrator artefact.
- **Build in the engine crate, not the bridge.** The tests build the pendulum directly with `World::add_particle` / `add_rod`, like `pendulum_small_angle`. They then check that `create_double_pendulum` uses the same integrator, so the demo is covered too.
- **Lyapunov exponent declined.** Published largest-exponent values depend on the energy level and the definition used, so there is no single number the test could honestly require.

## Implementation

### 1. Normal-mode tests

**File**: `crates/simbiguity-physics/src/world_tests.rs`

Add `double_pendulum_slow_mode_period` and `double_pendulum_fast_mode_period`. Measure the period of `θ₁` from interpolated zero crossings over 10 periods. Track the mode purity as the ratio of the other mode's projected amplitude to the started one's. If the file is near its size limit, put the tests in `crates/simbiguity-physics/src/double_pendulum_tests.rs` (new), wired as the other `*_tests.rs` modules are in `lib.rs`.

### 2. Chaotic-energy test

**File**: `crates/simbiguity-physics/src/world_tests.rs`

Add `double_pendulum_energy_holds_through_chaos`. Use the demo geometry (2 m rods, a 135° release) and step for 60 s at 1/240 s with the integrator the demo uses. Record the max of `|ΔE/E₀|`.

### 3. Fix whatever goes red

If a mode drifts or energy leaks past the bound, fix the rod-constraint projection or the velocity update in `crates/simbiguity-physics/src/world_integrate.rs` / `constraints.rs`. Never widen the tolerance. The existing pendulum and twin-divergence tests must stay green.

## Reused existing code

- `World::add_particle`, `World::add_rod`, `World::step`, `World::compute_energy` (`crates/simbiguity-physics/src/world.rs`, `crates/simbiguity-physics/src/world_energy.rs`)
- `create_double_pendulum` in `crates/simbiguity-physics-wasm/src/presets.rs` (glossary entry: `create_double_pendulum`), the demo geometry
- The pattern of `pendulum_small_angle` / `pendulum_energy_is_conserved_by_verlet` in `crates/simbiguity-physics/src/world_tests.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `double_pendulum_slow_mode_period` | 2.6211 | ±0.5% | required | s; l = 1 m, m = 1 kg, θ₁ = 0.02 rad, θ₂ = +√2·θ₁ |
| `double_pendulum_fast_mode_period` | 1.0857 | ±0.5% | required | s; θ₂ = −√2·θ₁ |
| `double_pendulum_slow_mode_period` | ≤ 0.02 | — | required | other-mode amplitude / started-mode amplitude after 10 periods |
| `double_pendulum_energy_holds_through_chaos` | ≤ 0.01 | — | target | max abs(ΔE/E₀) over 60 s at dt = 1/240, 135° release |

## Scenarios to Demonstrate

- A slow-mode start swinging in phase for 10 periods
- A fast-mode start swinging in opposition
- The demo's chaotic release, with energy logged across 60 s