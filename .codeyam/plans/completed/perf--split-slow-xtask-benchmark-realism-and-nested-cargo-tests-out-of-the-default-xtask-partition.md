---
title: "perf -- Split slow xtask benchmark, realism, and nested-cargo tests out of the default xtask partition"
mode: backend
createdAt: "2026-12-19T16:20:00Z"
prefix: "perf"
source: codeyam-audit-speed
---

## Summary

Split `xtask`'s heavy release-benchmark, frame-timing, headless browser-bench, and Monte Carlo realism tests out of the default `xtask` test partition, mark `realism_tests::materials_and_indirect_references_converged` with `#[ignore = "reference_convergence"]` to match its siblings, remove the duplicate `acceptance_tests::cargo_doc_warnings` and `examples_build_and_run` nested-`cargo` tests already enforced by `scripts/check-extra.sh`, and decouple `one_heavy_test_at_a_time` / `plain_cargo` from `xtask/src/acceptance_tests.rs`.

**Measured evidence & expected before → after (`.codeyam/analysis/speed/2026-12-19.md`):**
- `xtask` is the slowest Cargo partition (`475.4s` / `7.92 min`, `343` tests, `version: 414` runs — `38.2%` of all `116` Cargo partitions' combined runtime) and is pulled into reach by `11` of the `25` hottest files (`xtask/Cargo.toml` depends on `41` workspace crates).
- All top `12` uncontended slow tests in `speed-history --kind slow-tests --since 14d` (`5,654` uncontended test-minutes across `5–8` hosts, `57` timeout kills) live in `xtask`, serialized behind `static BUSY_CPU: Mutex<()>` (`xtask/src/acceptance_tests.rs:12`).
- `acceptance_tests::examples_build_and_run` (`201.5m` uncontended) and `acceptance_tests::cargo_doc_warnings` (`135.7m` uncontended) spawn nested `cargo` processes inside `cargo test -p xtask` while duplicating `scripts/check-extra.sh` (which runs `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features` and `cargo run -q -p simbiguity --all-features --example room_with_a_falling_book` as a cached static check).
- `realism_tests::materials_and_indirect_references_converged` (`95.0m` uncontended, `3` timeouts) runs on every default `xtask` test invocation because it lacks `#[ignore = "reference_convergence"]` unlike `flagship_reference_has_converged` and `house_reference_has_converged`.
- **Before → after:** editing `xtask/src/main.rs` (`28` edits/14d): `226 owed tests (7.92 min partition) → ~60 fast CLI tests (<0.7 min)`; editing `crates/simbiguity-render/src/frame.rs` or `simbiguity-render-wasm/src/lib.rs`: `137–200 xtask tests (7.92 min) → ~20 fast unit/parity tests (<0.7 min)`. **Estimated saving: ≈ `11.6 min/session`** (estimate: ~1.6 `xtask` triggers per feature × `[7.92 min − 0.7 min]`), plus eliminating the main driver of `125` contended-only >60s stalls on `vm-4`.

## Key Decisions

- **Preserve every single verification gate — move, do not delete coverage:** Every heavy check remains wired into an explicit runner/partition or `scripts/check-extra.sh` so total test and CI guarantees stay equal or stronger.
- **Unify workspace doc and all-examples checks in `scripts/check-extra.sh`:** Extend `scripts/check-extra.sh` to iterate every `crates/*/examples/*.rs` (not just `room_with_a_falling_book`) and keep `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features` there, retiring the duplicate nested-`cargo` tests (`cargo_doc_warnings` and `examples_build_and_run`) from `xtask/src/acceptance_tests.rs` so they stop contending with parallel `cargo test` partitions and holding `BUSY_CPU`.
- **Move `materials_and_indirect_references_converged` to `#[ignore = "reference_convergence"]`:** Update `scripts/check-reference-convergence.sh` filter so all three Monte Carlo convergence checks (`flagship_reference_has_converged`, `house_reference_has_converged`, `materials_and_indirect_references_converged`) run under the dedicated `reference-convergence` partition and pass `audit_workspace_reference_convergence_gates`.
- **Isolate release-build benchmarks, frame-ratio timing, browser-bench, and realism scoring into dedicated `#[ignore]` runner/partition(s) or a separate workspace crate (`xtask-perf`):** Prefer isolating slow perf/realism suites into their own partition (or `xtask-perf` crate with its own `cargo` partition) so `xtask` CLI unit tests stay sub-minute and avoid `BUSY_CPU` queuing behind `cargo build --release -p xtask` (`release_xtask_bin`).
- **Keep `xtask/src/main.rs` free of test-helper coupling:** Move any retained `plain_cargo` / mutex helpers into a dedicated small helper module (not `acceptance_tests.rs`) and replace `use super::*` in `xtask/src/main_tests.rs` with explicit imports so `edit-reach xtask/src/main.rs --explain-hops` stops walking into benchmark modules.

## Implementation

### 1. Move `materials_and_indirect_references_converged` into the `reference-convergence` gate

**File**: `xtask/src/realism_tests.rs`
**File**: `scripts/check-reference-convergence.sh`

- Add `#[ignore = "reference_convergence"]` to `materials_and_indirect_references_converged` in `xtask/src/realism_tests.rs` (matching `flagship_reference_has_converged` and `house_reference_has_converged`).
- Update `scripts/check-reference-convergence.sh` so its test filter matches `materials_and_indirect_references_converged` alongside `reference_has_converged` (or rename to `materials_and_indirect_reference_has_converged` if `repo-rules` / `test-registry` expects that convention), and verify `audit_workspace_reference_convergence_gates` in `repo-rules/src/reference_convergence_gate.rs` passes.

### 2. Consolidate workspace rustdoc & all-examples checks in `scripts/check-extra.sh`

**File**: `scripts/check-extra.sh`
**File**: `xtask/src/acceptance_tests.rs`

- Extend `scripts/check-extra.sh` so it builds and runs every `crates/*/examples/*.rs` (preserving `room_with_a_falling_book` and any other crate examples) in addition to `cargo clippy -p simbiguity --all-features --all-targets -- -D warnings`, `cargo test -p simbiguity --all-features`, and `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features`.
- Remove the duplicate `cargo_doc_warnings` and `examples_build_and_run` tests from `xtask/src/acceptance_tests.rs` (updating `.codeyam/test-registry.json` via `reconcile-registry` and ensuring any `repo-rules` / capability check referencing them points to the check or updated test location).

### 3. Separate heavy perf/SIMD/walk-path/browser-bench/realism tests from the default `xtask` partition

**File**: `xtask/Cargo.toml`
**File**: `xtask/src/main.rs`
**File**: `xtask/src/simd_tests.rs`
**File**: `xtask/src/stencil_simd_tests.rs`
**File**: `xtask/src/walk_path.rs`
**File**: `xtask/src/browser_bench_tests.rs`
**File**: `xtask/src/realism_demos.rs`
**File**: `.codeyam/editor.json`

- Survey existing gates in `repo-rules/src/timing_budget.rs`, `repo-rules/src/realtime_budget_gate.rs`, and `xtask/timing-inventory.toml` so no timing-inventory rule breaks.
- Extract the slow release-build / timing / realism test modules (`simd_tests`, `stencil_simd_tests`, `walk_path`'s `walk_path_p99_frame_ratio`, `browser_bench_tests`'s live Chromium runs, and `realism_demos`'s `evaluate_for_report_scores_demos_writes_images_and_checks_floors`) into either:
  - a separate workspace integration-test crate (e.g. `xtask-perf`) with its own `cargo` partition in `.codeyam/editor.json` and narrowed `sourceFilePatterns`, OR
  - dedicated `#[ignore]` groups wired to explicit runners/partitions in `.codeyam/editor.json` (mirroring `realtime-budget` and `reference-convergence`) so `session-finalize` still runs them while normal `xtask` CLI / render edits only run fast `xtask` unit tests.
- Move `plain_cargo` and `one_heavy_test_at_a_time` out of `xtask/src/acceptance_tests.rs` (only keeping `BUSY_CPU` around tests that genuinely require quiet CPU, never across unrelated CLI unit tests).

### 4. Narrow `xtask/src/main.rs` entity-walk hops

**File**: `xtask/src/main.rs`
**File**: `xtask/src/main_tests.rs`

- Replace the glob import in `xtask/src/main_tests.rs` (`glob-import` flagged by `edit-reach xtask/src/main.rs --explain-hops`) with explicit imports and ensure CLI routing in `xtask/src/main.rs` does not create file-level hops into heavy test modules.
- Re-measure `xtask` partition duration via `refresh-tests --partition xtask` and confirm `edit-reach xtask/src/main.rs` and `edit-reach crates/simbiguity-render/src/frame.rs` drop heavy benchmark/realism tests from default `xtask` reach.

## Reused existing code

- `frame_costs` in `xtask/src/walk_path.rs` (glossary entry: `frame_costs`)
- `evaluate_for_report` in `xtask/src/realism_demos.rs` (glossary entry: `evaluate_for_report`)
- `audit_workspace_reference_convergence_gates` and `find_uncovered_reference_convergence_tests` in `repo-rules/src/reference_convergence_gate.rs` (glossary entries: `audit_workspace_reference_convergence_gates`, `find_uncovered_reference_convergence_tests`)
- `audit_workspace_realtime_budget_gates` and `realtime_budget_crates` in `repo-rules/src/realtime_budget_gate.rs` and `repo-rules/src/timing_budget.rs` (glossary entries: `audit_workspace_realtime_budget_gates`, `realtime_budget_crates`)
- Existing `scripts/check-extra.sh` and `scripts/check-reference-convergence.sh` gate scripts (surveyed directly on disk; the `reference-convergence` partition already exists in `.codeyam/editor.json`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `xtask_default_partition_runtime_s` | ≤ 60 | — | target | Default `xtask` partition runtime after splitting heavy perf/realism tests (down from 475.4s) |
| `xtask_main_rs_owed_tests` | ≤ 80 | — | advisory | `edit-reach xtask/src/main.rs` owed test count (down from 226) |

## Scenarios to Demonstrate

- Running `codeyam-editor editor refresh-tests --partition xtask` completes in under a minute with zero tests crossing the 60-second slow-test threshold.
- Running `sh scripts/check-reference-convergence.sh` runs all three convergence tests including `materials_and_indirect_references_converged` and passes.
- Running `sh scripts/check-extra.sh` verifies workspace `cargo doc` with `-D warnings` and builds/runs every example under `crates/*/examples/*.rs`.
- Running `codeyam-editor editor edit-reach xtask/src/main.rs --explain-hops` shows no file-level hop into `simd_tests.rs` or `walk_path.rs`.
- All workspace partitions (including the new/updated heavy benchmark partition and `repo-rules` gate checks) pass green with zero coverage regressions.