---
title: "Split the physics World into sibling files so world.rs fits its 500-line budget"
mode: backend
createdAt: "2026-12-28T11:44:16Z"
source: manual
---

## Summary

`crates/simbiguity-physics/src/world.rs` is the most-edited file in the physics engine, and it is more than twice its size budget: `codeyam-editor editor size-query` reports **1109 production lines against a ceiling of 500 (over by 609)**. The follow-up raised when the joints plan landed said 779 lines; it has grown by a further ~330 since. Every new physics feature (CCD substeps, contact sounds, fracture, hands) touches this one file, so parallel branches collide in it and reviewers read a 1,400-line file to check a 20-line change. This plan moves `impl World` blocks out into sibling files by concern, the same way `world_hands.rs` and `world_joints.rs` already do, until `world.rs` holds only the `World` struct, its constructor and builders, and the `step` loop. No behaviour changes.

## Investigation

- `crates/simbiguity-physics/src/world.rs` (1395 lines total, 1109 production). Its largest items per `size-query`: `World` (struct, 129 lines), `World::step` (77), `World::process_fractures` (55).
- Seams in the file as it stands:
  - Energy bookkeeping: `compute_kinetic_energy`, `compute_uniform_gravity_potential`, `compute_attractors_potential`, `compute_mutual_gravity_potential`, `compute_spring_potential`, `compute_energy` (lines ~448–546).
  - Preset scenes: `setup_orbit`, `setup_binary`, `setup_figure_eight`, `setup_tennis_racket`, `setup_rolling_ramp`, `setup_box_drop`, `setup_deterministic_ball_pit` (lines ~547–686).
  - Forces: `add_drive`, `add_drag`, `apply_drags`, `apply_drives`, `apply_gravity`, `apply_external_pushes`, `apply_spring_forces`, `apply_attractors`, `apply_mutual_gravity`, `apply_forces` (lines ~231–290 and ~687–804).
  - Constraints and integration: `satisfy_position_constraints`, `satisfy_velocity_constraints`, `process_inputs`, `integrate_particles` (lines ~805–956).
  - Fracture: `process_fractures` (lines ~957–1013).
  - An inline `#[cfg(test)] mod tests` (lines 1116–1395) beside the existing `crates/simbiguity-physics/src/world_tests.rs`.
- The pattern to copy: `crates/simbiguity-physics/src/world_joints.rs` and `crates/simbiguity-physics/src/world_hands.rs` each open with a `//!` paragraph, `use crate::world::{PhysicsInput, World};`, and one `impl World { … }` block. `lib.rs` declares them as private `mod world_joints;` / `mod world_hands;`.
- `size-query` reports "no .codeyam/size-ledger.json — every file is held to the budget", so the target is the plain 500-line budget.

## Key Decisions

- **Split by concern into private sibling modules, not a `world/` directory.** The crate already uses flat `world_*.rs` siblings; following that keeps `crate::world::World` and every public path unchanged, so no caller in the 40+ dependent crates or the bridges moves.
- **Move code verbatim.** Write each new file with the moved items exactly as they are, then delete them from `world.rs` with Edit, and let the compiler list the imports to fix (project rule: never split a file with a script). Visibility stays as it is; private helpers that move become `pub(crate)` only where the compiler requires it.
- **Move the inline tests into `world_tests.rs`.** They are not production lines, but the file is the place readers look for them and it already exists.
- **Target: `world.rs` at or under 500 production lines, and no new file over 500.** If the five moves below leave it a little over, move the `add_*` builders next (`add_particle`, `add_ball`, `add_spring`, `add_rod`, `add_attractor`, `add_cloth`, `add_soft_body`, `add_grain_set`, `add_ground_field`) into `world_builders.rs`.
- **Fingerprints are the safety net.** A pure move cannot change results, and the bridges' determinism fingerprints (`physics_fingerprint`, the `det_probe` tests) prove it.

## Implementation

### 1. Energy

**New file**: `crates/simbiguity-physics/src/world_energy.rs`

The five `compute_*_potential` / `compute_kinetic_energy` helpers and `compute_energy`.

### 2. Preset scenes

**New file**: `crates/simbiguity-physics/src/world_scenes.rs`

The seven `setup_*` methods.

### 3. Forces

**New file**: `crates/simbiguity-physics/src/world_forces.rs`

Drives, drags, gravity, pushes, springs, attractors, mutual gravity and `apply_forces`.

### 4. Constraints, inputs and integration

**New file**: `crates/simbiguity-physics/src/world_integrate.rs`

`satisfy_position_constraints`, `satisfy_velocity_constraints`, `process_inputs`, `integrate_particles`, and `process_fractures` (or put fracture in its own `world_fracture.rs` if this file would pass 500).

### 5. Wire up and trim

**File**: `crates/simbiguity-physics/src/lib.rs`

Declare the new private modules next to `mod world_hands;` / `mod world_joints;`.

**File**: `crates/simbiguity-physics/src/world.rs`

Delete the moved items and move the inline `mod tests` into `crates/simbiguity-physics/src/world_tests.rs`. Run `codeyam-editor editor size-query crates/simbiguity-physics/src/world.rs` and record the before/after numbers in the commit message.

### 6. Glossary

Moving functions changes their file paths in the glossary and dependency graph. Use `codeyam-editor editor glossary-repair-test-refs --auto-apply` after the split rather than editing entries by hand.

## Reused existing code

- The sibling-`impl World` pattern in `crates/simbiguity-physics/src/world_joints.rs` and `crates/simbiguity-physics/src/world_hands.rs`
- The existing test module `crates/simbiguity-physics/src/world_tests.rs`
- Glossary entries `resolve_collisions`, `resolve_particle_collision` (called from `World::step`, unchanged)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `world_rs_production_lines` | ≤ 500 | — | target | `size-query crates/simbiguity-physics/src/world.rs`; was 1109 |

## Scenarios to Demonstrate

- No visual change: the physics demo's existing scenarios (pendulum, ball pit, cradle) render identically before and after.