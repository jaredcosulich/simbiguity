---
title: "perf -- Every file a test reads belongs to that test's partition"
mode: backend
createdAt: "2026-12-10T16:04:31Z"
prefix: "perf"
source: manual
---

## Summary

codeyam-editor picks the tests an edit owes from the partition table in `.codeyam/editor.json`, so a partition must name every file its tests read. Several tests read files outside their own partition. An edit to one of those files reaches no tests, or the wrong ones, and the test input key can mark a stale test green. This plan makes each of those cross-boundary reads either move inside the owning partition or be declared on it. It also adds a repo test that keeps it that way, so the rule "each partition owns what its tests read" is enforced in the repo, not just remembered.

Gaps found with `codeyam-editor editor edit-reach` (2026-12-10):

| Edited file | Who actually reads it | What codeyam-editor runs today |
|---|---|---|
| `crates/simbiguity-circuits-wasm/src/*.rs` | `site/js/determinism.test.js`, `site/test/ac.test.js` (they load `site/pkg/simbiguity_circuits_wasm.wasm`) | only `simbiguity-circuits-wasm`, never the node tests |
| `crates/simbiguity-circuits-wasm/golden-hashes.json` | `site/js/determinism.test.js` | only `simbiguity-circuits-wasm` |
| `site/models/chair.sbmesh`, `triplanar.sbmesh`, `corrupt.sbmesh` | `include_bytes!` in `crates/simbiguity-render-wasm/src/models.rs` tests | `unsupported`, so nothing runs |
| `site/demos/manifest.json`, `site/demos/**/index.html` | `site/smoke.test.js` | `unsupported`, and also listed in `testCacheIgnorePatterns` |
| `scripts/check-extra.sh`, `scripts/check-all.sh`, `scripts/check-budgets.sh` | `xtask/src/repo_hygiene_tests.rs`, `xtask/src/check_budgets_tests.rs` | `unsupported`, and `scripts/**` is in `testCacheIgnorePatterns` |
| `site/docs/browser-api.md`, `site/*-budget.txt`, `site/realism-floor.txt` | xtask bridge-API / budget / realism-floor tests | `unsupported` or ignored |
| `crates/*/Cargo.toml` (any crate) | `xtask/src/architecture_tests.rs` (the layer table) | only the edited crate's own partition |

## Key Decisions

- **Move a read inside its partition when the read is test-only; declare it when the file really belongs elsewhere.** The two node tests that load built WASM are Rust-to-JS integration tests, so they move into their own folder and partition. The render-wasm model tests deliberately check the real demo assets, so those assets stay in `site/models/` and the partition declares them.
- **New `site/integration/` folder and `node-wasm` partition** for tests that need `site/pkg` built from Rust. This keeps the ~100 plain JS unit tests in the `node` partition from depending on every Rust crate, and makes the Rust→JS edge one named, visible thing.
- **The guard lives in the repo, not in codeyam config.** The repo test checks a rule on the source tree (includes stay inside the crate unless allowlisted; node tests read only `site/` sources unless they sit in `site/integration/`). It never parses `.codeyam/editor.json`, so the repo doesn't depend on codeyam's internal schema. Each allowlist entry says which partition must declare it.
- **xtask gets its repo-wide inputs declared now, accepting over-selection.** Correct first: an edit to any `crates/*/Cargo.toml` or a checked script will rerun all of xtask. The follow-up plan "split repo-wide rule tests out of xtask" narrows that again.
- **Considered and rejected:** removing `scripts/**` from `testCacheIgnorePatterns` wholesale. Only the three scripts the tests read get un-ignored, so unrelated script edits stay free.

## Implementation

### 1. Integration partition for node tests that load built WASM

**File**: `site/js/determinism.test.js` (moves into the new `site/integration/` folder)
**File**: `site/test/ac.test.js` (moves into the new `site/integration/` folder)

Fix the relative `new URL(...)` paths after the move. Then, in `.codeyam/editor.json`:

- Add a `node-wasm` entry to `testPartitions` (runner `node`). Its `sourceFilePatterns` are `site/integration/**/*.js`, `crates/simbiguity-circuits-wasm/**/*`, `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`. Its `dependsOn` is `simbiguity-circuits-wasm` plus that crate's own `dependsOn` list. Copy that list from the existing `simbiguity-circuits-wasm` partition.
- Add `site/integration/**` to the `node` partition's `excludePatterns`.
- Make sure the node runner's `command` glob (`site/**/*.test.js`) still picks the moved files up. Confirm the junit test ids, then run `codeyam-editor editor rename-test` for each moved test so registry entries and evidence follow.

Check with `codeyam-editor editor edit-reach crates/simbiguity-circuits-wasm/src/lib.rs`. It must now list `node-wasm`.

### 2. Declare render-wasm's site model inputs

**File**: `.codeyam/editor.json`

Add `site/models/chair.sbmesh`, `site/models/triplanar.sbmesh`, and `site/models/corrupt.sbmesh` to the `simbiguity-render-wasm` partition's `sourceFilePatterns`. Clippy's static check already lists `site/models/*.sbmesh` as an input, so this matches.

Check: `edit-reach site/models/chair.sbmesh` → `simbiguity-render-wasm`, no longer `unsupported`.

### 3. Smoke test owns the demo pages it walks

**File**: `.codeyam/editor.json`

`site/smoke.test.js` reads `site/demos/manifest.json` and each demo's `index.html` (following `<script src>`). Two changes:
- Add `site/demos/manifest.json`, `site/demos/**/index.html`, and `site/index.html` to the `node` partition's `sourceFilePatterns`.
- Remove those same patterns from `testCacheIgnorePatterns`.

If, at execution, the smoke test reads other files the ignore list hides (`site/examples/**/index.html`?), handle them the same way. Read the test to see.

### 4. Declare xtask's repo-wide inputs

**File**: `.codeyam/editor.json`

Add these to the `xtask` partition's `sourceFilePatterns`: `crates/*/Cargo.toml`, `scripts/check-extra.sh`, `scripts/check-all.sh`, `scripts/check-budgets.sh`, `scripts/build-site.sh`, `site/docs/browser-api.md`, `site/pkg-budget.txt`, `site/bench-budget.txt`, `site/realism-floor.txt`. Remove the scripts and budget files from `testCacheIgnorePatterns` (keep `site/bench.json` ignored; see the `bench-json-rewritten-by-every-build` memory).

Before writing the list, confirm it by grepping `xtask/src/*_tests.rs` for paths read at runtime. The grep that found these at plan time matched string literals starting `crates`, `site`, `scripts`, `ARCHITECTURE`.

### 5. Ownership guard test

**File**: `xtask/src/repo_hygiene_tests.rs`

Add two tests, each with a `///` description written for a learner:

- `include_targets_stay_inside_their_crate`: scan `crates/*/src/**/*.rs` for `include_str!` / `include_bytes!`. Resolve each path relative to the including file. Fail if the path leaves the crate's directory, unless it appears in an `OUT_OF_CRATE_INCLUDES` allowlist constant. Each allowlist line names the crate, the glob, and the reason, e.g. `("simbiguity-render-wasm", "site/models/*.sbmesh", "tests load the real demo assets")`.
- `node_tests_read_only_site_sources`: scan `site/**/*.test.js` outside `site/integration/` for `readFileSync`/`new URL(` targets. Fail on any target under `site/pkg/` or outside `site/`. This is the rule that keeps plain JS tests from silently depending on Rust builds.

Add a short "Test ownership" paragraph to `ARCHITECTURE.md`. It says a test reads only its own crate or folder, and that cross-boundary reads are allowlisted in the guard and declared on the partition. The test failure message should point there.

## Reused existing code

- `xtask/src/repo_hygiene_tests.rs` already walks the repo and checks `scripts/check-extra.sh` / `scripts/check-all.sh`. Reuse its repo-root and file-walk helpers.
- `xtask/src/architecture_tests.rs` `LAYER_TABLE`: the existing pattern of rules written down as code with a teaching doc.
- `include_bytes!` sites in `crates/simbiguity-render-wasm/src/models.rs` (`CHAIR`, `TRIPLANAR`, `CORRUPT`) are the only out-of-crate includes today. The `include_str!` sites in `crates/simbiguity-sky/src/stars.rs` and `crates/simbiguity-circuits-puzzle/src/level_format.rs` already stay inside their crates.
- `codeyam-editor editor edit-reach <file>` is the before/after check for every step. `codeyam-editor editor test-key "<test>"` shows a test's `reached files` and `non-code inputs`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `include_targets_stay_inside_their_crate` | 0 | — | required | unallowlisted out-of-crate includes |
| `node_tests_read_only_site_sources` | 0 | — | required | plain node tests reading `site/pkg` or outside `site/` |

## Scenarios to Demonstrate

- `edit-reach` on each file in the Summary table: no row says `unsupported`, and each lists the partition that reads it.
- Edit `crates/simbiguity-circuits-wasm/golden-hashes.json` → `refresh-tests --owed --dry-run` owes the `node-wasm` determinism test.
- Edit `site/js/thermal-bridge.js` → owes only `node`, not `node-wasm` (the plain JS tests stay cheap).
- Add a stray `include_str!("../../../README.md")` to a crate → the guard fails and names the crate and the allowlist.