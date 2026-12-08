---
title: "Surfaces that show their age: marble, stone, leather and cloth detail, parallax depth and weathering"
mode: ui
createdAt: "2026-12-08T00:11:45Z"
source: manual
dependsOn: ["layered-surfaces-varnish-clearcoat-velvet-sheen-brushed-metal-anisotropy-and-rough-metals-that-keep-their-brightness"]
---

## Summary

Even with a perfect reflectance model, a surface looks fake if it is perfectly clean and perfectly uniform. Real objects carry their history: varnish worn through on the arms of a chair, fingerprints on brass, dust settled on the tops of shelves and not the sides, rust in the crevices of cast iron, scuffs on floorboards along the walking path, marble veins and granite crystals. `simbiguity-texture` today has seven presets (oak, walnut, floorboards, plaster, damask, brass, tarnished brass) producing albedo, metal/rough and normal maps. This plan adds **procedural micro-detail and weathering**: new material recipes (marble, granite, slate, leather grain, cloth weave, brushed metal, rust), a **height/parallax** map so grooves and grout have depth, an **ambient-occlusion** channel, and physically motivated **wear layers** — dust by surface up-facing and exposure, edge wear by curvature, fingerprints and smudges as roughness breakup — driven by plain numbers (age in years, handling) so scenes can age.

## Key Decisions

- **Wear is placed by geometry, not painted**: dust uses the up-facing normal and a sheltering term (the same AO), edge wear and rust use mesh curvature computed in `simbiguity-geometry` per vertex, so any imported model ages plausibly.
- **Rates come from cited sources where they exist** (e.g. household dust deposition of the order of µg/cm²/day; ISO 9223 atmospheric corrosion categories for steel rust rate) so "50 years in a damp cellar" maps to a real thickness, which the metals plan's thin-film / roughness then renders.
- **Maps feed the new layer fields**: wear can thin a clearcoat (varnish worn through) and break up anisotropy, which is why this depends on the layered-surfaces plan.
- **Parallax occlusion mapping** in the shader with a fixed step count, height in a new map channel; no tessellation (WebGL2 has none).
- **Generation speed matters**: these recipes run at load; they use the SIMD helpers if the SIMD plan has landed but do not depend on it.

## Implementation

### 1. New recipes

**File**: `crates/simbiguity-texture/src/library.rs`

Add `Preset` entries Marble, Granite, Slate, Leather, Linen weave, BrushedSteel, Rust; each in its own module like `crates/simbiguity-texture/src/wood.rs` (e.g. `stone.rs`, `cloth.rs`, `leather.rs` — new). Catalog `texture` keys in `crates/simbiguity-materials/src/catalog.rs` point to them.

### 2. Height and AO channels

**File**: `crates/simbiguity-texture/src/maps.rs`

`MaterialMaps` gains height and AO; `crates/simbiguity-render/src/scene.rs` `Maps` gains `height` and `parallax_scale`; `site/js/shaders/pbr.frag` adds parallax occlusion mapping.

### 3. Weathering

**New file**: `crates/simbiguity-texture/src/weathering.rs`

`dust`, `edge_wear`, `rust_spread`, `fingerprints`, `scuffs_along(path)` producing masks that modify albedo, roughness, clearcoat and height. Curvature helper in `crates/simbiguity-geometry/src/measure.rs`.

### 4. Demo

**File**: `site/demos/material-library/demo.js`

An "age" slider (new → 100 years) and environment picker (dry room / damp cellar / outdoors) applied to a chair, a brass lamp and a cast-iron pan.

## Reused existing code

- `Noise` and `grain` from `crates/simbiguity-texture/src/noise.rs` and `crates/simbiguity-texture/src/wood.rs`
- `normal` map helpers from `crates/simbiguity-texture/src/normal.rs`
- `MaterialMaps` from `crates/simbiguity-texture/src/maps.rs`
- `apply_finish`, `apply_wetness` from `crates/simbiguity-materials/src/modifiers.rs`
- clearcoat and anisotropy fields from the layered-surfaces plan

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `dust_zero_on_downward_faces` | 0 | 1e-9 | required | normal pointing down |
| `sphere_curvature_is_one_over_radius` | 2.0 | ±2% | required | r = 0.5 m icosphere |
| `textures_deterministic_for_seed` | 0 | 0 | required | byte-identical maps for same seed |
| `marble_512_generation_time` | ≤ 150 ms | — | advisory | native release |

## Scenarios to Demonstrate

- Same oak chair new, 10 years, 100 years (worn varnish on arms)
- Brass lamp with fingerprints and tarnish in crevices
- Cast-iron pan rusting in a damp cellar vs dry room
- Marble and granite tiles with parallax grout
- A dusty shelf top vs its clean sides