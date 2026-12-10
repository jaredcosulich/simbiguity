---
title: "Ropes over pulleys: counterweights, block and tackle, and friction where a rope wraps"
mode: ui
createdAt: "2026-12-10T13:18:27Z"
source: manual
---

## Summary

Ropes over pulleys become part of simbiguity's physics: a cord that joins two or more bodies over fixed or moving pulleys, carries tension but never pushes, and loses some pull to friction where it wraps. Old houses run on them. A sash window is held at any height by iron weights on cords running over pulleys hidden in the frame. A dumbwaiter, a clothes airer, a stage's fly bars and a trapdoor's counterweight work the same way. simbiguity can already hinge a door, slide a sash (`JointKind::Slider`) and balance a counterweighted lever, but nothing ties two bodies together through a rope, so a sash can't be counterweighted honestly and the brainstorm's stage machine (ropes, counterweights and trapdoors) has nothing to run on. The House of Ambiguity's Painter's Room has a sash window that the player pushes up. With this plan its weights rise and fall behind the frame, and a broken cord would let it drop.

## Key Decisions

- **An ideal rope as a constraint, not a chain of links.**
  - A `Rope` joins anchor points on bodies through a list of pulleys. Each pulley is fixed in the world or carried by a body.
  - It holds the total length of its straight segments at or below its length: an inequality, tension-only constraint.
  - It is solved alongside the existing joints, with the same warm-started, deterministic solver, so it is stable under stacking and replays exactly.
  - A rope that should visibly sag or swing can still be drawn with the XPBD cloth and distance constraints. This plan is about what the rope does, not how it looks.
- **Block and tackle comes for free.** A pulley carried by a body, with the rope running round it, gives that body a mechanical advantage equal to the number of falls supporting it. This falls out of the length constraint, so it doesn't need a special case.
- **Friction where the rope wraps, by the capstan equation.** Each pulley has a friction coefficient and the angle the rope wraps it. Tension on the two sides may differ by at most the factor `e^(μθ)` (Euler–Eytelwein). An ideal free-turning pulley has μ = 0. A rope round a fixed post or peg does not.
- **Ropes can break.** Each rope has an optional breaking tension. Past it the rope parts and stays parted, so a program can tell the story of the cord that gave way.
- **Additive API, so a patch-level change.** There is a new `Rope` type and a `World` method to add one. The joint kinds are untouched.

## Implementation

### 1. The rope constraint

**New file**: `crates/simbiguity-physics/src/rope.rs`
**File**: `crates/simbiguity-physics/src/world_joints.rs`
**File**: `crates/simbiguity-physics/src/joint_rows.rs`
**File**: `crates/simbiguity-physics/src/lib.rs`

`Rope`, `Pulley` and `RopeId`; `World::add_rope`; and readouts for each rope's tension, each segment's length, and whether it has parted. Capstan friction and breaking tension go here too.

### 2. A demo

**File**: `crates/simbiguity-physics-view/src/mechanisms.rs`
**File**: `site/demos/mechanisms/demo.js`

Add an Atwood machine, a counterweighted sash window and a four-fall block and tackle to the mechanisms demo, with tension readouts.

### 3. Records

**File**: `CHANGELOG.md`
**File**: `xtask/src/capabilities.rs`

An Unreleased **Added** entry, and a model card. The card says the rope is massless and inextensible, pulleys have no inertia unless a body carries them, and friction is applied only where the rope wraps. It cites the Atwood machine and the capstan equation, using OpenStax University Physics and the Wikipedia page on the capstan equation.

## Reused existing code

- The joint solver and `JointKind::Slider` in `crates/simbiguity-physics/src/joints.rs` and `crates/simbiguity-physics/src/world_joints.rs`
- `counterweighted_lever` and `moment_about_pivot` in `crates/simbiguity-physics/src/balance.rs`
- `DistanceConstraint` in `crates/simbiguity-physics/src/xpbd.rs`, for ropes drawn as cloth
- The mechanisms demo in `crates/simbiguity-physics-view/src/mechanisms.rs`
- Nothing equivalent exists: no rope, pulley or capstan model anywhere in `simbiguity-physics` (searched for rope, pulley, cable and capstan).

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `atwood_machine_accelerates_at_textbook_rate` | 3.270 m/s² | ±1% | required | 2 kg and 1 kg over a free pulley: g(m₁ − m₂)/(m₁ + m₂) |
| `atwood_tension` | 13.08 N | ±1% | required | 2·m₁·m₂·g/(m₁ + m₂) |
| `balanced_sash_stays_where_it_is_left` | 0 m | ±1e-3 | required | 6 kg sash on two 3 kg weights, moved and released, drift over 5 s |
| `four_falls_lift_with_a_quarter_of_the_weight` | 98.1 N | ±1% | required | 40 kg on a four-fall block and tackle, held still |
| `capstan_holds_a_bigger_load` | 2.566 | ±1% | required | tension ratio round a post, μ = 0.3, wrap π: e^(μθ) |
| `rope_never_pushes` | 0 N | exact | required | a weight lifted from below: the rope goes slack, with zero tension |
| `rope_parts_past_its_breaking_tension` | 1 | exact | required | sash cord rated 300 N, loaded past it: parts and stays parted |
| `same_inputs_same_motion` | 1 | exact | required | bit-identical replay of the Atwood machine |

## Scenarios to Demonstrate

- The Atwood machine with readouts of acceleration and tension
- A sash window pushed up, left anywhere, staying there, with the weights moving behind the frame
- A block and tackle lifting a heavy crate with a quarter of the pull
- A sash cord breaking: the window drops and the weight falls in the frame