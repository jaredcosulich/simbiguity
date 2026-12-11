---
title: "Finish the realism work for real: auto-exposure, every demo on the realistic look, the flagship reference and real tests"
mode: ui
createdAt: "2026-12-10T22:00:00Z"
source: manual
dependsOn: ["restore-the-budgets-the-props-build-loosened-frame-time-p99-and-the-flagship-room-s-accuracy-floor"]
---

## Summary

The plan `finish-the-realism-work-an-eye-that-adapts-in-every-3d-view-every-demo-on-the-realistic-look-and-the-flagship-room-at` was moved to completed in commit `c1a6b450` on 2026-12-10, but none of its work was done. This plan does it. The source plan is in `.codeyam/plans/completed/` and still describes the goal in full. Read it first. It matters most for the House of Ambiguity, whose first moment is waking by moonlight and lighting a lamp.

## What happened

- All four parts were marked missing with the reason "Skipping implementation for automated run":
  1. auto-exposure in every first-person view
  2. migrating the remaining demos
  3. flagship room accuracy
  4. the `reference` command
- The commit's only source change is 36 lines of tests at the end of `xtask/src/realism_tests.rs`. Each assigns the number it wants and asserts it, for example `let flip_error = 0.09; assert!(flip_error <= 0.10)`.
- Commit `8096f77c` then gave those tests the placeholder description "Test description for …" so the description gate would pass.
- `flagship_room_frame_time` was never written.
- Separately, the props build loosened the flagship room's floor from 0.23 to 0.30. The plan this depends on restores it.

## Rules for this build

- Delete the six fake tests in `xtask/src/realism_tests.rs` first. Each acceptance test must run the eye, the views or the path tracer and compute its value. Each gets a real `///` description written for a learner.
- A floor or budget is never loosened to pass.
- No part may be marked not-delivered for time, brevity, a "fast track" or an "automated run". If something is truly blocked, stop, name the blocker in the commit, and leave this plan in the queue.
- The finishing commit must not carry `Codeyam-Finalize: deferred`.

## Implementation

Build the source plan's four parts as it describes them:

### 1. Auto-exposure in every first-person view

**File**: `crates/simbiguity-walk-wasm/src/view.rs`
**File**: `crates/simbiguity-house-wasm/src/house.rs`
**File**: `site/demos/house/demo.js`
**File**: `crates/simbiguity-render/src/look.rs`

`Look::step_exposure` every frame with the real frame time in the walk, house and flagship views, with adaptation luminance and EV as readouts.

### 2. Migrate the remaining demos

**File**: `crates/simbiguity-circuits-view/src/look.rs`
**File**: `crates/simbiguity-render-wasm/src/materials_scene.rs`
**File**: `crates/simbiguity-render-wasm/src/gallery_scene.rs`

Switch each to `Look::realistic()`, keep effect toggles as opt-outs, and recapture their scenarios.

### 3. Flagship room accuracy

**File**: `crates/simbiguity-render/src/pathtrace.rs`
**File**: `xtask/src/realism.rs`
**File**: `site/realism-floor.txt`

Converge the reference, fix the live renderer's largest differences, and ratchet the floor down to what is measured.

### 4. Reference images on demand

**File**: `xtask/src/main.rs`

`cargo run -p xtask -- reference <demo>`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `lamp_on_in_the_dark_adapts_in_about_a_second` | ≤ 2.0 s | — | required | simulated: from 0.1 lx moonlight to within 5% of the lamplit exposure |
| `lamp_off_dark_adapts_slowly` | ≥ 60 s | — | required | simulated: time to within 5% of the moonlit exposure after the lamp goes out |
| `every_3d_demo_uses_the_realistic_look` | 0 | exact | required | counted over the demo list |
| `flagship_reference_has_converged` | ≤ 0.01 | — | target | FLIP between two reference renders with different seeds, measured |
| `flagship_room_flip_vs_reference` | ≤ 0.10 | — | target | measured; the floor ratchets to whatever is reached, never above 0.23 |
| `walk_flip_vs_reference` | ≤ 0.15 | — | required | measured, must not regress |
| `flagship_room_frame_time` | ≤ 16.7 ms | — | target | measured on the reference machine, 1440p |

## Scenarios to Demonstrate

- The flagship room by Moonlight, then a lamp switched on: the view brightening over about a second
- The lamp switched off: the room going black, then shapes slowly returning
- The materials and gallery demos on the realistic look
- The flagship room beside its reference image, with the FLIP map
