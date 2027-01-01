---
title: "Finish: 5. Release and example"
mode: ui
createdAt: "2026-12-30T18:17:57Z"
source: proposed-plan
---

## Summary

The cycle that built plan `browser-api-ready-for-outside-programs-stable-names-versions-js-modules-and-releases` closed with this part unbuilt:

> ### 5. Release and example — the box-drop example loads physics and the renderer but does not show material-catalog values — no material values are exposed through a browser bridge yet

Re-read the completed plan and the current code before planning: the rest of that plan has shipped.

## Current State & Remaining Gap

An earlier backend-mode pass (`a11d5cf34`, `finish-release-and-example-from-browser-api-ready-for-outside-programs-stable-names-versions-j`) shipped `crates/simbiguity-materials-wasm`, `site/js/engines/materials.js`, `api/browser-abi/materials.txt`, and wired `site/examples/box-drop/index.html`, `main.js`, and `readouts.js` to load physics, render, and materials together; tag-triggered GitHub release packaging already lives in the existing release workflow and `scripts/package-release.sh`.

However, running `site/examples/box-drop/` in a browser immediately crashes on frame 1 with `CommandBufferError: texture 18 was never uploaded` (visible in the current `box-drop-running-from-release-files` screenshot). Because `drawFrame` in `site/examples/box-drop/draw-frame.js` only uploads mesh vertices and indices without mesh surface attributes (`meshSurface`) or procedural textures (`textureCount` / `texture`), `main()` catches the error, hides the canvas and all readouts (including the material-catalog cards), and renders the error panel instead. The worked example in `site/docs/browser-api.md` has the same omission.

## Choices Made for You

- **Add `hasTexture(id)` to `WebGL2Executor` (mirroring `hasMesh(id)`)**: gives outside callers and the worked example the same clean one-time upload idiom for procedural textures as for meshes.
- **Keep release workflow unchanged**: tag-triggered GitHub release packaging of every built `.wasm` (including `simbiguity_materials_wasm.wasm`) and ES module already works in the existing release workflow and `scripts/package-release.sh`.

## Reproduction Test

In `site/examples/box-drop/draw-frame.test.js`, add `draw_frame_uploads_textures_referenced_by_box_drop_wasm`: load the real `site/pkg/simbiguity_physics_wasm.wasm`, create a `box_drop` world, run `drawFrame(world, gpu, { width: 960, height: 540 })` with a recording GPU that decodes `words` via `decodeCommands` and asserts every `bindTextures` texture id was uploaded via `uploadTexture` prior to `execute`. Fails before the fix (`texture 18 was never uploaded`) and passes after.

## Implementation

### 1. Add `hasTexture(id)` to `WebGL2Executor`

**File**: `site/js/webgl2-executor-methods.js`

Add `hasTexture(id) { return this.textures.has(id); }` alongside `uploadTexture`, matching `hasMesh(id)`.

### 2. Upload mesh surfaces and procedural textures in box-drop `drawFrame`

**File**: `site/examples/box-drop/draw-frame.js`

Pass `world.meshSurface(i)` (when present) to `gpu.uploadMesh` and upload every procedural texture `0..world.textureCount` once via `gpu.uploadTexture` (guarded by `gpu.hasTexture(i)` or `gpu.textures?.has(i)`) before calling `gpu.execute(words)`.

### 3. Fix worked example in browser API docs

**File**: `site/docs/browser-api.md`

Update the worked `box_drop` example so it passes `world.meshSurface(i)` and uploads `world.texture(i)` once via `gpu.hasTexture(i)` / `gpu.uploadTexture(...)`, matching the live standalone example.

### 4. Tests & Scenarios

**File**: `site/examples/box-drop/draw-frame.test.js`
**File**: `site/js/webgl2-executor.test.js`

- Test that `drawFrame` forwards `meshSurface(i)` to `uploadMesh`, uploads each procedural texture once before `execute`, and handles worlds with no textures.
- Test that `WebGL2Executor.hasTexture(id)` reports `false` before `uploadTexture` and `true` afterward.
- Verify `/examples/box-drop/` live in the preview (3D box drop + `physics v1, render v1, materials v1` + `Oak` material card + `Oak on Concrete` contact-friction card) and update/recapture `box-drop-running-from-release-files`.
