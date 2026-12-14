---
title: "perf -- Run the reference-convergence renders in their own CI step"
mode: backend
createdAt: "2026-12-14T13:31:47Z"
prefix: "perf"
source: manual
---

## Summary

Two xtask tests, `flagship_reference_has_converged` and `house_reference_has_converged` (`xtask/src/realism_tests.rs`), each render two full path-traced references with different seeds. That is 1536 samples per pixel at 64×40 for the flagship, and 10240 at 32×20 for the house. They run in every plain `cargo test --workspace`, so they dominate xtask's test time. Under `cargo llvm-cov` instrumentation they run so long that codeyam's per-partition coverage run for `xtask` never finishes (it timed out at 900 s and again at 2400 s on fast-sim-5). The only way to collect xtask coverage was a ~1h45m full-workspace coverage bootstrap. This plan keeps both convergence checks enforced in CI but moves them out of the default parallel suite, so normal test and coverage runs stay fast.

## Key Decisions

- **Keep the check, move where it runs.** Mirror the existing `#[ignore = "realtime_budget"]` pattern: mark both tests `#[ignore = "reference_convergence"]` and run that group in its own CI step. The convergence guarantee (two-seed FLIP ≤ 0.01) is unchanged; only scheduling changes. This is not a loosening: the thresholds and sample counts stay as they are.
- **Considered, rejected for now: caching seed renders.** Reusing `render_reference_cached` for seed 0 would halve the cost, but a convergence test whose input comes from a cache can go stale silently. If the CI step proves too slow, revisit with a cache keyed by `scene_cache_hash` plus the sample count.
- **Measure before and after.** Record each test's native and coverage-instrumented wall time at execution. "Too slow" is a measurement here, not an assumption.

## Implementation

### 1. Ignore-gate the two convergence tests

**File**: `xtask/src/realism_tests.rs`

Add `#[ignore = "reference_convergence"]` to `flagship_reference_has_converged` and `house_reference_has_converged`. Extend their `///` descriptions with one sentence saying why they run in their own group (the cost of a full reference render), keeping the learner tone.

### 2. Run the group in CI

**File**: `.github/workflows/ci.yml`

Add a step after "Real-time budgets (serial)" that runs `cargo test -p xtask --release -- --ignored reference_convergence` (or an equivalent name filter). Release mode keeps it fast. A small script in `scripts/` would match `scripts/check-realtime-budgets.sh`.

### 3. Keep repo rules consistent

**File**: `repo-rules/src/realtime_budget_gate.rs`

Check whether the realtime-budget gate audits `#[ignore = "..."]` reasons or CI steps. If it does, register the new `reference_convergence` group the same way, so an ignored test cannot silently stop running anywhere.

### 4. Tell codeyam about the group

Make sure the editor's test runners still execute these tests somewhere (the way `realtime-budget` has its own runner), so the registry does not flag them as unrun. Declaring the runner under a partition also addresses the existing "runner 'realtime-budget' is owned by no declared partition" notice.

## Reused existing code

- `render_reference_with_seed`, `flip` from `simbiguity-reference` (via `xtask/src/realism_render.rs`)
- The `realtime_budget` ignore-group pattern and `scripts/check-realtime-budgets.sh`
- `audit_workspace_realtime_budget_gates` in `repo-rules/src/realtime_budget_gate.rs`, as the model for gating a named ignore group

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `flagship_reference_has_converged` | ≤ 0.01 | — | required | two-seed FLIP, unchanged |
| `house_reference_has_converged` | ≤ 0.01 | — | required | two-seed FLIP, unchanged |

Target (not a pinned test): `refresh-tests --partition xtask --with-coverage` finishes within the default 900 s runner floor.

## Scenarios to Demonstrate

- `cargo test --workspace` no longer runs either convergence render, and xtask's default test time drops measurably.
- The new CI step runs both tests and fails if either two-seed FLIP exceeds 0.01. Demonstrate by temporarily lowering the sample count locally.
- `codeyam-editor editor refresh-tests --partition xtask --with-coverage` completes and ingests xtask coverage without the full-workspace bootstrap.