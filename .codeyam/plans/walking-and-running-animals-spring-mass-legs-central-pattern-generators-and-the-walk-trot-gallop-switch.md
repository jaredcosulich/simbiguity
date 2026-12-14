---
title: "Walking and running animals: spring-mass legs, central pattern generators and the walk-trot-gallop switch"
mode: ui
createdAt: "2026-12-14T13:58:46Z"
source: manual
---

## Summary

simbiguity has flocks of point animals (`simbiguity-flocks`) and a first-person
character controller, but no animal that actually walks. Legged locomotion has
elegant textbook physics. Walking is an **inverted pendulum** vaulting over a stiff
leg. Running and trotting bounce on a **spring** (the SLIP model, Blickhan 1989). A
**central pattern generator** of coupled oscillators sets the rhythm of the legs.
Animals of every size switch gait at about the same **Froude number** v²/(gL)
(Alexander 1989). This plan adds a new engine, **`simbiguity-locomotion`**: bipeds and
quadrupeds (human, dog, horse, cat) that walk, trot, pace and gallop over uneven
ground. It outputs a body trajectory, foot contacts and leg angles that a game
animates directly.

## Key Decisions

- **Reduced-order mechanics, not full ragdolls**: inverted pendulum for walking, SLIP
  for running, with leg stiffness and length from cited allometry; cheap enough for
  herds.
- **CPG of phase oscillators** with gait-specific phase offsets (trot = diagonal pairs,
  pace = lateral pairs, gallop = transverse sequence); the CPG switches gait when the
  Froude number crosses measured thresholds. The oscillators are written in-crate
  (no dependency on `simbiguity-rhythms`).
- **Ground is a closure** `ground_at(x, z) -> height`, so any terrain works.
- **Two-link leg IK** turns foot targets into hip/knee angles for skinning.
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore for undo, replay and lockstep networking), is seeded through `Rng`, answers cheap point queries so a game can sample it without copying grids, and takes and returns plain numbers (slices, `Vec3`, closures) so a caller couples it to other engines without a crate dependency. A game-scale real-time budget test is added, marked `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`).

## Implementation

### 1. New engine

**New file**: `crates/simbiguity-locomotion/src/lib.rs`

`Animal::new(body_plan, seed)`, presets (human, dog, horse, cat), `set_target_speed`,
`set_heading`, `step(dt, ground_at)`, `foot_contacts()`, `leg_angles()`, `gait()`.
Modules `pendulum.rs`, `slip.rs`, `cpg.rs`, `ik.rs`, `allometry.rs`, `error.rs`.

### 2. Register the new engine

**File**: `repo-rules/src/architecture_tests.rs`

Add `simbiguity-locomotion` to `LAYER_TABLE` as a layer-3 engine (path dependencies on
`simbiguity-math` and `simbiguity-core` only, `#![no_std]` + `alloc`, opt-in `std`).
Also: the layer diagram and table in `ARCHITECTURE.md`; a `locomotion` feature (with
`std` pass-through) in `crates/simbiguity/Cargo.toml` and a re-export plus prelude
types in `crates/simbiguity/src/lib.rs`; `crates/simbiguity-locomotion/capabilities.toml` (new);
`api/simbiguity-locomotion.txt` (new, from `cargo run -p xtask -- public-api`); an *Unreleased*
entry in `CHANGELOG.md`; and a demo entry in `site/demos/manifest.json`.

### 3. Bridge and demo

**New file**: `crates/simbiguity-locomotion-wasm/src/lib.rs`

**New file**: `site/demos/gaits/index.html`

A horse on a slider of speed: walk, trot, canter, gallop, with footfall diagrams
(Hildebrand plots) and the Froude number; a human switching walk→run; a dog crossing
bumpy ground.

## Reused existing code

- `Simulation`, `Snapshot` from `crates/simbiguity-core/src/simulation.rs`
- `Rng` from `crates/simbiguity-core/src/rng.rs`
- `Lockstep` from `crates/simbiguity-core/src/lockstep.rs` (stepping it beside other engines)
- `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`
- `Vec2`, `Vec3` from `crates/simbiguity-math/src/vec.rs`
- `Quat` from `crates/simbiguity-math/src/quat.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `inverted_pendulum_max_walk_speed` | 2.971 m/s | ±0.005 | required | √(g·L), L = 0.9 m |
| `walk_to_run_froude_number` | 0.5 | ±0.1 | target | human preset |
| `walking_duty_factor_above_half` | > 0.5 | — | required | each foot on the ground > half the stride |
| `running_duty_factor_below_half` | < 0.5 | — | required |  |
| `trot_diagonal_pairs_in_phase` | 0.5 | ±0.05 | required | phase offset front-left vs front-right |
| `slip_stance_conserves_energy` | 0 | ≤ 1e-6 relative | required | undamped stance phase |
| `hundred_animals_step` | ≤ 2 ms | — | advisory | real-time budget |

## Scenarios to Demonstrate

- A horse speeding up through every gait
- A person walking then breaking into a run
- A dog trotting across rough ground
- Footfall diagrams for walk, trot, pace and gallop side by side