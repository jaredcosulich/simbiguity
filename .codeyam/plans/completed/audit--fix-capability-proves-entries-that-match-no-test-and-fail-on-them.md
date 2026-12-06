---
title: "audit -- Fix capability proves entries that match no test, and fail on them"
mode: backend
createdAt: "2026-12-06T12:55:18Z"
prefix: "audit"
source: manual
---

## Summary

Four `proves` entries in the engine capability manifests point at tests that don't match anything, so the public engine status page shows those capabilities as unproven even though most of them are tested. `site-report` only prints a warning for this, so the problem went unnoticed. This plan fixes the four entries and makes an unmatched `proves` entry fail `cargo test`, so a stale reference can't reach main again. It follows PR #2, which fixed a puzzle-crate manifest that couldn't be read at all and broke the Pages deploy.

## Key Decisions

- **Fix references rather than delete them.** Three of the four tests exist under slightly different paths; only the oscilloscope probe ring buffer genuinely lacks a Rust test, so write that one.
- **Rust tests only in `proves`.** `site-report` matches entries against `cargo test` results; a JS file path (`site/test/ac.test.js`) can never match. Replace it with a Rust test instead of teaching site-report about JS.
- **Catch it statically in `cargo test`, not only in site-report.** `test_descriptions::scan` already finds every `#[test]` from source without running anything, and `capabilities::proves` already does the matching. An xtask unit test combining them runs in milliseconds under the pre-commit hook and CI. Also make `site-report` exit non-zero on unmatched entries, so the deploy fails loudly instead of quietly publishing "untested".

## Investigation

Verified on main at 2bd42aa by running `cargo run -p xtask -- site-report`, which warns:

1. `crates/simbiguity-circuits/capabilities.toml`, "Diodes and LEDs (nonlinear solving)": `invariants_tests::kcl_with_diodes`. The test exists, but `crates/simbiguity-circuits/src/invariants_tests.rs` wraps its tests in an inner `mod tests`, so the real path is `invariants_tests::tests::kcl_with_diodes`.
2. Same file, "Large circuits (sparse solver)": `invariants_tests::dense_and_sparse_agree` has the same inner-`mod tests` problem; the real path is `invariants_tests::tests::dense_and_sparse_agree`.
3. Same file, "Oscilloscope probes": `site/test/ac.test.js` is a JS file and can never match. In `crates/simbiguity-circuits/src/sim.rs`, `add_probe` and `probe_samples` implement a fixed-capacity ring buffer, but no Rust test checks the wrap-around (the only probe test, `charge_probe_measures_capacitance_times_voltage`, checks a measured value, not capacity).
4. `crates/simbiguity-physics/capabilities.toml`, "Damped and driven oscillators (resonance)": `oscillator_tests::driven_oscillator_at_resonance_has_amplitude_f0_over_c_omega` doesn't exist. The test is `oscillator_tests::driven_at_resonance` in `crates/simbiguity-physics/src/oscillator_tests.rs`, and the same file has `phase_lag_at_resonance`, `power_balance_at_resonance`, `damped_period` and `critical_damping_no_overshoot`, which also belong to this capability.

## Implementation

### 1. Point the circuits entries at their real paths

**File**: `crates/simbiguity-circuits/capabilities.toml`

Change items 1 and 2 to `invariants_tests::tests::kcl_with_diodes` and `invariants_tests::tests::dense_and_sparse_agree`. Replace `site/test/ac.test.js` with the new probe test from step 2.

### 2. Write the missing probe ring-buffer test

**File**: `crates/simbiguity-circuits/src/sim.rs`

Add a test in its `mod tests`: add a probe with a small capacity (e.g. 4), step the simulation more times than that, and assert `probe_samples` returns exactly `capacity` samples, oldest first, with the newest sample last. Hand-compute the expected times from the fixed timestep so it doubles as a worked example. Give it a learner-facing `///` description.

### 3. Fix the physics entry, and widen it

**File**: `crates/simbiguity-physics/capabilities.toml`

Replace the missing name with `oscillator_tests::driven_at_resonance`, and add the other oscillator tests listed in Investigation item 4. Also rewrite the description "Simulates damped and driven oscillators (resonance).", which just repeats the name, so it says what a learner sees (e.g. amplitude peaks at the natural frequency, and damping sets how high).

### 4. Fail `cargo test` on an unmatched `proves` entry

**File**: `xtask/src/capabilities_tests.rs`

Next to the existing `every_crate_manifest_in_the_repo_parses` test, add a test that, for each crate under `crates/` with a `capabilities.toml`, collects test paths with `test_descriptions::scan` (the `src/lib.rs` root, plus each `tests/<file>.rs` as target `tests/<file>`), then asserts every `proves` pattern matches at least one test via `capabilities::proves`. On failure it lists crate, capability and pattern. First confirm it fails on the four entries above, then fix them.

### 5. Make site-report fail on unmatched entries

**File**: `xtask/src/main.rs`

Where site-report currently prints `warning: ... matched no test`, return an error once all warnings are printed, so the Pages deploy stops instead of publishing unproven capabilities.

## Reused existing code

- `capabilities::parse` and `capabilities::proves` from `xtask/src/capabilities.rs`
- `test_descriptions::scan` from `xtask/src/test_descriptions.rs`
- `every_crate_manifest_in_the_repo_parses` in `xtask/src/capabilities_tests.rs`, whose directory walk the new test can share
- `CircuitSim::add_probe` / `CircuitSim::probe_samples` in `crates/simbiguity-circuits/src/sim.rs`, the code under test in step 2

## Scenarios to Demonstrate

- Engine status page: "Diodes and LEDs", "Large circuits", "Oscilloscope probes" and "Damped and driven oscillators" all show as proven, with their tests listed
- `cargo run -p xtask -- site-report` prints no `matched no test` warnings
- A deliberately misspelled `proves` entry makes `cargo test -p xtask` fail and name the crate, capability and pattern