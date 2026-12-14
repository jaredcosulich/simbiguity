---
title: "Materials and indirect light within 0.10 of their references"
mode: ui
createdAt: "2026-12-11T19:30:00Z"
source: manual
dependsOn: ["the-walkable-house-demo-within-0-15-of-its-reference-find-and-fix-what-makes-it-56-percent-wrong", "every-shader-checked-against-its-rust-model-p0-pbr-and-composite-first"]
---

## Summary

After the house demo, the next-worst realism floors are `materials` (FLIP 0.18) and `indirect` (0.18). Then come `walk` and `camera` at 0.15, against the flagship room's 0.10. These two demos isolate the material models (`brdf`, `brdf_layers`, `brdf_fresnel`, `subsurface`, the catalog materials) and the live indirect light (`probes`, `screen_gi`). Their error therefore points at shared renderer pieces that every room, including the game's, relies on.

## Implementation

For each of `materials` and `indirect`, in that order:

1. **Break the error down** by image region, by light path (direct versus indirect), and per material (one swatch at a time for `materials`). Write it up in `docs/realism/materials.md` and `docs/realism/indirect.md`.
2. **Fix the largest contributors in the shared code.** For example:
   - a BRDF term that differs between the GLSL and the Rust model (and so the path tracer);
   - probe resolution or leaking;
   - missing multiple scattering on rough metals;
   - subsurface or transmission differences.

   Physical fixes only, and each with a test that computes the corrected value against the Rust model or the path tracer.
3. **Ratchet** both floors to the measured values. No other floor rises, and `walk`, `camera` and `flagship-room` are re-measured afterwards. If they improved, ratchet them too.

## Rules

- References must have converged first (two seeds within FLIP 0.01).
- If 0.10 can't be reached, stop at the best value, ratchet to it, and list what remains as proposed plans with each one's measured share of the error.
- `Codeyam-Finalize: deferred` is expected on this commit.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `materials_flip_vs_reference` | ≤ 0.10 | — | target | from 0.18 |
| `indirect_flip_vs_reference` | ≤ 0.10 | — | target | from 0.18 |
| `other_floors_not_raised` | 0 | exact | required | floors in `site/realism-floor.txt` that went up |
| `fixes_have_computed_tests` | 0 | exact | required | renderer changes without a test computing the corrected value |
