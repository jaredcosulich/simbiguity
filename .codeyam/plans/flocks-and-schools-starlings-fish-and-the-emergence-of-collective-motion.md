---
title: "Flocks and schools: starlings, fish and the emergence of collective motion"
mode: ui
createdAt: "2026-12-08T00:28:31Z"
source: manual
dependsOn: ["outdoor-worlds-to-the-horizon-clipmap-terrain-instanced-forests-with-impostors-and-aerial-perspective"]
---

## Summary

Starlings over a field, a school of fish turning as one, midges in a sunbeam: some of the most striking sights in nature come from many animals each following a few local rules. This plan adds a new engine, **`simbiguity-flocks`**, for collective motion: Reynolds' **boids** (separation, alignment, cohesion; 1987) with limited field of view and a fixed number of neighbours (starlings track about seven, Ballerini et al. 2008), **predator avoidance** that produces the flash-expansion and wave patterns of real flocks, obstacle and ground avoidance, and the **Vicsek model** (1995) as the teaching tool for the phase transition from disorder to order as noise falls. Each animal has a real speed range and turning limit (starling, sardine, midge presets), and the flock renders through the outdoor plan's transform instancing.

## Key Decisions

- **Topological neighbours, not a fixed radius**: each bird responds to its nearest ~7, which keeps flocks cohesive as density changes (Ballerini 2008). Found with a uniform spatial hash; ties broken by index so results are deterministic.
- **Vicsek model alongside boids**: the same engine runs the minimal Vicsek rule so a learner can measure the order parameter `φ = |Σ vᵢ| / (N·v)` against noise and see the transition — the cleanest example of emergence.
- **Simple flight physics**: speed limits, maximum turn rate and banking for rendering; not aerodynamics. Stated in the model card.
- **Inputs as numbers**: wind (from weather) drifts the flock; obstacles as boxes/heightfield samples handed in by the composing code.
- **Seeded and fixed-step** like every engine.

## Implementation

### 1. New engine

**New file**: `crates/simbiguity-flocks/src/lib.rs`

`Flock`, `Species` presets, `step(dt)`, modules `boids.rs`, `vicsek.rs`, `neighbours.rs` (spatial hash, k-nearest), `predator.rs` (all new); `crates/simbiguity-flocks/Cargo.toml` and `crates/simbiguity-flocks/capabilities.toml` (new); registered in `xtask/src/architecture_tests.rs`, `ARCHITECTURE.md`, `crates/simbiguity/src/lib.rs`.

### 2. Bridge

**New file**: `crates/simbiguity-flocks-wasm/src/lib.rs`

`flock_new`, `flock_step`, transforms buffer for instancing, `flock_order_parameter`.

### 3. Demo

**New file**: `site/demos/flocks/index.html`

Starling murmuration at dusk with a falcon you can steer; a fish school; a Vicsek panel plotting φ against noise with `simbiguity-plot`.

## Reused existing code

- `Rng` from `crates/simbiguity-core/src/rng.rs`
- `Vec3` from `crates/simbiguity-math/src/vec.rs`
- `simbiguity-plot` time-series for the order-parameter chart
- transform instancing from the outdoor-rendering plan
- wind from `WeatherSim` in `crates/simbiguity-weather/src/evolve.rs` (passed in by the bridge)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `vicsek_zero_noise_orders` | ≥ 0.99 | — | required | N = 400, density 4, after 2 000 steps |
| `vicsek_max_noise_disordered` | ≤ 0.1 | — | required | η = 2π |
| `separation_keeps_minimum_distance` | ≥ 0.9 | — | required | min distance / separation radius, 500 boids |
| `speeds_stay_within_species_limits` | 0 | 0 | required | violations |
| `flock_deterministic` | 0 | 0 | required | native vs WASM |
| `murmuration_5000_birds_step_cost` | ≤ 3 ms | — | advisory | native release |

## Scenarios to Demonstrate

- A murmuration of 5 000 starlings at dusk, a falcon diving through
- A sardine school splitting around a predator and re-forming
- Vicsek panel: noise slider from order to chaos
- A single bird (no neighbours) flying straight