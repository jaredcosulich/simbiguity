---
title: "Physically based materials and lights in real units"
mode: ui
createdAt: "2026-12-05T18:37:17Z"
source: manual
---

## Summary

The renderer has one directional light and a Blinn-Phong shader (`site/js/shaders/lit.frag`). That is enough for a circuit board, not for a candle-lit old house. This plan adds physically based materials (roughness, metalness) and lights measured in real units: point and spot lights in lumens and candela, falling off with the inverse square of distance. It is the base for the House of Ambiguity's visuals and keeps simbiguity honest. A lamp in a scene is as bright as its physics says.

## Key Decisions

- **Cook-Torrance GGX, Smith height-correlated visibility, Schlick Fresnel.** The standard real-time PBR model (Filament, Unreal). Well documented, so the shader is teachable.
- **The BRDF lives in Rust too.** `brdf.rs` implements the same formulas in `f64` and is unit-tested (energy conservation, reciprocity). The GLSL mirrors it line for line. Accuracy is proven natively; the shader is a port.
- **Real light units.** Point lights take luminous flux in lumens; intensity I = Φ / 4π cd; illuminance E = I·cosθ / d². Spot lights take flux plus inner/outer cone angles. The sun takes illuminance in lux. A smooth window at the light's `range` (Karis 2013) keeps the cost bounded without changing the inverse-square law inside it.
- **Keep `Shading::Lit`.** Existing demos keep working. `Shading::Pbr` is new.
- **Up to 8 lights per draw**, passed as a uniform array. Light count is a uniform; no shader permutations.
- **Linear colour throughout; sRGB encode at the end of the PBR shader** until the HDR plan adds a separate tone-mapping pass.

## Implementation

### 1. Materials and lights in the scene

**File**: `crates/simbiguity-render/src/scene.rs`

Add `roughness` and `metallic` to `Material` (new constructor `Material::pbr(color, roughness, metallic)`), a `Shading::Pbr` variant, and a `LightSource` enum (`Sun { direction, lux }`, `Point { position, lumens, range }`, `Spot { position, direction, lumens, inner, outer, range }`). `Scene` gains `lights: Vec<LightSource>`; the existing `Light` stays as the ambient/sun default.

### 2. BRDF and photometry in Rust

**New file**: `crates/simbiguity-render/src/brdf.rs`

`ggx_d`, `smith_g`, `schlick_f`, `brdf(n, v, l, material) -> [f64; 3]`, and `illuminance(light, point, normal) -> f64` in lux. Every function documented with the formula and its source.

### 3. Commands for light arrays

**Files**: `crates/simbiguity-render/src/commands.rs`, `crates/simbiguity-render/src/decode.rs`, `crates/simbiguity-render/src/frame.rs`

Add `Program::Pbr`, a `Uniform` slot for the light array and light count, and a `Command::SetUniformArray` (or equivalent) that the decoder validates (length a multiple of the light stride, at most 8 lights).

### 4. Shader and executor

**New file**: `site/js/shaders/pbr.frag`
**File**: `site/js/webgl2-executor.js`

The PBR fragment shader, a port of `brdf.rs`, and executor support for the new program and the uniform array. Like `site/js/shaders/lit.frag` since the bloom work (`7b732cb`), it writes two outputs: lit colour and emissive colour for the bloom buffer.

### 5. A bulb that lights the room

**File**: `crates/simbiguity-circuits-view/src/lib.rs` (or wherever bulbs become glow nodes)

In the 3D circuit demo, each bulb also becomes a point light with flux = solved power × luminous efficacy (tungsten ≈ 15 lm/W, cited). The board is lit by the circuit.

## Reused existing code

- `Scene`, `Material`, `Light`, `Shading` from `crates/simbiguity-render/src/scene.rs`
- `Command`, `Program`, `Uniform` from `crates/simbiguity-render/src/commands.rs`
- Command decoding in `crates/simbiguity-render/src/decode.rs`
- `site/js/webgl2-executor.js` and `site/js/shaders/mesh.vert`
- Pixel-comparing screenshot test in `xtask/src/screenshot_tests.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `point_light_inverse_square` | 0.25 | ±1e-9 | required | illuminance ratio at 2 m vs 1 m |
| `point_light_lux_at_one_metre` | 79.577 | ±1e-3 | required | 1000 lm bulb, normal incidence: 1000/4π |
| `lambert_white_furnace` | 1.0 | ±1e-3 | required | hemisphere-integrated albedo of white diffuse |
| `ggx_white_furnace_never_gains_energy` | ≤ 1.0 | — | required | all roughness 0.05..1, single scatter |
| `brdf_is_reciprocal` | 0 | ±1e-12 | required | f(l, v) − f(v, l) |
| `spot_outside_cone_is_dark` | 0 | ±1e-12 | target | |

## Scenarios to Demonstrate

- A rough wooden sphere, a polished brass sphere and a plaster wall under one 800 lm bulb
- The same scene with the bulb moved twice as far away (a quarter of the light)
- The 3D circuit demo with bulbs lighting the board
- Eight lights at once; a ninth is rejected by the decoder