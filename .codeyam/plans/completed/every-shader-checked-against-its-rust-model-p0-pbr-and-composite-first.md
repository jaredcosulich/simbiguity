---
title: "Every shader checked against its Rust model: P0 (PBR and composite) first"
mode: backend
createdAt: "2026-12-11T19:50:00Z"
source: manual
dependsOn: ["add-headless-webgl2-shader-parity-test-for-the-shadow-filter"]
---

## Summary

`bc6d0d5e` (the shader-parity investigation) proved that headless Chromium with SwiftShader runs the real `site/js/shaders/pbr.frag`. Against `shadow_filter.rs` it agrees within 2.2e-4, and six deliberately broken shaders all fail by 0.07 to 0.38, so a 1e-3 tolerance separates right from wrong. The queued plan `add-headless-webgl2-shader-parity-test-for-the-shadow-filter` turns that into a test for the shadow filter.

The report also found that **18 shader files mirror 17 Rust modules, and none of them is run against its Rust model**. The only existing check, `brdf.rs::shader_matches_rust_brdf`, greps `pbr.frag` for function names. Every realism number simbiguity reports is computed from the Rust models and the path tracer, but players see the GLSL. A wrong term in a shader would show on screen while passing every test. It could also be part of why `materials` and `indirect` sit at FLIP 0.18.

This plan extends the harness to every P0 and P1 shader in the report's table (`docs/shader-parity-report.md`, section 4).

## Implementation

Use the harness in `scripts/shader-parity/` as the shadow-filter plan leaves it. For each shader and Rust model pair, render fixed inputs through the real shader, read the results back as float, and compare them with the Rust function at the same inputs. Include enough cases to cover each branch. Check that the parity test catches a deliberately broken copy of each shader. Then set a tolerance just above the honest difference measured on the correct shader.

**P0, in this plan:**
1. `pbr.frag` against `brdf.rs`, `brdf_layers.rs` and `brdf_fresnel.rs`: GGX D, visibility, Schlick and Fresnel LUT, clearcoat, sheen (Charlie and Neubelt), anisotropy, multiple-scattering energy compensation, sphere-light form factor, diffuse transmission. Replace the grep-only `shader_matches_rust_brdf` with this.
2. `pbr.frag` against `ltc.rs`, `probes.rs` (plus `octahedral` and `lookup`), `ibl.rs`, `photometry.rs` (IES), `projector.rs`, `subsurface.rs` and `catalog_material.rs` (triplanar).
3. `composite.frag` against `tonemap.rs`, `vision.rs`, `bloom.rs` and `physical_camera.rs`: AgX and the filmic curve, sRGB encoding, the mesopic and Purkinje stage, vignetting, the LUT. These decide every pixel's final colour.

**P1, if time allows, otherwise as proposed follow-up plans:** `taa.frag`, `gtao.frag` and `ssr.frag` (including the second copy of `probe_irradiance`), `air.frag` and `air_apply.frag`, `clouds.frag` and `cloud_shadow.frag`, `sss.frag`.

**Every mismatch found is a bug.** Fix it in whichever side is wrong, usually the shader, with the parity test as the proof. List each one in the commit with its size. Afterwards, re-measure the realism floors in `site/realism-floor.txt`, and ratchet any that improved.

## Rules

- Shaders change only to fix a measured mismatch. No refactoring beyond that.
- Tolerances are measured, never guessed, and each test fails on a broken copy of the shader.
- The parity tests must run in the editor's test runners and CI. If the headless browser is too slow for every commit, run them when shaders or their Rust models change, and say so.
- `Codeyam-Finalize: deferred` is expected on this commit.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `p0_shaders_without_parity_test` | 0 | exact | required | P0 shader and Rust pairs from the report with no execution parity test |
| `broken_shader_copies_caught` | 1 | exact | required | every parity test fails on a deliberately broken copy of its shader |
| `mismatches_left_unfixed` | 0 | exact | required | shader/Rust differences above tolerance still present |
| `grep_only_shader_checks` | 0 | exact | required | parity checks that only search shader source text |
| `realism_floors_raised` | 0 | exact | required | floors in `site/realism-floor.txt` that went up |
