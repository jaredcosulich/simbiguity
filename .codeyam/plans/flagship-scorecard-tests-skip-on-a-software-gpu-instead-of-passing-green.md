---
title: "Flagship scorecard tests skip on a software GPU instead of passing green"
mode: backend
createdAt: "2026-12-22T16:55:29Z"
source: manual
---

## Summary

In `site/integration/flagship-scorecard.test.js`, `flagship_time_to_first_picture_s` (lines 326-373) and `flagship_walk_frame_ms_p95` (lines 376-420) pass `--walk-query ?gi=probes --allow-software-walk --no-gate` and guard the `<= 2.5s` and `<= 16.7ms` assertions inside `if (!sc.adapter.software)`. On SwiftShader-only hosts the hardware budget assertions never run, yet both tests report green while also bypassing default RT GI and governor-fallback walk paths.

## Investigation: Flagship scorecard acceptance tests pass green on SwiftShader without running hardware budgets

### Root cause
Both live Chromium acceptance tests in `site/integration/flagship-scorecard.test.js` pass `--walk-query ?gi=probes --allow-software-walk --no-gate` and wrap their live `<= 2.5s` cold-load and `<= 16.7ms` walk frame-time assertions inside `if (!sc.adapter.software)`. When headless Chromium runs on SwiftShader instead of a hardware WebGPU adapter, the hardware budget checks are silently skipped without marking the test skipped, and the `?gi=probes` override prevents the default ray-traced GI and quality-governor fallback path from being exercised.

### Evidence
- `fnd-de69ed582e57`: `site/integration/flagship-scorecard.test.js:340-358` (`flagship_time_to_first_picture_s`) passes `--walk-query ?gi=probes --allow-software-walk --no-gate` and gates `sc.axes.load.timeToFirstPictureS <= SCORECARD_TARGETS.firstPictureS` behind `if (!sc.adapter.software)`.
- `site/integration/flagship-scorecard.test.js:382-399` (`flagship_walk_frame_ms_p95`) uses the same `--walk-query ?gi=probes --allow-software-walk --no-gate` flags and gates `sc.axes.usability.walkFrameP95Ms <= SCORECARD_TARGETS.walkFrameP95Ms` behind `if (!sc.adapter.software)`.

### Smallest fix
Update `site/integration/flagship-scorecard.test.js` to separate the software-adapter smoke/refusal checks from the hardware-GPU acceptance tests, call Node's `t.skip("requires hardware WebGPU adapter")` when `sc.adapter.software` is true instead of returning green, and drop `--walk-query ?gi=probes` on hardware runs so the default RT GI and governor recovery path is actually measured.

### Cost of leaving it
Regressions in flagship cold-load time, walk frame pacing, or default RT GI governor recovery can pass headless test runs with false-green acceptance results whenever tests execute on SwiftShader.

## Implementation

Follow each **Smallest fix** above; add the tests named there.

## Source

Harvested 2026-12-22 by the fleet control center from the project VMs' end-of-plan suggestions (proposal ids: flagship-scorecard-acceptance-tests-pass-green-on-swiftshader-without-running-hardware-budgets).