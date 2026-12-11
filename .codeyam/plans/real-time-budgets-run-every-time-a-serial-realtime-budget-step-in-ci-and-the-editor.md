---
title: "Real-time budgets run every time: a serial realtime_budget step in CI and the editor"
mode: backend
createdAt: "2026-12-11T19:30:00Z"
source: manual
---

## Summary

`91633125`/`3341351c` ("Machine-independent timing regression tests") moved six absolute real-time tests behind `#[ignore = "realtime_budget"]` so parallel runs can't starve them:
- `flagship_room_frame_time` and `flagship_room_frame_time_with_new_props` (`simbiguity-render-wasm/src/flagship.rs`);
- `gi_frame_cost` (`simbiguity-render-wasm/src/indirect.rs`);
- `ten_room_house_frame_time` and `realistic_house_frame_time` (`simbiguity-house-wasm/src/house.rs`);
- `photo_step_respects_time_budget` (`simbiguity-render/src/trace/tests.rs`).

`CLAUDE.md` documents the serial command, `-- --ignored --test-threads=1`, but **no CI job, `scripts/check-all.sh` or `.codeyam/editor.json` test runner runs it**. The 60 fps budgets `CLAUDE.md` calls a requirement are now checked nowhere. That plan also skipped its "Prove it" step: 10 full runs with pass counts reported.

## Implementation

### 1. Run them, serially, everywhere that gates

**File**: `.github/workflows/ci.yml`
**File**: `scripts/check-all.sh`
**File**: `.codeyam/editor.json`, through the editor's configure commands

Add a step that runs every `#[ignore = "realtime_budget"]` test with `--ignored --test-threads=1`, after the normal parallel suite, so nothing else competes for the CPU. Make it a codeyam test runner too, scoped to the crates that hold these tests, so a commit that breaks a 16.7 ms budget is refused before commit, not found later. `repo-rules/src/timing_budget.rs` already finds these tests, so use it to build the list rather than hard-coding crate names.

### 2. A guard that keeps the step

**File**: `repo-rules/src/timing_budget_tests.rs`

Add a test that fails if any `realtime_budget` test exists and no CI step and no codeyam runner runs ignored tests serially.

### 3. Prove it

Run the full workspace tests 5 times in parallel, then 5 times while `sh scripts/build-site.sh` runs alongside, each followed by the serial `realtime_budget` step. Report the pass counts and the worst measured value of each budget in the commit message. This is a measurement for the record, not a new test. If any budget fails, fix the cause or report it. Don't loosen it.

## Rules

- No budget is loosened.
- `Codeyam-Finalize: deferred` is expected on this commit.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `realtime_budgets_run_in_ci_and_editor` | 1 | exact | required | both CI and a codeyam runner run every `realtime_budget` test serially |
| `ignored_realtime_tests_without_a_runner` | 0 | exact | required | `realtime_budget` tests that no gate runs |
| `timing_failures_in_10_runs` | 0 | exact | required | reported from the 5 parallel and 5 loaded runs, with each budget's worst value |
