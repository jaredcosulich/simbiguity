---
title: "Stop normal-mapped surfaces twinkling under moonlight: specular anti-aliasing and stable shadow noise"
mode: backend
createdAt: "2026-12-12T13:05:19Z"
source: manual
---

## Summary

The House of Ambiguity (`../ambiguity-house`, pinned to v0.2.0) reports single bright pixels twinkling all over a still room lit only by moonlight: on linen bedding, a walnut easel, a painted window frame. The effect crosses materials, so its cause is in the shared PBR path in `site/js/shaders/pbr.frag`, not in one material. Reading the shader turns up two likely sources:

1. **Specular aliasing.** Every catalog material tilts its normal with a 64×64 procedural normal map (`mapped_normal` and the triplanar branch). The tilted normal is normalised and then fed to GGX, clearcoat and sheen at the material's own roughness. Nothing widens the lobe when the normal varies faster than a pixel: no Toksvig term, no geometric (screen-space) roughness, no `fwidth`/`dFdx` anywhere in the shader. Under a small, bright source like the moon, an odd pixel's normal lines up with the half-vector and fires. TAA's sub-pixel jitter then moves which pixels fire from frame to frame. Low-key night exposure and bloom make those pixels stand out. The path tracer, which averages many rays per pixel, has no such spikes, so the shader and the converged reference disagree here.
2. **Temporal shadow-filter noise.** `shadow_filter.rs` `shadow_rotation_angle` rotates the PCF disc with interleaved-gradient noise per frame. In moon-shadow penumbrae that leaves per-pixel noise. TAA (`taa.rs`) has to resolve it, and may not if its neighbourhood clamp rejects history.

Film grain is ruled out by number: `grain_strength(100)` is about 0.003.

This plan reproduces the twinkle in simbiguity, bisects it, fixes whichever source the numbers implicate (both, if both do), and keeps the Rust models, shader parity and the path-traced reference in agreement. The house then picks the fix up through a release tag.

## Key Decisions

- **Reproduce here before fixing.** The cause above is a reading of the shader, not an observation. Steps 1–2 measure it on a simbiguity scene that matches the house's case: catalog materials with normal maps, moonlight only, night auto-exposure, TAA and bloom on.
- **Specular AA that keeps energy, in Rust first.** Widen roughness by the normal map's filtered variance (Toksvig, from the mip-filtered normal's length before normalising) and by screen-space normal variation (Tokuyoshi & Kaplanyan 2019, geometric specular AA). Apply it to the GGX, clearcoat and sheen lobes. Add it to `brdf.rs` and `catalog_material.rs` as a pure function of (roughness, filtered-normal length, normal derivatives) and mirror it in the shader. A flat surface with a constant normal must keep its roughness exactly.
- **Shadow noise, only if the bisection implicates it.** Change the rotation sequence or TAA's clamp so the noise resolves over frames. A fixed rotation is not acceptable because it bands. Update `shadow_rotation_angle` and its shader mirror together.
- **No look regressions.** Real highlights resolved at close range (brass, polished walnut, the lamp-lit case) keep their peak. The walkable house demo's FLIP against its converged path-traced reference must not get worse.
- **Ship as a release tag.** The house can only take it from a tag (its rule: never a branch or a bare commit). The CHANGELOG entry names the fix and the measured before/after twinkle numbers.

## Implementation

### 1. A twinkle metric on a still, moonlit frame

**File**: `xtask/src/realism.rs`

Add a scene, or a variant of the walkable house demo, lit only by a moon-scale directional light. Give it night auto-exposure, catalog materials with normal maps (linen, walnut, painted wood), TAA and bloom on. Hold the camera still and render 32 frames with the jitter and frame index advancing as they do live. Report:
- **twinkle fraction**: pixels more than 3× their 3×3 neighbourhood median in some frame, counted only when they change state between frames;
- **temporal noise**: p99 per-pixel std of tone-mapped luminance after 8 warm-up frames.

### 2. Bisect

Measure step 1 with each source switched off in turn: normal maps (strength 0), the shadow rotation (frame frozen), grain, TAA, bloom. Record which one brings the twinkle fraction to near zero, and write it down before changing any model.

### 3. Specular AA in the Rust model and the shader

**File**: `crates/simbiguity-render/src/brdf.rs`
**File**: `crates/simbiguity-render/src/catalog_material.rs`
**File**: `site/js/shaders/pbr.frag`

Add the roughness-widening function and use it wherever a mapped normal feeds a specular lobe (GGX, clearcoat, sheen), in both the planar and triplanar paths. Extend the shader-parity harness's PBR runner to cover the new function, with a deliberately broken shader copy that it must catch.

### 4. Shadow-noise stability (only if step 2 implicates it)

**File**: `crates/simbiguity-render/src/shadow_filter.rs`
**File**: `crates/simbiguity-render/src/taa.rs`

Change the rotation sequence or the clamp so the penumbra converges under TAA. Keep the shadow-filter parity test passing.

### 5. Release

Add a CHANGELOG entry with the before/after numbers and tag a patch release, so the house can pin it.

## Reused existing code

- `shadow_rotation_angle` and `filter_lit_fraction` from `crates/simbiguity-render/src/shadow_filter.rs`
- the TAA history clamp in `crates/simbiguity-render/src/taa.rs`
- the triplanar weights in `crates/simbiguity-render/src/catalog_material.rs`
- the headless WebGL2 shader-parity harness in `scripts/shader-parity/` (PBR runner and mutation tests from the "every shader checked against its Rust model" work)
- the walkable house demo's FLIP-vs-path-traced check in `xtask/src/realism.rs`

## Reproduction Test

Single pixels twinkle on a still, moonlit frame of normal-mapped catalog materials. This is a temporal, GPU-side artefact, so there is no pure-Rust unit repro of the twinkle itself. The red-first check is step 1's twinkle metric. Status: PROPOSED — at execution, confirm it is red: the twinkle fraction should be clearly above the target on the v0.2.0 shaders before the fix. Set the thresholds from the measured baseline.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `flat_normal_keeps_roughness` | 0 | 1e-9 | required | specular AA adds nothing when the normal does not vary |
| `specular_aa_parity` | 0 | 1e-3 | required | shader against Rust model, headless WebGL2 |
| `moonlit_still_frame_twinkle_fraction` | ≤ 0.0001 | — | target | fraction of the frame, 32 still frames |
| `moonlit_still_frame_temporal_noise_p99` | ≤ 0.01 | — | target | tone-mapped luminance std after TAA warm-up |
| `walkable_house_flip` | ≤ 0.15 | — | target | must not regress against its path-traced reference |
| `frame_time_p99_walkable_house` | ≤ 16.7 ms | — | advisory | reference machine, 1440p |

## Scenarios to Demonstrate

- Still camera, moonlight only: linen, walnut and painted wood hold steady with no twinkle
- A slow walk past the same surfaces: no crawling highlights on wood grain or weave
- Lamp-lit close-up on brass and polished walnut: highlights stay crisp and as bright as before
- A grazing view of linen: the sheen still shows