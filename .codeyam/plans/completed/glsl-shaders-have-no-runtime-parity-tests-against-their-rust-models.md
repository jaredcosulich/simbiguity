---
title: "GLSL shaders have no runtime parity tests against their Rust models"
mode: backend
createdAt: "2026-12-17T16:28:12Z"
source: proposed-plan
---

## Root cause
The render crate's shader parity test does not compile or execute GLSL in a WebGL2 context; it checks for function signature substrings in `pbr.frag` and evaluates the Rust BRDF formula cast to `f32`, leaving all 18 mirrored GLSL shaders untested for actual runtime numerical divergence from their Rust reference models.

## Evidence
- `fnd-dd3936300714`: audit of `site/js/shaders/` found 18 GLSL shaders mirroring 17 Rust modules with zero runtime parity tests.
- `crates/simbiguity-render/src/brdf.rs:1261`: `shader_matches_rust_brdf()` only checks `frag.contains(...)` for function names in `site/js/shaders/pbr.frag` and compares Rust `brdf_in_frame` f64 vs f32.

## Smallest fix
Add a headless WebGL2 parity harness under `scripts/shader-parity/` (or `site/js/`) that compiles and executes `site/js/shaders/pbr.frag` and sibling mirrored shaders against golden outputs from `crates/simbiguity-render/src/brdf.rs` and the corresponding Rust modules, and wire it into the test suite.

## Cost of leaving it
Shader bugs and numerical drift between the browser renderer and Rust reference physics/lighting models go undetected even when the parity test reports green.