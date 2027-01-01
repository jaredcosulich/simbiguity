---
title: "Follow up: The fluids and weather plans also add Program and Uniform ids; whichever lands second…"
mode: ui
createdAt: "2026-12-31T09:10:24Z"
source: proposed-plan
---

## Summary

The cycle that built plan `light-in-the-air-sunbeams-fog-and-dust-motes` closed with this follow-up open on a file it changed:

> The fluids and weather plans also add Program and Uniform ids; whichever lands second must renumber its ids and update decode.rs, command-decode.js and the executor pin tests.

Re-read the completed plan and the current code before planning: the rest of that plan has shipped.

## Audit Findings

All three plans (`light-in-the-air`, `fluids`, and `weather`) have already shipped with contiguous, collision-free `Program` (`0..=34`, 35 entries) and `Uniform` (`0..=129`, 130 entries) numbering across `commands.rs`, `decode.rs`, `command-decode.js`, `webgl2-executor.js`, and `wgpu-pipelines.js`. Auditing every table and pin test uncovered three concrete drift bugs to close:

1. **WebGL2 uniform cache slot-width drift (`site/js/gl-uniform-cache.js`)**: Slot `125` (`u_causticMap`, `mat4`) is present in `wgpu-uniforms.js::MAT4_SLOTS` but missing from `gl-uniform-cache.js::GL_MAT4_SLOTS`, causing slot `125` to allocate only 4 floats instead of 16 and clobber slots `126..128` (`u_wearBare`, `u_wearTint`, `u_spectralLo`) on write.
2. **Rust decoder test type mismatch (`crates/simbiguity-render/src/decode.rs`)**: `bind_height_map_and_parallax_uniform_round_trip` encodes `Uniform::Parallax` (slot `41`, `float u_parallax`) with `SetUniformVec4` instead of `SetUniformF32`, and `every_command()` / comments lag behind the 35-program / 130-uniform tables.
3. **Cross-executor pin test gaps and stale counts (`site/js/gl-uniform-cache.test.js`, `site/js/webgl2-executor.test.js`, `site/js/webgpu-executor.test.js`, `site/js/wgpu-pipelines.js`)**: No test pins WebGL2 uniform-cache slot widths against `wgpu-uniforms.js::SLOT_LAYOUT` across all 130 slots, and several executor comments/test labels still cite 30 programs (`0..29`).

## Implementation

### 1. Share uniform slot type sets and fix WebGL2 `u_causticMap` cache width
**Files**: `site/js/command-decode.js`, `site/js/gl-uniform-cache.js`, `site/js/wgpu-uniforms.js`

Export `MAT4_UNIFORM_SLOTS` (including `125`) and `F32_UNIFORM_SLOTS` from `site/js/command-decode.js` and consume them in both `site/js/gl-uniform-cache.js` and `site/js/wgpu-uniforms.js` so the two executors cannot drift on uniform widths.

### 2. Fix Rust decoder test and pin all 35 `Program` and 130 `Uniform` ids
**Files**: `crates/simbiguity-render/src/decode.rs`, `crates/simbiguity-render/src/commands.rs`

Use `SetUniformF32(Uniform::Parallax, 0.04)` in `bind_height_map_and_parallax_uniform_round_trip`, pin full contiguous coverage of all `Program` (`0..=34`) and `Uniform` (`0..=129`) ids and `Program::is_fullscreen()` in `decode.rs`, and update stale slot-count comments.

### 3. Add cross-executor slot-width and program-table pin tests
**Files**: `site/js/gl-uniform-cache.test.js`, `site/js/command-decode.test.js`, `site/js/webgl2-executor.test.js`, `site/js/webgpu-executor.test.js`, `site/js/wgpu-pipelines.js`

Pin that `createProgramUniformCache` widths match `SLOT_LAYOUT` for all 130 uniform slots and that writing `mat4` slot `125` (`u_causticMap`) preserves `126..128`; assert full `PASS_PROGRAMS` / `WGPU_PASS_PROGRAMS` and 35-program parity; update stale `30` / `0..29` comments.

## Choices made for you

- No user-facing design choices were left open by the plan. Sharing `MAT4_UNIFORM_SLOTS` / `F32_UNIFORM_SLOTS` in `command-decode.js` was chosen over manually duplicating slot `125` in `gl-uniform-cache.js` so future uniform additions stay in sync across WebGL2 and WebGPU.