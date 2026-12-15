---
title: "Epidemics on contact networks: SIR spread, R0, herd immunity and vaccination strategies"
mode: ui
createdAt: "2026-12-14T13:59:10Z"
source: manual
---

## Summary

How a disease spreads is one of the most useful simulations a learner can meet. It
explains why R0 matters, why an epidemic peaks before everyone is infected, why
herd immunity needs 1 − 1/R0 of the population immune, and why vaccinating
well-connected people works better than vaccinating at random. This plan adds a new
engine, **`simbiguity-epidemics`**: deterministic SIR/SEIR compartments, a stochastic
seeded Gillespie version for small towns, and spread over contact networks. A game
can give each villager a contact list and watch an illness move through it.

## Key Decisions

- **Three views of one model**: ODE compartments (exact final-size checks), stochastic
  (chance fade-outs), network (structure matters).
- **Networks**: random (Erdős–Rényi), scale-free (Barabási–Albert), small-world
  (Watts–Strogatz) and caller-supplied contact lists by id; written in-crate.
- **Interventions as inputs**: vaccination (random, targeted by degree, ring),
  isolation, distancing (lower transmission), over time.
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore for undo, replay and lockstep networking), is seeded through `Rng`, answers cheap point queries so a game can sample it without copying grids, and takes and returns plain numbers (slices, `Vec3`, closures) so a caller couples it to other engines without a crate dependency. A game-scale real-time budget test is added, marked `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`).

## Implementation

### 1. New engine

**New file**: `crates/simbiguity-epidemics/src/lib.rs`

Modules `compartments.rs` (`Sir`, `Seir`, `final_size`, `herd_immunity_threshold`),
`gillespie.rs`, `network.rs` (`ContactNetwork` builders, `NetworkEpidemic`),
`interventions.rs`, `error.rs`. Ids are newtypes (`PersonId`).

### 2. Register the new engine

**File**: `repo-rules/src/architecture_tests.rs`

Add `simbiguity-epidemics` to `LAYER_TABLE` as a layer-3 engine (path dependencies on
`simbiguity-math` and `simbiguity-core` only, `#![no_std]` + `alloc`, opt-in `std`).
Also: the layer diagram and table in `ARCHITECTURE.md`; a `epidemics` feature (with
`std` pass-through) in `crates/simbiguity/Cargo.toml` and a re-export plus prelude
types in `crates/simbiguity/src/lib.rs`; `crates/simbiguity-epidemics/capabilities.toml` (new);
`api/simbiguity-epidemics.txt` (new, from `cargo run -p xtask -- public-api`); an *Unreleased*
entry in `CHANGELOG.md`; and a demo entry in `site/demos/manifest.json`.

### 3. Bridge and demo

**New file**: `crates/simbiguity-epidemics-wasm/src/lib.rs`

**New file**: `site/demos/epidemics/index.html`

A village of dots joined by contacts; set R0 and press start; compare the epidemic
curve with the ODE; vaccinate at random vs the hubs and compare total infected.

## Reused existing code

- `Simulation`, `Snapshot` from `crates/simbiguity-core/src/simulation.rs`
- `Rng` from `crates/simbiguity-core/src/rng.rs`
- `Lockstep` from `crates/simbiguity-core/src/lockstep.rs` (stepping it beside other engines)
- `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`
- `Vec2`, `Vec3` from `crates/simbiguity-math/src/vec.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `sir_final_size_r0_two` | 0.7968 | ±1e-4 | required | z = 1 − e^(−R0·z) |
| `herd_immunity_threshold_r0_two` | 0.5 | ±1e-12 | required | 1 − 1/R0 |
| `sir_population_conserved` | 0 | ≤ 1e-12 relative | required | S + I + R = N |
| `epidemic_peaks_when_s_equals_n_over_r0` | 1.0 | ±1% | required | S at the peak ÷ N/R0, ODE |
| `targeted_vaccination_beats_random` | < 1.0 | — | target | final size ratio, scale-free network, same coverage |
| `epidemics_deterministic` | 0 | 0 | required | same seed → same outbreak |

## Scenarios to Demonstrate

- An outbreak in a well-mixed town vs the ODE curve
- R0 just above 1: some outbreaks fizzle by chance
- Vaccinating hubs vs random people
- Distancing flattening the curve