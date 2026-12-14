---
title: "Investigate: checking the GLSL shadow filter against its Rust mirror"
mode: backend
createdAt: "2026-12-11T17:00:00Z"
source: manual
---

## Summary

`dae38acd` ("Smooth shadow edges") built the shadow filter twice:
- a Rust copy in `crates/simbiguity-render/src/shadow_filter.rs`, which the tests check, such as `filtered_edge_has_no_texel_staircase` and `bilinear_filter_matches_nearest_far_from_edges`;
- the GLSL the browser runs, in `site/js/shaders/pbr.frag`, `air.frag` and `motes.frag`.

Nothing checks that the two agree. A mistake in the shader port would pass every test and show only in screenshots.

This plan is an investigation. It decides how to check them against each other, builds a prototype if it's cheap, and proposes the real work as a follow-up plan.

## What to find out

1. **Can the headless test browser run the shader?** The site tests already use a headless WebGL2 (SwiftShader) in places. Find out whether it can render a fixed scene: a single shadowed edge at a known angle, with a known shadow map and fixed `u_shadowFrame` rotation. Then read back pixels and compare them with `filter_lit_fraction` from the Rust copy at the same points.
2. **What tolerance is honest?** Software rasterisation, float precision and texture filtering differ from Rust f64. Measure the difference on a correct shader, then deliberately break the shader (for example, nearest-texel sampling instead of bilinear) and confirm the check catches it.
3. **What's the alternative if the browser can't run it?** For example, generating the GLSL filter and the Rust copy from one source, or a smaller GLSL unit harness. Give the cost of each.
4. **Does the same gap exist elsewhere?** Look for other shader code with a Rust copy, such as the PBR lighting, probes or exposure, and list them.

## Output

- `docs/shader-parity-report.md`: what works, the measured tolerances, and the cost of each option.
- One proposed follow-up plan, in `.codeyam/plans/`, for the chosen approach, with its acceptance values. If a working prototype comes cheaply, include it as a test marked as a prototype.

## Rules

- No shader or renderer behaviour changes in this plan.
- `Codeyam-Finalize: deferred` is expected on this commit.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `report_written` | 1 | exact | required | the report exists with measured numbers |
| `broken_shader_detected` | 1 | exact | target | if a prototype is built, it fails on a deliberately broken filter |
