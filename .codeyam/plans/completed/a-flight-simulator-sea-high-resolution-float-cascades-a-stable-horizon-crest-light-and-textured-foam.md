---
title: "A flight-simulator sea: high-resolution float cascades, a stable horizon, crest light and textured foam"
mode: ui
createdAt: "2026-12-17T14:08:33Z"
source: manual
dependsOn: ["reflections-of-the-real-world-a-high-resolution-prefiltered-sky-and-live-reflection-probes", "perf--a-fast-ocean-fft-on-the-cpu-simd-radix-4-real-signal-packing-and-a-phasor-spectrum-update"]
---

## Summary

Make the sea look like Flight Simulator's ocean. Today each cascade is a 64² FFT (`crates/simbiguity-waves-wasm/src/ocean_scene.rs`) packed into an 8-bit atlas (`crates/simbiguity-render/src/ocean.rs`), the horizon shows striped aliasing, the buoy's reflection streaks, and the water uses generic PBR with no light through wave crests or textured foam. This plan raises ocean detail and gives water its own shading.

## Key Decisions

- 128–256² float (half-float) cascades, three or four of them, so waves have detail from 50 cm to 500 m. The CPU cost is covered by the fast ocean FFT plan; when GPU simulation is available the cascades come from there.
- Horizon anti-aliasing: filter normals by distance (LEAN/Toksvig-style roughness from normal variance) so distant water becomes rougher instead of shimmering.
- Water shading: Fresnel with the new prefiltered sky and probes, subsurface scattering through thin crests, depth-based absorption colour near shore, and a foam texture (scanned) driven by the existing Jacobian foam, with foam that persists and decays.
- Spray and whitecaps from wind speed out of the weather engine.

## Implementation

### 1. Cascades

**File**: `crates/simbiguity-waves-wasm/src/ocean_scene.rs`

Resolution, float storage, cascade sizes.

### 2. Ocean surface shader

**File**: `site/js/shaders/ocean.vert`

Pass normal variance; add a water shading mode in `site/js/shaders/pbr.frag` (or a new `water.frag`).

### 3. Foam and spray

**File**: `crates/simbiguity-render/src/ocean.rs`

Foam accumulation and decay texture; spray particles from wind.

## Reused existing code

- `crates/simbiguity-waves/src/ocean.rs`, `crates/simbiguity-waves/src/cascades.rs` (spectrum, cascades)
- `crates/simbiguity-render/src/ocean.rs` (Jacobian foam, atlas)
- `crates/simbiguity-render/src/clipmap.rs` (ocean clipmap)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `ocean_cascade_resolution` | >= 128 | — | target | per cascade |
| `ocean_horizon_temporal_stability` | ≤ 0.02 | — | target | mean frame-to-frame change near the horizon, still camera |
| `sea_flip_vs_reference` | ≤ 0.15 | — | target | realism board |
| `sea_frame_p99` | ≤ 16.7 ms | — | advisory | reference machine |

## Scenarios to Demonstrate

- Calm sea at sunset with a stable horizon
- Storm sea with whitecaps, foam streaks and spray
- Low sun shining through wave crests
- Shallow water near a beach turning turquoise