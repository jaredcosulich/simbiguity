---
title: "Sand, gravel and soil that pile, pour and hold footprints"
mode: ui
createdAt: "2026-12-08T00:28:31Z"
source: manual
---

## Summary

Sand, gravel, soil, sugar and grain are neither solids nor liquids: they pile into cones at a fixed slope, flow through an hourglass at a steady rate whatever the height above, hold a footprint, and avalanche when tipped too far. simbiguity can simulate rigid bodies, cloth and liquid but not grains. This plan adds **granular materials** to `simbiguity-physics` as position-based particles with Coulomb friction between grains (Macklin et al. 2014, *Unified Particle Physics*), validated against two classic experiments — the **angle of repose** of a poured pile and **Beverloo's law** for the flow rate out of a hole — plus a height-field "deformable ground" mode for footprints and wheel ruts in sand and soil that costs almost nothing over large areas.

## Key Decisions

- **Particles via XPBD**, reusing the cloth solver's machinery: contact constraints between grains, static/kinetic friction applied as position corrections (Macklin 2014 §6), and a spatial hash for neighbours. Grain friction comes from the catalog's friction values, so dry sand, wet sand (cohesion) and sugar differ by data, not code.
- **Cohesion for damp soil and wet sand** as a small tensile constraint scaled by moisture (a plain number, which the moisture plan's engine can supply through a bridge), so a sandcastle stands when damp and slumps when dry.
- **Height-field mode** for wide areas: the ground stores a height per cell; a foot or wheel pushes material down and to the sides, and any slope steeper than the angle of repose slumps (the same talus rule the terrain plan uses, written independently here because engines may not depend on each other).
- **Two-way with rigid bodies**: a dropped ball craters the pile, grains push the ball.

## Implementation

### 1. Granular particles

**New file**: `crates/simbiguity-physics/src/granular.rs`

`GrainSet` (positions, radii, material), spatial hash, contact + friction + cohesion constraints, coupling with rigid bodies through `crates/simbiguity-physics/src/world.rs`.

### 2. Deformable ground

**New file**: `crates/simbiguity-physics/src/ground_field.rs`

`GroundField::press(shape, pose)`, `relax()` with talus angle; collides with the character controller in `crates/simbiguity-physics/src/character.rs` so footprints follow the walker.

### 3. Catalog

**File**: `crates/simbiguity-materials/src/catalog.rs`

Add dry sand, wet sand, gravel, sugar with cited angle of repose, bulk density and Beverloo coefficient; soil gains its angle of repose.

### 4. View and demo

**File**: `crates/simbiguity-physics-view/src/lib.rs`

Grain instances for the renderer; demo with an hourglass, a sand pile and a beach patch you can walk on.

## Reused existing code

- XPBD projection from `crates/simbiguity-physics/src/xpbd.rs`
- `pair_friction` and `SurfaceFriction` from `crates/simbiguity-physics/src/surface.rs`
- `Bvh` from `crates/simbiguity-geometry/src/bvh.rs` for rigid-body coupling
- the character controller in `crates/simbiguity-physics/src/character.rs`
- `Instances` from `crates/simbiguity-render/src/scene.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `poured_dry_sand_angle_of_repose` | 34° | ±3° | required | μ = 0.67, 5 000 grains |
| `beverloo_flow_rate` | 0.0182 kg/s | ±10% | required | C = 0.58, ρ_b = 1500 kg/m³, D = 10 mm, d = 1 mm, k = 1.5: C·ρ_b·√g·(D−kd)^2.5 |
| `flow_rate_independent_of_fill_height` | 0 | ≤ 5% | required | relative change from full to quarter full |
| `granular_mass_conserved` | 0 | 0 | required | grain count over 10 s |
| `ground_field_volume_conserved_by_footprint` | 0 | ≤ 1e-9 | required | relative |
| `granular_deterministic` | 0 | 0 | required | native vs WASM |

## Scenarios to Demonstrate

- An hourglass running at a steady rate
- Sand poured into a cone, then the same with damp sand holding a steeper wall
- Walking on a beach leaving footprints
- A ball dropped into a pile making a crater