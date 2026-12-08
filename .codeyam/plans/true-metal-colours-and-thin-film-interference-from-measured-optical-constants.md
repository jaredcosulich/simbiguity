---
title: "True metal colours and thin-film interference from measured optical constants"
mode: ui
createdAt: "2026-12-08T00:11:29Z"
source: manual
dependsOn: ["reference-renderer-for-every-material-mesh-path-tracing-ggx-importance-sampling-and-a-photo-mode"]
---

## Summary

Gold, copper and brass get their colour from how electrons in the metal absorb light, which differs at every wavelength; that is why gold looks warm head-on and nearly white at a grazing angle, and why polished copper's reflections turn pinkish. Today a metal is one RGB "reflectance at normal incidence" tinted by Schlick's approximation, which gets the angle dependence of coloured metals visibly wrong. Separately, the most striking real-world colours that no pigment makes — tempered steel's straw-to-blue heat tint, the rainbow on a soap bubble or an oil film on a puddle, the bloom on old glass — come from **thin-film interference**. This plan adds measured **complex refractive indices** (n + ik, per wavelength) for the catalog metals, the exact conductor Fresnel equations computed spectrally and baked to RGB, and an **Airy thin-film** layer driven by a film thickness, so metals, tarnish and films show the right colours at every angle.

## Key Decisions

- **Spectral in Rust, RGB on the GPU.** Fresnel is computed over the `simbiguity-colour` `Spectrum` bands (it already carries CIE matching and D65), then integrated to linear RGB. For live rendering the result is baked per material into a small `F(θ)` lookup (or Gulbrandsen 2014's artist-friendly edge-tint `F₀`/`F₈₂` fit, as Hoffman 2019 recommends) so the shader cost is one texture fetch.
- **Exact conductor Fresnel** (Born & Wolf) with unpolarised averaging, not Schlick. Schlick stays the dielectric fallback.
- **Cited optical constants** (Johnson & Christy 1972 for Au, Ag, Cu; Rakić 1998 for Al; Querry/Palik for Fe and brass approximations), stored in `simbiguity-colour` beside the pigment data, at the existing band wavelengths. Values sit in the colour crate because they are spectral data, and `simbiguity-materials` refers to them by key (both are foundation layer).
- **Thin film by the Airy summation** (Belcour & Barla 2017 is the real-time reference; this plan does the plain spectral Airy sum in Rust and bakes per thickness into a 1D texture over thickness × angle). Oxide-on-steel uses Fe₃O₄/Fe₂O₃ indices so the temper colours fall out of thickness rather than being painted on.
- **Ties to time and heat**: tarnish/temper film thickness is a plain number, so the thermal engine (steel heated in a flame) or reaction rates can drive it from the bridge without engines depending on each other.

## Implementation

### 1. Optical constants and Fresnel

**File**: `crates/simbiguity-colour/src/spectrum.rs`

Add a complex-index table type and `conductor_fresnel(n, k, cosθ)`, `dielectric_fresnel(n, cosθ)` (exact, polarisation-averaged), and `thin_film_reflectance(n_film, thickness_nm, n_base, k_base, cosθ)`. Data for gold, silver, copper, aluminium, iron, brass, chromium in a new `crates/simbiguity-colour/src/metals.rs` (new).

### 2. Baking to RGB for the renderer

**File**: `crates/simbiguity-render/src/brdf.rs`

`metal_fresnel_lut(metal) -> Texture` and `thin_film_lut(film) -> Texture`; `scene::Material` gains an optional `fresnel_lut: Option<TextureId>` and `film_thickness_nm`. Port the fetch into `site/js/shaders/pbr.frag`. The path tracer evaluates the spectral Fresnel directly.

### 3. Catalog

**File**: `crates/simbiguity-materials/src/catalog.rs`

Metals (brass, copper, steel, silver, cast-iron, plus new gold, aluminium, chromium) reference their optical-constant key; their RGB albedo becomes derived from it, with a test that the derived value matches the cited one within tolerance.

### 4. Demo

**File**: `site/demos/materials/demo.js`

A metal picker and a "film thickness / temper" slider (0–400 nm) on a polished steel sphere showing straw → bronze → purple → blue.

## Reused existing code

- `Spectrum`, `Spectrum::d65`, band wavelengths and CIE conversion from `crates/simbiguity-colour/src/spectrum.rs` and `crates/simbiguity-colour/src/cie.rs`
- `fresnel_f0` from `crates/simbiguity-materials/src/derived.rs`
- `schlick_f` from `crates/simbiguity-render/src/brdf.rs`
- `Texture` from `crates/simbiguity-render/src/scene.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `conductor_fresnel_gold_550nm_normal` | 0.788 | ±0.002 | required | n = 0.43, k = 2.46: ((n−1)²+k²)/((n+1)²+k²) |
| `dielectric_fresnel_glass_normal` | 0.04 | ±1e-6 | required | n = 1.5 |
| `dielectric_brewster_angle_p_is_zero` | 56.31° | ±0.01° | required | n = 1.5, arctan 1.5 |
| `conductor_fresnel_grazing_is_one` | 1.0 | ±1e-6 | required | cos θ = 0 |
| `soap_film_first_bright_reflection_wavelength` | 532 nm | ±2 nm | required | n = 1.33, d = 100 nm, λ = 4nd |
| `gold_rgb_from_spectra_matches_catalog` | 0 | ≤ 0.03 | target | per-channel difference |

## Scenarios to Demonstrate

- Gold, copper, silver, aluminium spheres head-on and at grazing angle
- Steel temper slider from bright to straw to blue
- Soap bubble / oil-on-water film with thickness varying across the surface
- Old brass vs polished brass with a thin oxide film