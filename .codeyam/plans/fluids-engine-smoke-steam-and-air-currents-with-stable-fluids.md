---
title: "Fluids engine: smoke, steam and air currents with stable fluids"
mode: ui
createdAt: "2026-12-06T13:20:54Z"
source: manual
---

## Summary

Moving air and smoke make a room feel alive: candle smoke curling upward, steam from a kettle, dust drifting in a draught, a fire's hot air rising up a chimney. Simbiguity has no fluid simulation. This plan adds `simbiguity-fluids`, a grid-based incompressible fluid solver (Stam's "stable fluids") for smoke, steam and air currents, with buoyancy from temperature so hot air rises. Each piece is checked against a textbook flow with a known answer, so it also teaches why fluids swirl, spread and rise.

## Key Decisions

- **Stable fluids on a fixed grid.** Semi-Lagrangian advection, implicit viscosity and a pressure projection. It is unconditionally stable at the game's fixed step, deterministic and well documented, and it is the standard teaching method. Particle methods (SPH) suit splashing water better, but that is not this plan's target.
- **2D first, then 3D.** A 2D solver is easy to see and test. 3D smoke in a room uses the same code on a coarse grid (for example 64×64×64), sized to fit the frame budget.
- **Projection with the shared solvers.** The pressure Poisson equation is a sparse symmetric system, solved with conjugate gradient (written here and documented) or `SparseLu` from `simbiguity-math`. The choice is benchmarked at build time.
- **Buoyancy from temperature and density.** Hot, light fluid rises (the Boussinesq approximation). A later coupling to the heat plan's room temperatures happens in the caller, so the crates stay independent.
- **Rendered as volume, kept out of JS.** Rust produces a density texture and the draw commands; the JS executor gains only a generic 3D-texture upload and a ray-marching shader, consistent with "keep logic out of the JS".
- **Liquids are out of scope.** Pouring and splashing water need a free surface (level sets or particles) and get their own plan if a puzzle needs them.

## Implementation

### 1. The crate and grid

**New file**: `crates/simbiguity-fluids/src/lib.rs`

`#![no_std]` + `alloc`, a `FluidError` enum, a staggered (MAC) velocity grid with density and temperature fields, solid cells for walls and objects, and module docs explaining incompressibility.

### 2. The solver steps

**New file**: `crates/simbiguity-fluids/src/stable.rs`

Advection, diffusion, buoyancy and external forces, and pressure projection, as separate documented functions in a fixed-timestep `step`. Implement `Simulation` from `simbiguity-core`.

### 3. Pressure solve

**New file**: `crates/simbiguity-fluids/src/poisson.rs`

The Poisson system and its solver, with a test-backed convergence tolerance.

### 4. Volume rendering

**File**: `crates/simbiguity-render/src/commands.rs`

A command to upload a 3D density texture and draw it with a ray-marching program, plus the matching shader in `site/js/shaders/`.

### 5. Demo and capabilities

**New file**: `crates/simbiguity-fluids/capabilities.toml`

A candle-smoke and kettle-steam demo, and a 2D "stir the fluid" demo for learners.

### 6. Register the new crate in the architecture

**File**: `crates/simbiguity/Cargo.toml`

- `simbiguity-fluids` is an engine (layer 3: may depend only on `simbiguity-math`, `simbiguity-core` and foundation data such as `simbiguity-materials`, never on another engine or on rendering; it shares results with other engines as plain numbers passed by the caller). Add an umbrella feature `fluids` (with its `std` pass-through) and a re-export in `crates/simbiguity/src/lib.rs`, and give it a `capabilities.toml`.

If the architecture plan (`architecture-that-stays-modular-documented-crate-layers-enforced-by-a-test`) has already landed, also add each crate to the layer table in `xtask/src/architecture_tests.rs` and to the diagram in `ARCHITECTURE.md`; the layering test fails until you do. If it hasn't landed yet, that plan registers the crate when it runs.

If the world builder (`simbiguity-world`) has landed, also add this engine's world adapter behind a feature, following the adapter guide in that crate's docs, so worlds built from material descriptions drive it automatically. If it hasn't landed, the world builder plan leaves the slot ready.

## Reused existing code

- `SparseMatrix` and `SparseLu` in `crates/simbiguity-math/src/sparse.rs`
- The `Simulation` and `Snapshot` traits and `Seconds` in `crates/simbiguity-core/src/simulation.rs`
- `Rng` in `crates/simbiguity-core/src/rng.rs` for seeded smoke turbulence
- `Command` in `crates/simbiguity-render/src/commands.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `projection_leaves_the_velocity_divergence_free` | 0 | ≤ 1e-8 per cell | required | the defining property of incompressible flow |
| `channel_flow_settles_to_a_parabola` | 1.5 | ±2% | required | plane Poiseuille flow: u_max / u_mean |
| `still_fluid_stays_still` | 0 | ±1e-12 | required | no forces, no motion |
| `smoke_mass_is_nearly_conserved_by_advection` | 1.0 | ±2% | target | mass after 100 steps / initial; semi-Lagrangian is not exactly conservative |
| `solid_walls_have_no_flow_through_them` | 0 | ±1e-9 | required | |
| `fluid_snapshot_restore_replay_is_bit_identical` | 0 differing bits | exact | required | determinism |

## Tests

Checks with no single number to pin, alongside the Acceptance Values above:

- `hot_blob_rises`: a blob warmer than its surroundings moves upward and a cooler one sinks, confirming buoyancy's sign and direction.

## Scenarios to Demonstrate

- Candle smoke rising and curling in still air
- The same candle in a draught from an open window
- Steam from a kettle spout
- A 2D tank where the learner drags to stir the fluid