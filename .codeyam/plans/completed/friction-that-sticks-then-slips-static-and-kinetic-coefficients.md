---
title: "Friction that sticks, then slips: static and kinetic coefficients"
mode: backend
createdAt: "2026-12-07T15:32:34Z"
source: manual
---

## Summary

Things stick until they slip, then slide more easily, as real surfaces do. Today each body and catalog material has one friction coefficient. The catalog's values are *static* coefficients (the materials crate says so), but the contact solver uses that one value both to hold a resting object and to slow a sliding one, so everything slides as if it were gripping. A steel block given a push across steel stops in about 0.28 m instead of about 0.36 m. On a 30° steel slope it grinds to a halt instead of creeping on. This plan gives every contact a static coefficient μs (the limit while stuck) and a lower kinetic coefficient μk (the drag while sliding), with cited data. The first consumer is the House of Ambiguity's key-under-the-door puzzle: a key rides a sheet of paper drawn back under a door while the pull stays below μs·g, about 2.9 m/s² for iron on newsprint, slips above it, and then slides with less grip. Every stack of books, drawer and dragged object in a walkable room benefits too.

## Key Decisions

- **Two coefficients, both cited.** `Mechanics` in the materials catalog gains `friction_kinetic: Option<Cited<f64>>` beside the existing static `friction`. Values come from the sources already cited for static friction (The Engineering ToolBox and Serway & Jewett Table 5.1 list both). Where a source gives only static, kinetic is the static value × 0.75, marked as an estimate. `FrictionPair` gains `mu_kinetic` the same way.
- **The solver remembers whether a contact is stuck.** A contact starts stuck. Its sideways impulse is capped at μs·N while the relative sliding speed at the patch stays below a small threshold (1 mm/s, stated in the docs). Once it breaks free, the cap is μk·N until the sliding speed falls back under the threshold. The stuck/sliding state lives in the contact's existing warm-start cache, so it is deterministic and replays exactly.
- **Bodies carry both values.** `RigidBody` and `StaticBody` gain `friction_kinetic`, filled from the catalog by `made_of`. Hand-built bodies default to μk = 0.75 × μs, so existing scenes change only by sliding a little further.
- **This is a breaking change, so it is 0.2.0.** New public fields break `RigidBody { .. }` and `StaticBody { .. }` literals, and sliding results change. The CHANGELOG lists both under **Breaking**, with what to change, per the versioning policy.
- **Tests that pinned sliding distances are re-derived, not loosened.** Any existing test whose expected value changes is recomputed from μk with its derivation in the `///` comment.

## Implementation

### 1. Kinetic friction data

**File**: `crates/simbiguity-materials/src/lib.rs`
**File**: `crates/simbiguity-materials/src/catalog.rs`
**File**: `crates/simbiguity-materials/src/modifiers.rs`

Add `friction_kinetic` to `Mechanics` and `mu_kinetic` to `FrictionPair`, with values and citations for every catalog material that has a static value (including `paper`, `cast-iron` and `steel`, which the key puzzle needs). Add a kinetic counterpart of `measured_pair` and a test that μk ≤ μs for every entry.

### 2. Surfaces and bodies

**File**: `crates/simbiguity-physics/src/surface.rs`
**File**: `crates/simbiguity-physics/src/rigid.rs`
**File**: `crates/simbiguity-physics/src/pairs.rs`

`pair_friction` returns both coefficients for a pair (the same combining rule applied to each), and `surface_of` and `made_of` fill both.

### 3. Stick, then slip

**File**: `crates/simbiguity-physics/src/constraints.rs`
**File**: `crates/simbiguity-physics/src/impulse.rs`
**File**: `crates/simbiguity-physics/src/solver.rs`

The contact constraint carries μs, μk and a stuck flag. The friction clamp uses μs while stuck and μk while sliding, switching on the sliding-speed threshold. Torsional friction follows the same rule.

### 4. Records

**File**: `CHANGELOG.md`
**File**: `xtask/src/capabilities.rs`

A **Breaking** entry with migration notes, the regenerated `api/` listings, and a model card update naming the new tests.

## Reused existing code

- `pair_friction`, `surface_of` and `StaticBody` in `crates/simbiguity-physics/src/surface.rs`
- `measured_pair` and `FrictionPair` in `crates/simbiguity-materials/src/modifiers.rs`
- The patch friction impulse in `crates/simbiguity-physics/src/impulse.rs`, and the contact warm-start cache it already keeps
- The inclined-plane test helper in `crates/simbiguity-physics/src/contact_tests.rs`
- Nothing equivalent exists: no kinetic coefficient or stick/slip state anywhere in `simbiguity-physics` or `simbiguity-materials` (searched for kinetic, static, slip and stick).

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `sliding_block_stops_by_kinetic_friction` | 0.3577 m | ±2% | required | 2 m/s on flat, μk = 0.57: v²/(2μk·g) |
| `block_rests_below_the_static_angle` | 0 m | ±1e-4 | required | 35° slope, μs = 0.74 (tan 35° = 0.700): no creep over 2 s |
| `block_released_above_the_static_angle_accelerates_at_kinetic_rate` | 2.022 m/s² | ±3% | required | 40° slope (tan 40° = 0.839 > μs = 0.74), μk = 0.57: g(sin θ − μk cos θ) |
| `pushed_block_keeps_sliding_on_a_gentle_slope` | 0.0624 m/s² | ±10% | required | 30° slope, started at 0.5 m/s, μk = 0.57: speeds up, not stops |
| `key_rides_paper_below_the_static_limit` | 0 m | ±1e-3 | required | iron key on paper, μs = 0.3, paper drawn at 2.5 m/s² |
| `key_slips_on_paper_above_the_static_limit` | > 0.01 m | — | required | same, drawn at 3.5 m/s²: the key lags the paper |
| `kinetic_never_exceeds_static_in_the_catalog` | 0 | exact | required | count of materials and pairs with μk > μs |

## Scenarios to Demonstrate

- The physics demo: a block pushed across a table slides a little further than before and stops
- A block on a ramp tilted past its static angle: still, then suddenly sliding
- A sheet drawn from under an object: slowly it carries the object, quickly the object stays behind (the tablecloth trick)