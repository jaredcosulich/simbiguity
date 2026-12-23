---
title: "perf -- Parallel startup: every demo starts its engine, modules and shaders the moment the page arrives, so first pictures come hundreds of ms sooner"
mode: ui
createdAt: "2026-12-21T21:22:40Z"
prefix: "perf"
order: 12
source: manual
---

## Summary

Demos take longer than they need to on a first visit because they load in a strict sequence. The browser downloads the page, then discovers the JavaScript one import level at a time (five levels for most demos, seven for the sandbox). Only after `main()` runs does it start downloading the WebAssembly engine, and only once that has compiled does a WebGL2 demo start fetching its 36 shader files. On a 40 ms connection we measured, cold:

- **Glaciers** ready in 1,109 ms. The JavaScript finished at 369 ms, the engine downloaded from 379 to 477 ms, and the shaders from 478 to 798 ms. All of these could have overlapped.
- **Dunes** ready in 994 ms. **Walk** in 1,325 ms. **Flagship room** in 1,926 ms. **Landscape** in 3,358 ms.

With this plan, every demo page starts everything it will need at the moment the page arrives:

- The full JavaScript module list, through `<link rel="modulepreload">` tags generated from the real import graph.
- The engine's `.wasm`, compiled while it downloads (`WebAssembly.compileStreaming`).
- The shader sources for WebGL2 demos.
- The right renderer's module graph (WebGPU or WebGL2), chosen early.

When `main()` asks for the engine, it is already compiled. When the renderer asks for shaders, they have already arrived. The user sees the picture sooner on every demo. Glaciers should reach its first picture in about 750 ms instead of 1,109 ms on that 40 ms connection, with the same pixels. Repeat visits, and the shared frame module, are covered by other plans. This plan is only about the first visit.

## Key Decisions

**Measured 2026-12-21** on the reference Mac, against the local preview (port 4790, HTTP/1.1). The browser was Chrome with the cache disabled, emulating 40 ms latency and 2.5 MB/s down. The script was `scratchpad/fs9c/j02/crit.cjs`, using Resource Timing.

| demo | html end | JS graph end | wasm start→end | shaders start→end | ready |
|---|---|---|---|---|---|
| glaciers | 51 | 369 | 379→477 | 478→798 (36 files) | 1,109 |
| dunes | 53 | 368 | 374→453 | 454→773 | 994 |
| walk | 55 | 784 | 374→513 | 785→1,104 | 1,325 |
| flagship-room | 53 | 1,077 | (in worker) | 1,064→1,507 (39) | 1,926 |
| landscape | 55 | 556 | 562→840 | 843→1,166 | 3,358 |

At 0 ms latency the same demos are ready in 303–472 ms. The waterfall is all latency, so the existing localhost survey (median ready 381 ms) cannot see it. This plan's bench must emulate latency.

**Why the waterfall happens:**
- A static walk of the import graph (`scratchpad/fs9c/j02/graph.mjs`) over all 78 demos finds a median of 33 modules and a median depth of 5. The flagship room has 63 static modules at depth 6, and the sandbox reaches depth 7. The survey counted 87 to 105 JS requests for the flagship because `renderer-select.js` does `await import("./webgpu-executor.js")`, which adds another level after `pickExecutor` runs.
- In 44 of the 78 demos, `main()` awaits the bridge load *before* `WebGL2Executor.create` / `pickExecutor`. Examples are `site/demos/glaciers/demo.js` lines 17–20, dunes, walk, landscape and sea. So shader fetches never overlap the engine download.
- No HTML in `site/` has a `modulepreload` or `preload` link today.

**The "six loaders that compile from bytes" are mostly not on any demo's path.**
- `loadWalk`, `loadHouse`, `loadFluids`, `loadWaves` and `loadAudio` (in `site/js/walk-bridge.js`, `house-bridge.js`, `simbiguity-fluids.js`, `simbiguity-waves.js` and `simbiguity-audio.js`) are only called by their own tests.
- Demos load bridges through `site/js/engines/*.js` → `loadBridge` → `instantiate` in `site/js/engines/bridge.js`. That path already uses `instantiateStreaming`. The rule `zero_demos_use_legacy_loaders_or_raw_wasm_instantiate` in `engines.test.js` keeps it that way.
- The only live loader that compiles from bytes is `site/js/texture-worker.js`, so this plan switches only that one. Retiring the five dead loaders is a separate cleanup and is not part of this speed plan.

**The real fix is to start the work earlier, not to stream more of it.**
- Streaming compile already happens. It just starts about 330 ms late, because nothing can request the `.wasm` until the whole module graph has executed.
- So a tiny dependency-free module, `site/js/early-start.js`, is loaded `async` from `<head>` and starts all the fetches and compiles at once.
- `bridge.js` and the WebGL2 shader loader then *take* the already-started promises by URL. They take them from that module's export, not from a global, so there is no hidden global state.
- Everything falls back to today's path when nothing was started early, or when the early attempt fails.

**Preload lists are generated in Rust, committed, and checked. They are not emitted by `build-site.sh`.**
- `build-site.sh` builds the WASM bridges and writes into gitignored `site/pkg/`. The preload block belongs in each demo's committed `index.html`, so that local preview, codeyam captures and GitHub Pages all serve the same thing.
- `cargo run -p xtask -- preloads` rewrites a marked block in each `index.html`. A `repo-rules` freshness test fails when a block is stale, the same pattern used for `cargo run -p xtask -- headers` / `bridge_headers::check_all`.
- The block is plain HTML plus a JSON manifest. It needs no bundler and no npm.

**Choices made at runtime, not at build time:**
- **SIMD versus scalar `.wasm`.** `early-start.js` makes the same `preferSimd()` choice as `bridge.js`. That logic moves to a new leaf module, `site/js/engines/wasm-url.js`, which both import, and `bridge.js` re-exports it.
- **WebGPU versus WebGL2 executor graph.** It is chosen by `navigator.gpu` presence and `?renderer=` override. Only the chosen graph is modulepreloaded.
- **Shader texts** are fetched early only when WebGL2 will be used. A WebGPU demo never downloads the 420 KB of GLSL.

**Worker-loaded bridges get the compiled module.**
- The flagship room loads its engine in `room-worker.js`, and the sim-worker demos use `site/js/engines/sim-worker.js`.
- For these, the main-thread client forwards the early `WebAssembly.Module` (it is structured-cloneable) in place of a URL.
- `sim-worker.js` `defaultLoadExports` already accepts a `Module`, because `instantiate()` handles `WebAssembly.Module`.

**Guards:**
- **Realism guard.** The picture must be the same pixels with early start on or off. A `?early=0` switch disables `early-start.js`. The bench hashes a `?still=1` canvas readback for glaciers and dunes under both settings, and the hashes must match.
- **The ABI check still applies.** `checkBridge` and `BridgeVersionError` still run on every instance, including those from early modules.
- **Speed guard: no extra bytes.** The bytes transferred per demo must not grow, and Chrome's "preloaded but not used" console warning must not appear on any demo. A stale or over-broad list would show up as one or the other.
- **Speed guard: zero-latency.** Ready time at 0 ms latency must not regress by more than 5%.

**Follow-ups, deliberately left out:**
- Requesting the WebGPU adapter and device inside `early-start.js` and handing them to `pickExecutor`.
- Linking WebGL2 programs before the bridge resolves. This needs the canvas context early.
- Retiring the five dead byte loaders.
- HTTP/2 measurements on the deployed site. GitHub Pages serves h2, so the shader burst will be shorter there than on the local HTTP/1.1 preview, which allows six connections.

**Not duplicated:**
- Repeat visits are handled by `perf--instant-repeat-visits-a-hand-written-service-worker-with-content-hashed-versioned-caches-quiet-background-updates`. Its manifest is separate. A future version can reuse this plan's per-demo lists to decide what to cache, but nothing here depends on it.
- Sharing the renderer `.wasm` across demos is `perf--shared-frame-module-one-cached-render-encoder-for-3d-demos-glaciers-first-and-a-measured-per-demo-wasm-download`. When it lands, its `simbiguity_frame_wasm` URL shows up in the generated lists automatically, because the generator follows `new URL("….wasm", import.meta.url)` through the import graph.
- The generic per-demo first-picture signal reuses `dataset.ready`. `perf--every-demo-healthy-on-a-real-gpu-ready-signal-everywhere-blank-and-broken-readout-checks-and-frame-cost-during` adds the 22 missing ready signals, and this bench reports "no ready signal" for those until it lands.

## Implementation

### 1. Early start module: begin every fetch and compile the moment the page arrives

**New file**: `site/js/early-start.js`

A module with no imports except the new leaf `./engines/wasm-url.js`. When it is evaluated, it:

- Reads `<script type="application/json" id="simbiguity-early">`, which has the fields `{ wasm: [url…], executor: "webgl2" | "auto", shaders: [name…], graphs: { webgpu: [url…], webgl2: [url…] } }`.
- For each wasm URL, resolves the SIMD sibling with `wasmUrlFor(url, preferSimd())`. It then starts `WebAssembly.compileStreaming(fetch(u))`, falls back to `WebAssembly.compile(await res.arrayBuffer())` on a MIME error, and falls back to the scalar URL if the SIMD file is missing.
- Decides the executor. `"webgl2"` means WebGL2. `"auto"` means WebGPU when `navigator.gpu` is present and `?renderer=` is not `webgl2`. It injects `<link rel="modulepreload">` for that executor graph and, for WebGL2, starts `fetch` of each shader name under `site/js/shaders/`.
- Marks `performance.mark("simbiguity:early-start")`.

It exports pure take-once accessors:
- `takeEarlyModule(url)` returns `Promise<WebAssembly.Module> | null`. The key is the *requested* (scalar) URL, normalised with `new URL(…, location).href`.
- `takeEarlyText(url)` returns `Promise<string> | null`.
- `earlyStartPlan(json, env)` is the pure planner the tests call: given manifest JSON plus `{ simd, gpu, search }`, it returns the exact list of fetches.

`?early=0` makes the module a no-op.

**New file**: `site/js/engines/wasm-url.js`

This moves `supportsSimd`, `preferSimd` and `wasmUrlFor` out of `site/js/engines/bridge.js` unchanged. `bridge.js` re-exports them so no import site changes.

**New file**: `site/js/early-start.test.js`

`node --test`. The tests, each with a `///`-style comment above it:

- `early_start_plan_compiles_each_wasm_once_with_simd_choice`
- `early_start_plan_skips_glsl_when_webgpu_is_chosen`
- `early_start_plan_honours_renderer_and_early_overrides`
- `take_early_module_is_take_once_and_url_normalised`
- `early_compile_falls_back_to_scalar_when_simd_missing`

### 2. Bridges, workers and shader loader consume the early work

**File**: `site/js/engines/bridge.js`

At the top of `instantiate(source, options)`, for URL sources, use `const early = takeEarlyModule(source)`. If it resolves, return `WebAssembly.instantiate(module, {})`. If it rejects, continue on today's fetch/`instantiateResponse` path. Add these tests to `site/js/engines/bridge.test.js`:

- `instantiate_uses_early_module_without_refetching`, which counts calls to a fake `fetch` and expects 0.
- `instantiate_falls_back_when_early_compile_rejects`.

**File**: `site/js/engines/worker-client.js`

In `SimWorkerClient.init`, when `takeEarlyModule(wasmUrl)` exists, await it and post `wasmModule` alongside `wasmUrl`.

**File**: `site/js/engines/sim-worker.js`

`defaultLoadExports` uses `msg.wasmModule ?? msg.wasmBytes ?? msg.wasmUrl`.

**File**: `site/demos/flagship-room/room-worker-client.js`

Its `preload` and init posts forward the early module in the same way.

**File**: `site/js/webgl2-executor.js`

`fetchText(name)` first uses `takeEarlyText(new URL(\`./shaders/${name}\`, import.meta.url))`.

**File**: `site/js/texture-worker.js`

`ensureWasm` switches to `WebAssembly.compileStreaming(fetch(wasmUrl))` + `instantiate(module)`, with the bytes fallback. This is the one live from-bytes loader. Its existing test in `site/js/texture-assets.test.js` gains a streaming stub.

**File**: `site/js/boot.js`

`boot(mainFn)` marks `performance.mark("simbiguity:main")` before calling `mainFn`, so the bench can see when the module graph finished.

### 3. Generate each demo's preload block from its real import graph

**New file**: `repo-rules/src/demo_preloads.rs`

Pure Rust with no dependencies. It reuses the repo's own `json` writer.

- Parses the single `<script type="module" src>` from `site/demos/<demo>/index.html`.
- Walks static `import … from "./x.js"` / `export … from` specifiers through the closure. Comments are stripped first. Dynamic `import()` is not followed.
- Collects every `new URL("….wasm", import.meta.url)`, resolved against its module.
- Sets `executor` from whether the closure reaches `renderer-select.js` (`"auto"`) or only `webgl2-executor.js` (`"webgl2"`).
- Takes the shader names from `PROGRAMS` in `site/js/webgl2-executor.js`, parsing the `["x.vert", "y.frag"]` pairs.
- Builds the two executor graphs by walking from `webgpu-executor.js` and `webgl2-executor.js`.

It then renders the block between `<!-- simbiguity:preload:begin -->` and `<!-- simbiguity:preload:end -->`, placed just before `</head>`:

- one `<link rel="modulepreload" href>` per static module, sorted by depth then path so the output is deterministic;
- the `simbiguity-early` JSON;
- `<script type="module" async src="…/js/early-start.js">`.

It exposes `write_all(root)` and `check_all(root)`, following `bridge_headers.rs`.

**New file**: `repo-rules/src/demo_preloads_tests.rs`

Tests with `///` descriptions, each on a hand-built mini site in a temp dir:

- `preload_graph_follows_static_imports_only`. For a 3-module chain plus one `import()`, it expects 3 links, not 4.
- `preload_block_collects_wasm_urls_relative_to_their_module`.
- `preload_block_is_byte_identical_on_rerun`.
- `demo_preload_blocks_are_fresh`, which runs `check_all` on the real `site/` and expects 0 stale demos.

**File**: `repo-rules/src/lib.rs`

Add `pub mod demo_preloads;`.

### 4. `xtask preloads` subcommand, the template, and all 78 demos

**File**: `xtask/src/main.rs`

Add `Some("preloads") => run_subcommand("preloads", demo_preloads::write_all(&repo_root()))`, next to `exports` and `headers`.

**File**: `xtask/src/new_engine_templates_demo.rs`

The demo `index.html` template gains the empty marker pair. The `new-engine` flow then runs the generator, so new demos start preloaded.

**File**: `site/demos/glaciers/index.html` (and the other 77 `site/demos/*/index.html`)

Regenerate with `cargo run -p xtask -- preloads`. This is the only edit to these pages.

**File**: `CLAUDE.md`

One line under the bridge bullet: `cargo run -p xtask -- preloads` regenerates demo preload blocks.

### 5. Cold-load critical-path bench with emulated latency and an A/B switch

**New file**: `scripts/browser-bench/load.js`

A mode of `scripts/browser-bench-runner.js` (`--mode load [--latency 40] [--demos a,b]`). For each demo it loads a fresh context with the Chrome DevTools Protocol cache disabled and network emulation set to 40 ms latency and 2.5 MB/s down (Network domain; an external browser API, not repo code). It does this twice, with `?early=0` and without, and records from Resource Timing and marks:

- `htmlEnd`, `graphEnd` (last main-thread `.js` `responseEnd`), `mainMark`;
- `wasmStart` / `wasmEnd`, `shaderStart` / `shaderEnd`;
- `firstPicture`: `flagship:first-picture` if present, otherwise the time `dataset.ready` is set, watched by a MutationObserver installed with `addInitScript`;
- `bytes`, and the count of console warnings matching "preloaded using link preload but not used".

It also takes a `?still=1` canvas readback hash for glaciers and dunes with early start on and off. It writes `target/browser-bench/load.json` and prints a per-demo before/after table.

**New file**: `scripts/browser-bench/load.test.js`

`node --test` of the pure summariser:

- `load_summary_reports_overlap_and_round_trips` on a recorded entry list;
- `load_summary_flags_unused_preloads`.

### 6. Status-page row for time to first picture

**File**: `xtask/src/browser_bench.rs`

Parse `load.json` (the existing `browser_bench_parse.rs` style) into `site/status/` report rows. Each row has the median first picture at 40 ms latency, before and after, across all demos, plus the five demos in the table above. The history plan (`perf--speed-and-realism-by-release-on-the-status-page-per-demo-load-interaction-p95-and-flip-sparklines-from-v0-3-0-on`) can then chart it over releases.

## Reused existing code

- `instantiate`, `instantiateResponse`, `checkBridge`, `BridgeVersionError`, `preferSimd`, `wasmUrlFor` in `site/js/engines/bridge.js`. Streaming instantiate and SIMD/scalar fallback already exist; this plan feeds them earlier.
- `defaultLoadExports` in `site/js/engines/sim-worker.js`, which already accepts a `WebAssembly.Module` through `instantiate`.
- `SimWorkerClient.init` in `site/js/engines/worker-client.js`, and the `preload` op in `site/demos/flagship-room/room-worker-client.js`.
- `PROGRAMS` and `fetchText` in `site/js/webgl2-executor.js`. `compileEagerPrograms` and `KHR_parallel_shader_compile` in `site/js/webgl2-programs.js` are unchanged.
- `pickExecutor` in `site/js/renderer-select.js` (its `?renderer=` override parsing is mirrored, not changed).
- `startExecutorPrewarm` / `prewarmPipelines` in `site/js/wgpu-pipeline-prewarm.js`. WebGPU pipeline prewarm came from completed plan `perf--flagship-room-picture-in-seconds-show-the-first-frame-then-settle-gi-in-the-background-and-compile-shader` and is untouched.
- `setLoadStage` in `site/demos/flagship-room/controls.js`, and `markPerformance` with `flagship:first-picture` in `site/demos/flagship-room/quality.js`. The bench reads these marks.
- `bridge_headers::write_all` / `check_all` is the generate-and-check pattern. `repo_rules::json` writes the manifest.
- `scripts/browser-bench/walk.js` `readLoadMarks` and `scripts/browser-bench/server.js`.
- `boot` in `site/js/boot.js`, the shared entry for 59 demos.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `demo_preload_blocks_are_fresh` | 0 | 0 | required | stale demo `index.html` preload blocks; `cargo test -p repo-rules` |
| `preload_graph_follows_static_imports_only` | 3 | 0 | required | links for a 3-module chain plus one dynamic `import()` |
| `instantiate_uses_early_module_without_refetching` | 0 | 0 | required | extra `fetch` calls when an early module exists |
| `early_start_plan_skips_glsl_when_webgpu_is_chosen` | 0 | 0 | required | shader fetches planned when WebGPU is chosen |
| `early_start_still_frame_matches` | 0 | 0 | required | differing pixels between `?early=0` and default `?still=1` frames (glaciers, dunes) |
| `cold_load_unused_preload_warnings` | 0 | 0 | target | "preloaded but not used" warnings across all 78 demos |
| `cold_load_bytes_growth` | ≤ 0 | 1% | target | per-demo bytes transferred, early versus `?early=0` |
| `cold_load_wasm_start_after_html_ms` | ≤ 60 | — | target | glaciers at 40 ms RTT; 328 ms on 2026-12-21 (379 − 51) |
| `cold_load_first_picture_glaciers_ms` | ≤ 750 | — | target | 40 ms RTT, 2.5 MB/s, cache off; 1,109 ms on 2026-12-21 |
| `cold_load_first_picture_dunes_ms` | ≤ 700 | — | target | 994 ms on 2026-12-21 |
| `cold_load_first_picture_walk_ms` | ≤ 900 | — | target | 1,325 ms on 2026-12-21 (graph end 784 ms) |
| `cold_load_first_picture_flagship_ms` | ≤ 1500 | — | advisory | 1,926 ms on 2026-12-21; in-worker compile overlap |
| `cold_load_first_picture_landscape_ms` | ≤ 3000 | — | advisory | 3,358 ms; mostly build compute after 840 ms wasm end |
| `cold_load_first_picture_median_reduction` | ≥ 25 | — | advisory | % median reduction across demos with a ready signal, early versus `?early=0` |
| `zero_latency_ready_regression` | ≤ 5 | — | target | % change of localhost ready time (median 381 ms baseline) |

## Scenarios to Demonstrate

- **Glaciers cold load, side by side.** The same 40 ms connection with `?early=0` and with the default. The network waterfall shows the JS modules, the `.wasm` and the 36 shaders all requested within about one round trip of the HTML. The first picture appears about 350 ms sooner, with identical pixels.
- **Flagship room cold load.** The load-stage readout (`setLoadStage`) moves from "downloading" to "building" sooner. The worker receives an already-compiled engine, with no second `.wasm` request in the worker.
- **WebGPU demo (flagship) versus WebGL2 demo (dunes).** The network panel shows GLSL shader fetches only for dunes, and the WebGPU executor graph modulepreloaded only where `navigator.gpu` exists.
- **Status page "time to first picture" row.** Before/after medians at 40 ms latency, plus the five named demos.

## Left open by the last build (2026-12-22, 70bd4a40)

The independent review still found 1 of 18 required item(s) short after the rework rounds, so this plan was returned to the queue instead of completed. The work so far is in `70bd4a40`; build the items below on top of it.

- **3. Generate each demo's preload block from its real import graph** — reviewer: partly (evidence: repo-rules/src/lib.rs:38) — lib.rs declares demo_preloads modules, but demo_preloads.rs and its tests are not in this part; agent: open

Tests the last build left that prove nothing — delete or rewrite each before counting it:

- `.codeyam/plans/completed/perf--parallel-startup-every-demo-starts-its-engine-modules-and-shaders-the-moment-the-page-arrives-so-first-pictures.md:255` — [target] the plan pins `cold_load_unused_preload_warnings` to 0 exactly, and no test by that name was found
- `.codeyam/plans/completed/perf--parallel-startup-every-demo-starts-its-engine-modules-and-shaders-the-moment-the-page-arrives-so-first-pictures.md:256` — [target] the plan pins `cold_load_bytes_growth` to ≤ 0 1%, and no test by that name was found
- `.codeyam/plans/completed/perf--parallel-startup-every-demo-starts-its-engine-modules-and-shaders-the-moment-the-page-arrives-so-first-pictures.md:258` — [target] the plan pins `cold_load_first_picture_glaciers_ms` to ≤ 750, and no test by that name was found
- `.codeyam/plans/completed/perf--parallel-startup-every-demo-starts-its-engine-modules-and-shaders-the-moment-the-page-arrives-so-first-pictures.md:259` — [target] the plan pins `cold_load_first_picture_dunes_ms` to ≤ 700, and no test by that name was found
- `.codeyam/plans/completed/perf--parallel-startup-every-demo-starts-its-engine-modules-and-shaders-the-moment-the-page-arrives-so-first-pictures.md:260` — [target] the plan pins `cold_load_first_picture_walk_ms` to ≤ 900, and no test by that name was found
- `.codeyam/plans/completed/perf--parallel-startup-every-demo-starts-its-engine-modules-and-shaders-the-moment-the-page-arrives-so-first-pictures.md:264` — [target] the plan pins `zero_latency_ready_regression` to ≤ 5, and no test by that name was found

Returned incomplete 1 time(s) in a row.
