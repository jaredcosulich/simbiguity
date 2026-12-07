---
title: "Small, fast and thin: continuous collision so keys, coins and paper never pass through each other"
mode: backend
createdAt: "2026-12-06T15:34:56Z"
source: manual
dependsOn: ["rigid-bodies-that-collide-with-each-other-and-with-room-geometry", "shared-material-catalog-one-cited-source-for-how-every-material-looks-moves-heats-and-sounds"]
---

## Summary

Small, fast and thin things break physics engines. A key knocked out of a lock falls about a metre and hits the floor at 4.4 m/s, which at a 60 Hz step is 7 cm per step, far more than the thickness of the folded newspaper it should land on. A coin dropped down a stairwell or a pin rolling off a desk does the same. Without continuous collision detection these objects tunnel through thin surfaces or jitter on them. This plan makes simbiguity's rigid bodies robust at house scale: thin box and sheet shapes, swept (continuous) collision for fast small bodies, substepping, and stable resting and sliding contact between a small object and a thin moving sheet, including friction that drags a resting key along with a sheet pulled slowly and lets it slip when pulled too fast.

## Key Decisions

- **Speculative contacts plus conservative advancement.** Speculative contacts handle most fast motion cheaply inside the existing sequential-impulse solver; conservative advancement (time of impact) catches the rest for bodies flagged as "small and fast" or whose speed × step exceeds their thinnest dimension. Both are standard, deterministic and testable.
- **Thin shapes are boxes with a tiny half-extent**, plus a capsule for pins and rods. No separate "cloth" path for a stiff sheet of folded newspaper. Cloth stays in the cloth plan; this plan states that a folded newspaper is modelled as a thin rigid plate and why.
- **Substeps are fixed and declared.** A world can choose 1, 2, 4 or 8 substeps per 60 Hz frame; results are bit-identical across runs for a given choice. No adaptive stepping that would break replays.
- **Friction honest at small scale.** Static and kinetic friction from the shared material catalog's pairs (iron on paper, paper on oak), so a resting key moves with a sheet pulled with acceleration below μₛ·g and slips above it.
- **Measured cost.** Continuous collision only for flagged or fast bodies, with a budget for a room of about 200 bodies.

## Implementation

### 1. Thin shapes and capsules

**File**: `crates/simbiguity-physics/src/rigid.rs`

Add a capsule shape and validate thin boxes (inertia, contact generation on near-zero extents).

### 2. Continuous collision

**New file**: `crates/simbiguity-physics/src/ccd.rs`
**File**: `crates/simbiguity-physics/src/collide.rs`

Speculative contact generation, swept tests for sphere, capsule and box against boxes and the static triangle meshes from the walkable-worlds plan, and time-of-impact advancement.

### 3. Substeps and the stepping loop

**File**: `crates/simbiguity-physics/src/world.rs`

A declared substep count and the "small and fast" flag on bodies; the capabilities manifest gains the CCD capability and its stated limits.

### 4. Demo

A drop table: keys, coins and pins dropped onto paper, felt and oak from different heights, with a "tunnelled" counter that stays at zero, and a sheet pulled slowly and quickly from under a key.

## Reused existing code

- `RigidBody` and `Shape` in `crates/simbiguity-physics/src/rigid.rs`
- `resolve_rigid_ground_collision` in `crates/simbiguity-physics/src/collide.rs`
- The contact solver and BVH from the rigid-contacts and walkable-worlds plans this depends on
- `Rng` in `crates/simbiguity-core/src/rng.rs` for seeded randomized drop tests

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `fast_key_never_passes_a_thin_sheet` | 0 tunnelled | exact | required | 1000 seeded drops, 45 g key from 1.0 m onto a 0.4 mm plate, 60 Hz |
| `key_rides_a_slowly_pulled_sheet` | ≤ 2 mm | — | required | relative slip, sheet accelerated at 2.0 m/s², μₛ = 0.3 |
| `key_slips_on_a_quickly_pulled_sheet` | ≥ 20 mm | — | required | relative slip, sheet accelerated at 4.0 m/s² for 0.2 s |
| `key_impact_speed_after_one_metre` | 4.43 m/s | ±0.5% | required | √(2gh), no drag |
| `resting_coin_has_no_jitter` | ≤ 0.01 mm | — | target | position drift over 10 s on oak |
| `ccd_room_step_cost` | ≤ 1.0 ms | — | advisory | 200 bodies, 20 flagged fast, native, reference machine |

## Scenarios to Demonstrate

- A key knocked from a keyhole onto a sheet of newspaper on an oak floor
- A sheet drawn slowly (the key comes with it) and yanked (the key stays behind)
- A coin spun on a table, settling without jitter