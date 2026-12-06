---
title: "Browser API ready for outside programs: stable names, versions, JS modules and releases"
mode: ui
createdAt: "2026-12-06T15:11:00Z"
source: manual
dependsOn: ["give-each-engine-its-own-browser-bridge-move-circuit-exports-out-of-render-wasm"]
---

## Summary

Separate projects, including a browser-based game, will build worlds from simbiguity's engines in JavaScript. Today the browser interface is shaped by the demos rather than by an outside user. Bridge exports use mixed prefixes (`circuit_`, `phys_`, `c3d_`, `puzzle_`, `sb_`, `sandbox_`, `sim_`), there's no version to check compatibility against, memory and error conventions aren't written down, and there's no packaged download, only the demo site. This plan turns the bridges into a stable public browser API: consistent names, a version per bridge, one documented set of conventions, a small hand-written JavaScript module per engine, and a downloadable release. A web game can then load two or three engines and the renderer on one page without reading Rust.

## Key Decisions

- **One naming pattern: `<engine>_<noun>_<verb>`**, such as `physics_world_step` or `circuits_part_add`. The demos are updated to the new names. The circuits golden hashes prove behaviour didn't change.
- **A version export per bridge.** Each `.wasm` exports `<engine>_abi_version`, and the JavaScript wrapper refuses to start against a version it doesn't support, with a clear message instead of a crash.
- **One conventions document for all bridges**, covering handles, shared-memory buffers and who frees them, error codes and how to read their messages, units, and the fixed timestep. The existing `slot.rs` and `alloc.rs` patterns in the circuits bridge become the standard.
- **A thin hand-written ES module per engine.** It turns raw exports into a small object API (`world.step(dt)`), with no simulation logic and no npm dependencies, in line with the project rules. A test checks that every export appears in its wrapper and in the docs, and that nothing in the wrapper is missing from the bridge, so Rust and JavaScript stay in step.
- **Released as files, not an npm package.** A tagged GitHub release attaches each `.wasm` and its ES module, so a game can copy them in or load them from a URL.
- **Depends on the bridge-separation plan**, which gives each engine its own bridge first.

## Implementation

### 1. Rename exports and add versions

**File**: `crates/simbiguity-circuits-wasm/src/lib.rs`

**File**: `crates/simbiguity-physics-wasm/src/lib.rs`

**File**: `crates/simbiguity-render-wasm/src/lib.rs`

Apply the naming pattern, add `<engine>_abi_version`, and keep the native unit tests passing.

### 2. Conventions document

**New file**: `site/docs/browser-api.md`

Handles, buffers, freeing, errors, units, timestep and versioning, with a short worked example.

### 3. Engine modules

**New file**: `site/js/engines/physics.js`

One module per bridge (circuits, physics, render, plus each future engine's bridge), each with a node test. Move the demos onto these modules and retire the ad-hoc helpers in `site/js/simbiguity.js` that they replace.

### 4. Keeping Rust and JS in step

**New file**: `xtask/src/bridge_api_tests.rs`

List each bridge's `extern "C"` exports from source and check that they match its JS module and its docs.

### 5. Release and example

**File**: `.github/workflows/pages.yml`

On a version tag, attach every `.wasm` and ES module to a GitHub release. Add a standalone example page that loads physics, the renderer and the material catalog's values together, as an outside game would.

## Reused existing code

- The handle and memory patterns in `crates/simbiguity-circuits-wasm/src/slot.rs` and `crates/simbiguity-circuits-wasm/src/alloc.rs`
- `site/js/simbiguity-render.js` and `site/js/webgl2-executor.js`, the renderer's existing JS side
- Golden hashes in `crates/simbiguity-circuits-wasm/src/golden.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `every_export_follows_the_naming_pattern` | 0 exceptions | exact | required | |
| `every_bridge_reports_its_abi_version` | 0 missing | exact | required | |
| `bridge_exports_match_js_and_docs` | 0 differences | exact | required | |
| `circuits_golden_hashes_unchanged` | 0 differing | exact | required | renames change no behaviour |

## Tests

- `wrapper_refuses_an_unsupported_version`: loading a bridge with a different ABI version fails with a clear message.

## Scenarios to Demonstrate

- A standalone page, outside the demo site, that loads the physics and render modules from a release and drops a box onto a floor
- The browser API document, with its worked example
- A version mismatch producing a readable error