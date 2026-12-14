---
title: "Add headless WebGL2 shader parity test for the shadow filter"
mode: backend
createdAt: "2026-12-11T18:49:14Z"
source: investigation
---

## Summary

From `docs/shader-parity-report.md` (commit `10ed9d17`), headless Chromium with ANGLE + SwiftShader WebGL2 compiles and executes unmodified `site/js/shaders/pbr.frag` + `mesh.vert` into an `RGBA32F` framebuffer (`EXT_color_buffer_float`) in ~1–3 s total. Across all 16 TAA frames × 2,304 interior pixels (36,864 evaluations) on the 30° tilted shadow edge, `pbr.frag` agrees with `crates/simbiguity-render/src/shadow_filter.rs::filter_lit_fraction` within **`2.19 × 10⁻⁴`** (`5.87 × 10⁻⁵` on active near-hard sun penumbra pixels; `0.00` on an all-dark interior), while every deliberately broken filter mutation (nearest-texel sampling, averaging depths before comparison, lowering `MIN_FILTER_TEXELS`, flipping rotation sign, freezing `u_shadowFrame`, shifting a `POISSON_12` tap) produces **`7.09 × 10⁻²` to `3.82 × 10⁻¹`** error — 320× to 6,500× above the precision floor.

The prototype in `scripts/shader-parity/shadow-filter.js` and `site/integration/shadow-parity.prototype.test.js` still duplicates `filter_lit_fraction` in JS and skips when Playwright is absent on CI. This plan promotes it into a permanent, Rust-backed parity test and reusable SwiftShader harness.

## What to do

1. **Emit ground truth directly from Rust (eliminate the JS copy):**
   - Add an `xtask` subcommand (e.g., `cargo run -q -p xtask -- shader-parity-ref shadow-filter`) that calls `simbiguity_render::shadow_filter::{filter_lit_fraction, shadow_rotation_angle}` directly on the 64×64 tilted-edge (`30°`), all-dark (`depth = 1.0`), and near-hard sun (`lightSize = 0.00465`) cases across `u_shadowFrame` values (including frames `0`, `7`, and wrap `16 == 0`) and writes the exact `f64` reference grids as JSON to stdout.
2. **Promote the SwiftShader WebGL2 harness out of prototype status:**
   - Replace the inline JS `filterLitFraction` / `shadowRotationAngle` copy in `scripts/shader-parity/shadow-filter.js` with the `xtask` Rust reference output, and extract a small reusable `scripts/shader-parity/webgl2-harness.js` (supporting both Playwright and direct CDP against a system `chrome`/`chromium` binary so it runs with minimal footprint).
   - Rename `site/integration/shadow-parity.prototype.test.js` to `site/integration/shadow-parity.test.js`, covering:
     - Soft penumbra (`r = 5.0`) at `u_shadowFrame = 0`, `7`, and `16` (verifying `16` wraps to `0`) with interior max abs error `<= 1e-3`;
     - Near-hard sun floor (`lightSize = 0.00465`, active `found > 0` pixels) with interior max abs error `<= 1e-3`;
     - All-dark interior (`depth = 1.0`) with max abs error `<= 1e-5`;
     - In-memory fault-injection tests confirming `broken_nearest`, `broken_avg_depth`, `broken_floor`, `broken_rot_sign`, `broken_frozen_frame`, and `broken_poisson_tap` all fail the `1e-3` check;
     - Also extend the harness to verify `air.frag` and `motes.frag` compile and match `shadow_cascades.rs` quadrant selection on SwiftShader.
3. **Wire headless WebGL2 into CI so parity checks never silently skip:**
   - Update `.github/workflows/ci.yml` so the Node parity test runs against Chromium + SwiftShader on `ubuntu-latest` (using preinstalled Chrome via CDP or a cached Playwright browser) and fails hard rather than skipping when `CI=true`.
4. **Document the PCSS blocker-search early-out nuance:**
   - Add a brief doc note in `crates/simbiguity-render/src/shadow_filter.rs` documenting that `pbr.frag`'s 12-tap nearest-texel blocker search (`found == 0.0` early return) clips the outer 0.5-texel bilinear fringe when `search == MIN_FILTER_TEXELS`, matching the parity test's `found > 0` boundary.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `shadow_filter_soft_parity` | 0.0 | <= 0.001 | required | max interior abs error vs Rust `filter_lit_fraction` across frames 0, 7, 16 (measured 2.19e-4) |
| `shadow_filter_sun_floor_parity` | 0.0 | <= 0.001 | required | max interior abs error on active (`found > 0`) near-hard sun penumbra (measured 5.87e-5) |
| `shadow_filter_broken_mutations_caught` | 6 | exact | required | all 6 in-memory broken shader mutations exceed the 1e-3 tolerance (measured >= 7.09e-2) |
| `shadow_filter_no_js_reference_copy` | 1 | exact | required | reference grids come directly from `crates/simbiguity-render/src/shadow_filter.rs` via `xtask` |
| `shadow_parity_runs_in_ci` | 1 | exact | target | parity test executes (not skipped) in `.github/workflows/ci.yml` |