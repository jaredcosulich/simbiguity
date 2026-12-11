---
title: "Turbid engine: light through skin, blood, milk and wax, for fNIRS and for checking subsurface scattering"
mode: ui
createdAt: "2026-12-10T13:23:41Z"
source: manual
---

## Summary

A new engine, `simbiguity-turbid`, simulates light travelling through scattering, absorbing media: skin, blood, milk, wax, marble, fog. It gives the physics behind two things simbiguity needs. The first is functional near-infrared spectroscopy (fNIRS), one of the Universal Brain Model's five devices: light enters the scalp, wanders, and comes back carrying the oxygen level of the blood beneath. The second is the reference truth for the renderer's subsurface scattering, which today uses Burley's fitted profile and catalogued coefficients without a physical model to check them against. The engine covers the diffusion approximation, a seeded Monte Carlo photon tracer as ground truth, the modified Beer–Lambert law, and cited absorption spectra for oxy- and deoxyhaemoglobin, water and melanin. In the House of Ambiguity it drives "Light through a hand", from "The brain and the heart" in `ambiguity-house/docs/puzzle-brainstorm.md`: candlelight glows red through Mira's fingers, and two coloured lamps read the oxygen in her blood.

## Key Decisions

- **A calculator engine** (no time state; listed in `NOT_STEPPED` with that reason). Photon Monte Carlo is seeded and bounded, so results are deterministic.
- **Two models that check each other:**
  - Diffusion theory: effective attenuation μ_eff = √(3μa(μa + μs′)), the semi-infinite dipole solution for reflectance at distance ρ (Farrell, Patterson & Wilson 1992), mean photon path and differential pathlength factor.
  - Monte Carlo: Henyey–Greenstein scattering, Fresnel boundaries, layered slabs (scalp, skull, CSF, brain), photon weights. It is the ground truth the diffusion result must match away from the source.
- **Spectroscopy:** the modified Beer–Lambert law at two or more wavelengths, solved for changes in oxy- and deoxyhaemoglobin with `lu_solve`; a short-separation channel to subtract scalp signal (why the Universal Brain Model drops pairs closer than 15 mm).
- **Cited spectra 650–950 nm** for HbO₂, HbR (Prahl's compilation, omlc.org), water and melanin, kept in this crate because `simbiguity-colour` spectra stop at 780 nm. The overlap 650–780 nm is offered to colour for rendering skin.
- **Renderer cross-check:** a function returns the diffuse mean free path ℓ_d = 1/μ_tr from μa and μs′, and a test confirms it reproduces the catalogued skin and marble values in `simbiguity-materials`.
- **Errors:** `TurbidError` for negative coefficients, g outside (−1, 1), or singular wavelength sets.

## Implementation

### 1. The engine

**New file**: `crates/simbiguity-turbid/src/lib.rs`
**New file**: `crates/simbiguity-turbid/src/medium.rs` — μa, μs, g, μs′, refractive index; layers
**New file**: `crates/simbiguity-turbid/src/diffusion.rs`
**New file**: `crates/simbiguity-turbid/src/monte_carlo.rs`
**New file**: `crates/simbiguity-turbid/src/chromophores.rs` — cited spectra
**New file**: `crates/simbiguity-turbid/src/spectroscopy.rs` — modified Beer–Lambert, short channels
**New file**: `crates/simbiguity-turbid/src/error.rs`
**New file**: `crates/simbiguity-turbid/capabilities.toml`

### 2. Wiring

**File**: `Cargo.toml`
**File**: `crates/simbiguity/Cargo.toml`
**File**: `xtask/src/architecture_tests.rs` (`Layer::Engine`; `NOT_STEPPED` with reason)
**File**: `ARCHITECTURE.md`
**File**: `.codeyam/editor.json`

### 3. Bridge and demo

**New file**: `crates/simbiguity-turbid-wasm/src/lib.rs`
**New file**: `site/demos/turbid/index.html` (with `demo.js`, `state.js` and tests)

A slab seen from the side with photon paths drawn as they wander (a few hundred, seeded), the "banana" between a source and detector, and a slider for their separation. A head panel: raise oxygen in the brain layer and watch the 760 nm and 850 nm detector signals move in opposite directions. A hand panel: candlelight through a finger, red getting through and blue not.

### 4. Records

**File**: `CHANGELOG.md`
**File**: `xtask/src/capabilities.rs`

Model card. Assumptions: diffusion valid when μs′ ≫ μa and more than a few mean free paths from sources and boundaries; layered planar geometry; no fluorescence or polarisation. References: Prahl, optical absorption of haemoglobin (https://omlc.org/spectra/hemoglobin/), Farrell, Patterson & Wilson 1992 (https://doi.org/10.1118/1.596777), Jensen et al. 2001 (https://graphics.stanford.edu/papers/bssrdf/), Wang, Jacques & Zheng 1995, MCML (https://omlc.org/software/mc/).

## Reused existing code

- `Rng` from `crates/simbiguity-core/src/rng.rs` for photon sampling
- `Vec3` from `crates/simbiguity-math/src/vec.rs`; `sqrt`, `exp`, `ln` from `crates/simbiguity-math/src/float.rs`; `DenseMatrix` from `crates/simbiguity-math/src/mat.rs` and `lu_solve` from `crates/simbiguity-math/src/linsolve.rs`
- Catalogued scattering coefficients in `crates/simbiguity-materials/src/catalog_subsurface.rs` (`SKIN`, `MARBLE`, `MILK`), used by the cross-check test
- The renderer's Burley profile in `crates/simbiguity-render/src/subsurface.rs` (the consumer the cross-check protects; no dependency)
- Nothing equivalent exists: no diffusion-theory, Monte Carlo photon or Beer–Lambert code in `crates/` (searched for beer, lambert, photon, hemoglobin, haemoglobin, mu_eff).

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `effective_attenuation` | 0.17407 mm⁻¹ | ±0.1% | required | μa 0.01 mm⁻¹, μs′ 1 mm⁻¹ |
| `penetration_depth` | 5.745 mm | ±0.1% | required | 1/μ_eff for the same medium |
| `skin_mean_free_path_matches_catalog` | 3.67 mm | ±0.5% | required | Jensen Skin1 red: μa 0.032, μs′ 0.74 mm⁻¹ |
| `beer_lambert_round_trip` | 0 | ±1e-9 | required | known ΔHbO₂ and ΔHbR recovered from 760 and 850 nm |
| `haemoglobin_isosbestic_point` | 800 nm | ±15 | target | HbO₂ and HbR extinction curves cross |
| `diffusion_matches_monte_carlo` | ≤ 10% | — | target | reflectance at ρ = 10–30 mm, semi-infinite medium |
| `short_channel_sees_only_scalp` | ≥ 0.9 | — | target | fraction of an 8 mm channel's sensitivity in the scalp and skull layers |
| `same_seed_same_photons` | 1 | exact | required | bit-identical rerun |

## Scenarios to Demonstrate

- A thin finger in front of a candle: red through, blue absorbed
- Source and detector moved apart: the banana dives deeper and the signal falls
- A burst of brain activity: oxygenated rises, deoxygenated falls, the two lamps disagree in the right way
- Milk against marble against skin: three glows from the same light