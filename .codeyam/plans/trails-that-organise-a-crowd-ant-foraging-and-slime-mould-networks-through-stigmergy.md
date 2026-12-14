---
title: "Trails that organise a crowd: ant foraging and slime-mould networks through stigmergy"
mode: ui
createdAt: "2026-12-14T13:59:09Z"
source: manual
---

## Summary

Ants find the shortest way to food with no leader: each ant lays pheromone, follows
stronger trails, and shorter paths are reinforced faster (Deneubourg's double-bridge
experiment, Goss et al. 1989). The slime mould *Physarum* builds networks between food
sources that rival railway planners (Tero et al. 2010). Both coordinate by changing
their environment, which is called **stigmergy**. This plan adds a new engine,
**`simbiguity-stigmergy`**, with two models over one shared trail field: ant colonies
(agents that forage, lay and follow pheromone that evaporates and diffuses) and
Physarum (Jones 2010 agent model for the look, Tero 2007 tube-adaptation flow model for
exact shortest paths).

## Key Decisions

- **One trail field** (deposit, diffuse, evaporate) shared by both models; a game can
  read it as a texture or drive NPC paths from it.
- **Ants**: nest, food sources, obstacles, two pheromones (to-food, to-nest), the
  Deneubourg choice rule `(k+A)ⁿ/((k+A)ⁿ+(k+B)ⁿ)`.
- **Physarum two ways**: Jones agents for organic visuals; Tero's conductance
  adaptation on a graph, which provably converges to the shortest path in a maze.
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore for undo, replay and lockstep networking), is seeded through `Rng`, answers cheap point queries so a game can sample it without copying grids, and takes and returns plain numbers (slices, `Vec3`, closures) so a caller couples it to other engines without a crate dependency. A game-scale real-time budget test is added, marked `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`).

## Implementation

### 1. New engine

**New file**: `crates/simbiguity-stigmergy/src/lib.rs`

Modules `trail.rs` (`TrailField`), `ants.rs` (`Colony`), `physarum_agents.rs`
(`SlimeMould`), `physarum_flow.rs` (`TubeNetwork`), `error.rs`. Point queries:
`trail_at(x, z)`, `ants()`, `food_remaining()`.

### 2. Register the new engine

**File**: `repo-rules/src/architecture_tests.rs`

Add `simbiguity-stigmergy` to `LAYER_TABLE` as a layer-3 engine (path dependencies on
`simbiguity-math` and `simbiguity-core` only, `#![no_std]` + `alloc`, opt-in `std`).
Also: the layer diagram and table in `ARCHITECTURE.md`; a `stigmergy` feature (with
`std` pass-through) in `crates/simbiguity/Cargo.toml` and a re-export plus prelude
types in `crates/simbiguity/src/lib.rs`; `crates/simbiguity-stigmergy/capabilities.toml` (new);
`api/simbiguity-stigmergy.txt` (new, from `cargo run -p xtask -- public-api`); an *Unreleased*
entry in `CHANGELOG.md`; and a demo entry in `site/demos/manifest.json`.

### 3. Bridge and demo

**New file**: `crates/simbiguity-stigmergy-wasm/src/lib.rs`

**New file**: `site/demos/ants/index.html`

The double bridge with two branch lengths; a colony foraging around obstacles you
draw; a slime mould connecting oat flakes placed on a map; a maze solved by tubes.

## Reused existing code

- `Simulation`, `Snapshot` from `crates/simbiguity-core/src/simulation.rs`
- `Rng` from `crates/simbiguity-core/src/rng.rs`
- `Lockstep` from `crates/simbiguity-core/src/lockstep.rs` (stepping it beside other engines)
- `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`
- `Vec2`, `Vec3` from `crates/simbiguity-math/src/vec.rs`
- `SparseMatrix`, `SparseLu` from `crates/simbiguity-math/src/sparse.rs` (Tero flow solve)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `equal_trails_give_even_choice` | 0.5 | ±1e-12 | required | Deneubourg rule, A = B |
| `double_bridge_short_branch_wins` | > 0.8 | — | target | share of ants on the short branch, branch ratio 2 |
| `trail_decay_exact` | 1.0 | ±1e-9 | required | total pheromone ÷ M₀(1−ρ)ⁿ, no deposit, periodic box |
| `tube_network_solves_maze` | 1.0 | ±1e-6 | required | converged path length ÷ Dijkstra shortest path |
| `stigmergy_deterministic` | 0 | 0 | required | same seed → identical trails |
| `colony_2000_ants_step` | ≤ 2 ms | — | advisory | real-time budget |

## Scenarios to Demonstrate

- The double bridge: random at first, then the short branch dominates
- Moving the food: the old trail fades and a new one forms
- A slime mould network between scattered food
- A maze solved by the tube model