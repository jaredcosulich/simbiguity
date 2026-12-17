---
title: "Worlds full of real objects: scanned CC0 models with automatic levels of detail, furnished rooms and real rocks"
mode: ui
createdAt: "2026-12-17T14:08:33Z"
source: manual
dependsOn: ["photographic-surfaces-scanned-cc0-materials-1024-procedural-bakes-detail-maps-and-no-visible-tiling"]
---

## Summary

Fill the worlds with real objects. Hyper-real games convince largely through dense, varied, well-modelled content: cluttered rooms, rocks with real silhouettes, kerbs, skirting boards, bottles on shelves. Our house rooms are nearly bare, rocks are low-poly, and the GLB-to-`.sbmesh` importer (`xtask/src/import_mesh.rs`) has been used for one chair (`site/models/chair.sbmesh`). This plan builds a scanned CC0 model pipeline with automatic levels of detail and uses it to furnish the house and flagship room and to replace the landscape rocks.

## Key Decisions

- Import CC0 scanned and modelled assets (furniture, household objects, rocks, debris) through the existing GLB importer, extended to carry their scanned materials into the catalog from the scanned-materials plan.
- Generate a level-of-detail chain at import (edge-collapse simplification with error metric) so dense scans stay affordable; the renderer picks a level by projected size. Today LOD exists only for brass spheres.
- Place clutter procedurally with rules (on shelves, along walls, by use of the room) using the props kit, so rooms look lived-in without hand layout, and stay deterministic from a seed.
- Physics colliders come from the lowest LOD so simulations stay fast.

## Implementation

### 1. Importer upgrades

**File**: `xtask/src/import_mesh.rs`

Materials and UVs from GLB, tangents, LOD generation, collider export, license manifest entry.

### 2. LOD selection

**File**: `crates/simbiguity-render/src/cull.rs`

Screen-size LOD selection for any mesh with a chain, with dithered cross-fade to avoid popping.

### 3. Clutter placement

**File**: `crates/simbiguity-props`

Rule-based dressing of rooms (surfaces, density, categories) from a seed.

### 4. Content

Furnish the house rooms and flagship room; replace landscape rocks with scanned rocks scattered by slope.

## Reused existing code

- `xtask/src/import_mesh.rs`, `xtask/src/glb_write.rs`, `crates/simbiguity-render/src/sbmesh.rs`
- `crates/simbiguity-props` (procedural prop kit)
- `crates/simbiguity-render/src/cull.rs`, `crates/simbiguity-render/src/portals.rs` (culling)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `lod_chain_error_bound` | ≤ 1 px | — | target | screen-space error at the switch distance |
| `house_frame_p99_with_clutter` | ≤ 16.7 ms | — | advisory | reference machine |
| `clutter_placement_is_deterministic` | 0 | — | required | differences between two runs with the same seed |

## Scenarios to Demonstrate

- Each house room furnished and dressed
- Landscape with scanned rocks at close and far range, no visible LOD popping
- Same seed gives the same room twice