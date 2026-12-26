---
title: "GPU budget tests skip on a software adapter instead of passing unchecked"
mode: backend
createdAt: "2026-12-26T22:40:46Z"
source: manual
---

## Summary

`indirect_frame_ms_p95` in `site/integration/indirect-performance.test.js` reports green on CI without checking its frame-time budget. CI renders on a software GPU (SwiftShader). The `<= 16.7 ms` assertion sits inside `if (!res.telemetry.isFallbackAdapter) { … }`, and there is no `t.skip(...)` on the other branch. So on every software adapter the test passes as if the budget held. The same shape appears six more times in `site/integration/webgpu-restir-gi.test.js`. The flagship scorecard had the same bug and was fixed in `flagship-scorecard-tests-skip-on-a-software-gpu-instead-of-passing-green` (completed 2026-12-23). That fix did not reach these two files, and nothing stops the pattern from coming back. This plan splits every hardware-only budget into its own test that calls `t.skip("requires hardware WebGPU adapter")` on a fallback adapter, and adds a static check that fails on the pattern anywhere under `site/`.

## Investigation

- **`site/integration/indirect-performance.test.js:246`**, inside `it("indirect_frame_ms_p95", …)` (line 223): the functional assertions run first (live rAF samples, positive p95, the quality readout, the ceiling tint, the chandelier fade, a non-black mid-fade frame). Then `if (!res.telemetry.isFallbackAdapter) { assert.ok(res.p95Ms <= 16.7, …) }`. On SwiftShader the test passes without the budget ever being checked. `runIndirectBrowserSuite` caches its browser run (`cachedIndirectBrowserRun`, line 61), so splitting the budget into a second `it()` costs no extra browser launch.
- **`site/integration/webgpu-restir-gi.test.js`** has the same guard in six tests:
  - `gi_gpu_ms_flagship_default` (line 250): GI ≤ 4.0 ms
  - `flagship_frame_ms_default_webgpu` (281): frame ≤ 50 ms
  - `flagship_ready_s_default_webgpu` (305): ready ≤ 5 s
  - `gi_frame_cost_webgpu` (325): GI ≤ 4.0 ms
  - `gi_gpu_ms_flagship_walking_rung` (377): ≤ 8.0 ms
  - `gi_gpu_ms_flagship_full_quality` (404): ≤ 25 ms
- **The established fix** is in `site/integration/flagship-scorecard.test.js`. `verifyHardwareFirstPictureBudget` and `verifyHardwareWalkFrameBudget` call `t.skip("requires hardware WebGPU adapter")` and return `false` on a software adapter. Unit tests at lines 985 and 1047 pin that helper behaviour.
- **The pending proposal** `flagship-scorecard-acceptance-tests-pass-green-on-swiftshader-without-running-hardware-budgets` (evidence fnd-de69ed582e57, fnd-0ea0bf4c51aa) names this exact site as its second sighting. Its theme is `fixed-pending-confirmation` for the flagship half only.

## Key Decisions

- **Split rather than skip the whole test.** Calling `t.skip` at the end of `indirect_frame_ms_p95` would hide the functional checks that do run on SwiftShader. Each test becomes two: the functional checks keep the original name, and a new `<name>_hardware_budget` test reads the cached result, skips on a fallback adapter, and asserts the budget otherwise. Test names in the registry stay stable for the functional half.
- **One shared helper.** Add `requireHardwareAdapter(t, isFallback)` in a small module under `site/integration/` (new). It calls `t.skip("requires hardware WebGPU adapter")` and returns `false`. Both files use it, and later tests will too. The flagship-scorecard helpers keep their own wrappers but call it.
- **Prevent recurrence with a static check.** A node test scans `site/**/*.test.js` for an `if (!<expr>isFallbackAdapter…)` block that contains `assert` with no `t.skip` in the same test. It is fast, needs no browser, and runs in the default node partition.

## Implementation

### 1. Shared skip helper

**New file**: `site/integration/hardware-adapter.js`

Exports `requireHardwareAdapter(t, isFallback)`.

### 2. Split the indirect budget

**File**: `site/integration/indirect-performance.test.js`

Remove the guarded block from `indirect_frame_ms_p95`. Add `it("indirect_frame_ms_p95_hardware_budget", …)`: it reads `runIndirectBrowserSuite()`, skips when unavailable or on a fallback adapter, then asserts `p95Ms <= 16.7`. Keep the `// Verifies …` description comment convention.

### 3. Split the six ReSTIR budgets

**File**: `site/integration/webgpu-restir-gi.test.js`

Apply the same split to the six tests above. Each budget moves into a `*_hardware_budget` test that uses the helper and the same cached batch/result.

### 4. Static guard

**New file**: `site/js/hardware-budget-guards.test.js`

Fails, naming file and line, for any guarded-assert-without-skip in `site/**/*.test.js`. Includes fixture strings for a positive and a negative case.

## Reused existing code

- `verifyHardwareFirstPictureBudget` and `verifyHardwareWalkFrameBudget` in `site/integration/flagship-scorecard.test.js` (the pattern being generalised)
- `runIndirectBrowserSuite` and its `cachedIndirectBrowserRun` cache in `site/integration/indirect-performance.test.js`

## Reproduction Test

Any test that guards a budget assertion behind `isFallbackAdapter` without skipping reports green on SwiftShader.

**Target**: `site/js/hardware-budget-guards.test.js` (new). Run with `codeyam-editor editor refresh-tests --test no_silent_hardware_budget_guards`.

```js
// A hardware-only budget hidden behind an isFallbackAdapter check, with no t.skip, reports green on CI's software GPU without checking anything; this scan keeps that false green out of every site test.
it("no_silent_hardware_budget_guards", () => {
  const offenders = findSilentHardwareGuards(listSiteTestFiles(repoRoot));
  assert.deepEqual(offenders, [], `guarded budgets without t.skip:\n${offenders.join("\n")}`);
});
```

Status: PROPOSED. Confirm it is red at execution. Expected failure: 7 offenders are listed, `site/integration/indirect-performance.test.js:246` plus six lines in `site/integration/webgpu-restir-gi.test.js`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `no_silent_hardware_budget_guards` | 0 | — | required | offenders after the fix, 7 before |

## Scenarios to Demonstrate

- On SwiftShader, `indirect_frame_ms_p95` passes its functional checks and `indirect_frame_ms_p95_hardware_budget` shows as skipped, not passed.
- On a hardware adapter, both run, and a 20 ms p95 fails the budget test.