---
title: "Capabilities, timing inventory, size budgets and bridge export lists live in one file per entry, so parallel plans stop conflicting on them"
mode: backend
createdAt: "2026-12-14T22:16:20Z"
source: manual
---

## Summary

Four code registries are single shared lists that every engine plan edits, so parallel plans on one branch conflict on them in nearly every sync: each crate's `capabilities.toml` (several plans add capabilities to the same engine), `repo-rules/src/timing_budget.rs`'s `TIMING_TEST_INVENTORY` array (every budget test is listed by hand), `site/pkg-budget.txt` (every WebAssembly bundle's size budget plus a running "reason" history), and each `site/js/engines/<engine>.js` `EXPORTS` list (every export of the bridge, hand-sorted). On 2026-12-14 `simbiguity-5`'s syncs stopped twice on "RESOLVE NOW" over `crates/simbiguity-plants/capabilities.toml`, `repo-rules/src/timing_budget.rs`, `site/pkg-budget.txt` and `site/js/engines/plants.js`, and every hand-merge then owed a test run. This plan gives each entry its own file, or derives the list from the code it describes, so two plans adding two things touch two different files.

## Key Decisions

- **Capabilities: one file per capability.** `crates/<crate>/capabilities/<slug>.toml` (one `[[capability]]` each). `repo-rules/src/capabilities.rs` (`parse`, `dangling_proves`) and `xtask site-report` read the directory, falling back to `capabilities.toml` while a crate still has one; a one-time migration splits the existing files.
- **Timing inventory: one file per crate, next to the tests.** `crates/<crate>/timing-inventory.toml` lists that crate's entries (file, test, kind, guards); `TIMING_TEST_INVENTORY` becomes a loader over those files (or a build-generated table), and `find_uninventoried_timing_tests` keeps checking that every scanned timing test is inventoried.
- **Size budgets: one file per bundle.** `site/pkg-budget/<bundle>.txt` with that bundle's budget and its own reason history; `scripts/wasm-size/budget.js`, `scripts/build-site.sh`, `repo-rules/src/wasm_budget_tests.rs` and `repo-rules/src/render_budget_gate.rs` read the directory.
- **Bridge export lists: derived, not hand-kept.** Each `site/js/engines/<engine>.js` `EXPORTS` is generated from the bridge crate's `#[no_mangle]` exports (an `xtask exports` step writing `site/js/engines/<engine>.exports.js`, imported by the module), with a staleness test; `engines.test.js` keeps checking the ABI export is present.

- **Generated listings are regenerated, not merged.** `api/<crate>.txt` (the public-API listings `cargo run -p xtask -- public-api` writes, checked by `repo-rules/src/public_api.rs`) is already one file per crate, but several plans change the same crate's API (most often the umbrella `simbiguity` crate), so `api/simbiguity.txt` still conflicts — `simbiguity-3`'s sync at 22:21Z on 2026-12-14: "api/simbiguity.txt needs a hand merge — both sides changed the same lines". Declare a regenerate merge rule for `api/*.txt` (command `cargo run -p xtask -- public-api`) in `.codeyam/editor.json` once codeyam-editor supports project merge rules (plan `commit--projects-declare-merge-rules-for-generated-and-append-only-files-so-shared-branch-syncs-stop-needing-hand-merges` there); until then, the agent resolves such a conflict by regenerating rather than hand-merging.

## Implementation

### 1. Capabilities directory

**File**: `repo-rules/src/capabilities.rs` — read `capabilities/*.toml` (and the legacy single file); update `dangling_proves` and `model_card_gaps` callers. **File**: `xtask/src/main.rs` — `site-report` reads the same. Migrate each `crates/*/capabilities.toml`.

### 2. Per-crate timing inventory

**File**: `repo-rules/src/timing_budget.rs` — replace the inline `TIMING_TEST_INVENTORY` entries with a loader over `crates/*/timing-inventory.toml`; keep `InventoryEntry`, `find_uninventoried_timing_tests` and `find_absolute_ms_regression_guards`.

### 3. Per-bundle size budgets

**File**: `scripts/wasm-size/budget.js` and **File**: `scripts/build-site.sh` — read `site/pkg-budget/*.txt`. **File**: `repo-rules/src/wasm_budget_tests.rs`, **File**: `repo-rules/src/render_budget_gate.rs` — same. Split `site/pkg-budget.txt` by bundle, keeping each bundle's reason lines.

### 4. Generated export lists

**File**: `site/js/engines/plants.js` (and each engine module) — import `EXPORTS` from a generated `<engine>.exports.js`; add the `xtask exports` generator and a staleness check in `site/js/engines/engines.test.js`.

## Reused existing code

- `parse`, `dangling_proves`, `model_card_gaps` in `repo-rules/src/capabilities.rs`; `capabilities_tests.rs`.
- `InventoryEntry`, `scan_workspace_timing_tests`, `find_uninventoried_timing_tests` in `repo-rules/src/timing_budget.rs`.
- `scripts/wasm-size/budget.js`, `scripts/wasm-size.js`, `repo-rules/src/wasm_budget_tests.rs`, `repo-rules/src/render_budget_gate.rs` — today's readers of `site/pkg-budget.txt`.
- `site/js/engines/bridge.js` (`loadBridge` checks `EXPORTS` at load) and `site/js/engines/engines.test.js`.
- Existing-implementation survey: no per-capability, per-crate inventory, per-bundle budget or generated export file exists today.

## Investigation

codeyam-fleet's `simbiguity-5`, 2026-12-14, `.codeyam/state/command-output/runs/pre-commit-sync-*.txt`: 21:13:47Z `RESOLVE NOW` over `.codeyam/data-structure.json`, `README.md`, `crates/simbiguity-plants/capabilities.toml`, `repo-rules/src/timing_budget.rs`, `site/js/engines/plants.js`, `site/pkg-budget.txt`; 21:20:13Z again over `repo-rules/src/timing_budget.rs`. In this tree: `repo-rules/src/timing_budget.rs` is 705 lines with `pub const TIMING_TEST_INVENTORY: &[InventoryEntry] = &[` at line 63; `site/pkg-budget.txt` is 407 lines; `site/js/engines/` holds 40+ engine modules (7,261 lines), `plants.js` with a hand-sorted `EXPORTS` array; `crates/` has 81 crates.

## Scenarios to Demonstrate

- Two plans each adding a capability to `simbiguity-plants`, a timing test, a bundle budget and an export: both sync with no conflict.
- A new timing test with no inventory entry: `find_uninventoried_timing_tests` still fails, naming the crate's `timing-inventory.toml`.
- A bridge export added in Rust without regenerating: the staleness check fails and names `xtask exports`.