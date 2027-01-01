---
title: "Follow up: The GLSL port of perceive, mesopic and the acuity blur in composite.frag is not checked…"
mode: ui
createdAt: "2027-01-01T19:47:52Z"
source: proposed-plan
---

## Summary

The cycle that built plan `night-vision-how-the-eye-sees-by-moonlight-from-colour-to-grey` closed with this follow-up open on a file it changed:

> The GLSL port of perceive, mesopic and the acuity blur in composite.frag is not checked against the tested Rust reference by any automated test; only the screenshots show it.

Re-read the completed plan and the current code before planning: the rest of that plan has shipped.

## Implementation

### Current State (verified during Explore)
The P0 shader parity suite (`xtask/src/shader_parity_composite.rs`, `scripts/shader-parity/composite-runner.js`, `scripts/shader-parity/composite-mutations.js`, `site/integration/p0-shader-parity.test.js`, and `scripts/shader-parity/wgsl-parity-rust.js`) already runs basic WebGL2/WebGPU parity for `visionPerceive` (8 inputs) and `visionBlur` (16×16 all-scotopic step edge with zero bloom), with two mutations (`mesopicPerceive`, `blurRadius`).

### Remaining Gaps Closed by This Plan
1. **Rust reference expansion (`xtask/src/shader_parity_composite.rs`, `xtask/src/shader_parity_p0_tests.rs`)**:
   - Expand `visionPerceive` from 8 to 16 pixels covering black, negative-scotopic pure red (`dot(SCOTOPIC, rgb) < 0`), negative/out-of-gamut channels, colour-chart red/blue Purkinje pair at `1e-4 cd/m²`, CIE 191 knees (`0.005` and `5.0 cd/m²`), mesopic ramp, and photopic daylight; emit Purkinje red/blue indices.
   - Add `visionBlurMixed` (`compute_vision_blur_with_bloom_expected` + `write_vision_blur_mixed_section`) exercising a 16×16 mixed bright-lamp (`r <= 0.25`, unblurred) + dark scotopic edge (`r > 0.25`, blurred) with nonzero bloom fraction (`u_pass.x = 0.2`) and 8×8 `u_src1` tent upsample.
   - Add unit tests in `xtask/src/shader_parity_p0_tests.rs` for the expanded reference generators.
2. **Targeted night-vision fault injection (`scripts/shader-parity/composite-mutations.js`)**:
   - Add `mesopicVPrime`, `mesopicFormula`, `scotopicWeights`, and `blurBloomWeight` in-memory mutations proving regressions inside `mesopic`, `SCOTOPIC`, and bloom-weighted acuity blur are caught.
3. **WebGL2 & WebGPU runners (`scripts/shader-parity/composite-runner.js`, `scripts/shader-parity/wgsl-parity-rust.js`)**:
   - Execute and summarize `visionBlurMixed` in both `composite.frag` (WebGL2) and `composite.wgsl` (WebGPU), expose the GPU Purkinje blue/red luminance ratio from `visionPerceive`, and wire the 4 new mutations in `COMPOSITE_MUTATION_TARGETS`.
4. **Integration tests (`site/integration/p0-shader-parity.test.js`, `site/integration/webgpu-renderer-parity.test.js`)**:
   - Add a dedicated night-vision parity test verifying `composite.frag` `perceive`, `mesopic`, Purkinje ratio (`>= 3.0`), `visionBlur`, `visionBlurMixed`, and all 6 night-vision fault injectors; update `broken_shader_copies_caught` and `webgpu-renderer-parity.test.js` for `visionBlurMixed`.
