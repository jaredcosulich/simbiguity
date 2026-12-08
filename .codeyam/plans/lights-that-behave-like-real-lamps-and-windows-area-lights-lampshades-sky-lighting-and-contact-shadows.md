---
title: "Lights that behave like real lamps and windows: area lights, lampshades, sky lighting and contact shadows"
mode: ui
createdAt: "2026-12-08T17:42:52Z"
source: manual
dependsOn: ["realistic-by-default-one-look-every-3d-demo-uses-with-shadows-bounce-light-auto-exposure-and-dynamic-resolution"]
---

## Summary

The house screenshot shows the third reason demos look fake. Each room's 800-lumen lamp is an infinitely small point a few centimetres from the ceiling, so the ceiling above it burns to a hard white disc, every shadow edge is equally sharp whatever the distance, and objects such as the walk demo's crates and the material library's spheres seem to float because nothing darkens where they touch the floor. Outdoors, the sky lights everything only through a flat ambient number (`u_ambient` in `site/js/shaders/pbr.frag`), so a shiny object reflects nothing. This plan makes light behave like real light sources. **Area lights** (sphere, tube and rectangle) give soft falloff and highlights the right shape. **Lamp fixtures** shade bulbs and shape their light with photometric (IES) profiles. **Windows** become rectangle lights fed by the sky engine. **Image-based lighting** from the sky gives every surface the right ambient colour and real reflections. **Contact shadows** ground objects where they touch, and the banded shadow acne visible on the foyer ceiling is fixed.

## Key Decisions

- **Linearly transformed cosines** (Heitz, Dupuy, Hill & Neubelt 2016) for rectangle and tube lights: exact for diffuse and accurate for GGX specular, with two small tables generated in Rust (no hand-copied data). Sphere lights use Karis 2013's representative point with energy normalisation. Every lamp keeps its lumens, so brightness stays in real units.
- **Soft shadows sized by the emitter**: penumbra width follows the light's physical size through the existing PCSS-style soft shadows. A big window gives soft shadows, and a bare filament gives crisp ones.
- **Fixtures and IES profiles**: a lampshade is a translucent emitter plus a shaped distribution. Generic cited profiles (bare bulb, drum shade, downlight, desk-lamp reflector) are stored as data in render. glTF imports with an IES-tagged light pick them up.
- **Sky IBL from the sky engine**: the bridge renders the Preetham/atmosphere sky into a small cube map. Rust prefilters it into spherical-harmonic diffuse and a few GGX-roughness mip levels (split-sum, matching the existing `env_brdf`). Indoors, the probes provide the ambient, and the IBL enters through windows.
- **Contact shadows**: a short screen-space ray march toward each shadow-casting light, fixed step count, enabled in the realistic look. Shadow acne is fixed by normal-offset bias scaled by texel size, with a regression test on the foyer view.

## Implementation

### 1. Area lights

**File**: `crates/simbiguity-render/src/brdf.rs`

`ltc_rect_irradiance`, `ltc_ggx` and `sphere_light_representative_point`, with LTC tables generated in a new `crates/simbiguity-render/src/ltc.rs`. `LightSource` in `crates/simbiguity-render/src/scene.rs` gains a `shape` (point, sphere r, tube, rect w×h). The shader port goes in `site/js/shaders/pbr.frag`.

### 2. Fixtures and IES

**New file**: `crates/simbiguity-render/src/photometry.rs`

An IES LM-63 parser (text, no deps), generic profiles, and candela lookup by angle. The house lamps become shaded fixtures.

### 3. Sky IBL

**New file**: `crates/simbiguity-render/src/ibl.rs`

Cube-map capture commands, SH projection and GGX prefiltering. Fed from the sky in `crates/simbiguity-render-wasm/src/sun_scene.rs` and used by the realistic look.

### 4. Contact shadows and acne fix

**Files**: `crates/simbiguity-render/src/shadow_pass.rs`, `site/js/shaders/pbr.frag`

## Reused existing code

- `illuminance`, `point_candela`, `spot_candela` and `env_brdf` from `crates/simbiguity-render/src/brdf.rs` and `crates/simbiguity-render/src/screen_gi.rs`
- soft shadows in `crates/simbiguity-render/src/shadow.rs`
- `sunlight` from `crates/simbiguity-sky/src/atmosphere.rs`, and the sky colour in `crates/simbiguity-sky/src/preetham.rs`
- the octahedral mapping in `crates/simbiguity-render/src/probes/octahedral.rs`
- the reference path tracer from the reference-renderer plan, to check area-light results

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `rect_light_irradiance_matches_form_factor` | 0.2395 | ±1e-3 | required | form factor of a 1 m square 1 m above, on axis (four corner rectangles, X = Y = 0.5); E = π·L·F |
| `sphere_light_far_field_matches_point` | 0 | ≤ 0.5% | required | r = 1 cm at 5 m vs a point light of the same lumens |
| `ltc_matches_reference_path_tracer` | 0 | ≤ 3% | target | GGX roughness 0.3, rect light |
| `ies_profile_integrates_to_lumens` | 0 | ≤ 1% | required | relative error |
| `sky_sh_irradiance_matches_cosine_integral` | 0 | ≤ 1% | required | uniform sky, E = πL |
| `no_shadow_acne_on_foyer_ceiling` | 0 | ≤ 0.1% | required | fraction of lit-texel pixels falsely shadowed |

## Scenarios to Demonstrate

- House room: a shaded pendant lamp lighting the ceiling with a soft gradient instead of a white disc
- Window light: a soft-edged patch of sun on the floor, blue sky fill in the shadows
- Material spheres on the floor grounded by contact shadows
- Polished brass sphere reflecting the sky outdoors
- Foyer ceiling with no banding