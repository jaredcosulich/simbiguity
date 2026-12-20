---
title: "Replace hardcoded JS route lists in headless WebGPU test runners"
mode: backend
createdAt: "2026-12-18T22:21:37Z"
source: proposed-plan
---

## Root cause
The headless Chromium Dawn test harnesses serve browser ES modules from manually maintained filename allowlists instead of serving the `site/js/` directory directly. Whenever an existing module adds a new static or dynamic ES import, the allowlist falls out of sync and headless Dawn verification fails with a generic dynamic-import fetch error even though the live site works.

## Evidence
- `fnd-8c3badc4eb61`: `verifyAllWgslPipelinesInBrowser` omitted `gpu-timer.js` after `site/js/frame-pacer.js:15` imported it, breaking `test › compiles all 34 WGSL shaders and validates all 30 pipelines in Dawn` until `gpu-timer.js` was patched into the allowlist.
- `scripts/shader-parity/wgsl-runner.js:76-92`: hardcodes 10 `/js/*.js` files despite `startSiteServer` already serving `site/` directly at `scripts/shader-parity/wgsl-runner.js:33-61`.
- `scripts/gpu-sim-parity/runner.js:17-58`: repeats the same hardcoded `JS_MODULES` and `SHADER_FILES` route allowlist pattern for the five compute simulation modules.

## Smallest fix
Update `scripts/shader-parity/wgsl-runner.js` and `scripts/gpu-sim-parity/runner.js` to serve files under `site/js/` (including `site/js/shaders/wgsl/`) dynamically from disk using a shared static directory handler (such as `startSiteServer` in `scripts/shader-parity/wgsl-runner.js`) instead of hardcoded filename lists.

## Cost of leaving it
Any future refactor that splits or adds an ES module under `site/js/` silently breaks Dawn shader and compute-parity tests on unrelated branches until someone manually updates each runner's hardcoded route list.