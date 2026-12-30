---
title: "perf -- The fireflies meadow advances in under 2 ms per frame, flashing exactly the same"
mode: backend
createdAt: "2026-12-30T02:33:34Z"
prefix: "perf"
source: manual
---

## Summary

The fireflies demo simulates only 160–240 fireflies, yet its browser step ceiling is `fireflies 55` / `fireflies_simd 60` in `site/bench-budget.txt`. That is about ten times the 3–6 that most demos need for far larger simulations. The swarm itself uses a CSR spatial hash for neighbour queries, so the cost is probably not in the flash-coupling physics. Each `MeadowScene::advance` runs the swarm at 120 Hz substeps, appends a history sample, and then rebuilds the visuals in `sync_swarm_to_scene`. That rebuild calls `bin_flashes`, which returns freshly allocated `Vec`s for every brightness bin, evaluates the trigonometric `meadow_height` for every firefly, and recomputes the cluster lights. This plan profiles that path, removes the dominant cost, keeps the flashing bit-identical, and tightens the ceiling.

## Key Decisions

- **Same flashes.** The fireflies' phases, flash times and synchrony must not change. `determinism_golden_matches` stays green, and a new golden hash of the encoded frame after N advances pins the visuals too.
- **Profile first.** Add a native ratio test for one live `advance` and an ignored per-phase breakdown covering the swarm substeps, the history push and drain, `bin_flashes`, the height lookups, `firelight` and the frame encode. Suspects from reading the code: allocation in `bin_flashes` / `firelight`, `meadow_height` per firefly per frame (fireflies drift but sit on fixed ground, so a cached height or a height-grid lookup is exact only if it is bit-identical to the direct call), and `self.history.drain(0..excess)` shifting a 240-entry vector every step. None is assumed.
- **No per-frame allocation.** Bins and lights write into buffers owned by the scene and reused, matching the project's alloc-free rule for warm steps.

## Implementation

### 1. Golden frame hash, step-cost ratio test, phase breakdown

**File**: `crates/simbiguity-fireflies-wasm/src/tests.rs`

Add `fireflies_live_frame_hash_unchanged_from_golden`, `fireflies_live_advance_cost` (`#[ignore = "same_run_ratio"]`, using `measure_interleaved_ratio` / `check_ratio_budget`) and an ignored per-phase print.

### 2. Reusable bins and lights

**File**: `crates/simbiguity-fireflies-wasm/src/glow.rs`, `crates/simbiguity-fireflies-wasm/src/scene_build.rs`

Make `bin_flashes` / `firelight` fill caller-owned buffers. `sync_swarm_to_scene` passes the scene's scratch storage.

### 3. Cut whatever the breakdown names as dominant

**File**: `crates/simbiguity-fireflies-wasm/src/scene.rs`

Candidates: a ring buffer for `history`, cached per-firefly ground heights refreshed only when a firefly moves (bit-identical to `meadow_height`), and skipping the visual sync for intermediate substeps (it already runs once per advance, so check that it is not also triggered elsewhere).

### 4. Tighten the browser ceiling

**File**: `site/bench-budget.txt`

Lower `fireflies` / `fireflies_simd` to the measured value plus the usual headroom.

## Reused existing code

- `sync_swarm_to_scene`, `bin_flashes`, `firelight`, `meadow_height` (glossary entries; `crates/simbiguity-fireflies-wasm/src/scene_build.rs`, `crates/simbiguity-fireflies-wasm/src/glow.rs`, `crates/simbiguity-fireflies-wasm/src/terrain.rs`)
- `measure_interleaved_ratio`, `check_ratio_budget` in `crates/simbiguity-core/src/timing.rs`
- `determinism_golden_matches` in `crates/simbiguity-fireflies-wasm/src/determinism.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `fireflies_live_frame_hash_unchanged_from_golden` | 0 | — | required | XOR of golden and new hash after 120 advances |
| `fireflies_live_advance_cost` | ≤ 2 | — | target | ms per 1/60 s live advance (240 fireflies), via the same-run ratio |
| `fireflies_live_advance_cost` | 0 | — | target | heap allocations per warm advance |
| `fireflies_live_advance_cost` | ≤ 6 | — | advisory | browser `fireflies` max_ratio after tightening (today 55) |

## Scenarios to Demonstrate

- The 240-firefly meadow synchronising, flashing exactly as before
- The torch beacon on, with the cluster lights recomputed without allocation
- The occluding-wall preset, unchanged