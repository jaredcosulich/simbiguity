---
title: "Add simbiguity-lava-wasm to the realtime-budget partition and runner patterns"
mode: backend
createdAt: "2026-12-30T12:43:44Z"
source: proposed-plan
---

## Root cause
The `realtime-budget` test runner (`scripts/check-realtime-budgets.sh`) discovers crates dynamically via `repo-rules/src/bin/realtime_budget_crates.rs`, but `.codeyam/editor.json` hardcodes per-crate glob lists in both `testPartitions` (`realtime-budget`) and `testRunners` (`realtime-budget`). When a new crate adds `#[ignore = "same_run_ratio"]` tests without also updating both hardcoded pattern lists (and `repo-rules/src/realtime_budget_gate.rs` only checks `testRunners` when `repo-rules` runs), targeted test runs skip the new ignored tests and leave them missing from the test cache.

## Evidence
- `fnd-54b185197f46`: `crates/simbiguity-lava-wasm/src/tests.rs:515` (`lava_live_tick_cost_ratio`) and `crates/simbiguity-lava-wasm/src/tests.rs:557` (`lava_live_tick_stage_breakdown`) carry `#[ignore = "same_run_ratio"]`.
- `.codeyam/editor.json:2214-2320` (`testPartitions` `realtime-budget`) and `.codeyam/editor.json:3559-3670` (`testRunners` `realtime-budget`) both include `crates/simbiguity-lava/**/*.rs` but omit `crates/simbiguity-lava-wasm/**/*.rs`.
- `repo-rules/src/realtime_budget_gate.rs:195` only validates `.codeyam/editor.json` `testRunners` and does not validate `testPartitions`.

## Smallest fix
- Add `"crates/simbiguity-lava-wasm/**/*.rs"` to `sourceFilePatterns` and `testFilePatterns` in both the `realtime-budget` `testPartitions` and `testRunners` entries in `.codeyam/editor.json`.
- Extend `repo-rules/src/realtime_budget_gate.rs` to also check that `.codeyam/editor.json` `testPartitions` (`realtime-budget`) matches every discovered crate.

## Cost of leaving it
`lava_live_tick_cost_ratio` and `lava_live_tick_stage_breakdown` stay missing from cached test evidence, and any future crate that adds `#[ignore = "same_run_ratio"]` or `#[ignore = "realtime_budget"]` tests can silently hit the same delivery block in fast-commit sessions.