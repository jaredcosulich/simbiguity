---
title: "audit -- Recapture scenarios for 3D circuit bloom effect"
mode: ui
createdAt: "2026-12-03T17:07:38Z"
prefix: "audit"
source: manual
---

## Summary

The recent "Add bloom effect to 3D circuits" plan was fully and successfully implemented (commit 7b732cb), adding Multiple Render Targets (MRT) and post-processing shaders to the `WebGL2Executor` to render the bloom effect. However, the finalisation step of the editor workflow was deferred (`Codeyam-Finalize: deferred`), meaning the scenario screenshots in `.codeyam/scenarios/screenshots/` were never recaptured to reflect the new effect. They still show the pre-bloom state, which is why the captured scenarios do not look realistic yet.

## Key Decisions

- No application code changes are required, as the bloom effect is already correctly implemented and working in the live WebGL2 renderer.
- The scenarios must be recaptured to bring the screenshot assets up to date with the current codebase.

## Implementation

### 1. Recapture stale scenarios

**File**: `.codeyam/scenarios/screenshots/circuit-3d-lit-at-rated-voltage--desktop.png`

Run the scenario recapture to update the screenshot assets with the new WebGL2 bloom effect.