---
title: "perf -- Target Node test runner to changed files and split JS, WASM, and browser partitions"
mode: backend
createdAt: "2026-12-19T16:19:59Z"
prefix: "perf"
source: codeyam-audit-speed
---

## Summary

Add file-, change-, and test-name targeting to the `node` test runner in `.codeyam/editor.json`, split pure-JavaScript unit tests, Node-WASM integration tests, and headless Chromium/Playwright tests into distinct partitions with real `runnerArgs`, remove the 20 `crates/*-wasm/**/*` globs from `node-wasm.sourceFilePatterns`, and narrow `"site/js/shaders/**"` out of `node.testInputs` (and remove the conflicting `testCacheIgnorePatterns` entry).

**Measured evidence & expected before → after (`.codeyam/analysis/speed/2026-12-19.md`):**
- `config-query` and `explain-test-selection --project` show `node` has no `filesCommand`, `changedCommand`, or `targetedCommand`, and both `node` and `node-wasm` have `runnerArgs: []`. Both partitions therefore run all `518` JS test files (`2,943` tests, `538.4s` / `8.97 min` in `test-cache-query`, `version: 384` + `122`).
- `test-command --for site/js/flagship-bridge.js` falls back to `"site/**/*.test.js"` even though `edit-reach` owes only `23` tests in `3` files (`refresh-tests --file` hit `p95 = 399.5s` and `--file --file` hit `p50 = 312.6s`).
- Because `node-wasm.sourceFilePatterns` lists `20` `crates/*-wasm/**/*` globs, Rust edits to `crates/simbiguity-render/src/{frame,commands,scene,ocean,pipeline}.rs` (`71` edits in 14d) owe `node-wasm` (`42` tests → `538.4s` full JS run).
- Because `node.testInputs` lists `"site/js/shaders/**"` (plus duplicate `"site/js/shaders/*"`), editing `site/js/shaders/pbr.frag` (`14` edits in 14d) owes all `2,651` tests in `node` + `82` in `node-wasm` + `343` in `xtask` (`3,076` tests).
- **Before → after:** pure-JS edit (`site/js/flagship-bridge.js`): `2,943 run → 23 run` (`3` files); shader edit (`site/js/shaders/pbr.frag`): `3,076 owed → ~5 shader-parity JS files + xtask parity`; `simbiguity-render` Rust edit (`frame.rs`): drops `node-wasm` (`2,943 run → 0` JS run on Rust-only walks). **Estimated saving: ≈ `16.9 min/session`** (estimate: ~2.0 `node`/`node-wasm` triggers per feature × `[8.97 min − ~0.5 min targeted subset]`).

## Key Decisions

- **Use Node's built-in test filtering (`v24.13.0`) rather than introducing a new test framework:** `node --test` natively accepts explicit file lists (`{test_files}` for `filesCommand` and partition globs via `runnerArgs`) and `--test-name-pattern` for `targetedCommand`, keeping zero JS runtime dependencies.
- **Separate headless Chromium/Playwright tests from pure-Node WASM tests into a third partition (`node-browser`):** Tests that launch Chromium or acquire `withChromiumLock` (`site/integration/browser-bench.test.js`, `worker-offload.test.js`, `gpu-sim-parity.test.js`, `p0-shader-parity.test.js`, `p1-p2-shader-parity.test.js`, `shadow-parity.test.js`, `webgpu-photo-parity.test.js`, `webgpu-prototype.test.js`, `webgpu-renderer-parity.test.js`, `webgpu-restir-gi.test.js`, `clouds-parity.test.js`, `realism-capture.test.js`) dominate the `538.4s` tail; isolating them lets pure-JS unit tests (`464` files) and pure-Node WASM checks (`*-wasm.test.js`) finish in seconds.
- **Keep WASM-to-JS cache invalidation on `dependsOn`, not `sourceFilePatterns`:** Remove `crates/*-wasm/**/*` from `node-wasm.sourceFilePatterns` so Rust files remain owned solely by their Cargo crate partitions, while `node-wasm.dependsOn` continues to mark `node-wasm` stale whenever an upstream WASM crate changes.
- **Align `testInputs` and `testCacheIgnorePatterns`:** Remove `"site/js/shaders/**"` (and the duplicate `"site/js/shaders/*"`) from `node.testInputs` and from `testCacheIgnorePatterns`, declaring `"site/js/shaders/**"` only on the partition(s) whose tests actually read shaders (`node-browser`), so `audit --only IGNORED_TEST_INPUT` stays clean.
- **Apply runner and partition changes via `codeyam-editor editor configure-test-runner` / `configure-test-partition`** (as documented by `explain-test-selection --project`) and verify with `edit-reach`, `test-command --for`, `refresh-tests --file`, and `audit`.

## Implementation

### 1. Add `filesCommand`, `changedCommand`, and `targetedCommand` to the `node` test runner

**File**: `.codeyam/editor.json`

Update the `node` entry under `testRunners` (using `codeyam-editor editor configure-test-runner` or direct schema-compliant update) to:
- Keep `command` running all `site/**/*.test.js` with both `spec` and `junit` reporters writing `.codeyam/state/node-junit.xml` (using per-partition or unique JUnit output handling compatible with parallel partition runs if needed).
- Add `filesCommand` passing `{test_files}` directly to `node --test --test-reporter=spec --test-reporter-destination=stdout --test-reporter=junit --test-reporter-destination=.codeyam/state/node-junit.xml {test_files}`.
- Add `targetedCommand` using `--test-name-pattern` (and `{test_files}` when supported by the editor runner placeholder schema) so `refresh-tests --test <name>` runs only the matching test rather than all `2,943` tests.
- Add `changedCommand` (or verify `filesCommand` satisfies narrowed `--changed` / `--owed` runs in `explain-test-selection --project` and `test-command --for`).

### 2. Scope `node`, `node-wasm`, and new `node-browser` partitions with explicit `runnerArgs`

**File**: `.codeyam/editor.json`

Update `testPartitions` so each Node-backed partition executes only its own test files instead of running the full `"site/**/*.test.js"` glob:
- **`node` partition:** Set `runnerArgs` (or runner-supported file globs) to exclude `site/integration/**`, keeping the `464` fast unit test files under `site/boot.test.js`, `site/js/**/*.test.js`, `site/demos/**/*.test.js`, `site/status/**/*.test.js`, and `site/examples/**/*.test.js`. Remove `"site/js/shaders/**"` and duplicate `"site/js/shaders/*"` from `node.testInputs`.
- **`node-wasm` partition:** Keep pure-Node WASM integration tests (`site/integration/*-wasm.test.js`, `ac.test.js`, `analogies.test.js`, `circuit-*.test.js`, `determinism.test.js`, `nonlinear.test.js`, `physics.test.js`, `sandbox-api.test.js`, `wasm-size.test.js`) with matching `testFilePatterns`, `excludePatterns`, and `runnerArgs`. Remove the `20` `crates/simbiguity-*-wasm/**/*` entries from `node-wasm.sourceFilePatterns` (retaining `dependsOn` for cross-crate cache freshness) and remove `"site/js/shaders/**"` / `"site/js/shaders/*"` if no pure-Node WASM test reads shader source files.
- **`node-browser` partition (new):** Own the headless Chromium/Playwright and shader-parity tests under `site/integration/` (`browser-bench.test.js`, `clouds-parity.test.js`, `gpu-sim-parity.test.js`, `p0-shader-parity.test.js`, `p1-p2-shader-parity.test.js`, `realism-capture.test.js`, `shadow-parity.test.js`, `webgpu-photo-parity.test.js`, `webgpu-prototype.test.js`, `webgpu-renderer-parity.test.js`, `webgpu-restir-gi.test.js`, `worker-offload.test.js`) with explicit `runnerArgs`, `testInputs: ["site/js/shaders/**"]`, and the relevant browser-script `sourceFilePatterns` (`scripts/browser-bench/**`, `scripts/shader-parity/**`, `scripts/gpu-sim-parity/**`, `scripts/realism/**`, `scripts/webgpu-prototype/**`).

### 3. Clean up `testCacheIgnorePatterns` overlap and verify with editor queries

**File**: `.codeyam/editor.json`

- Remove `"site/js/shaders/**"` from `testCacheIgnorePatterns` so shader files are tracked cleanly through `node-browser.testInputs` (no `IGNORED_TEST_INPUT` or `UNOWNED_TEST_INPUT` audit findings).
- Verify no tracked file becomes `unsupported` via `codeyam-editor editor explain-test-selection --project` and `codeyam-editor editor audit --only UNOWNED_TEST_INPUT --only IGNORED_TEST_INPUT`.
- Confirm `test-command --for site/js/flagship-bridge.js`, `edit-reach site/js/shaders/pbr.frag`, and `edit-reach crates/simbiguity-render/src/frame.rs` reflect the narrowed reach, and run `refresh-tests --partition node`, `--partition node-wasm`, and `--partition node-browser` so all three partitions are green with fresh cache timings.

## Reused existing code

- Existing `node` test runner command and JUnit XML reporter output path `.codeyam/state/node-junit.xml` in `.codeyam/editor.json`
- Existing `node` and `node-wasm` partition definitions in `.codeyam/editor.json` (surveyed via `codeyam-editor editor config-query --format json` and `config-show`; no per-file, changed-file, or test-name runner command or browser-only partition currently exists)
- Existing Chromium lock helper `withChromiumLock` in `scripts/browser-bench/chromium-lock.js` used by browser tests under `site/integration/`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `node_unit_partition_runtime_s` | ≤ 60 | — | target | Pure-JS `node` partition wall-clock runtime (down from 538.4s shared suite) |
| `node_single_file_refresh_s` | ≤ 15 | — | advisory | `refresh-tests --file site/js/flagship-bridge.test.js` via `filesCommand` |

## Scenarios to Demonstrate

- Running `codeyam-editor editor test-command --for site/js/flagship-bridge.js` prints a narrowed `node --test` invocation rather than `"site/**/*.test.js"`.
- Running `codeyam-editor editor edit-reach crates/simbiguity-render/src/frame.rs` no longer attributes Rust test files to `node-wasm`.
- Running `codeyam-editor editor edit-reach site/js/shaders/pbr.frag` owes `node-browser` (and `xtask`) without owing the `2,651`-test pure-JS `node` partition.
- Running `codeyam-editor editor explain-test-selection --project` reports zero unsupported recently changed files and no "no changedCommand / no targetedCommand" warning for the `node` runner.
- All `3` Node-backed partitions (`node`, `node-wasm`, `node-browser`) pass green and `audit --only UNOWNED_TEST_INPUT --only IGNORED_TEST_INPUT` reports `0` findings.