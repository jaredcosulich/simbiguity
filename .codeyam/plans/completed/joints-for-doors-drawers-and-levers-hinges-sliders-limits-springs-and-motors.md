---
title: "Joints for doors, drawers and levers: hinges, sliders, limits, springs and motors"
mode: ui
createdAt: "2026-12-05T20:11:27Z"
source: manual
dependsOn: ["rigid-bodies-that-collide-with-each-other-and-with-room-geometry"]
---

## Summary

Doors swing, drawers slide, levers throw, clock pendulums hang from a pivot. In a realistic house these are joints between rigid bodies, not animations. This plan adds joints to simbiguity's rigid-body solver: hinge, slider, ball-and-socket and fixed, with limits, springs and motors, so every door and mechanism in the House of Ambiguity can be pushed, can swing shut, and can be locked by a puzzle.

## Key Decisions

- **Joints are velocity constraints in the same sequential-impulse solver** as contacts, with Baumgarte or split-impulse position correction.
- **Hinge** (doors, lids, levers), **slider** (drawers, sash windows), **ball** (hanging lamps), **fixed** (welded parts). Each takes optional limits, a spring/damper (door closers) and a motor (clockwork).
- **Locks are joint limits a puzzle can change.** A locked door is a hinge whose limit is closed; solving a puzzle opens the limit. The world, not a script, holds the door shut.
- **Energy-honest pendulums:** a rigid pendulum on a hinge must match the existing particle pendulum tests, so clocks keep time.

## Implementation

### 1. Joint types and solver rows

**New file**: `crates/simbiguity-physics/src/joints.rs`
**File**: `crates/simbiguity-physics/src/integrate.rs`

### 2. Bridge and demo

**File**: `crates/simbiguity-physics-wasm/src/lib.rs`
**New file**: `site/demos/mechanisms/index.html` (a door with a closer, a drawer, a lever, a hanging lamp)

### 3. Capabilities and model card

**File**: `crates/simbiguity-physics/capabilities.toml`

## Reused existing code

- `RigidBody` in `crates/simbiguity-physics/src/rigid.rs`
- The contact solver from the rigid-body contacts plan
- Pendulum reference tests in `crates/simbiguity-physics/src/world_tests.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `hinged_rod_pendulum_period` | 1.638 s | ±0.5% | required | uniform rod, L = 1 m, small swing: 2π√(2L/3g) |
| `door_stops_at_hinge_limit` | 90° | ±0.5° | required | |
| `locked_hinge_holds_against_200_newtons` | ≤ 0.5° | — | required | push at the handle |
| `door_closer_settles_without_overshoot` | ≤ 1° | — | target | critically damped spring |
| `drawer_slides_only_along_its_axis` | ≤ 1e-4 m | — | required | off-axis drift |

## Scenarios to Demonstrate

- Push a door open; it swings shut on its closer
- A locked door that won't budge; the same door after its puzzle is solved
- A drawer pulled out to its stop
- A hanging lamp swinging after being bumped