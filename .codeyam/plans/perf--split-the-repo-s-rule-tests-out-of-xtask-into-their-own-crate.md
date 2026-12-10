---
title: "perf -- Split the repo's rule tests out of xtask into their own crate"
mode: backend
createdAt: "2026-12-10T16:05:11Z"
prefix: "perf"
source: manual
dependsOn: ["perf--every-file-a-test-reads-belongs-to-that-test-s-partition"]
---

## Summary

`xtask` mixes two jobs. It holds the repo's **rules**: architecture layers, repo hygiene, budgets, capabilities, bridge API, public API snapshot, and test descriptions (~116 tests that read files across the whole repo). It also holds **tooling**: mesh/glTF import, realism rendering, bench, report, release (~167 tests that depend on a dozen engine crates). Because they share one partition, an edit to any engine crate reruns the rules, and an edit to any `crates/*/Cargo.toml` or checked script (declared as xtask inputs by the prerequisite plan) reruns the realism and import tooling. This plan moves the rule tests into their own workspace crate, `repo-rules`, with no engine dependencies. Each edit then reruns only the side it touches.

## Key Decisions

- **A crate, not a test filter.** A codeyam partition picks its tests by `runnerArgs` (`-p <pkg>`). A separate crate gets a clean `-p repo-rules`, its own `sourceFilePatterns`, and an empty `dependsOn`, so engine edits never reach it through the dependency graph. A name filter on `-p xtask` would still build all of xtask's engine dependencies.
- **`repo-rules` depends on no simbiguity crate.** It reads the tree as text (Cargo.toml files, scripts, docs). If a rule needs data from an engine (for example `public_api` walking `simbiguity::prelude`), keep that rule in xtask and say why in the move list. Do not pull an engine dependency into `repo-rules`.
- **CLAUDE.md and ARCHITECTURE.md keep naming one command.** Update their "`cargo test -p xtask` checks the layers" lines to `cargo test -p repo-rules`. The layer table moves with `architecture_tests.rs`, and CLAUDE.md's Layout section must name its new path.
- **Shared helpers move, not duplicate.** `json`, `dependencies`, and the file-walk helpers the rule tests use move into `repo-rules` (or stay in xtask if tooling also needs them; at most one small copy, flagged in a doc comment).

## Implementation

### 1. New crate and workspace member

**New file**: `repo-rules/Cargo.toml` and `repo-rules/src/lib.rs`

Add `"repo-rules"` to `members` in the root `Cargo.toml` (today `["crates/*", "xtask"]`). The crate is test-only plus the small helpers. Its lib doc explains what "the repo's rules" are and points to ARCHITECTURE.md.

### 2. Move the rule tests

**File**: `xtask/src/main.rs`

Move these modules into `repo-rules/src/`, keeping each `///` test description: `architecture_tests`, `repo_hygiene_tests`, `check_budgets_tests`, `capabilities_tests` (with `capabilities`, if it is only used by them), `bridge_api_tests`, `pkg_budget_tests`, `realism_floor_tests`, `test_descriptions_tests` (with `test_descriptions`). Also move `public_api_tests` if it can run without an engine dependency; otherwise it stays in xtask. Also move the two ownership guard tests added by the prerequisite plan.

Check every `crate::` path (at plan time: `crate::dependencies`, `crate::public_api`, `crate::json`) and every repo-root path computed from `CARGO_MANIFEST_DIR`. The crate moves from `xtask/` to `repo-rules/`, so the root is still one `..` up.

Then follow the test registry: run `codeyam-editor editor reconcile-registry` and apply its renames, so registry and evidence keys follow the tests from the `xtask` runner keys to the `repo-rules` ones.

### 3. Partitions

**File**: `.codeyam/editor.json`

- Add a `repo-rules` partition: runner `cargo`, `runnerArgs` `-p repo-rules`, `dependsOn` `[]`. Its `sourceFilePatterns` are `repo-rules/**/*` plus the repo-wide inputs the prerequisite plan put on xtask (`crates/*/Cargo.toml`, the checked scripts, `site/docs/browser-api.md`, the budget/floor files, `ARCHITECTURE.md`, `CHANGELOG.md`, `api/**/*`), plus the root manifests.
- Strip those repo-wide inputs from the `xtask` partition again, leaving `xtask/**/*` and the root manifests.

### 4. Docs

**File**: `ARCHITECTURE.md`, **File**: `CLAUDE.md`

Point every "`cargo test -p xtask` checks the layers" and "`xtask/src/architecture_tests.rs`" reference at the new crate and path.

## Reused existing code

- `LAYER_TABLE` in `xtask/src/architecture_tests.rs`: moves unchanged.
- `xtask/src/json.rs` (used by `repo_hygiene_tests`), `xtask/src/public_api.rs` (used by `architecture_tests` and `public_api_tests`).
- `codeyam-editor editor reconcile-registry` and `codeyam-editor editor rename-test` for the registry move.
- `codeyam-editor editor edit-reach` as the before/after check.

## Scenarios to Demonstrate

Checked with `codeyam-editor editor edit-reach` (no test can pin these; they are config outcomes):

- Edit a crate's `Cargo.toml` → owed tests are that crate plus `repo-rules`, without the realism/import tooling tests.
- Edit `xtask/src/gltf.rs` → owes `xtask` only.
- Edit `ARCHITECTURE.md` → owes `repo-rules` only (today: all 268 xtask tests).
- Add a crate without a layer → `cargo test -p repo-rules` fails naming it, as `-p xtask` did before.