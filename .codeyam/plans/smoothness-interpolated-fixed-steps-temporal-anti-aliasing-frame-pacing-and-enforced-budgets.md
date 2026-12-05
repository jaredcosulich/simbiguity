---
title: "Smoothness: interpolated fixed steps, temporal anti-aliasing, frame pacing and enforced budgets"
mode: ui
createdAt: "2026-12-05T20:13:28Z"
source: manual
dependsOn: ["hdr-rendering-with-physical-camera-exposure-filmic-tone-mapping-and-bloom"]
---

## Summary

Impressive is as much about smoothness as about pixels: no stutter, no shimmering edges, no jitter when physics and rendering run at different rates. This plan makes simbiguity's 3D demos and games feel smooth: interpolation between fixed physics steps, temporal anti-aliasing, frame pacing and a measured performance budget that CI enforces.

## Key Decisions

- **Fixed-step simulation, interpolated rendering.** Physics stays at a fixed rate (determinism); rendering interpolates between the last two states using the accumulator remainder (the "fix your timestep" pattern). Movement looks smooth at 60, 120 or 144 Hz.
- **TAA with motion vectors** (Halton jitter, neighbourhood clamping), so thin balusters and picture frames do not shimmer.
- **Frame pacing in the JS loop:** one `requestAnimationFrame` loop, no work outside it, measured with a frame-time histogram.
- **Dynamic resolution as a safety net only** on the reference machine (Apple M2 Pro-class or RTX 3060-class, 1440p): it absorbs rare spikes, and never changes the simulation. No low-end tier for now; quality is the goal.
- **Budgets are tests.** A headless benchmark renders fixed camera paths and checks p95 and p99 frame cost, as ratios to a calibration workload so they hold on any machine (matching Round 6's approach).

## Implementation

### 1. Interpolation

**File**: `crates/simbiguity-core/src/clock.rs` (alpha for the current frame)
**File**: `crates/simbiguity-render/src/scene.rs` (previous and current transforms per node)

### 2. TAA and motion vectors

**New file**: `site/js/shaders/taa.frag`
The TAA pass slots into the frame pipeline that the HDR plan creates.

### 3. Pacing and dynamic resolution

**File**: `site/js/webgl2-executor.js`

### 4. Budgets

**File**: `xtask/src/bench.rs`

## Reused existing code

- Fixed-timestep clock in `crates/simbiguity-core/src/clock.rs`
- The ratio-based benchmark harness in `xtask/src/bench.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `interpolated_position_is_continuous` | ≤ 1e-9 m | — | required | jump at a physics step boundary |
| `taa_converges_on_static_scene` | ≤ 0.5% | — | target | pixel change after 16 frames |
| `walk_path_p99_frame_ratio` | ≤ 1.5 | — | target | p99 / median frame cost |
| `simulation_identical_at_any_quality` | 1 | — | required | 1 = same state hash at low and high quality |

## Scenarios to Demonstrate

- A pendulum swinging on a 144 Hz display without judder
- A staircase banister with and without TAA
- A heavy moment (all lights switching, books falling) absorbed without a dropped frame