---
title: "Round 5: oscillator tests that match the plan's resonance table"
mode: backend
createdAt: "2026-11-29T18:38:49Z"
source: manual
dependsOn: ["round-5-green-again-authorised-render-budget-one-check-all-script-and-a-screenshot-test-that-compares-pixels"]
---

## Summary

The oscillator plan (round 4) gave a table of ten closed-form checks with fixed parameters. `crates/simbiguity-physics/src/oscillator_tests.rs` ignores it:

- **Wrong parameters.**
  - `test_damped_oscillator_decay` uses k = 1, c = 0.1, dt = 0.01.
  - `test_driven_oscillator_resonance` uses k = 1, F₀ = 0.1, c = 0.1.
  - The plan specified m = 1, k = 100, c = 0.2, dt = 1e-4.
- **Inequalities instead of values.**
  - The decay test only asserts `|x| ≤ envelope + 1e-3`. A stopped mass would pass.
  - The resonance test asserts `0.8 < max_amplitude < 1.2`, a ±20% band where the plan said ±1%.
  - It also takes the maximum over the whole run, including the transient, not the steady-state amplitude.
- **Seven rows missing:**
  - damped period;
  - ω = 9.9, 20 and 5;
  - phase at resonance;
  - critical damping;
  - step force;
  - power balance.

This plan replaces the tests with the plan's table exactly, and fixes the engine wherever it misses.

## Key Decisions

**Common setup (all rows).**
- Mass m = 1 kg on a spring (k = 100 N/m, rest length 1) to a pinned anchor, gravity off.
- Drag c = 0.2 N·s/m via `add_drag`. That makes ω₀ = 10, ζ = 0.01, Q = 50.
- Velocity Verlet, dt = 1e-4.

**Steady-state amplitude.**
1. Discard the first 30·τ, where τ = 2m/c = 10 s, so discard 300 s.
2. Then take (max − min)/2 of the displacement over the last 10 drive periods.

Write this as a helper, `steady_amplitude(world, omega) -> f64`, with its own unit test on a synthetic sine.

**Speed.** 300 s at dt = 1e-4 is 3M steps per case.
- If the suite gets too slow, reduce settling by starting from the analytic steady-state initial condition: x = A·cos φ, v = −A·ω·sin φ. Then 5 periods of settling suffice.
- Document which method was used. Don't change dt or the tolerances.

## Implementation

### 1. Steady-state measurement helper

**File**: `crates/simbiguity-physics/src/oscillator_tests.rs`

Add the `steady_amplitude` helper and its own test.

### 2. Replace the tests with the plan's table

| Test | Expected |
|---|---|
| `free_decay_envelope_after_10s` (x₀ = 0.1, no drive) | peak amplitude in the period around t = 10 s: 0.1·e^(−1) = 0.036788 ± 0.5% |
| `damped_period` | 0.628350 s ± 1e-4 (mean of successive upward zero crossings) |
| `driven_at_resonance` (F₀ = 1 N, ω = 10) | 0.5000 ± 1% |
| `driven_at_9_9` | 0.35622 ± 1% |
| `driven_at_20` | 0.0033330 ± 1% |
| `driven_at_5` | 0.013332 ± 1% |
| `phase_lag_at_resonance` | 90° ± 2° |
| `critical_damping_no_overshoot` (c = 20, x₀ = 0.1) | min x > −1e-9; \|x\| < 1e-3 at t = 1.0 s |
| `step_force_settles_at_f_over_k` (F = 1 N step, c = 20) | 0.0100 ± 1e-5 |
| `power_balance_at_resonance` | the average drive power equals the average c·v² within 1% |

Delete the two inequality tests they replace. Keep the unit tests of `add_drag`, `add_drive` and the force application.

### 3. Fix the engine where rows fail

Likely suspects when a row misses:
- drive and drag forces evaluated at the wrong time inside Verlet (they must be re-evaluated at t + dt using the new velocity);
- double-application of drag;
- the drive using step-start time for both half-steps.

If a row still misses after an honest attempt, ignore it with the observed value.

### 4. Bridge check

**File**: `crates/simbiguity-physics-wasm/src/lib.rs`

Add a test running `phys_new_driven_oscillator(1, 100, 0.2, 1, 10)` that checks for 0.5 ± 1%.

## Reused existing code

- `World::add_drag` and `World::add_drive`
- the `Drive` and `DriveKind` types in `crates/simbiguity-physics/src/forces.rs`
- `World::step` and the Verlet integrator in `crates/simbiguity-physics/src/integrate.rs`
- `phys_new_driven_oscillator` (`crates/simbiguity-physics-wasm/src/lib.rs:904`)

## Reproduction Test

`driven_at_20` (0.0033330 ± 1%) is written against the current engine. Record whether it passes before any engine changes. The inequality tests never checked it.

## Acceptance rules (the whole build must meet these)

Each rule comes from a failure in rounds 1–4. Finalize may be deferred; that is the owner's choice. These rules still apply.

- **Commit only when green.** Run `sh scripts/check-all.sh` (added by the first round-5 plan) before every commit. If it exits non-zero, don't commit. In round 4, two plans committed with `build-site.sh` failing, and the dev server stopped starting.
- **Miss a number? Report it, don't move it.**
  - Keep the plan's value and tolerance.
  - Mark the test `#[ignore = "misses plan value: observed <x>"]`, or `test.skip` with the observed value in the message.
  - List it under NOT DELIVERED.
  - Changing an expected value, widening a tolerance, or swapping in different parameters than the plan's is not allowed. Round 4's oscillator tests used k = 1 and c = 0.1 instead of the plan's k = 100 and c = 0.2, with a ±20% band.
- **"Real WASM" means real WASM.** When a test is listed as running through the real engine, it must load the `.wasm` from `site/pkg/` and call it. Mocking the engine and asserting the mock's own values is not a test.
- **No hollow tests.** Forbidden:
  - tests that only check something "doesn't panic";
  - tests that only check a custom element registered;
  - asserting a constant;
  - an always-true condition;
  - an inequality where the plan gives a value and tolerance.
- **No fake output, placeholders, or console-only pages.** A page that only `console.log`s is not a demo. Also forbidden: "stub", "would go here", "wait", "We just verify", "remain stubs".
- **Never close a plan as "already shipped"** unless every file it creates exists and every test it names exists and passes. Round 4 closed the rigid-body plan this way with none of it built.
- **Don't loosen gates.** These are off limits:
  - coverage thresholds in `.codeyam/editor.json`;
  - `site/pkg-budget.txt` and `site/bench-budget.txt` (except where a plan explicitly authorises an amount);
  - lint levels and test tolerances.

  No empty or dummy commits.
- **Touch only what's listed.**
  - No changes to `rust-toolchain.toml`, `.gitignore`, or unnamed crates and demos.
  - No junk at the repo root.
- **Delivery ledger.**
  - The final commit body lists every Implementation section and named test, as DELIVERED (with the test name) or NOT DELIVERED (with the reason).
  - If anything is NOT DELIVERED, say so in the plan's completion summary. Never write "deferred by the user" unless the user said so.
- **Capabilities.** New capabilities go in `capabilities.toml`, with `proves` entries naming real, passing tests.