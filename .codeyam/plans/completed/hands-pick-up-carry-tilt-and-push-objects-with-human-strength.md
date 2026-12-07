---
title: "Hands: pick up, carry, tilt and push objects with human strength"
mode: backend
createdAt: "2026-12-06T15:34:57Z"
source: manual
dependsOn: ["joints-for-doors-drawers-and-levers-hinges-sliders-limits-springs-and-motors", "walkable-worlds-triangle-mesh-colliders-and-a-first-person-character-controller"]
---

## Summary

In a first-person house the player's hands are the main way to do anything: lift a book, tilt a box to roll the ball inside it, slide a drawer, push a door, hold a letter up to a lamp, push a pin into a keyhole. simbiguity's walkable-worlds plan gives the player a body and the joints plan gives doors and drawers, but nothing lets a person take hold of an object and move it with human strength. This plan adds hands to the physics engine: look-ray picking against physics colliders, a grab constraint that carries a body with a force- and torque-limited spring (so heavy things lag and very heavy things can't be lifted), tilting and turning a held object, pushing and pulling jointed objects, and placing one object against another precisely enough to do fine work like pushing a pin into a keyhole.

## Key Decisions

- **Grabbing is a constraint in the same solver**, not teleportation: a 6-degree-of-freedom spring-damper between a hand target and the held body, critically damped, with a maximum force and torque. A book follows the hand closely; a 25 kg door lifted off its hinges sags and swings; a wardrobe won't lift at all.
- **Human strength as cited numbers**: a comfortable one-hand hold force and a two-hand lift limit, with sources, both adjustable by a game.
- **Fine work by precision mode.** Holding a button slows hand motion and shortens reach so a pin can be lined up with a keyhole; the constraint stays physical, so pushing too hard still bends or slips.
- **Tilting is rotating the hand target**; the held object's contents (a ball in a box) feel gravity and inertia through the existing contact solver.
- **Picking uses physics colliders**, through the walkable-worlds BVH, not the renderer's pick, so what you can touch is what physics says is there.
- **Deterministic input.** Hand targets are inputs on the fixed clock, so a recorded playthrough replays exactly.

## Implementation

### 1. Pick and grab

**New file**: `crates/simbiguity-physics/src/hands.rs`

Ray cast against bodies and static meshes, grab and release, the force-limited 6-DOF constraint, precision mode and tilt.

### 2. Pushing jointed things

**File**: `crates/simbiguity-physics/src/world.rs`

Let a hand constraint act on a body that is attached by a joint (door, drawer, lever) so the joint's limits and springs push back.

### 3. Bridge and demo

**File**: `crates/simbiguity-physics-wasm/src/lib.rs`

Exports for pick, grab, move-target, tilt and release; a demo table with a book, a box with a ball inside, a drawer, a door, and a keyhole with a pin.

## Reused existing code

- `RigidBody` in `crates/simbiguity-physics/src/rigid.rs`
- The joint solver rows from the joints plan, and the BVH and character controller from the walkable-worlds plan
- The pick-ray maths in `crates/simbiguity-render/src/pick.rs` as a reference for the ray set-up (physics does not depend on the renderer; reimplement against colliders)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `held_kilogram_sags_by_weight_over_stiffness` | 4.9 mm | ±0.1 mm | required | m = 1 kg, k = 2000 N/m, static |
| `hand_cannot_lift_beyond_its_force_limit` | 0 m | ±1 mm | required | 30 kg body, 250 N limit: no lift |
| `tilting_a_box_rolls_the_ball_inside` | ≥ 0.1 m | — | required | ball travel after a 15° tilt for 1 s |
| `door_pushed_against_a_closed_limit_stays_shut` | ≤ 0.5° | — | required | 200 N push |
| `released_body_keeps_its_velocity` | 0 | ±1e-9 | required | momentum before and after release |
| `grab_constraint_cost` | ≤ 0.05 ms | — | advisory | per held body, native |

## Scenarios to Demonstrate

- Lifting a book and dropping it on a table
- Tilting a puzzle box and hearing the ball roll (with the contact-sounds plan)
- Trying to lift a wardrobe; dragging it instead
- Pushing a pin into a keyhole in precision mode