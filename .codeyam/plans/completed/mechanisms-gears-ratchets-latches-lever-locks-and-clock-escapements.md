---
title: "Mechanisms: gears, ratchets, latches, lever locks and clock escapements"
mode: backend
createdAt: "2026-12-06T15:34:57Z"
source: manual
dependsOn: ["joints-for-doors-drawers-and-levers-hinges-sliders-limits-springs-and-motors"]
---

## Summary

An old house is full of mechanisms: lever-tumbler locks and their keys, latches, ratchets, gear trains, clock escapements, cams in music boxes, counterweighted levers. The joints plan gives simbiguity hinges, sliders, limits, springs and motors, which are the parts. This plan adds the mechanisms built from them, as tested, reusable building blocks: gear pairs and racks as ratio constraints, ratchet and pawl, cam and follower, spring latches, lever-tumbler and warded locks driven by a key's real bit profile, counterweighted levers, and an anchor escapement driven by a pendulum. Each is a physical model a game composes, not an animation. The right key opens a lock because its bit lifts every lever into its gate, not because a flag says so.

## Key Decisions

- **Built on the joint solver, in `simbiguity-physics`**, as a `mechanisms` module. Mechanisms are compositions of rigid bodies, joints and contacts plus a few extra constraint rows (gear ratio, one-way ratchet), so they belong to the physics engine and keep its determinism.
- **Gear pairs as velocity-ratio constraints**, with backlash as an optional dead band. Real tooth contact is overkill for a house; the ratio is exact, which is what a gear puzzle tests.
- **Locks from geometry.** A lever-tumbler lock has levers with gate heights; a key's bit is a profile of step heights. Turning the key lifts each lever by the step under it; the bolt moves only if every lever's gate lines up within a tolerance. A warded lock checks the key's cuts against fixed wards. Both take data (heights, wards), so a game can author a lock and a key, and a wrong key fails for a physical reason.
- **Escapement honest to the pendulum.** An anchor escapement driven by a hinged pendulum ticks at the pendulum's period and gives it small impulses; the clock keeps time the way the pendulum tests say it should.
- **Each mechanism has a worked textbook example** as its test: a 21:9 gear pair, a ratchet that holds against a back torque, a counterweighted lever in balance.

## Implementation

### 1. Constraint rows

**New file**: `crates/simbiguity-physics/src/mechanisms.rs`

Gear ratio, rack-and-pinion, one-way ratchet, and cam-follower rows in the joint solver.

### 2. Locks and latches

**New file**: `crates/simbiguity-physics/src/locks.rs`

Spring latch, lever-tumbler lock and warded lock built from bodies, joints and the constraint rows above, plus the key-profile data type.

### 3. Escapement

**New file**: `crates/simbiguity-physics/src/escapement.rs`

Anchor escapement and escape wheel coupled to a hinged pendulum, with a falling weight or spring as the drive.

### 4. Model card and demo

Capabilities entries (assumptions: rigid teeth, no wear, Coulomb friction) and a demo: a gear train, a ratchet, a lock with two keys, and a pendulum clock movement.

## Reused existing code

- `RigidBody` in `crates/simbiguity-physics/src/rigid.rs`
- The joints module and solver rows from the joints plan this depends on
- The existing pendulum tests in `crates/simbiguity-physics/src/oscillator_tests.rs` as the timing reference for the escapement

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `gear_pair_turns_seven_thirds` | 2.3333 turns | ±1e-6 | required | 21-tooth driver, 9-tooth follower, 1 turn in |
| `ratchet_holds_against_back_torque` | 0 rad | ±1e-3 | required | 5 N·m reverse torque |
| `right_key_lifts_every_lever_into_its_gate` | 1 | exact | required | bolt throws |
| `wrong_key_by_one_step_does_not_open` | 0 | exact | required | one bit 1 mm high |
| `counterweighted_lever_balances` | 0 rad/s² | ±1e-6 | required | 0.2 kg at 0.3 m vs 0.3 kg at 0.2 m |
| `escapement_ticks_with_a_seconds_pendulum` | 1.000 s | ±0.5% | target | 0.994 m pendulum, g = 9.81 |

## Scenarios to Demonstrate

- Turning the right key and the wrong key in a lever lock, levers visible
- A ratchet winding a weight that stays up
- A clock movement ticking off seconds from a pendulum