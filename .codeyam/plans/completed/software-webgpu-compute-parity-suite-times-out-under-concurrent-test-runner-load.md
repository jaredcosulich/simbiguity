---
title: "Software WebGPU compute parity suite times out under concurrent test runner load"
mode: backend
createdAt: "2026-12-30T02:16:59Z"
source: proposed-plan
---

## Root cause
The GPU compute simulation parity suite launches headless Chromium Dawn on SwiftShader with `includeBench1024: true` and a 480 s `page.evaluate` timeout without acquiring an exclusive Chromium lock, so concurrent Dawn/Playwright suites and cargo builds starve SwiftShader CPU threads until the 480 s deadline expires.

## Evidence
- fnd-f4350cb1ef05 and fnd-90aa97b805c1: `site/integration/gpu-sim-parity.test.js:125` calls `runGpuSimParityInBrowser` directly (without `withChromiumLock("exclusive", ...)`), and `scripts/gpu-sim-parity/runner.js:50` defaults `timeoutMs = 480_000`; both sessions timed out at 480000ms under parallel runners and passed cleanly (~256-371s) with `--max-concurrent-runners 1`.

## Smallest fix
Wrap the `runGpuSimParityInBrowser` invocation in `site/integration/gpu-sim-parity.test.js` with `withChromiumLock("exclusive", ...)` (matching `site/integration/webgpu-photo-parity.test.js`) and adjust the SwiftShader timeout budget in `scripts/gpu-sim-parity/runner.js`.

## Cost of leaving it
Every concurrent `node-browser` run risks an 8-minute timeout failure that blocks `pre-commit-sync` and forces a full sequential re-run.