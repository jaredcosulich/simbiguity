---
title: "Cloth and rope: curtains, tablecloths and ropes with position-based dynamics"
mode: ui
createdAt: "2026-12-06T13:21:30Z"
source: manual
---

## Summary

Curtains, tablecloths, flags and ropes are everywhere in a lived-in house, and simbiguity has no way to simulate them. This plan adds cloth and rope to the physics engine: grids and chains of particles held by stretch, shear and bend constraints, pushed by gravity and air drag, colliding with simple shapes, and rendered as a mesh that deforms every frame. A curtain should sway when a window opens and a rope should hang in a catenary, checked against the textbook curve.

## Key Decisions

- **XPBD constraints, not stiff springs.** Cloth is nearly inextensible. With the existing `World::add_spring` that needs tiny timesteps to stay stable. Extended position-based dynamics (XPBD) gives stiffness that does not depend on the timestep, is stable at the game's fixed step, and is deterministic. Existing particles and integrators stay as they are; cloth uses its own solver.
- **Rope first, then cloth.** A rope is a 1D chain with the same constraints, and it has an exact answer (the catenary) to test against. Cloth is the 2D version with shear and bend added.
- **Air drag per triangle.** Drag uses each triangle's area facing the relative air velocity, so cloth falls like a sheet and a breeze can push a curtain. Wind is an input, so it stays deterministic.
- **Collisions with spheres, capsules, boxes and planes now; meshes later.** Enough for a tablecloth on a table or a curtain against a wall. Collision with arbitrary triangle meshes waits for the walkable-worlds BVH. Self-collision is deferred.
- **A render command for deforming meshes.** No command in the draw-command buffer updates a mesh's vertices today. Add one that uploads new positions and normals for an existing mesh id, so the JS executor stays a thin replayer.

## Implementation

### 1. XPBD solver

**New file**: `crates/simbiguity-physics/src/xpbd.rs`

Distance, bending and pin constraints with compliance, a fixed number of substeps per step, and docs explaining position-based dynamics for a learner.

### 2. Rope and cloth builders

**New file**: `crates/simbiguity-physics/src/cloth.rs`

Builders for a rope (N segments between two points) and a cloth grid (width, height, resolution, pinned corners or edge), plus per-triangle drag and simple-shape collision. Hook stepping into `World::step` so a world can hold particles, rigid bodies and cloth together.

### 3. Deforming meshes in the renderer

**File**: `crates/simbiguity-render/src/commands.rs`

A new `Command` that updates an existing mesh's vertex positions and normals, and the matching handler in the JS executor.

### 4. Demo and capabilities

**File**: `crates/simbiguity-physics/capabilities.toml`

Add "Cloth and rope" proved by the new tests, and add a curtain-and-breeze demo to the physics demos.

## Reused existing code

- `World::step` and `World::add_particle` in `crates/simbiguity-physics/src/world.rs`
- `World::add_rod` as the existing rigid-distance idea that XPBD generalises
- `Command` and `CommandBuffer` in `crates/simbiguity-render/src/commands.rs`
- `Vec3` from `simbiguity-math`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `hanging_rope_sags_like_a_catenary` | 0.664 m | ±2% | required | 64 segments, ends 2 m apart, length 2.5 m: c·sinh(1/c) = 1.25 gives c = 0.8455, sag = c(cosh(1/c) − 1) |
| `rope_length_is_preserved_under_load` | 2.5 m | ±0.5% | required | XPBD with zero compliance |
| `falling_sheet_reaches_terminal_velocity` | 1.60 m/s | ±5% | target | v = √(2mg / (ρ·C_d·A)), m = 0.2 kg, A = 1 m², C_d = 1.28, ρ = 1.2 |
| `tablecloth_rests_on_a_box_without_passing_through` | 0 penetrations | — | required | |
| `stiffness_does_not_change_with_substeps` | 1.0 | ±1% | required | ratio of rope sag at 4 vs 16 substeps; the point of XPBD |
| `cloth_snapshot_restore_replay_is_bit_identical` | 0 differing bits | exact | required | determinism |

## Tests

Checks with no single number to pin, alongside the Acceptance Values above:

- `cloth_does_not_gain_energy_without_forces`: with gravity and drag off, a shaken cloth's total energy never rises from one step to the next.

## Scenarios to Demonstrate

- A curtain hanging still, then swaying when a breeze starts
- A rope bridge or bell-pull hanging in a catenary
- A tablecloth dropped onto a table, draping over the edges
- A flag in steady wind