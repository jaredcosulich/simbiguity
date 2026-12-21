---
title: "perf -- Flagship room never goes black: defer GI texture destruction past submit, allocate GI targets once, and redraw after a rejected frame"
mode: ui
createdAt: "2026-12-21T20:06:47Z"
prefix: "perf"
order: 1
source: manual
---

## Summary

The Flagship Period Room goes black, and stays black, after you walk and then stop. Reproduced on 2026-12-21 at v0.5.0 (WebGPU on Apple Metal, headless Chrome, 1440×900 at DPR 2). Walk with `W`, then move the mouse: within one frame the canvas turns fully black and stays black while the camera is still. Chrome logs `Destroyed texture [Texture "dn-upsample-diff"] used in a submit` four times.

The quality governor changes the GI scale and render scale as you start and stop moving. Each change makes `ensureGiTargets` call `destroyGiTargets` and allocate new GI targets. That happens inside `exec.giEngine.dispatch`, which runs partway through recording the frame's command encoder. Commands already recorded earlier in the same encoder still reference the old `dn-upsample-diff` texture, so WebGPU rejects the entire submit and nothing reaches the screen. When the camera is still the demo stops redrawing (`loop.js` idles once exposure settles), so the black frame is never replaced until you move again.

Expected: changing quality never drops a frame, and a rejected frame is always followed by a good one.

## Key Decisions

- **Never destroy a GPU resource that the encoder being recorded may still use.** Queue destroyed GI textures and buffers in a `pendingDestroy` list. Free them only after the frame's `queue.submit`, and only once `onSubmittedWorkDone` resolves. This is the general rule, not just a fix for `dn-upsample-diff`.
- **Prefer not reallocating at all.** Allocate the GI targets once, at the maximum GI scale for the current canvas size, and run lower GI scales in a sub-rectangle through the existing uniforms. A rung change then moves a number instead of reallocating about 15 textures. That also removes the history reset (`resetGiHistory`) that makes lighting pop on every rung change. Reallocation remains only for a canvas resize.
- **Recover from any rejected frame.** Listen for `uncapturederror` on the device. When one arrives, mark the frame dirty so the loop draws again, even while idle, and count it in a readout so tests can assert it stays at 0.
- **Treat realism as a guard.** The converged still image must match today's (the realism FLIP stays within the board tolerance).

## Implementation

### 1. Deferred destruction

**File**: `site/js/wgpu-restir-gi-state.js`

`destroyGiTargets` pushes onto `state.pendingDestroy` instead of calling `destroy()`. A new `flushPendingDestroy(state)` frees them after submit.

### 2. Allocate once, use a sub-rect

**File**: `site/js/wgpu-restir-gi-state.js`

`ensureGiTargets` allocates at the max scale and records the active `giW`/`giH` separately. The passes in `site/js/wgpu-restir-gi-passes.js` and the shaders `restir_gi.wgsl`, `denoise.wgsl` and `denoise_upsample.wgsl` read the active size from uniforms.

### 3. Flush after submit

**File**: `site/js/wgpu-restir-gi-dispatch.js`

After the executor's submit, call the flush once `onSubmittedWorkDone` has resolved.

### 4. Redraw after a rejected frame

**File**: `site/demos/flagship-room/loop.js`

A device `uncapturederror` sets the redraw flag and increments a `gpuErrors` readout.

## Reused existing code

- `ensureGiTargets`, `destroyGiTargets` and `resetGiHistory` in `site/js/wgpu-restir-gi-state.js`
- `invalidateGroup1BindGroupCache` in `site/js/wgpu-bindgroups.js`
- The `uncapturederror` capture pattern in `site/js/wgpu-gi-verify-page.js`

## Reproduction Test

A GI scale change during a frame destroys a texture that the same frame already referenced.

**Target**: `site/js/wgpu-restir-gi.test.js`, run with `codeyam-editor editor refresh-tests --test gi_scale_change_defers_destroy_past_submit`.

```js
// A quality-rung change happens while a frame is being recorded; no texture
// that frame already bound may be destroyed before the frame is submitted.
it("gi_scale_change_defers_destroy_past_submit", () => {
  const { state, destroyed } = makeGiStateWithFakeDevice(1680, 1050, 0.5);
  const usedThisFrame = state.denoisedDiffuseTexture;
  ensureGiTargets(state, 1680, 1050, 1.0); // governor climbs back to full GI
  assert.equal(destroyed.includes(usedThisFrame), false);
});
```

Status: PROPOSED — confirm red at execution. Expected failure: today `destroyGiTargets` calls `destroy()` on `dn-upsample-diff` right away, so `destroyed` contains it. The fake-device helper is to be written next to the existing GI test helpers. Confirm empirically that a 0.5 → 1.0 change reproduces it.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `gi_scale_change_defers_destroy_past_submit` | 0 | 0 | required | destroyed-before-submit count |
| `flagship_walk_gpu_validation_errors` | 0 | 0 | target | `uncapturederror` count over the scripted walk, stop and look |
| `flagship_walk_black_frames` | 0 | 0 | target | canvas frames with mean luminance under 5 % during walk, stop and look |

## Scenarios to Demonstrate

- Walk, stop, look around: the image never goes black, and lighting does not pop.
- Rapid walk/stop toggling for 20 s: no `uncapturederror`, and GPU memory is stable.
- Resizing the window while walking: targets reallocate once, with no black frame.