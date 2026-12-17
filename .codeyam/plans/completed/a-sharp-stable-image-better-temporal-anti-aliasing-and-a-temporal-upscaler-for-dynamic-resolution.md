---
title: "A sharp, stable image: better temporal anti-aliasing and a temporal upscaler for dynamic resolution"
mode: ui
createdAt: "2026-12-17T14:08:25Z"
source: manual
dependsOn: ["realism-you-can-see-score-every-flagship-demo-at-full-resolution-against-a-high-sample-reference-including-detail-and"]
---

## Summary

A sharp, stable image like a modern game's. Detail is wasted if it shimmers or blurs. Today TAA reads history bilinearly and clamps it to the 3×3 RGB min/max (`site/js/shaders/taa.frag`), which softens and ghosts, and dynamic resolution drops to half resolution (`crates/simbiguity-render/src/taa.rs`) with no upscaler, so busy scenes go blurry. This plan upgrades temporal anti-aliasing and adds a temporal upscaler, so the extra detail from the other realism plans survives on screen at a frame rate the simulations can afford.

## Key Decisions

- TAA: bicubic (Catmull-Rom) history sampling, variance clipping in YCoCg instead of an RGB box clamp, motion-vector dilation, disocclusion detection from depth, and a light sharpening pass.
- Temporal upscaler: render at 50–77% and reconstruct to native resolution with jittered samples accumulated over frames (in the spirit of FSR 2), replacing plain upscaling under dynamic resolution.
- Shared between WebGL2 and WebGPU backends; the Rust model in `taa.rs` is extended first and the shaders checked against it.
- Judged by the realism board's temporal-stability and detail measures, not by eye.

## Implementation

### 1. TAA upgrade

**File**: `site/js/shaders/taa.frag`

Catmull-Rom history, YCoCg variance clip, dilation, disocclusion, sharpening.

### 2. Rust model

**File**: `crates/simbiguity-render/src/taa.rs`

Mirror the new maths and the upscale reconstruction for parity tests.

### 3. Upscaler and dynamic resolution

**File**: `site/js/frame-pacer.js`

Drive render scale from frame cost; output always at native resolution.

## Reused existing code

- `crates/simbiguity-render/src/taa.rs` (jitter sequence, current TAA model)
- `site/js/shaders/velocity.frag` (motion vectors)
- `site/js/frame-pacer.js` (dynamic resolution)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `taa_still_camera_stability` | ≤ 0.01 | — | target | mean frame-to-frame change, flagship room |
| `upscaled_67pct_vs_native_flip` | ≤ 0.03 | — | target | FLIP of reconstructed frame vs native render |
| `taa_ghosting_on_moving_object` | ≤ 2 frames | — | target | frames until a moved object's trail fades below 1% |

## Scenarios to Demonstrate

- Fence, grass and wire detail with no shimmer while the camera pans
- Fast-moving object with no ghost trail
- Heavy scene running at 67% resolution and looking native