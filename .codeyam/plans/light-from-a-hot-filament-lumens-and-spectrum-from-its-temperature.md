---
title: "Light from a hot filament: lumens and spectrum from its temperature"
mode: backend
createdAt: "2026-12-07T15:32:34Z"
source: manual
---

## Summary

A tungsten filament gives off light the way a real one does: how many lumens and what colour of light, computed from its temperature. Today the filament model (`crates/simbiguity-circuits/src/filament.rs`) gives a bulb's temperature, resistance and total radiated watts, but not how much of that is *visible* light. A program that wants the lamp's lumens for the renderer, or lux on a page, has to assume a fixed efficacy such as 10 lm/W. That is roughly right only near full brightness. Most of a dim filament's output is infrared: by the blackbody estimates under Acceptance Values, a filament at 2000 K gives about a tenth as many lumens per watt as one at 2800 K. This plan adds luminous flux and an 8-band spectrum from filament temperature, so a dimmed lamp is as dim and as orange as a real one. The first consumer is the House of Ambiguity's Painter's Room, whose lamp puzzle is solved by lux on a page and whose portrait puzzle depends on a dim lamp's spectrum (metamerism). It also gives simbiguity's own renderer a physically sourced light for any bulb.

## Key Decisions

- **Photometry belongs in colour.** `simbiguity-colour` (layer 1) already has Planck's law, the CIE 1931 observer (whose ȳ is the eye's daylight sensitivity V(λ)) and the 8 render bands. A new `photometry` module adds luminous efficacy and flux for any spectral power, using 683 lm/W at 555 nm. Engines use it; it knows nothing about bulbs.
- **Tungsten's emissivity is real data.** Tungsten is not grey: its emissivity is about 0.45 in the visible and falls into the infrared, which is why a filament is somewhat more efficient than a blackbody at the same temperature. The filament module carries a cited spectral emissivity table (de Vos 1954, *Physica* 20, 690; Larrabee 1959, *JOSA* 49, 619) with its temperature dependence held fixed, as a stated simplification.
- **Lumens come from the watts the model already radiates.** `light(rated_v, rated_p, kelvin)` takes `radiated_power(kelvin)` (already calibrated to the rated power) and multiplies it by the filament's luminous efficacy at that temperature. The two numbers stay consistent by construction, and a warming filament's light follows `step_kelvin` with no extra state.
- **Circuits may now use colour.** The architecture allows an engine to depend on the foundation layer. `simbiguity-circuits` gains a dependency on `simbiguity-colour`, staying `no_std + alloc`.
- **The spectrum is given as render bands.** `FilamentLight` carries `bands: Bands`, the relative spectral power in simbiguity-render's 8 bands, so a program can hand it straight to a spectral light. It also carries `lumens`, `efficacy` (lm/W) and the existing glow colour.
- **Stated simplifications:** a bare filament in vacuum (the glass envelope's infrared absorption and heat lost through the leads are ignored), and emissivity independent of temperature. The model card says so, with the range it holds for (1000–3400 K).
- **New API, nothing breaks.** Only additions, so this is a patch release (0.1.1) under the versioning policy.

## Implementation

### 1. Photometry

**New file**: `crates/simbiguity-colour/src/photometry.rs`

`luminous_efficacy(spectral: impl Fn(f64) -> f64) -> f64` (lm per watt of total radiant power, integrating radiant power over 100 nm – 50 µm and visible power over 360–830 nm with ȳ from the existing CIE table), `blackbody_efficacy(kelvin)`, and `bands_of(spectral)`. Export from `crates/simbiguity-colour/src/lib.rs`.

### 2. Filament light

**New file**: `crates/simbiguity-circuits/src/filament_light.rs`
**File**: `crates/simbiguity-circuits/src/filament.rs`
**File**: `crates/simbiguity-circuits/Cargo.toml`

The tungsten emissivity table with citations, `FilamentLight { lumens, efficacy, bands, rgb }`, and `light(rated_voltage, rated_power, kelvin) -> FilamentLight`. A filament at room temperature gives zero lumens. Add the dependency on `simbiguity-colour`.

### 3. Bridge, docs and records

**File**: `crates/simbiguity-circuits-wasm/src/lib.rs`
**File**: `site/docs/browser-api.md`
**File**: `CHANGELOG.md`

A per-bulb lumens readout from the circuits bridge, documented in the browser API guide (kept in step by `cargo test -p xtask bridge_api`). Add a model card entry in the capabilities registry (`xtask/src/capabilities.rs`) whose `proves` entries name the new tests, and an Unreleased **Added** entry in the CHANGELOG.

### 4. Show it

**File**: `site/demos/hello-circuit/readouts.js`

The hello-circuit demo's bulb readouts gain lumens and lm/W beside the filament temperature, so the collapse in efficacy is visible as the voltage is turned down.

## Reused existing code

- `planck_relative` and `cie_xyz_bar` in `crates/simbiguity-colour/src/blackbody.rs`
- `Bands`, `BANDS` and `BAND_EDGES_NM` in `crates/simbiguity-colour/src/bands.rs`
- `radiated_power`, `steady_kelvin` and `step_kelvin` in `crates/simbiguity-circuits/src/filament.rs`
- The render light units (lumens, candela) documented in `crates/simbiguity-render/src/scene.rs`, and spectral lights in `crates/simbiguity-render/src/spectral.rs`
- Nothing equivalent exists: no lumens, luminous flux or efficacy anywhere outside `simbiguity-chemistry`'s flames (searched every crate's `src`).

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `blackbody_efficacy_peaks_near_6600_k` | 95 lm/W | ±3% | required | the textbook maximum for a blackbody, reached near 6600 K |
| `blackbody_efficacy_at_2800_k` | 14.8 lm/W | ±5% | target | numerical estimate with a Gaussian V(λ); the CIE table may move it slightly |
| `blackbody_efficacy_at_2000_k` | 1.58 lm/W | ±8% | target | same estimate |
| `dim_filament_gives_a_tenth_the_light_per_watt` | 0.107 | ±10% | target | efficacy at 2000 K ÷ at 2800 K |
| `tungsten_beats_a_blackbody_at_the_same_temperature` | > 1.0 | — | required | tungsten efficacy ÷ blackbody efficacy at 2800 K |
| `cold_filament_gives_no_light` | 0 lm | exact | required | at room temperature, 293.15 K |
| `lumens_follow_the_warm_up` | 1 | exact | required | lumens rise monotonically along `step_kelvin` from switch-on |

## Scenarios to Demonstrate

- The hello-circuit demo's bulb at rated voltage: about 2800 K with its lumens and lm/W shown
- The same bulb at half voltage: much lower lm/W, glowing orange
- Switch-on: lumens climbing as the filament warms over about a tenth of a second