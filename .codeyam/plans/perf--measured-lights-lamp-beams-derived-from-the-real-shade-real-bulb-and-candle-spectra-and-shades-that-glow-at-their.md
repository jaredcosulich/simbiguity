---
title: "perf -- Measured lights: lamp beams derived from the real shade, real bulb and candle spectra, and shades that glow at their true brightness"
mode: ui
createdAt: "2026-12-21T21:21:49Z"
prefix: "perf"
order: 34
source: manual
---

## Summary

Lamps in the house and the flagship room still look like generic glowing blobs. In the house screenshot taken on 2026-12-21, each ceiling pendant's shade is a flat, evenly white cylinder. Its brightness is a fixed number (`Material::unlit(...).with_emissive(1.0)`) that has nothing to do with the 800 lm bulb inside. The walls get no bright edge where the light leaving the shade's open bottom stops. Every lamp in every scene uses the same hand-drawn `IesProfile::drum_shade()` curve. That includes the house pendants, the flagship's linen pendant and the flagship's green cased-glass brass desk lamp (a banker's lamp, whose hood should cut off almost all light above the desk). Every lamp colour is also a hand-picked RGB triple, such as `[1.0, 0.80, 0.54]` for the pendant and `[1.0, 0.62, 0.24]` for the chest candle.

After this plan, each lamp's light pattern is worked out from the fixture it sits in:
- The pool of light under a drum shade ends at the angle set by the shade's real radius and height. The pendant throws a bright-edged pool down the walls and a softer wash onto the ceiling.
- The fabric glows at the brightness its own transmission gives it, about 120 cd/m² for the house's 800 lm linen drum.
- The banker's lamp lights a tight pool on the desk and leaves the wall above dark.
- Colours come from real spectra: a 2700 K incandescent bulb, a phosphor-white LED and a sooty candle flame. That makes the candle visibly redder than the bulb, and it gives spectral surfaces the right answer under each lamp.

The profiles are computed by our own code. They are also published as plain IES LM-63 files that we wrote and release as CC0. No third-party photometry files are used, and a repo rule rejects any `.ies` file that lacks a licence entry.

## Key Decisions

- **Derive the profiles; don't download them.** Manufacturer IES files usually have unclear redistribution terms, and the public "sample" collections mix licences. A small, cited geometric luminaire model replaces the four hand-drawn curves:
  - a bulb at a known point inside a shade (a straight or tapered drum, or a cased-glass hood);
  - direct light through the open ends, cut off at `θc = atan(r / (h/2))`;
  - Lambertian transmission `τ` through the side wall, with projected area `2·r·h·sin θ`;
  - interreflection inside the shade, summed as the geometric series `ρ·(1 − f_open)`.

  Every assumption is stated in the module docs. The model's output is exported as LM-63 text that we write ourselves (`IesProfile::to_lm63`), checked in, and listed in a manifest as `CC0-1.0`, origin "derived by `crates/simbiguity-render/src/luminaire.rs`". A new repo rule rejects any `*.ies` file anywhere in the tree that is not in that manifest with an SPDX licence and a SHA-256. If a measured third-party file is ever vendored, it goes through the same manifest with its real licence.
- **Spectra live in `simbiguity-colour`, fixtures in `simbiguity-render`.** Render already depends on colour, and spectral lights already exist (`Scene::set_light_spectrum` sets a light's RGB tint from its 8 bands via `light_tint`). So "real bulb spectra" means three new spectrum constructors and one new CCT readout. No shader changes are needed. Simulation crates are not involved: render must not depend on `simbiguity-chemistry` or `simbiguity-circuits`. The candle is therefore an analytic soot spectrum, not a call into `Flame`.
  - **Incandescent:** Planck at the lamp's temperature (2700 K). This reuses `Spectrum::blackbody`. Tungsten's emissivity slope stays in `simbiguity-circuits::filament_light`, and the module docs note it shifts the CCT by about 1 % at most.
  - **Phosphor-white LED (Ohno 2005 model):** a blue InGaN Gaussian (peak 450 nm, FWHM 20 nm) plus a broad YAG:Ce phosphor Gaussian (peak 555–600 nm, FWHM about 120 nm). The blue-to-phosphor ratio and the phosphor peak are solved by bisection so the light hits the requested CCT on the Planckian locus.
  - **Candle:** soot radiating as a grey-ish body at 1850 K, with Hottel–Broughton emissivity `ε ∝ λ^−1.39` (Hottel & Broughton 1932).
  - **CCT readout:** McCamy 1992 cubic in `(x, y)`. Hand check for illuminant A (x 0.44757, y 0.40745): n = −0.52141, CCT = 2857 K.
- **Shade glow in real units.** The shade material's emissive comes from luminance `L = τ·Φ_side / (π·A_side)`, scaled by the bulb spectrum's tint and the fabric's colour. It replaces the magic 1.0 (house) and 3.5 / 18 / 16 (props pendant, bulb and desk lamp). Auto-exposure then treats the glowing shade the same way it treats every other luminance. Worked example for the house drum (r 0.21 m, h 0.22 m, 800 lm, τ 0.30): `θc = 62.35°`, side fraction `cos θc = 0.4640`, `Φ_side = 371.2 lm`, 111.4 lm transmitted, area 0.2903 m², exitance 383.7 lm/m², so **L = 122.1 cd/m²**.
- **Keep the 1D LUT path.** `bake_polar_row` (LUT width `LIGHT_LUT_WIDTH`) and `IES_SAMPLES = 192` in `trace/gpu_pack.rs` already feed WebGL2 `pbr.frag`, WebGPU `pbr.wgsl`, `restir_gi.wgsl` and `pathtrace.wgsl`. All derived fixtures are rotationally symmetric, so the live, ReSTIR and path-traced renderers keep reading one row per profile and stay in agreement. Asymmetric (Type C, full-azimuth) LUTs are a follow-up.
- **Follow-ups, not in this milestone:**
  - asymmetric 2D profile LUTs (wall sconces, half-shades);
  - a bulb-type picker in the materials demo UI;
  - flicker coupling, where the candle light's lumens follow `simbiguity-chemistry::Flame` in the composing wasm crate;
  - lampshade subsurface translucency through the SSS path.
- **Speed guard.** Everything new runs once at scene build: a few hundred multiply-adds per fixture plus an 8-band spectrum. The per-frame cost changes only by one LUT row per distinct fixture (at most 4 rows in any scene). An interleaved-ratio test guards house command encoding, and the existing realism floors (`house flip 0.15`, `flagship-room flip 0.09`) must not get worse.

## Implementation

### 1. Lamp spectra and a CCT readout

**New file**: `crates/simbiguity-colour/src/lamps.rs`

`Spectrum::incandescent(kelvin)` (Planck, reusing `Spectrum::blackbody`), `Spectrum::white_led(cct)` (two-Gaussian phosphor model, solved so `cct_mccamy` hits the target and `|Duv| ≤ 0.006`) and `Spectrum::candle()` (1850 K soot with `λ^−1.39` emissivity). Each constructor's docs teach where the shape comes from, with citations. Add `Xyz::chromaticity()`, `cct_mccamy(x, y)` and `duv(x, y)` (Ohno 2014) in `crates/simbiguity-colour/src/cie.rs`, and re-export them from `crates/simbiguity-colour/src/lib.rs`. Luminous efficacy of radiation for each spectrum comes from the existing `luminous_efficacy` in `crates/simbiguity-colour/src/photometry.rs`. A test shows an LED spends about 20× fewer watts of light per lumen than a 2700 K body.

### 2. A geometric luminaire model that produces the IES profile and the shade glow

**New file**: `crates/simbiguity-render/src/luminaire.rs`

`Luminaire { bulb: Bulb { lumens, spectrum: BulbSpectrum }, shade: Shade }`, where:
- `Shade` is `Bare`, `Drum { r_top, r_bottom, height, bulb_y }`, or `CasedGlassHood { half_width, depth, lip_angle_deg }`;
- `Fabric { transmittance, reflectance, tint_bands }` has documented linen and opal-glass defaults.

Methods:
- `profile(&self) -> IesProfile` is built through the existing `IesProfile::symmetric` in `crates/simbiguity-render/src/photometry.rs`. It conserves flux: out = bulb × (open fraction + τ·side fraction + interreflection escape).
- `shade_luminance_cd_m2()` gives the shade's own brightness.
- `light_spectrum()` returns a `simbiguity_colour::Spectrum`.
- `shade_emissive_tint()` gives the colour of the glowing shade.

Register the module in `crates/simbiguity-render/src/lib.rs`. Point the `profile_for_gltf_tag` tags `"drum-shade"` and `"desk-lamp"` at the derived luminaires. Keep the old hand-drawn presets callable, marked as legacy in their docs.

### 3. LM-63 writer, CC0 sample profiles, and the licence rule

**File**: `crates/simbiguity-render/src/photometry.rs`

Add `IesProfile::to_lm63(&self) -> String`: an `IESNA:LM-63-2002` header with a `[_LICENSE] CC0-1.0` keyword line and `TILT=NONE`, writing candela to 4 significant figures. It must round-trip through the existing `parse_lm63`.

**New file**: `crates/simbiguity-render/photometry/manifest.json`

Commit `linen-drum-800lm.ies`, `tapered-linen-pendant-1100lm.ies`, `cased-glass-bankers-520lm.ies` and `bare-a19-800lm.ies` next to the manifest. They are generated by an ignored `#[test]` regenerator in `luminaire.rs`. A normal test asserts that the committed bytes equal the freshly generated text. Each manifest entry records `license: "CC0-1.0"`, `origin: "derived"`, `generator` and `sha256`.

**New file**: `repo-rules/src/photometry_assets.rs`

This walks the repo for `*.ies` files and fails on any file that is missing from a manifest, lacks an SPDX licence, or has a SHA-256 mismatch. It reuses `crate::sha256` and `crate::json`, as `repo-rules/src/scanned_assets.rs` does.

### 4. Real fixtures in the house, the flagship room and the area-lights scene

**File**: `crates/simbiguity-house-wasm/src/furnishing.rs`

The pendant becomes a `Luminaire` (straight linen drum r 0.21, h 0.22, matching `Mesh::drum_shade(0.21, 0.22, 24)` in `crates/simbiguity-house-wasm/src/house_scene.rs`, with a 2700 K incandescent bulb). `shade_mat` emissive and tint come from `shade_luminance_cd_m2`. The light's colour is set with `Scene::set_light_spectrum` instead of the hand-picked `[1.0, 0.84, 0.62]`.

**File**: `crates/simbiguity-render-wasm/src/flagship_scene/lighting.rs`

`apply_lamplight` gives the pendant a tapered drum (r_top 0.17, r_bot 0.21, h 0.22, taken from `crates/simbiguity-props/src/fixtures.rs` `pendant`) and gives the green banker's lamp its own `CasedGlassHood` profile instead of `shade_ies`. The chest candle gets `Spectrum::candle()`. The glow overrides in `crates/simbiguity-render-wasm/src/flagship_scene/fixtures.rs` (`place_lit_pair` lit emissive) use the luminaire's luminance.

`crates/simbiguity-render-wasm/src/lighting_scenes.rs` `area_lights_scene` uses the derived drum.

Also fix the hard-coded `vec3(0.0, -1.0, 0.0)` IES axis for area lights in `site/js/shaders/pbr.frag` and `site/js/shaders/wgsl/pbr.wgsl`, so these lights use the light's own axis the way the sphere branch already does.

### 5. Live and reference agree on a lamp next to a wall

**New file**: `crates/simbiguity-reference/src/ground_truth/lamp_wall.rs`

This adds a small deterministic scene: the house drum luminaire 0.40 m from a matte white wall and 1.2 m above a matte floor. It is rendered by the CPU live shader `render_live_linear` and by the path tracer `render_reference_with_seed` (fixed seed). The test checks three things:
- the wall's mean relative error;
- the height of the cutoff edge on the wall, which should be `0.40 / tan(62.35°) = 0.210 m` below the bulb;
- the shade pixels' luminance against `shade_luminance_cd_m2`.

Register the module in `crates/simbiguity-reference/src/ground_truth.rs`. It reuses `illuminance_with_ies` (`crates/simbiguity-render/src/brdf.rs`), which `crates/simbiguity-reference/src/render/shade.rs` already calls.

### 6. Speed guard and realism floors

**File**: `crates/simbiguity-house-wasm/src/house_scene.rs`

Add a regression test, `luminaire_house_encode_cost_ratio`. It uses `simbiguity_core::timing::measure_interleaved_ratio` / `check_ratio_budget` to time house frame-command encoding with derived luminaires, interleaved with the same scene using the legacy `drum_shade` preset. List the test in `crates/simbiguity-house-wasm/timing-inventory.toml`.

Add a count test: the IES LUT rows packed by `crates/simbiguity-render/src/frame/gi.rs` stay at most 4 for the flagship room and at most 1 for the house.

Leave `site/realism-floor.txt` floors unchanged; the existing realism scoring must still pass at `house flip 0.15` and `flagship-room flip 0.09`.

## Reused existing code

- `IesProfile::parse_lm63`, `IesProfile::symmetric`, `total_lumens`, `bake_polar_row` and `profile_for_gltf_tag` in `crates/simbiguity-render/src/photometry.rs`, from the completed plan `lights-that-behave-like-real-lamps-and-windows-area-lights-lampshades-sky-lighting-and-contact-shadows`.
- `LightSource::sphere(...).with_ies` and `Scene::add_ies_profile` in `crates/simbiguity-render/src/scene.rs`; `illuminance_with_ies` in `crates/simbiguity-render/src/brdf.rs`.
- `Scene::set_light_spectrum` and `light_tint` in `crates/simbiguity-render/src/spectral.rs` (8-band spectral lights).
- `Spectrum::blackbody`, `Spectrum::illuminant_a`, `Bands`, `light_xyz` and `luminous_efficacy` in `crates/simbiguity-colour` (`crates/simbiguity-colour/src/spectrum.rs`, `crates/simbiguity-colour/src/cie.rs`, `crates/simbiguity-colour/src/photometry.rs`), from `colour-science-spectra-historical-pigments-paint-mixing-and-metamerism` and `light-from-a-hot-filament-lumens-and-spectrum-from-its-temperature`.
- The IES LUT already packed for `pbr.frag`, `pbr.wgsl`, `restir_gi.wgsl` and `pathtrace.wgsl` (`IES_SAMPLES` in `crates/simbiguity-render/src/trace/gpu_pack.rs`), so the live, ReSTIR and GPU path-traced renderers need no new data paths.
- `render_live_linear` and `render_reference_with_seed` in `crates/simbiguity-reference`; the ground-truth layout of `crates/simbiguity-reference/src/ground_truth/cornell.rs`.
- The SHA-256 and JSON helpers used by `repo-rules/src/scanned_assets.rs`.
- Related queued plans this does not duplicate: `perf--checked-against-real-measurements-not-only-our-own-path-tracer-measured-gloss-from-epfl-a-second-colorchecker` (materials, not lamps) and `perf--volumetric-light-everywhere-froxel-light-shafts-and-valley-haze-reused-across-frames-in-the-flagship-room-house` (it will pick up the new profiles automatically).

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `cct_mccamy_of_illuminant_a` | 2856 | ±5 K | required | McCamy 1992 on CIE A chromaticity (0.44757, 0.40745); hand value 2857 |
| `incandescent_2700_reads_2700` | 2700 | ±20 K | required | Planck 2700 K through `cct_mccamy` |
| `white_led_hits_requested_cct_on_locus` | 2700 | ±50 K | target | also `|Duv| ≤ 0.006`; repeated at 4000 K |
| `candle_spectrum_is_redder_than_bulb` | 1900 | ±150 K | target | soot 1850 K with λ^−1.39 emissivity |
| `white_led_efficacy_far_above_incandescent` | ≥ 15 | 0 | target | LER(LED 2700 K) / LER(Planck 2700 K) |
| `drum_cutoff_angle_matches_shade_geometry` | 62.35 | ±0.5° | required | atan(0.21 / 0.11) for the house drum |
| `luminaire_conserves_lumens` | 0 | ≤ 1% | required | relative error of integrated profile vs bulb × escape fraction |
| `drum_shade_luminance_matches_hand_value` | 122.1 | ±2 cd/m² | required | 800 lm, τ 0.30, r 0.21, h 0.22 (worked in Key Decisions) |
| `bankers_hood_has_no_uplight` | ≤ 0.02 | 0 | required | flux above horizontal / total flux |
| `derived_profiles_round_trip_through_lm63` | 0 | ≤ 1e-3 | required | max relative candela difference after `to_lm63` → `parse_lm63` |
| `committed_ies_files_match_generator` | 0 | 0 bytes | required | committed CC0 files equal regenerated text |
| `every_ies_file_has_a_licence_entry` | 0 | 0 files | required | repo rule: unlisted or unlicensed `.ies` files |
| `lamp_wall_live_matches_reference` | 0 | ≤ 3% | target | mean relative error on the lit wall, live vs path tracer |
| `lamp_wall_cutoff_edge_height` | 0.210 | ±0.02 m | target | edge 0.40 / tan 62.35° below the bulb, in both renderers |
| `luminaire_house_encode_cost_ratio` | ≤ 1.05 | 0 | target | interleaved vs legacy-preset house encode |
| `ies_lut_rows_stay_small` | ≤ 4 | 0 | target | flagship room; house ≤ 1 |
| `house_realism_floor_holds` | ≤ 0.15 | 0 | target | existing `site/realism-floor.txt` house floor |

## Scenarios to Demonstrate

- House, room 1 walk view (the 2026-12-21 survey camera): the pendant shade glows at a real brightness, with a bright-edged pool of light down the walls about 21 cm below the shade and a soft wash on the ceiling, instead of a flat white cylinder.
- Flagship room, Lamplight preset: the green banker's lamp lights a tight pool on the desk and leaves the wall above it dark. The tapered linen pendant lights the ceiling more softly than the floor.
- Flagship room, Lamplight preset, close on the chest: the candle's light is visibly redder than the bulb's.
- Materials demo `#scene=arealights`: the derived drum pendant next to the softbox and tube, with the bright pool edge on the floor matching the shade's geometry.
- Status page: the new `lamp_wall_live_matches_reference` row, showing that the live shader and the path tracer agree on a lamp next to a wall.