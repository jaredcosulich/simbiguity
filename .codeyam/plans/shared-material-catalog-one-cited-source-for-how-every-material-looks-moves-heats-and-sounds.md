---
title: "Shared material catalog: one cited source for how every material looks, moves, heats and sounds"
mode: backend
createdAt: "2026-12-06T15:01:20Z"
source: manual
---

## Summary

A real material is more than its look. Oak has a colour and a roughness, but also a density, a friction against other surfaces, a heat conductivity and a way of absorbing sound. Today each queued plan keeps its own table: the heat plan its own material list, the acoustics plan its own absorption values, the rigid-body plan its own friction, the texture plan its own looks. Built that way, a program using several engines would get several slightly different oaks, and a floor could look polished but sound and slide like carpet. This plan adds one shared, cited material catalog, `simbiguity-materials`, so every engine, and any program that builds worlds from them, reads the same oak. It is data, not logic, and every number names its source, so the model-cards plan can show learners where each value comes from.

## Key Decisions

- **A data-only crate in the foundation layer.** It sits beside `simbiguity-math`, depends on nothing else, and contains tables plus a few small derived helpers. Because it's foundation data rather than an engine, any engine may depend on it without breaking the "engines never depend on each other" rule.
- **One entry per material, every domain on it:**
  - **Look:** linear base colour (albedo), roughness, metalness, index of refraction, and which procedural texture recipe to use
  - **Mechanics:** density and a friction coefficient, plus a table of measured pairs (such as steel on steel, or rubber on concrete) that overrides the combining rule where data exists
  - **Heat:** conductivity, specific heat and emissivity
  - **Sound:** absorption coefficients by octave band (125 Hz to 4 kHz) and transmission loss for walls and doors
  - **Sources:** a citation for every number
- **Finishes and conditions as documented modifiers**, not duplicate entries. Polished, raw and worn change roughness and friction. Wet darkens colour, lowers roughness and lowers friction, so the weather plan can make a garden path slippery and glossy from one number.
- **Stable ids for programs that use the engines, and for Blender.** Each material has a stable string id (`oak`, `brick`, `brass`). The Blender import plan maps a `.glb` material named `oak` to this entry, and a program building a world can name materials by id.
- **Start with about 25 materials** that cover an old house and garden: oak, pine, walnut, brick, lime plaster, concrete, marble, granite, slate, window glass, brass, copper, cast iron, steel, silver, wool carpet, cotton, linen, leather, paper, porcelain, rubber, water, air and soil. Adding one is a single table entry with sources.

## Implementation

### 1. The crate

**New file**: `crates/simbiguity-materials/src/lib.rs`

`#![no_std]`, no dependencies except `simbiguity-math` if a helper needs it, a `MaterialError` enum, and the `Material` record with units in every field's doc comment. Module docs explain what albedo, roughness, conductivity and absorption mean for a learner.

### 2. The catalog

**New file**: `crates/simbiguity-materials/src/catalog.rs`

The entries, each with its citations, plus lookup by id. Keep the sources in one place so a reviewer can check them.

### 3. Pairs, finishes and conditions

**New file**: `crates/simbiguity-materials/src/modifiers.rs`

The measured friction-pair table and the documented combining rule for unmeasured pairs, plus the finish and wetness modifiers.

### 4. Derived helpers

**New file**: `crates/simbiguity-materials/src/derived.rs`

Small, tested helpers that other crates would otherwise each rewrite: Fresnel reflectance at normal incidence from the index of refraction, thermal diffusivity, mass from volume, and Sabine absorption area from surface area.

### 5. Register the crate

**File**: `crates/simbiguity/Cargo.toml`

Add a `materials` umbrella feature and a `capabilities.toml`. If the architecture plan has landed, add the crate to its layer table as foundation data, beside `simbiguity-math`. If it hasn't, that plan registers it.

## Reused existing code

- `sqrt` and `exp` in `crates/simbiguity-math/src/float.rs`, if a helper needs them
- The `Material` struct in `crates/simbiguity-render/src/scene.rs`, whose look fields the catalog's look data will drive once the physically based materials plan extends it

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `glass_reflects_four_percent_head_on` | 0.04 | ±1e-9 | required | F0 = ((n − 1)/(n + 1))², n = 1.5 |
| `water_reflects_two_percent_head_on` | 0.0204 | ±1e-4 | required | n = 1.333 |
| `cubic_metre_of_water_has_a_mass_of_a_tonne` | 1000 kg | ±1e-9 | required | density × volume |
| `wet_surface_is_darker_and_smoother` | 1 | exact | required | 1 = darker albedo and lower roughness than dry, for every non-metal |
| `every_number_has_a_source` | 0 missing | exact | required | no property without a citation |
| `ids_are_unique_and_stable` | 0 duplicates | exact | required | |

## Tests

- `albedos_are_physically_plausible`: every base colour lies between about 0.02 and 0.95, since no real surface reflects more or less diffuse light than that.
- `measured_pair_overrides_the_combining_rule`: steel on steel uses its measured friction, not the combined value.

## Scenarios to Demonstrate

- A catalog page on the site: each material as a swatch with its properties and sources
- Oak, marble and wool side by side, showing how they differ in look, friction, heat and sound
- One floor, dry and wet