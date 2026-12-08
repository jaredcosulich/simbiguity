---
title: "Glass and water you can see through: refraction, frosted glass, absorption by thickness and dispersion"
mode: ui
createdAt: "2026-12-08T00:11:29Z"
source: manual
dependsOn: ["reference-renderer-for-every-material-mesh-path-tracing-ggx-importance-sampling-and-a-photo-mode"]
---

## Summary

Glass, water and gems are the materials people instantly recognise as fake. Today a see-through object is just `alpha < 1`, drawn back to front and blended (`scene::Material::alpha`), so a glass of water does not bend what is behind it, a thick bottle is no greener at its edges than its middle, frosted glass is merely faded, and a window has no reflection that grows at a grazing angle. This plan adds physically based **transmission**: refraction by Snell's law, Fresnel-weighted reflection vs transmission (including total internal reflection), **rough refraction** for frosted and etched glass (Walter et al. 2007 microfacet transmission), **Beer–Lambert absorption** so colour deepens with thickness (green bottle glass, tea, sea water), and **dispersion** in the reference renderer so a prism or a cut crystal splits white light. Live, the browser does screen-space refraction of the scene behind; the photo mode and tests use the full path-traced answer, including caustics on the table.

## Key Decisions

- **Live: screen-space refraction with thickness.** Opaque scene first, then a transmission pass samples the opaque colour buffer at the refracted offset, blurred by roughness through the existing mip/bloom chain, attenuated by `exp(−σ_a·d)` with `d` from back-face depth (one extra depth pass for transmissive nodes). This is the Filament / Unreal approach; it misses refractions of off-screen objects, a limitation stated in the model card.
- **Reference: full dielectric BSDF** in the path tracer (smooth and rough, with Fresnel choice between reflect and refract, wavelength-sampled IOR from Cauchy coefficients for dispersion). That makes caustics and dispersion appear in photo mode, and gives the live pass something to be measured against.
- **Absorption is stated physically**: an attenuation colour at a reference distance (as glTF `KHR_materials_volume`), converted to σ_a per channel, cited per material (window glass, bottle glass, water, tea).
- **Water uses the same model**, so the liquid-water engine's free surface (`simbiguity-fluids` FLIP surface) renders as real water with no special case.
- **glTF import** maps `KHR_materials_transmission`, `KHR_materials_ior` and `KHR_materials_volume`, so Blender glass arrives as glass.

## Implementation

### 1. Dielectric formulas and BSDF

**File**: `crates/simbiguity-render/src/brdf.rs`

Add `refract`, `fresnel_dielectric_exact` (or reuse the colour crate's from the metals plan), `ggx_transmission`, `beer_lambert`, `cauchy_ior`. Add `Dielectric { ior, roughness, sigma_a, dispersion }` to the path tracer's BSDF enum in `crates/simbiguity-render/src/pathtrace.rs`.

### 2. Scene material and pass

**File**: `crates/simbiguity-render/src/scene.rs`

`Material` gains `transmission`, `ior`, `attenuation_color`, `attenuation_distance`. `crates/simbiguity-render/src/frame.rs` sorts transmissive nodes into a new pass after opaque, with a back-face thickness pre-pass; new commands in `crates/simbiguity-render/src/commands.rs`.

### 3. Shader

**New file**: `site/js/shaders/transmission.frag`

The refraction pass; `site/js/shaders/pbr.frag` gains the reflected Fresnel part for transmissive surfaces. The executor (`site/js/`) only binds the opaque colour/depth textures, no logic.

### 4. Catalog and import

**File**: `crates/simbiguity-materials/src/catalog.rs`

Glass and water get attenuation; add frosted glass, bottle glass, crystal (lead glass with dispersion), ice, diamond. Map the KHR extensions in `xtask/src/gltf.rs`.

### 5. Demo

**File**: `site/demos/materials/demo.js`

A glass-of-water preset on a table under a spotlight, with sliders for IOR, roughness and tint; photo mode shows the caustic.

## Reused existing code

- `schlick_f`, `ggx_d`, `visibility` from `crates/simbiguity-render/src/brdf.rs`
- `fresnel_f0` from `crates/simbiguity-materials/src/derived.rs` and `DEFAULT_DIELECTRIC_IOR` from `crates/simbiguity-materials/src/lib.rs`
- the BSDF enum, furnace harness and photo mode from the reference-renderer plan
- the bloom mip chain (`crates/simbiguity-render/src/bloom.rs`) for roughness blur
- `crates/simbiguity-optics/src/trace.rs` Snell's-law ray tracing, as the hand-checked comparison for refraction angles

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `snell_45_degrees_into_glass` | 28.13° | ±0.01° | required | n = 1.5 |
| `critical_angle_water` | 48.75° | ±0.01° | required | n = 1.333, arcsin(1/n) |
| `critical_angle_glass` | 41.81° | ±0.01° | required | n = 1.5 |
| `beer_lambert_one_centimetre` | 0.9048 | ±1e-4 | required | σ = 10 /m, d = 0.01 m → e^−0.1 |
| `clear_glass_slab_transmits_92_percent` | 0.9216 | ±0.002 | required | two faces at 4 % each, no absorption, ignoring multiple bounces |
| `rough_dielectric_furnace_conserves_energy` | 1.0 | ±0.02 | required | path-traced, roughness 0.5 |
| `live_refraction_matches_reference` | 0 | ≤ 5% | advisory | glass-of-water test view, mean pixel difference |

## Scenarios to Demonstrate

- A glass of water bending the stripes of a tablecloth behind it
- A thick green bottle, darker and greener at the edges
- Frosted vs clear window pane
- A prism / crystal in photo mode splitting white light, with a caustic on the table
- Looking up from under the water surface: total internal reflection