---
title: "node-browser partition cache drops tests omitted by changedCommand selection"
mode: backend
createdAt: "2026-12-26T22:34:20Z"
source: proposed-plan
---

## Summary

The local `node-browser` test partition keeps re-running in full. On 2026-12-25 it ran six times at 53–57 minutes each, about 5.5 hours of test time on one day. Three things in this repo's runner config cause it:

- **Fallback to the whole suite.** `scripts/node-test-select.js` turns changed paths into test files. When none of the changed paths maps to a site test, it falls back to **every** runnable `site/**/*.test.js`. That is 581 files, far more than node-browser's 19. A Rust edit in one of the seven wasm crates node-browser `dependsOn` always hits this fallback, because a `.rs` path has no JS importer in the dependency graph.
- **Lost serial flag.** `testRunners.node.changedCommand` ends in ` #`, which comments out the partition's `runnerArgs`. So the changed-file run also drops node-browser's `--test-concurrency=1`, which the browser suites need to avoid SwiftShader timeouts.
- **Saved record does not match the partition.** Whatever subset or superset that run executes is written as node-browser's cache. The proposal's sighting showed a cache with 49 emitted tests from 2 files. That cache then reads stale or incomplete, and the next refresh pays the full 55-minute run again.

The fix makes a changed-file run of node-browser select only node-browser's own files that the change can actually affect. It keeps the serial flag, and it never falls back to the whole site suite.

**This is not the CI browser-shard plan.** The queued `shard-the-browser-ci-job-four-ways-so-serialized-suites-finish-in-about-30-minutes` changes the GitHub Actions `browser` job (`.github/workflows/ci.yml`, `scripts/check-all.sh run_browser`). This plan changes only the local codeyam partition selection (`.codeyam/editor.json` node runner, `scripts/node-test-select.js`). Neither plan touches the other's files. Sharding CI does nothing for local refresh-tests runs, and this fix does nothing for CI wall time.

## Investigation

- **Partition shape** (`.codeyam/editor.json`, the `node-browser` entry, around line 946): `dependsOn` lists `simbiguity-render-wasm`, `simbiguity-house-wasm`, `simbiguity-plants-wasm`, `simbiguity-quakes-wasm`, `simbiguity-fireflies-wasm`, `simbiguity-locomotion-wasm` and `simbiguity-waves-wasm`. `runnerArgs` is `--test-concurrency=1` plus the 19 test files. `testFilePatterns` lists the same 19 files. `sourceFilePatterns` adds `site/js/shaders/**`, `scripts/browser-bench/**/*.js`, `scripts/shader-parity/**/*.js`, `scripts/realism/**/*.js`, `site/demos/*/tour.json` and others.
- **Node runner** (`.codeyam/editor.json`, `testRunners` `node` entry, around line 3467): `changedCommand` is `node --test … $(node scripts/node-test-select.js {changed_files}) #`. The trailing `#` exists to stop codeyam from appending the partition's `runnerArgs` (the proposal `partition-runnerargs-appended-verbatim-onto-changedcommand-and-targetedcommand` is the codeyam-side report). It also drops `--test-concurrency=1`.
- **Fallback** (`scripts/node-test-select.js`, `selectNodeTestFiles`): `if (selected.size === 0) { return collectAllSiteTestFiles(repoRoot); }`. `collectAllSiteTestFiles` returns every runnable site test from the `site*` dependency-graph shards. `find site -name '*.test.js' -not -path 'site/pkg/*' | wc -l` gives 581. The behaviour is pinned by `returns direct test files immediately and falls back to all shard tests for unmapped inputs` in `site/js/node-test-select.test.js:215`.
- **Stale shader list:** `SHADER_TEST_FILES` in `scripts/node-test-select.js` omits `site/integration/caustics-parity.test.js`, which node-browser runs and which reads shaders.
- **Cache today:** `codeyam-editor editor test-cache-query --partition node-browser --format json` on 2026-12-26 shows `emittedTests: 234`, `runMs: 3391296` (56.5 min), last run `2026-12-25T19:20:07Z`. That was a full run. The proposal's 49-test cache was the partial case. Both states recur.
- **The wasm crates reach browser tests only through built `site/pkg/*` modules.** For example `simbiguity_render_wasm` is referenced by `caustics-parity.test.js`, `photo-mode.test.js` and `webgpu-photo-parity.test.js`. The dependency-graph shards exclude `site/pkg/`, so no importer walk can link a crate to those tests today.

## Key Decisions

- **Partition-scoped selection.** Add a `--within <file…>` mode, or an equivalent `--partition-files` list, to `node-test-select.js`. The partition's changed command passes node-browser's 19 files, and the selector only ever returns a subset of them. An unmappable change returns the **whole partition** (19 files), never the 581-file site suite. A change outside every partition file's reach returns nothing, and the run is skipped.
- **Wasm crate changes map through the pkg module name.** A changed `crates/<name>/**` path becomes the bridge module `simbiguity_<name with - as _>` (for example `simbiguity_render_wasm`). The selector then picks the partition test files whose source text references that module name. It is a plain text search over at most 19 files, cheap and deterministic. This replaces "nothing matched, run everything" for the common Rust-edit case.
- **Keep `--test-concurrency=1` in the command itself.** A browser partition's changed command carries the serial flag explicitly, so the trailing `#` no longer silently drops it. Do this with a node-browser-specific runner (for example a `node-browser` entry in `testRunners`, cloned from `node`, that the partition names), so the fast non-browser node partitions keep their parallelism.
- **Codeyam product side is reported, not planned.** The `#` hack and the cache-overwrite-on-partial-run warning are codeyam-editor behaviours. They already have proposals (`partition-runnerargs-appended-verbatim-onto-changedcommand-and-targetedcommand`). This plan only fixes what the repo controls.

## Implementation

### 1. Partition-scoped selection and wasm-crate mapping

**File**: `scripts/node-test-select.js`

- Add a `--within` option. The files after it are the allowed set. `selectNodeTestFiles(changed, repoRoot, { within })` intersects its result with `within`. When `within` is given and nothing matches but some changed path is under a `dependsOn` crate or a partition `sourceFilePatterns` path, return the whole `within` list. Never call `collectAllSiteTestFiles` when `within` is given.
- Map `crates/<crate>/…` changes to the bridge module name. Select `within` files whose text contains it.
- Add `site/integration/caustics-parity.test.js` to `SHADER_TEST_FILES`.

### 2. A browser node runner that keeps serial execution

**File**: `.codeyam/editor.json`

Add a `node-browser` test runner. Its `command`, `changedCommand` and `targetedCommand` match the `node` runner's, plus `--test-concurrency=1`. The changed command calls `node scripts/node-test-select.js --within <the 19 files> {changed_files}`. Point the `node-browser` partition's `runner` at it. Edit through the editor's config commands where one exists (`configure-test-partition` / `config-override`), not by hand, and confirm with `codeyam-editor editor config-query --runners`.

### 3. Tests

**File**: `site/js/node-test-select.test.js`

- Keep the existing fallback test for the no-`within` case.
- Add tests: `within` never returns a file outside the set; an unmapped `.rs` change returns the whole `within` set and not the site suite; `crates/simbiguity-render-wasm/src/lib.rs` selects exactly the `within` files that reference `simbiguity_render_wasm`; a shader edit includes `caustics-parity.test.js`.

## Reused existing code

- `selectNodeTestFiles`, `collectAllSiteTestFiles`, `directTestsForChangedPath` and `SHADER_TEST_FILES` in `scripts/node-test-select.js`
- `site/js/node-test-select.test.js` fixtures (shard directories built in a temp root)

## Reproduction Test

A Rust edit in a node-browser dependency selects the entire site suite instead of a subset of the partition.

**Target**: `site/js/node-test-select.test.js`, run with `codeyam-editor editor refresh-tests --test "never widens past the partition for an unmapped Rust change"`.

```js
// A Rust-only change under a node-browser dependency must stay inside the partition's 19 files; widening to all 581 site tests is what made each refresh a 55-minute run.
it("never widens past the partition for an unmapped Rust change", () => {
  const within = ["site/integration/photo-mode.test.js", "site/integration/caustics-parity.test.js"];
  const picked = selectNodeTestFiles(["crates/simbiguity-house-wasm/src/lib.rs"], fixtureRoot, { within });
  assert.ok(picked.every((f) => within.includes(f)), `selected outside the partition: ${picked}`);
});
```

Status: PROPOSED. Confirm it is red at execution. Expected failure: the third argument is ignored, and the fallback returns every shard test in the fixture, so the `every` assertion fails. Build `fixtureRoot` with the existing temp-shard helper in that file, and include at least one site test outside `within`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `never widens past the partition for an unmapped Rust change` | 0 | — | required | files selected outside the partition |
| `"selects only partition files that reference the changed bridge module"` | ≤ 19 | — | target | files selected for a `crates/simbiguity-house-wasm` edit, down from 581 |

## Source

Promoted from proposal `node-browser-partition-cache-drops-tests-omitted-by-changedcommand-selection` (fnd-311bb9af68be). The 2026-12-25 run counts come from the user's read-only review that day.
