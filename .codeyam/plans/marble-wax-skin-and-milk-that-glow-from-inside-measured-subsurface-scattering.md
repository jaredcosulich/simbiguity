---
title: "Marble, wax, skin and milk that glow from inside: measured subsurface scattering"
mode: ui
createdAt: "2026-12-08T00:11:44Z"
source: manual
dependsOn: ["reference-renderer-for-every-material-mesh-path-tracing-ggx-importance-sampling-and-a-photo-mode", "glass-and-water-you-can-see-through-refraction-frosted-glass-absorption-by-thickness-and-dispersion"]
---

## Summary

Marble, candle wax, skin, milk, jade, porcelain, soap, leaves and fruit all glow softly from inside because light enters them, wanders, and comes out somewhere else. Rendered as plain diffuse surfaces (as every material is today) they look like painted plaster: the marble bust is chalky, the candle beside the flame shows no warm glow through its sides, and a hand in front of a lamp has no red rim. This plan adds **subsurface scattering** grounded in measured scattering and absorption coefficients: the reference path tracer does it exactly with a volumetric random walk, and the live renderer approximates it with Burley's normalised diffusion profile as a screen-space blur plus a thin-object transmission term for back-lit edges.

## Key Decisions

- **Physical parameters, not artistic ones.** Each material stores a mean free path per RGB channel and a single-scattering albedo, taken from measured data (Jensen et al. 2001 table for marble, skim milk, whole milk, ketchup, skin; Donner & Jensen for skin layers), converted to the Burley profile parameters with Christensen & Burley 2015's fit. Artists' "SSS colour + radius" is derived, never stored.
- **Reference: random-walk SSS** (Chiang, Kutz & Burley 2016 approach) inside closed meshes in the path tracer, with the Henyey–Greenstein phase function. This is the ground truth the live pass is measured against.
- **Live: separable screen-space diffusion** (Jimenez et al. 2015) of the diffuse lighting only, masked to SSS materials, plus a thickness-based transmission term (Barré-Brisebois & Bouchard 2011) so thin parts glow when back-lit. Cost is paid only where SSS materials are on screen (same rule as bloom: cheap when nothing needs it).
- **Wax couples to the flames engine at the bridge**: a candle's lit-from-inside look is the same model with the flame as the light source inside the mesh; no engine dependency.

## Implementation

### 1. Profiles and conversions

**New file**: `crates/simbiguity-render/src/subsurface.rs`

`burley_profile(r, d)`, `burley_cdf_inverse` for importance sampling radii, `albedo_from_mfp` (Christensen–Burley), and Henyey–Greenstein `hg_phase`, `hg_sample`.

### 2. Path tracer random walk

**File**: `crates/simbiguity-render/src/pathtrace.rs`

A `Subsurface { sigma_s, sigma_a, g }` variant of the BSDF enum that, on refraction into the mesh, walks with exponential free-flight sampling until it exits.

### 3. Live pass

**New file**: `site/js/shaders/sss.frag`

Separable profile blur of a diffuse-only buffer, stencilled to SSS nodes; `crates/simbiguity-render/src/frame.rs` encodes the pass only when an SSS node is visible; `scene::Material` gains `subsurface` (mean free path RGB, scale) and `thickness` (from mesh or a constant).

### 4. Catalog

**File**: `crates/simbiguity-materials/src/catalog.rs`

Marble and porcelain get measured scattering; add candle wax, skin, milk, jade, soap with sources.

## Reused existing code

- `cosine_direction`, `basis`, `radiance` from `crates/simbiguity-render/src/pathtrace.rs`
- the BSDF enum, furnace harness and photo mode from the reference-renderer plan
- the dielectric boundary (refract + Fresnel) from the glass and water plan
- `Rng` from `crates/simbiguity-core/src/rng.rs`
- the cost-only-when-visible pattern of `crates/simbiguity-render/src/bloom.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `burley_profile_integrates_to_one` | 1.0 | ±1e-3 | required | ∫ R(r) 2πr dr |
| `hg_phase_normalised` | 1.0 | ±1e-3 | required | ∫ p dω over the sphere, g = 0.8 |
| `hg_mean_cosine_is_g` | 0.8 | ±1e-3 | required | g = 0.8 |
| `non_absorbing_slab_conserves_energy` | 1.0 | ±0.01 | required | reflected + transmitted, σ_a = 0, random walk |
| `semi_infinite_albedo_matches_christensen_burley` | 0 | ≤ 2% | target | random walk vs fit, single-scatter albedo 0.9 |
| `sss_pass_cost_zero_without_sss_nodes` | 0 | — | required | no SSS commands encoded |

## Scenarios to Demonstrate

- Marble bust under a spotlight: soft shadow terminator vs the old chalky look
- A lit candle: warm glow through the wax sides
- A hand / ear back-lit by a lamp (thin transmission)
- Glass of milk vs glass of water side by side (with the glass plan)
- Scene with no SSS materials: pass skipped