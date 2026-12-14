---
title: "Timing tests that hold on any machine: compare against a reference loop timed in the same run"
mode: backend
createdAt: "2026-12-11T17:00:00Z"
source: manual
---

## Summary

Several tests compare wall-clock time with fixed numbers measured on one machine, so they fail on a slower or busier one:
- `probe_update_cost` (`crates/simbiguity-render/src/probes.rs`) failed during a full parallel `cargo test --workspace` before the `v0.2.0` tag, then passed 3 times out of 3 on its own. It asks for ≤ 1.1× a baseline loop, which is too tight under load.
- The ocean's `OCEAN_256_STEP_BUDGET_MS = 60.0` (`crates/simbiguity-waves/src/cascades.rs`) was calibrated on one 2.25 GHz host.
- The build reports "absolute timing budgets" in several commits, checked through `site/pkg-budget.txt` and `check_budgets_tests.rs`.

## Implementation

### 1. Inventory

List every test that asserts on `std::time::Instant` or a timing budget. `grep -rl Instant::now crates` gives the starting list: waves, render, render-wasm, house-wasm, physics, terrain, texture, flocks and others. For each one, record what it guards and whether it is a ratio or an absolute number.

### 2. Make each one machine-independent

- **Absolute budgets that guard a real-time target** (16.7 ms frames): keep the absolute limit, but run them as a separate, serial test group (`cargo test -- --test-threads=1` or a named partition) so a parallel run can't starve them. Document that they are calibrated for the reference machine in `CLAUDE.md`.
- **Regression guards** (things like "didn't get slower"): time a fixed reference loop in the same run and assert a ratio against it, taking the median of several interleaved rounds, as `probe_update_cost` already does. Choose ratios with headroom for scheduler noise. Report the spread seen over 10 runs under `cargo test --workspace`.
- **The ocean budget**: express it as a ratio against a reference FFT loop. Separately, record that the original 2.0 ms target is about 12× below what was measured, so that someone decides whether to pursue it. Don't decide it here.

### 3. Prove it

Run the full workspace tests 5 times in parallel and 5 times while another heavy job runs (for example `sh scripts/build-site.sh` alongside). Report the pass counts.

## Rules

- No budget is loosened without stating the old and new values and the reason.
- `Codeyam-Finalize: deferred` is expected on this commit.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `timing_tests_inventoried` | 0 | exact | required | timing assertions in the workspace not in the inventory |
| `flaky_timing_failures_in_10_loaded_runs` | 0 | exact | required | timing-test failures over 5 parallel and 5 loaded full runs |
| `absolute_ms_regression_guards` | 0 | exact | required | regression guards still asserting fixed milliseconds instead of a same-run ratio |
