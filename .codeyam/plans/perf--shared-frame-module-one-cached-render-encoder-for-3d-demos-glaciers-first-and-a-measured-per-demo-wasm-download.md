---
title: "perf -- Shared frame module: one cached render encoder for 3D demos, glaciers first, and a measured per-demo WASM download tour"
mode: ui
createdAt: "2026-12-21T21:13:07Z"
prefix: "perf"
order: 28
source: manual
---

## Summary

Every 3D demo now downloads its own copy of the same renderer. Visit the glacier demo, then the lava demo, then the dunes demo, and the browser downloads the renderer's frame encoder three times. Each copy is compiled into a differently named `.wasm` file, so the browser cache never recognises that it already has it.

This plan starts sharing that code. It adds one small shared **frame module** that turns a scene into draw commands for every 3D demo that uses it, so the browser caches it once. Each demo keeps a much smaller module that only simulates and describes its scene.

The first demo moved over is **Glaciers**. The user sees the same glacier, pixel for pixel, at the same frame rate. In the network panel they see two files instead of one: `simbiguity_glaciers_wasm` and `simbiguity_frame_wasm`. The glacier file shrinks from about 67 KB to about 45 KB gzipped. The home page quietly fetches the frame module ahead of time, so the first 3D demo opened from the gallery finds it already cached. Each later 3D demo that moves over then saves about 25–50 KB on every visit after the first.

A new "WASM tour" table on the status page shows, for each demo, how many WASM bytes a first visit downloads and how many bytes a visitor touring ten 3D demos downloads in total. That number is what the follow-up plans move down.

## Key Decisions

**Measured on 2026-12-21, from `site/pkg` and the real-GPU survey (`survey.jsonl`, field `big`):**
- `site/pkg` holds 104 files (52 bridges × scalar + SIMD), 21 MB on disk: 11,053,891 B scalar and 11,065,441 B SIMD. A browser fetches only one variant.
- The 52 SIMD files are 4,291,710 B gzip-9 in total.
- xz-compressing each file on its own gives 3,467,492 B. xz-compressing all 52 concatenated gives 1,901,552 B. So about **45% of the shipped bytes repeat across bridges**.
- Only 73,437 B of function bodies are byte-identical across two or more files. The repeated code is the same Rust compiled into each module with different function indices and inlining. Stripped binaries cannot be deduplicated after the build, so sharing has to happen at the module level, before compilation.
- 37 of the 52 bridges link `simbiguity-render`, with 13 distinct feature sets. Per `docs/wasm-size-report.md`, the renderer's code is 65–155 KB raw in each bridge: aeolian 65,444; wind 66,266; fluids 117,217; snow 118,181; terrain 119,679; walk 129,164; house 155,002. `core`, `alloc` and `dlmalloc` add another 40–90 KB per bridge.
- Per-demo transfer from the survey:
  - glaciers wasm: 79,755 B, ready in 359 ms.
  - lava: 91,872 B. dunes: 90,392 B. winter: 114,018 B.
  - `simbiguity_render_wasm`: 439,299 B, already shared by URL across 13 demos.
  - `simbiguity_physics_wasm`: 366,998 B, shared across 7 demos.

**Mechanisms considered:**
- **Wasm dynamic linking (PIC side modules over an imported memory and table): rejected for now.**
  - Stable Rust's `wasm32-unknown-unknown` does not emit relocatable shared modules. It would need nightly `-Zbuild-std`, `wasm-ld --experimental-pic`, and a hand-written JS relocation linker for `GOT.mem`/`GOT.func`.
  - Each side module would still carry its own `dlmalloc`, and generics would still monomorphise on the caller's side.
  - Fat LTO would be lost across the seam. That LTO is what keeps the `opt-level = 3` SIMD floors checked by `scripts/build-site.sh --check-lto`.
- **One combined wasm per family: rejected as the main route.**
  - It makes the first visit worse. Ten outdoor bridges merged into one module would cost several hundred KB gzipped for the first demo, against about 80 KB today.
  - `ARCHITECTURE.md` also says *"Nothing depends on a bridge"*, so bridges cannot be linked into each other.
- **Chosen: split at a data boundary.**
  - Engine bridges keep building their `simbiguity_render::Scene`. Instead of calling `encode_frame`, they serialise the scene into a compact **scene wire** byte stream.
  - A new shared bridge, `simbiguity-frame-wasm`, mirrors the scene from those bytes and runs the unchanged `encode_frame`. It returns the same draw-command buffer the JS executors already replay.
  - JS only copies bytes between the two memories, so no logic moves into JS.
  - No bridge depends on another bridge. They are paired at runtime.
  - LTO drops the frame encoder and its passes from any engine bridge that no longer calls it.
- **Wire format rules:**
  - Little-endian, with floats sent as `to_bits()`, so a decoded scene is bit-identical to the original.
  - Meshes and textures are sent only when their content changes. Change detection reuses `hash_f32_slice` from `crates/simbiguity-render/src/frame/mesh_bounds.rs`, which `encode` already runs on every frame.
  - The camera is sent as its parameters (orbit or first-person), so the host computes the view-projection matrix for the real viewport aspect with the same code.
  - Any `Scene` layer the format does not yet carry (ocean, grass, clipmap terrain, instance sets, atmosphere, clouds) makes the writer return `WireError::Unsupported`. It is never dropped silently.
- **Realism guard:** the frame module must emit **byte-identical command buffers** to the direct `encode_frame` path. Identical commands mean identical pixels on every backend. This is a required test, not a tolerance.
- **Speed guard:**
  - The extra per-frame work (write the wire, copy it, apply it) is measured with `measure_interleaved_ratio` against the direct encode, with a target of ≤ 1.10×.
  - A frame in which only the camera moved must send ≤ 2 KB.
- **Feature tiers, not one fat host.**
  - Render features change which passes are compiled in. The milestone ships the `std`-only tier. It matches glaciers and 12 other 3D bridges that link the renderer with `features = ["std"]` (aeolian, aurora, avalanche, films, groundwater, ice, lava, orbits, quakes, rivers, wildfire, wind).
  - `probes`, `outdoor` and `clouds` tiers come later. There will be at most three hosts.
  - A union-feature host is not the default. Its renderer share alone would be about 236 KB raw, the size measured in `simbiguity_render_wasm`, which makes it too heavy for a cold first visit.
- **First-visit trade-off, stated plainly.**
  - Until a second bridge moves over, a cold visit to glaciers downloads the bridge and the frame module, about 95–100 KB gzipped instead of 67 KB. The acceptance value for this is advisory.
  - A low-priority home-page prefetch of the frame module (`site/js/home/home.js`) hides most of that cost for visitors who arrive from the gallery.
  - The payoff grows with each bridge converted. For the 13 `std`-tier 3D bridges, about 25–30 KB gzipped of renderer code per bridge comes off every visit after the first.
- **Follow-ups (not in this plan):**
  1. Convert the other 12 `std`-tier 3D bridges.
  2. Add `probes` and `outdoor` host tiers (snow, moisture, house, walk, terrain, flocks, waves, surf, evolution, plants, locomotion).
  3. Pair modules inside `site/js/engines/sim-worker.js` for worker-driven demos.
  4. circuit-lab and analogies download both `simbiguity_circuits_wasm` (63 KB) and `simbiguity_circuits_view_wasm` (173 KB), although the view already contains the solver. Fixing that needs an architecture decision, because bridges cannot depend on bridges.

## Implementation

### 1. Measure the WASM a visitor actually downloads

**New file**: `scripts/wasm-size/tour.js`
**File**: `scripts/wasm-size.js`

Add a `--tour` mode, zero-dependency and using `node:zlib` only:
- For each demo in `site/demos/manifest.json`, find the `pkg/simbiguity_*_wasm.wasm` URLs its scripts load, using the same static `new URL("…/pkg/…wasm", import.meta.url)` pattern found in `site/demos/glaciers/demo.js`.
- Gzip the SIMD variant from `site/pkg`.
- Report each demo's cold first-visit bytes. Also report the cumulative bytes for a fixed ten-demo 3D tour (glaciers, lava, dunes, winter, frozen-lake, wind, avalanche, aurora, orbits, films), counting each file once because it is cached by URL.
- With `--unstripped-simd`, also report each bridge's `simbiguity_render` code bytes, using `analyzeWasmFile` from `scripts/wasm-size/analyze.js`. That is the most each bridge can hand to the frame module.
- Write `site/status/wasm-tour.json` and show it as a table on the status page.

### 2. Scene wire format in the renderer

**New file**: `crates/simbiguity-render/src/wire.rs`
**File**: `crates/simbiguity-render/src/lib.rs`
**File**: `crates/simbiguity-render/src/frame.rs`

Add `SceneWriter` for the engine side:
- `write(&Scene, &WireCamera, &mut Vec<u8>) -> Result<usize, WireError>`.
- Tracks per-mesh and per-texture content hashes and resends only what changed.

Add `SceneMirror` for the host side:
- `apply(&[u8]) -> Result<(), WireError>`.
- Keeps a persistent `Scene` and replaces only changed meshes, so the pointer-keyed bounds cache in `frame/mesh_bounds.rs` behaves as it does today.
- Exposes the camera to `encode_frame`.

Both are `no_std` + `alloc`, with no dependencies. `WireError` joins the crate's error enum. Doc comments explain the format as a teaching example of how a scene is serialised for another process.

### 3. Shared frame module bridge

**New file**: `crates/simbiguity-frame-wasm/Cargo.toml`
**New file**: `crates/simbiguity-frame-wasm/src/lib.rs`
**New file**: `crates/simbiguity-frame-wasm/determinism.toml`
**File**: `ARCHITECTURE.md`
**File**: `site/pkg-baseline.txt`

The crate depends on `simbiguity-render` with `default-features = false, features = ["std"]` (the `std` tier) and on `simbiguity-core`.

It exports:
- `frame_abi_version`, `frame_new`, `frame_free`;
- `frame_input_ptr(handle, len)`, which reserves an input buffer;
- `frame_apply(handle, len)`, `frame_encode(handle, w, h)`, `frame_commands_ptr`;
- `frame_last_error_ptr`, `frame_last_error_len`;
- `frame_det_probe` and `frame_det_replay`, as a stateless contract that applies a built-in wire sample and fingerprints the commands.

Also:
- Add the crate to the bridges row of `ARCHITECTURE.md`.
- Add `site/pkg-budget/simbiguity_frame_wasm.txt` with a `# reason:` line.
- Add a baseline `approve` entry, since this is a new bridge.
- Regenerate `site/js/engines/frame.exports.js` and the C header with `cargo run -p xtask -- exports` and `cargo run -p xtask -- headers`.

`scripts/build-site.sh` picks the crate up through its existing `crates/*-wasm` glob.

### 4. Glaciers bridge describes its scene instead of encoding it

**File**: `crates/simbiguity-glaciers-wasm/src/scene.rs`
**File**: `crates/simbiguity-glaciers-wasm/src/lib.rs`
**File**: `site/pkg-budget/simbiguity_glaciers_wasm.txt`

- `GlacierView::encode` becomes `write_wire`, which uses `SceneWriter`. The `FrameBuf` and `CommandBuffer` fields go away.
- New exports `glaciers_scene_wire(handle) -> i32` (byte length) and `glaciers_wire_ptr(handle)` replace `glaciers_encode` and `glaciers_commands_ptr`.
- Mesh and texture export functions stay, so the executor's first uploads are unchanged.
- Native tests keep proving the picture. In `#[cfg(test)]` they run `SceneMirror::apply` followed by `encode_frame` and compare against a direct `encode_frame` on the same `GlacierView` scene, for all three presets (`grow`, `retreat`, `carve`) over 12 frames, including frames where `advance` changed the ice mesh.
- Lower both glaciers budgets to the measured size plus the standard headroom, with a `# reason:` line.

### 5. JS pairs the two modules (copy only)

**New file**: `site/js/engines/frame.js`
**File**: `site/js/glaciers-bridge.js`
**File**: `site/demos/glaciers/demo.js`
**File**: `site/js/home/home.js`

- `frame.js` exports `loadFrameHost(url)` through `loadBridge` from `site/js/engines/bridge.js`, which handles SIMD selection and ABI checks. It returns `{ create(), apply(handle, bytes), encode(handle, w, h) }`.
- `GlacierScene.frame(width, height)` in `site/js/glaciers-bridge.js` reads the wire bytes from glaciers memory, copies them into frame-module memory, and returns the command words. It does nothing else.
- `site/demos/glaciers/demo.js` loads both modules with `Promise.all`.
- `site/js/home/home.js` prefetches `simbiguity_frame_wasm` (`.simd.wasm` when `preferSimd()`) with `fetch(…, { priority: "low" })` once the page is idle.

### 6. Real-WASM pairing test and speed guard

**New file**: `site/integration/frame-wasm.test.js`
**File**: `site/integration/glaciers-wasm.test.js`
**New file**: `crates/simbiguity-glaciers-wasm/timing-inventory.toml`

- The node-wasm test loads the real `simbiguity_glaciers_wasm.wasm` and `simbiguity_frame_wasm.wasm`. It runs the `grow` preset for 6 frames and checks that the command-buffer fingerprint equals the native golden value recorded by the step-4 test.
- The existing glaciers integration test switches to `frame()` through the pair.
- The overhead ratio test, `glaciers_wire_frame_overhead_ratio`, lives next to `GlacierView`. It uses `measure_interleaved_ratio` and `check_ratio_budget` and is listed in the new timing inventory.

## Reused existing code

- `simbiguity_render::encode_frame` and `FrameBuf` (`crates/simbiguity-render/src/frame.rs`), unchanged. The frame module runs exactly the encoder the bridges ran.
- `hash_f32_slice` and the mesh-bounds cache (`crates/simbiguity-render/src/frame/mesh_bounds.rs`) for change detection.
- `loadBridge`, `instantiate`, `preferSimd` and `checkBridge` in `site/js/engines/bridge.js`, for loading, SIMD fallback and ABI checks.
- `analyzeWasmFile` (`scripts/wasm-size/analyze.js`) and the per-crate attribution from the completed `investigate-smaller-wasm-where-the-bytes-go-what-limits-make-sense-and-what-to-cut` plan (`docs/wasm-size-report.md`).
- The budget files and ratchet from the completed `enforce-wasm-size-budgets-for-every-bridge` and `ratchet-wasm-size-budgets` plans (`site/pkg-budget/`, `site/pkg-baseline.txt`, `scripts/check-budgets.sh`).
- The determinism contract (`determinism.toml`, `*_det_probe` and `*_det_replay`) from the completed `one-determinism-contract-for-every-bridge-shared-fingerprint-per-bridge-golden-snapshot-replay-and-a-single-node-native` plan.
- `simbiguity_core::timing::measure_interleaved_ratio` and `check_ratio_budget`.
- The export and header generators: `cargo run -p xtask -- exports` and `cargo run -p xtask -- headers`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `wire_round_trip_encodes_identical_commands` | 0 | exact | required | words differing between direct `encode_frame` and the wire → mirror → `encode_frame` path; 3 glaciers presets × 12 frames incl. mesh-changing frames |
| `wire_resends_only_changed_meshes` | 0 | exact | required | mesh/texture payload bytes in a wire frame where only the camera moved |
| `wire_refuses_unsupported_layer` | 1 | exact | required | a scene with an ocean layer returns `WireError::Unsupported`, never a silently dropped layer |
| `frame_det_probe_matches_contract` | 0 | exact | required | mismatching fingerprints in `crates/simbiguity-frame-wasm/determinism.toml` |
| `glaciers_wasm_pair_matches_native_fingerprint` | 0 | exact | required | real `.wasm` pair vs native golden command-buffer fingerprint |
| `wasm_tour_counts_shared_files_once` | 0 | exact | required | synthetic manifest where two demos share a file; double-counted bytes |
| `glaciers_wire_frame_overhead_ratio` | ≤ 1.10 | — | target | median interleaved ratio of (write + apply + encode) to direct encode |
| `glaciers_camera_only_wire_bytes` | ≤ 2048 | — | target | bytes per frame when only the orbit camera moved |
| `glaciers_bridge_simd_gz_bytes` | ≤ 45000 | — | target | gzip-9 of `simbiguity_glaciers_wasm.simd.wasm`; 66,812 B on 2026-12-21 |
| `frame_host_simd_gz_bytes` | ≤ 60000 | — | target | gzip-9 of `simbiguity_frame_wasm.simd.wasm` (`std` tier) |
| `glaciers_first_visit_wasm_gz_bytes` | ≤ 100000 | — | advisory | cold cache, bridge + frame module; 66,812 B today; falls below today once the second bridge converts |
| `glaciers_ready_ms` | ≤ 450 | — | advisory | real-GPU survey; 359 ms on 2026-12-21 |

## Scenarios to Demonstrate

- The Glaciers demo (`grow`, `retreat`, `carve`) looks identical to before, and the network panel lists `simbiguity_glaciers_wasm.simd.wasm` (smaller) plus `simbiguity_frame_wasm.simd.wasm`.
- After opening the home page, opening Glaciers serves `simbiguity_frame_wasm` from the browser cache.
- The status page's new "WASM tour" table shows each demo's cold download, the ten-demo 3D tour total, and each bridge's renderer bytes that could move to the frame module.