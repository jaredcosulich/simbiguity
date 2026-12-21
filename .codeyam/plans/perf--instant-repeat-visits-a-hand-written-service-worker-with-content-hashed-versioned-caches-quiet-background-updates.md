---
title: "perf -- Instant repeat visits: a hand-written service worker with content-hashed versioned caches, quiet background updates and offline demos"
mode: ui
createdAt: "2026-12-21T21:10:18Z"
prefix: "perf"
order: 22
source: manual
---

## Summary

The second time you open a demo, it should appear almost at once, and it should still open with no internet. Today every visit goes back to the network. The site has no service worker. GitHub Pages lets the browser trust its HTTP cache for only 10 minutes (`Cache-Control: max-age=600`). After that, each file has to be checked again. The flagship room loads 87 JavaScript modules in an import chain, plus a 0.9 MB WebAssembly engine, four 787 KB `.sbtex` material textures, shaders and models: 5.22 MB in all. A typical demo (dunes) loads 58 modules and 0.55 MB. The import chain has to be checked level by level, so a slow connection pays one round trip per level before anything runs.

This plan adds one small, hand-written service worker. It needs no npm and no Workbox, and it does three things:

- **It keeps every file you have already used, labelled with that file's content hash.** On a repeat visit the page loads entirely from the local cache, and the only network request is a small manifest fetched after the page is ready.
- **It updates quietly.** When a new version is deployed, the worker downloads only the files whose hash changed. It does this in the background, then switches to the new version all at once. A page that is already open keeps the files it started with, so it never mixes JavaScript from one release with WebAssembly from another (the mismatch `BridgeVersionError` exists to catch). There are no "reload to update" prompts. The next page you open uses the new version.
- **It works offline.** Any demo you have opened before opens again with no network.

Nothing changes on the first visit, and nothing changes in local development. The worker only registers when a deploy-generated `sw-manifest.json` is present. Adding `?sw=0` to the URL turns it off.

## Key Decisions

- **Hashes come from Rust at deploy time, not from a bundler.** A new `cargo run -p xtask -- site-manifest` hashes every shipped file under `site/` with the repo's existing hand-written SHA-256 (`repo_rules::sha256::sha256_hex`). It writes `site/sw-manifest.json` with a schema number, a version id (the first 16 hex digits of the SHA-256 of the sorted file list), and `{path: [hash16, bytes]}` for each file. File names do not change, so no import in `site/js` is rewritten. `site/pkg/*.wasm` filenames stay stable as well. The manifest is gitignored and generated only in `.github/workflows/pages.yml`, so local preview, codeyam captures and the browser bench stay worker-free unless they opt in.
- **Files are cached when used, not all up front.** The site ships about 56 MB across 78 demos (104 wasm files, 21 MB in `site/pkg`, 18 MB of `.sbtex`), and precaching all of it on a first visit would be rude. Instead, the worker caches each response it serves. After `dataset.ready` the page also posts its own same-origin `performance.getEntriesByType("resource")` URLs to the worker. The first visit's files, fetched before the worker took control, are then copied into the cache from the HTTP cache, so the second visit is already instant.
- **Every version gets its own cache, and switches are atomic.** Cache names are `simbiguity-v<version>`. During an update, unchanged entries are copied from the old cache, and changed entries that the user had cached are refetched with `cache: "reload"`. The new version becomes current only when that copy is complete. A small `simbiguity-meta` cache records `clientId → version`. Each client is a page or a module worker, and a worker inherits its page's version. Every request is served from its client's own version. An old version's cache is deleted only when `clients.matchAll({ includeUncontrolled: true })` shows that no live client still maps to it.
- **Update checks run off the critical path.** `sw-register.js` fetches `sw-manifest.json` with `cache: "no-store"` in `requestIdleCallback` after `dataset.ready`, and posts it to the worker if the version changed. `sw.js` itself rarely changes. When it does, it uses `skipWaiting()` + `clients.claim()`, which is safe because cache contents are versioned. A `SW_SCHEMA` constant drops all caches if their layout changes.
- **Some paths are never cached.** `status/*.json` (bench, report and scorecard data) and `sw-manifest.json` always come from the network, along with anything not listed in the manifest (and so not shipped). Cross-origin requests, and any method other than GET, pass straight through.
- **Logic is in a pure module, and the worker is thin.** Version planning, request routing and pruning live in `site/js/sw-core.js` as pure functions, tested with `node --test` like every other `site/js` module. `site/sw.js` only wires those functions to the `install`, `activate`, `fetch` and `message` events. The worker registers with `{ type: "module" }`. A browser without module service workers simply gets no worker, so this is a progressive enhancement.
- **Realism guard.** The worker must return exactly the bytes that were deployed. The bench re-hashes every response the worker serves against the manifest. It also compares a `?still=1` frame (glaciers) from a cache-served load with one from a network-served load.
- **Speed guard for the first visit.** Registration waits until after `dataset.ready`, so the first visit's time to ready must not get worse.
- **Follow-ups, out of scope here:**
  1. Switch the six loaders that compile from bytes (`walk-bridge.js`, `house-bridge.js`, `simbiguity-waves.js`, `simbiguity-fluids.js`, `simbiguity-audio.js`, `texture-worker.js`) to streaming compilation, so V8's compiled-code cache can apply.
  2. Check whether Chrome reuses compiled wasm code for responses from Cache Storage. If it does not, keep compiled modules in IndexedDB keyed by wasm hash.
  3. Add an optional "save this demo for offline" button that precaches a whole demo's file closure.

## Implementation

### 1. Deploy-time content-hash manifest

**New file**: `xtask/src/site_manifest.rs`

**File**: `xtask/src/main.rs`

Add a `site-manifest` subcommand (`Some("site-manifest") => run_subcommand(...)`, next to `exports` and `headers`). It walks `site/` and leaves out:

- `status/`, `integration/`, `isolated-components/`
- `*.test.js`
- `pkg-budget/`, `bench-budget.txt`, `realism-floor.txt`, `pkg-baseline.txt`
- the manifest itself

It hashes each remaining file with `repo_rules::sha256::sha256_hex` (from `repo-rules/src/sha256.rs`, already used by `xtask/src/assets.rs`). It writes deterministic, sorted JSON, so the same tree always gives a byte-identical manifest. Tests go next to the code in `xtask/src/site_manifest.rs` (`#[cfg(test)] mod tests`, with `///` descriptions) and use a small temp tree with hand-computed SHA-256 of `"abc"`.

### 2. Pure service-worker logic

**New file**: `site/js/sw-core.js`

**New file**: `site/js/sw-core.test.js`

The module exports these pure functions:

- `planUpdate(oldManifest, newManifest, cachedPaths)` returns `{ copy, refetch, drop }`.
- `routeRequest({ url, method, mode, scope, manifest })` returns `"cache" | "network" | "navigate"`.
- `versionForClient(meta, clientId, parentClientId, current)` gives a worker its page's version.
- `prunableVersions(meta, liveClientIds, current)` lists versions no live client uses.

The tests use hand-made three-file manifests. For example, one file changes and one is unused, and the plan must refetch exactly 1, copy 1 and drop 0.

### 3. The service worker

**New file**: `site/sw.js`

This is a module service worker at the site root, so its scope covers every demo under the GitHub Pages sub-path. It works as follows:

- **`install`**: calls `skipWaiting`.
- **`activate`**: calls `clients.claim`, drops caches from an old `SW_SCHEMA`, and prunes unused versions.
- **`fetch`**: uses `routeRequest`. Cached files are served cache-first from the client's version, and a miss goes to the network and is written into that version's cache. Navigations match with `ignoreSearch`, so `?simd=0` and deep links keep working. The `Content-Type` header is kept, so `instantiateStreaming` in `site/js/engines/bridge.js` (`instantiateResponse`) still takes the streaming path, and `.sbtex` coarse-to-fine streaming (`site/js/texture-assets.js`, `res.body.getReader()`) still reads a stream.
- **`message`**: handles `{type: "warm", urls}` (copy already-loaded files into the cache) and `{type: "manifest", manifest}` (run `planUpdate` in the background inside `event.waitUntil`, then switch atomically).

### 4. Registration on every page

**New file**: `site/js/sw-register.js`

**File**: `site/index.html` and every `site/demos/*/index.html` (78 pages, one `<script type="module" src="../../js/sw-register.js">` line each)

**File**: `xtask/src/new_engine_templates_demo.rs`

`site_demo_index_html` emits the same line, so new engines get it automatically.

**File**: `repo-rules/src/repo_hygiene_tests.rs`

Add a test that every demo `index.html` includes `sw-register.js`. After `dataset.ready`, or on `load` if a page never sets it, `sw-register.js` does the following:

- If `?sw=0` is set, it unregisters and stops.
- It fetches `sw-manifest.json` with `no-store`. If there is none, as on local builds, it does nothing.
- Otherwise it registers `sw.js` relative to `import.meta.url`, posts `warm` with this page's resource URLs, and posts `manifest` if the version changed.

### 5. Deploy wiring

**File**: `.github/workflows/pages.yml`

Add a final build step, `cargo run -p xtask --release -- site-manifest`, after `site-report` and before `upload-pages-artifact`. If the workflow audit in `repo-rules/src/ci_workflow.rs` or `repo-rules/src/ci_workflow_tests.rs` pins the step list, update it to match.

**File**: `.gitignore`

Add `site/sw-manifest.json`.

### 6. Repeat-visit measurement in the browser bench

**New file**: `scripts/browser-bench/repeat-visit.js`

**File**: `scripts/browser-bench-runner.js`

**File**: `scripts/browser-bench/args.js`

**File**: `scripts/browser-bench/server.js`

Add a `--repeat-visit <demo,...>` mode. It generates a manifest into a temp directory with `site-manifest --out` and serves it with `page.route`. The static server gets an option to send GitHub Pages headers (`Cache-Control: max-age=600` plus `ETag` with 304s). Network throttling uses the CDP Network.emulateNetworkConditions call: 20 Mbps down, 60 ms RTT.

For each demo the mode records:

- **Cold visit**: time to `dataset.ready`.
- **Revalidating visit, without the worker** (`?sw=0`, HTTP cache marked stale, as Pages behaves after 10 minutes).
- **Warm visit, with the worker**, after the CDP Network.clearBrowserCache call, so only the worker can help.
- **Offline visit**: `context.setOffline(true)`.
- **Bytes and bytes-hash check**: network bytes transferred before ready, and a SHA-256 check of every response the worker served against the manifest.

Results go to `site/status/bench.json` under `repeatVisit`. Remember to restore `site/status/bench.json` before pushing.

## Reused existing code

- `repo_rules::sha256::sha256_hex` (`repo-rules/src/sha256.rs`): the hand-written SHA-256, already used for asset hashes in `xtask/src/assets.rs` and `xtask/src/assets_manifest.rs`.
- `instantiate`, `instantiateResponse` and `wasmUrlFor` in `site/js/engines/bridge.js`: unchanged. The worker keeps the application/wasm content type, so streaming compilation and the SIMD-to-scalar fallback keep working. `checkBridge` / `BridgeVersionError` stay as the last line of defence against mixed releases.
- The `.sbtex` streaming in `site/js/texture-assets.js`: unchanged. Cached responses still expose `res.body`.
- `startStaticServer` / `mimeTypeForPath` (`scripts/browser-bench/server.js`), `loadPlaywright` and `withChromiumLock` (`scripts/browser-bench-runner.js`, `scripts/browser-bench/chromium-lock.js`): the bench harness the new mode plugs into.
- `site_demo_index_html` (`xtask/src/new_engine_templates_demo.rs`): the new-engine template.
- The `dataset.ready` signal every demo sets, for example `site/demos/dunes/controller.js`. The queued plan `perf--every-demo-healthy-on-a-real-gpu-ready-signal-everywhere-blank-and-broken-readout-checks-and-frame-cost-during` makes it universal. This plan works without it: registration falls back to `load`.
- The completed plan `perf--flagship-room-picture-in-seconds-show-the-first-frame-then-settle-gi-in-the-background-and-compile-shader` shortened the compute side of time to ready. This plan removes the network side.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `site_manifest_hash_matches_sha256_of_bytes` | 1 | 0 | required | file containing `abc` hashes to `ba7816bf8f01cfea` (first 16 hex of SHA-256("abc")) |
| `site_manifest_is_byte_identical_for_same_tree` | 1 | 0 | required | deterministic, sorted output |
| `site_manifest_excludes_status_tests_and_budgets` | 0 | 0 | required | no `status/`, `*.test.js` or budget files listed |
| `plan_update_refetches_only_changed_cached_files` | 1 | 0 | required | 3-file manifest, 1 changed and cached, 1 unchanged, 1 never used: refetch 1, copy 1 |
| `client_keeps_its_version_across_update` | 1 | 0 | required | open page and its module worker stay on the old version after the switch |
| `unused_version_cache_is_pruned` | 0 | 0 | required | old caches remaining once no client maps to them |
| `status_json_and_manifest_always_network` | 1 | 0 | required | `routeRequest` returns `network` |
| `every_demo_page_registers_service_worker` | 78 | 0 | required | repo-rules hygiene test over `site/demos/*/index.html` |
| `flagship_repeat_visit_ready_ms` | ≤ 700 | — | target | warm worker, 20 Mbps / 60 ms RTT, HTTP cache cleared. Unthrottled local ready today is 463 ms |
| `flagship_repeat_visit_speedup_vs_revalidate` | ≥ 2.0 | — | target | revalidating visit ÷ warm visit, same run |
| `median_demo_repeat_visit_ready_ms` | ≤ 450 | — | target | dunes (median of the 78-demo survey, 303 ms local, 0.55 MB, 58 modules) |
| `repeat_visit_network_bytes_before_ready` | ≤ 0.01 MB | — | target | only the navigation itself may touch the network, and the manifest is fetched after ready |
| `offline_repeat_visit_reaches_ready` | 1 | 0 | target | flagship and dunes with `setOffline(true)` |
| `sw_served_bytes_match_manifest_hash` | 1 | 0 | target | realism guard: every cache-served response re-hashed |
| `sw_warm_still_frame_matches_network_frame` | ≤ 0.5 | — | target | realism guard: mean abs pixel diff (0–255) on `glaciers/?still=1` |
| `first_visit_ready_overhead_ratio` | ≤ 1.05 | — | advisory | speed guard: first visit with the worker ÷ with `?sw=0` |

## Scenarios to Demonstrate

1. **Flagship room, second visit:** Open `demos/flagship-room/` once, close the tab, and open it again on a throttled connection. The room appears as fast as on an unthrottled local load. The bench's `repeatVisit` row shows cold, revalidating and warm times side by side.
2. **Offline:** After visiting dunes and the flagship room, turn the network off. Both open and run. A demo never visited still shows the browser's normal offline page, with no broken half-loaded state.
3. **Quiet update:** Deploy a change to one shader file. The open tab keeps running untouched. The next demo opened uses the new shader, and only that one file was downloaded (visible in the worker's update log in DevTools).
4. **Opt-out and local dev:** `?sw=0` unregisters the worker and loads from the network. A local `scripts/build-site.sh` preview has no `sw-manifest.json`, so no worker is ever installed and codeyam captures are unaffected.