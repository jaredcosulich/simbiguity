---
title: "Colour science: spectra, historical pigments, paint mixing and metamerism"
mode: ui
createdAt: "2026-12-06T15:34:56Z"
source: manual
---

## Summary

Colour is physics before it is RGB: a surface reflects some of each wavelength, a light emits some of each wavelength, and the eye integrates the product. simbiguity works in RGB, which is fine until the light changes. Under candle or tungsten light, two paints that look identical by day can look different, and the reverse (metamerism); a faded painting's original colour can be worked out only from its pigments; a filament or a star's colour follows from its temperature. This plan adds `simbiguity-colour`: spectra sampled across the visible range, standard illuminants and blackbodies, the CIE 1931 observer, colour difference (ΔE 2000), reflectance spectra for about 20 historical artists' pigments, Kubelka–Munk paint mixing, and an 8-band spectral shading mode in the renderer so metamerism really shows on screen. It underpins a painter's room whose hidden picture appears only in lamplight, a pigment cabinet, star colours, and faded paintings in the House of Ambiguity.

## Key Decisions

- **A foundation-layer crate of colour data and colour maths**, beside `simbiguity-math` and `simbiguity-materials`. The renderer, the sky crate (sky and star colour), the circuits engine (filament colour) and games may all depend on it. It depends on `simbiguity-math` only.
- **Spectra at 5 nm from 380 to 780 nm** (81 samples): CIE 1931 2° colour-matching functions, illuminants A and D65 from the CIE tables, Planck's law for any blackbody, and conversion to XYZ, xy, CIELAB and linear sRGB. Every table cites its source.
- **Historical pigments from open measured data.** Reflectance spectra for lead white, chalk, vermilion, red ochre, madder lake, Indian yellow, yellow ochre, lead-tin yellow, verdigris, green earth, emerald green, viridian, natural ultramarine, smalt, azurite, indigo, Prussian blue, bone black and two or three more. Data from open spectral databases of historical pigments (FORS reflectance spectra), each with its source and the binder it was measured in. Pigment ids are stable strings, so `simbiguity-materials` can name a paint's pigments.
- **Kubelka–Munk two-constant mixing** (absorption K and scattering S per pigment) for paints and glazes, with tinting strength. This is the textbook model of paint, and it predicts why blue plus yellow paint gives a dull green.
- **ΔE 2000 for "do these look the same?"**, with the usual reading: below 1 is invisible, above 5 is obvious.
- **8-band spectral shading in the renderer, opt-in per material.** Full spectral rendering is too slow for 60 fps; plain RGB cannot show metamerism. Lights and flagged materials carry 8 band values derived from the 5 nm data, the shader multiplies band by band, and the frame converts to linear sRGB at the end. Unflagged materials stay RGB. A test checks 8 bands against the full 5 nm computation.
- **Blackbody colour lives here.** If the tungsten-bulb plan has already added `crates/simbiguity-render/src/blackbody.rs`, move that function into this crate and have the renderer call it. If not, the tungsten plan uses this crate's function.

## Implementation

### 1. The crate and the standard data

**New file**: `crates/simbiguity-colour/src/lib.rs`
**New file**: `crates/simbiguity-colour/src/spectrum.rs`
**New file**: `crates/simbiguity-colour/src/cie.rs`

`#![no_std]` + `alloc`, a `ColourError` enum, the `Spectrum` type, illuminants, Planck's law, colour-matching functions and the conversions. Module docs teach why two different spectra can look the same.

### 2. Difference and appearance

**New file**: `crates/simbiguity-colour/src/difference.rs`

CIELAB, ΔE 2000, and a chromatic-adaptation transform (Bradford), so a white page reads as white under lamplight once the eye has adapted.

### 3. Pigments and paint

**New file**: `crates/simbiguity-colour/src/pigments.rs`
**New file**: `crates/simbiguity-colour/src/paint.rs`

The pigment table and Kubelka–Munk mixing: mix by weight, apply a layer over a ground, and fade by a fraction (the reaction-rates plan supplies how much fades over time).

### 4. Spectral shading in the renderer

**File**: `crates/simbiguity-render/src/scene.rs`
**File**: `crates/simbiguity-render/src/brdf.rs`

An optional 8-band spectrum on `LightSource` and on materials, the band-by-band shading path, and the conversion to linear sRGB. Register `simbiguity-colour` in the umbrella crate (feature `colour`) and in the architecture layer table as foundation data, if that plan has landed.

### 5. Demo and model card

A "same or different?" demo: two paint swatches mixed to match under a lamp, a dial that moves the light from candle to tungsten to daylight, and the ΔE readout. The capabilities manifest states the assumptions (2° observer, diffuse surfaces, no fluorescence, 8 bands in the renderer).

## Reused existing code

- `exp` and `pow`-style helpers in `crates/simbiguity-math/src/float.rs` for Planck's law
- `LightSource` and its `color` tint in `crates/simbiguity-render/src/scene.rs`
- `brdf` in `crates/simbiguity-render/src/brdf.rs`, which gains the band-wise path
- `mix3` in `crates/simbiguity-texture/src/lib.rs` stays for RGB textures; pigments do not replace it

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `d65_white_point_x` | 0.3127 | ±0.0005 | required | y = 0.3290 in `d65_white_point_y` |
| `d65_white_point_y` | 0.3290 | ±0.0005 | required | |
| `illuminant_a_x` | 0.4476 | ±0.0005 | required | |
| `illuminant_a_y` | 0.4074 | ±0.0005 | required | |
| `blackbody_2856_k_matches_illuminant_a` | 0 | ±0.001 | required | xy distance |
| `d65_white_is_srgb_white` | 1.0 | ±0.005 | required | each linear channel |
| `kubelka_munk_k_over_s_at_half_reflectance` | 0.25 | ±1e-12 | required | (1−R)²/2R, R = 0.5 |
| `metameric_pair_matches_under_lamp` | ≤ 1.0 | — | required | ΔE00 under 2200 K |
| `metameric_pair_differs_in_daylight` | ≥ 5.0 | — | required | same pair under D65 |
| `eight_bands_track_full_spectrum` | ≤ 2.0 | — | target | worst ΔE00 over the pigment set under A and D65 |
| `spectral_shading_cost_at_1440p` | ≤ 1.0 ms | — | advisory | reference machine, 8 lights |

## Scenarios to Demonstrate

- Two greens that match under candlelight and split apart in daylight
- Ultramarine plus lead-tin yellow mixed in steps, showing the dull green Kubelka–Munk predicts
- The colour of a blackbody from 1500 K to 10 000 K, with filament and star examples marked
- A vermilion swatch darkened by a fading fraction