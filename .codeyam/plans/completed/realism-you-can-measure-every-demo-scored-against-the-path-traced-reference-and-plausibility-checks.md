---
title: "Realism you can measure: every demo scored against the path-traced reference and plausibility checks"
mode: backend
createdAt: "2026-12-08T17:42:52Z"
source: manual
dependsOn: ["realistic-by-default-one-look-every-3d-demo-uses-with-shadows-bounce-light-auto-exposure-and-dynamic-resolution", "reference-renderer-for-every-material-mesh-path-tracing-ggx-importance-sampling-and-a-photo-mode"]
---

## Summary

"Most of the demos aren't realistic" is currently a judgement made by eye, after the fact. Each demo's screenshots are captured and checked for *changes* (`.codeyam/scenarios/screenshots/*.png.hash`), but nothing measures whether a picture is *plausible*. So a black wall, a burnt-out ceiling or a floating crate passes every gate. This plan makes realism measurable and part of the status page. Each 3D demo's canonical scenario is also rendered by the **reference path tracer** (the reference-renderer plan's photo mode, run natively), and the live frame is compared with it using **FLIP** (Andersson et al. 2020, a perceptual image-difference metric designed for exactly this comparison). Cheap **plausibility checks** run on every capture:
- the share of clipped highlights and crushed blacks
- whether every light casts a visible shadow
- whether any large surface is untextured or a flat colour
- whether objects touch their contact shadows
- whether the luminance histogram is in a natural range

The numbers appear per demo on the engine status page, with floor thresholds that stop a demo from regressing.

## Key Decisions

- **Reference, not taste**: the path tracer sees the same `Scene` as the live renderer, so FLIP error versus the converged reference measures the live renderer's approximations directly. That is the number to drive down. Its limits are stated: the reference is only as realistic as the shared materials and lights, which is why the plausibility checks also exist.
- **FLIP implemented in Rust** in `xtask` (tooling, not shipped to the browser): colour pipeline in a perceptually uniform space with contrast-sensitivity filtering and edge/point feature detection, following the paper's published description. It is validated on synthetic image pairs with known answers.
- **Statistics from data already captured**: depth and normal buffers for contact checks, light lists from the scene, and material ids for the untextured-area check. These run natively on the encoded frame, with no browser needed.
- **Floors ratchet**: each demo records its current scores. A change may not make any score worse beyond a tolerance, and the "required" floor thresholds tighten as the realism plans land (stored in a budget file like `site/pkg-budget.txt`).
- **Visible to learners**: the status page shows the live and reference images side by side with the FLIP heat map, which is itself a lesson in what real-time rendering approximates.

## Implementation

### 1. FLIP and statistics

**New file**: `xtask/src/realism.rs`

`flip(reference, test) -> (mean, heatmap)`, `clipped_fraction`, `crushed_fraction`, `untextured_area_fraction`, `lights_without_shadow` and `floating_objects`, with tests in `xtask/src/realism_tests.rs` (new).

### 2. Reference renders per scenario

**File**: `xtask/src/report.rs`

For each 3D scenario, build the scene natively, run the path tracer to a fixed sample count (seeded and cached by scene hash), compute the scores, and write them into the site report.

### 3. Floors

**New file**: `site/realism-floor.txt`

Per-demo floors, checked in the static checks like the bench and package budgets.

### 4. Status page

**File**: `site/index.html`

A realism column with scores and the side-by-side and heat-map views.

## Reused existing code

- the path tracer and photo mode from the reference-renderer plan
- `encode_frame` from `crates/simbiguity-render/src/frame.rs` and the command decoder in `crates/simbiguity-render/src/decode.rs`
- `check_bench` / `parse_budget` patterns in `xtask/src/bench.rs` for the floors file
- the screenshot pipeline in `xtask/src/screenshot_tests.rs`
- the site report in `xtask/src/report.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `flip_identical_images_is_zero` | 0 | 1e-9 | required | |
| `flip_black_vs_white_is_one` | 1.0 | ±0.01 | required | |
| `flip_is_symmetric_for_colour_term` | 0 | ≤ 1e-6 | target | swap reference and test on flat patches |
| `clipped_fraction_of_half_white_image` | 0.5 | 0 | required | |
| `floating_box_detected` | 1 | 0 | required | box 5 cm above floor with no contact shadow |
| `walk_demo_flip_after_realistic_look` | ≤ 0.15 | — | target | after the realistic-look and materials plans land |

## Scenarios to Demonstrate

- Status page: each 3D demo with its realism scores
- Side by side: live vs reference for the house, with the FLIP heat map highlighting missing bounce light
- A deliberately broken capture (lights off in one room) failing its floor