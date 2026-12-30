---
title: "perf -- The weather demo's plain build steps the curtain on the fast cloth path its SIMD build uses"
mode: backend
createdAt: "2026-12-30T04:45:17Z"
prefix: "perf"
source: manual
---

## Summary

The weather demo's plain build (the one browsers without WebAssembly SIMD get) has a much higher speed ceiling than its SIMD build: `weather 25` against `weather_simd 9.5` in `site/bench-budget.txt`. The leading suspect is the curtain. `Cloth::step` in `crates/simbiguity-physics/src/cloth.rs` takes the fast SoA path (`step_simd_soa`, graph-coloured batches through `F64x2`) on every target except plain `wasm32`. The `#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]` gates send the plain browser build down the older `step_substeps_scalar` path instead, with 16 substeps and 2 iterations. But `F64x2` already has a portable scalar fallback in `crates/simbiguity-math/src/simd.rs`, which native builds without SSE or NEON use, so the SoA path does not need SIMD hardware. The existing guard `coupled_tick_cost_ratio` in `crates/simbiguity-render-wasm/src/weather_coupling.rs` holds a coupled tick within 1.5× of a cloth-only tick, so the cloth is at least two thirds of the weather tick. This plan confirms where the plain build's extra time goes. If it is the cloth, the plain build gets the SoA path, bit-identical.

## Key Decisions

- **Measure before moving code.** First split the browser cost into step and encode for both builds. `WeatherView::tick_with_probe` already reports each `TICK_SCHEDULE` stage (gusts, wind field, grass, curtain cloth, rain), so time each stage too. If the gap is not in the cloth, the plan fixes whichever stage holds it, under the same bit-identity rule.
- **Bit-identical curtain.** `Cloth::step` is documented as "bit-identical to `Self::step_scalar`", and that must hold on plain wasm too. Add a test that runs the weather curtain for 600 steps through both paths and compares every position bit for bit. `F64x2` lanes are plain IEEE `f64` operations on every backend, so a native pass covers the scalar fallback's arithmetic too. Existing cloth tests (`crates/simbiguity-physics/src/cloth_tests.rs`) stay green.
- **Every cloth demo benefits.** The flagship room curtain (`crates/simbiguity-render-wasm/src/flagship_scene/curtain.rs`) uses the same `Cloth`, so its plain build should speed up too. Report its before and after browser ratios, but do not gate on them.
- **No native regression.** Native builds already use the SoA path, so removing the wasm-only exclusion changes no native code path.

## Implementation

### 1. Find the plain-build gap

**File**: `crates/simbiguity-render-wasm/src/weather_view.rs` (tests)

Add an ignored per-stage timing print using `tick_with_probe` plus `encode`, so it can be run for both wasm builds (for example under the browser bench, or `wasmtime` if the repo's bench tooling supports it). Record the stage split in the plan's journal.

### 2. Give plain wasm the SoA cloth path

**File**: `crates/simbiguity-physics/src/cloth.rs`

Remove the plain-`wasm32` exclusion from the `soa` and `packed` fields, `sync_aos_to_soa` and the `step_simd_soa` dispatch, so every target uses the same path. If `PackedStepScratch` or the packed helpers in `crates/simbiguity-physics/src/xpbd_packed.rs` carry the same gate, remove it there too.

### 3. Parity test

**File**: `crates/simbiguity-physics/src/cloth_tests.rs`

Add `soa_cloth_matches_scalar_cloth_bit_for_bit_on_the_weather_curtain`, built from the curtain's parameters (16 × 24, pinned top row, two plane colliders, drag 1.28, damping 0.3). Add `soa_cloth_tick_cost_ratio` (`#[ignore = "same_run_ratio"]`), which times the SoA path against `step_scalar` on the same curtain.

### 4. Re-measure and set the ceilings

**File**: `site/bench-budget.txt`

Lower `weather` to its measured value plus the file's usual headroom.

## Reused existing code

- `Cloth::step`, `Cloth::step_scalar` in `crates/simbiguity-physics/src/cloth.rs`
- `F64x2` scalar fallback in `crates/simbiguity-math/src/simd.rs`
- `WeatherView::tick_with_probe` in `crates/simbiguity-render-wasm/src/weather_view.rs`
- `curtain` in `crates/simbiguity-render-wasm/src/weather_scene.rs`
- `coupled_tick_cost_ratio` in `crates/simbiguity-render-wasm/src/weather_coupling.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `soa_cloth_matches_scalar_cloth_bit_for_bit_on_the_weather_curtain` | 0 | — | required | differing position bits after 600 steps |
| `soa_cloth_tick_cost_ratio` | ≤ 0.6 | — | advisory | SoA-path curtain tick / `step_scalar` curtain tick, same run, native (a proxy; native `F64x2` uses SSE2 or NEON) |
| `soa_cloth_tick_cost_ratio` | ≤ 12 | — | target | browser `weather` max_ratio after tightening (today 25; `weather_simd` 9.5) |

## Scenarios to Demonstrate

- A windy rainy afternoon with the curtain billowing, in both builds
- A calm clear morning, where the curtain hangs still
- The flagship room curtain, plain build, before and after