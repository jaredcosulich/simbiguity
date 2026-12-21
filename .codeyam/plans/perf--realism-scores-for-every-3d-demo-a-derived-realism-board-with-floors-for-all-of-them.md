---
title: "perf -- Realism scores for every 3D demo: a derived realism board with floors for all of them"
mode: ui
createdAt: "2026-12-21T21:03:28Z"
prefix: "perf"
order: 10
source: manual
---

## Summary

Only 18 demos have realism floors in `site/realism-floor.txt`, which scores them by FLIP against the native path-traced reference plus plausibility checks. Every other 3D demo can get better or worse and nobody would know. The worst current floors are gaits 0.21, lightning 0.20, caustics 0.20, quakes 0.19, house 0.15 and forest 0.15. This plan extends the realism board to every 3D demo (about 45 of the 78), so the rooms, outdoor and creatures plans are measured and ratcheted.

## Key Decisions

- **Score every demo that renders 3D through `simbiguity-render`.**
  - The list is derived, not hand-kept: any demo whose `demo.toml` declares a 3D view is included, and a repo rule fails when one is missing.
  - Plot-only demos are exempt (tides, epidemics, ciphers and the like).
- **Use the reference renderer for each demo's scene.** It already exists (`crates/simbiguity-reference`). Each demo exposes a deterministic capture pose, a seed and simulation time through `scripts/realism/capture-demo.js`.
- **Start each floor at the measured value plus margin, then ratchet.** Each plan that improves a demo tightens its floor in the same commit.
- **Add "temporal stability" and "detail energy" for every demo**, so blur and shimmer are scored too, not only still-frame error.
- **Put reference renders in a separate CI step**, as the completed convergence-renders plan did, so the default test partition stays fast.

## Implementation

### 1. Derived demo list

**File**: `xtask/src/realism_demos.rs`

Build the list from demo manifests plus a declared capture pose, replacing the hand-written list.

### 2. Capture poses

**File**: `scripts/realism/capture-demo.js`

Read the pose and seed from each demo's `demo.toml`.

### 3. Floors

**File**: `site/realism-floor.txt`

Add measured floors for the new demos. `scripts/check-budgets.sh` already enforces them.

### 4. Repo rule

**File**: `xtask/src/realism_tests.rs`

Every 3D demo must have a floor.

## Reused existing code

- `crates/simbiguity-reference/src/ground_truth.rs`
- `check_realism_floors` in `scripts/check-budgets.sh`
- `site/status/realism-section.js`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `every_3d_demo_has_a_realism_floor` | 0 | 0 | required | 3D demos missing a floor |
| `realism_scored_demo_count` | ≥ 40 | — | target | 18 today |
| `realism_capture_is_deterministic` | 0 | 0 | required | same pose and seed give an identical capture hash |

## Scenarios to Demonstrate

- The status page realism board lists every 3D demo with its FLIP, detail and stability.
- A deliberately blurred demo fails its floor.