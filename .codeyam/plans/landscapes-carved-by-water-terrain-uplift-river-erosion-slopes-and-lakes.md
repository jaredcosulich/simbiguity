---
title: "Landscapes carved by water: terrain uplift, river erosion, slopes and lakes"
mode: ui
createdAt: "2026-12-08T00:28:31Z"
source: manual
dependsOn: ["outdoor-worlds-to-the-horizon-clipmap-terrain-instanced-forests-with-impostors-and-aerial-perspective"]
---

## Summary

Real landscapes are written by water. Rain falls, runs downhill, gathers into streams, carves valleys and drops sediment into fans and deltas; steep slopes slump until they stand at their angle of repose; layered rock erodes at different rates into ledges and mesas. This plan adds a new engine, **`simbiguity-terrain`**: a heightfield with rock layers that is uplifted and then eroded by textbook geomorphology — the **stream power law** for river incision, **hillslope diffusion** and **talus slumping** for slopes, **priority-flood** depression filling for lakes, and **flow accumulation** for where rivers run. A learner can watch a random plateau become a drained, branching river network, and the output feeds the outdoor renderer as terrain, river and lake masks.

## Key Decisions

- **Landscape evolution, not noise**: noise only seeds the initial uplift. Shape comes from `∂h/∂t = U − K·A^m·S^n + D·∇²h` (uplift, stream power with drainage area `A` and slope `S`, hillslope diffusion), the standard model (Whipple & Tucker 1999), solved with the implicit O(n) stream-power scheme of Braun & Willett 2013 so large time steps (thousands of years per step) stay stable and deterministic.
- **Flow routing**: D8 steepest descent for the implicit solver; multiple-flow-direction accumulation for river width/rendering. Depressions filled by **priority-flood** (Barnes, Lehman & Mulla 2014) so water always reaches the edge or forms a lake.
- **Rock layers with cited erodibility**: each layer is a catalog rock (granite, slate, sandstone, limestone, soil) with an erodibility `K` and a talus angle; harder layers make ledges. New cited fields go in `simbiguity-materials`.
- **Two time scales**: geological (years per step) for shaping, and a fast "storm" mode for small-scale gullies by a shallow-water pipe model (Mei, Decaudin & Hu 2007) that a demo can run on a small patch.
- **Engine produces numbers only**: heights, flow, water depth, sediment, layer index per cell. The demo hands them to the clipmap renderer through the bridge.

## Implementation

### 1. New engine

**New file**: `crates/simbiguity-terrain/src/lib.rs`

`Heightfield`, `Layers`, `LandscapeSim` (implements the `Simulation` contract), modules `flow.rs` (D8, accumulation, priority-flood), `stream_power.rs` (Braun–Willett), `hillslope.rs` (diffusion, talus), `pipe.rs` (storm mode) — all new, with `crates/simbiguity-terrain/Cargo.toml` (new) and `crates/simbiguity-terrain/capabilities.toml` (new).

### 2. Architecture and catalog

**Files**: `xtask/src/architecture_tests.rs`, `ARCHITECTURE.md`, `crates/simbiguity/src/lib.rs`, `crates/simbiguity-materials/src/catalog.rs`

Register the engine layer; add erodibility and talus angle to rock entries, add sandstone and limestone.

### 3. Bridge and demo

**New file**: `crates/simbiguity-terrain-wasm/src/lib.rs`

`terrain_new(seed, size)`, `terrain_step(years)`, height and mask exports. Demo page `site/demos/landscape/` gains an "erode" control with a years counter.

## Reused existing code

- `Rng` from `crates/simbiguity-core/src/rng.rs` for the seeded uplift
- `Noise` from `crates/simbiguity-texture/src/noise.rs` is presentation-layer, so the engine writes its own small value-noise (as `crates/simbiguity-weather/src/noise.rs` does) rather than depending on it
- granite, slate, soil entries in `crates/simbiguity-materials/src/catalog.rs`
- clipmap terrain rendering from the outdoor-rendering plan

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `flow_accumulation_sums_to_cell_count` | 0 | 0 | required | outlet total = all cells, each cell area 1 |
| `priority_flood_leaves_no_pits` | 0 | 0 | required | every cell drains to the edge |
| `talus_relaxes_to_angle_of_repose` | 34° | ±1° | required | sand pile, talus 34° |
| `steady_state_slope_area_exponent` | −0.5 | ±0.05 | required | m/n = 0.5 → S ∝ A^(−0.5) at steady state |
| `hillslope_diffusion_matches_gaussian` | 0 | ≤ 1% | required | 1D bump, analytic diffusion |
| `landscape_deterministic` | 0 | 0 | required | height hash, native vs WASM |
| `erode_512_by_1000_steps_time` | ≤ 5 s | — | advisory | native release |

## Scenarios to Demonstrate

- A flat noisy plateau eroding into a branching valley network over a million years
- Hard granite cap over soft layers forming a mesa
- A lake forming in a basin, overflowing, and cutting an outlet
- Storm mode on a bare slope carving gullies