---
title: "audit -- Eliminate main-thread block in analogies demo failing preview-liveness"
mode: ui
createdAt: "2026-12-19T04:19:41Z"
prefix: "audit"
source: codeyam-audit
---

## Problem

`codeyam-editor editor preview-liveness` failed (exit 2, release blocker) on `/demos/analogies/#m=1&c=5&k=100&f0=1&omega=10`:

- Main thread blocked for `>= 3001 ms` (threshold `3000 ms`) within 10 s after load under headless Chromium with WebGPU/WebGL enabled (SwiftShader).
- Console warnings during the stall: `[warning] ... GL Driver Message (OpenGL, Performance, GL_CLOSE_PATH_NV, High): GPU stall due to ReadPixels`.

Inspection of `site/demos/analogies/analogies.js` shows three likely contributors:
1. Lines 110-113 construct three separate `WebGL2Executor` instances (`physGl`, `circGl`, `plotGl`) without `{ lazyPrograms: true }`, eagerly compiling and linking 3 x 30 = 90 GLSL shader programs on startup.
2. Lines 191-205 run `stepsPerFrame = 166` substeps per `requestAnimationFrame` callback (and invoke `circuit.step(dt)` twice per substep at lines 193 and 198), followed by three full WebGL2 `execute(...)` draws synchronously in one tick without frame pacing.
3. Because `preview-liveness` stops on its first unresponsive page, later demos in the corpus have not yet been audited past `/demos/analogies/`.

## Approach

1. Enable `{ lazyPrograms: true }` on the three `WebGL2Executor` instances in `site/demos/analogies/analogies.js` (or consolidate/pace draws so software WebGL2 never stalls a single `rAF` past 3000 ms), and audit the duplicate `circuit.step(dt)` call at line 198 so physics and circuit clocks stay synchronized.
2. Re-run `codeyam-editor editor preview-liveness` across the full sampled corpus and fix any additional demos that exceed the 3000 ms main-thread block threshold.
3. Re-capture affected `analogies-*` scenarios and verify `site/demos/analogies/analogies.test.js` and `node` / `node-wasm` pass.

## Acceptance

- `codeyam-editor editor preview-liveness` exits 0 across the entire sampled site corpus.
- All `analogies-*` scenarios render cleanly with no visual regressions and all `site/demos/analogies/*.test.js` tests pass.