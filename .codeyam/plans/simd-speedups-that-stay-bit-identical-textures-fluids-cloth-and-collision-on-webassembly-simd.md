---
title: "SIMD speedups that stay bit-identical: textures, fluids, cloth and collision on WebAssembly SIMD"
mode: backend
createdAt: "2026-12-08T00:11:29Z"
source: manual
---

## Summary

The engines are single-threaded scalar code compiled to WebAssembly without SIMD (`scripts/build-site.sh` builds `wasm32-unknown-unknown` with default target features). Every modern browser has run WebAssembly SIMD (`simd128`) since 2023, which processes two `f64`s or four `f32`s per instruction. This plan adds a small, zero-dependency, **deterministic SIMD layer** in `simbiguity-math` and uses it in the hottest loops — procedural texture generation (the 512² wood texture takes ~113 ms today, `wood_512_generation_time` in `site/bench.json`), the fluids pressure solve and advection, cloth/rope XPBD sweeps, and the rigid-body narrow phase — so bigger scenes and finer grids fit in a frame. Results must stay **bit-identical** to the scalar path on every platform, because puzzle checking, replay and the native-vs-WASM determinism test depend on it.

## Key Decisions

- **`core::arch` only, no crates.** A `F64x2` / `F32x4` type in `simbiguity-math` wraps `core::arch::wasm32` on WASM, `core::arch::aarch64` NEON and `x86_64` SSE2 natively, with a plain-array scalar fallback. `core::arch` is part of the standard library's `core`, so the zero-external-dependency rule holds.
- **Determinism by construction**: lanes only ever do element-wise IEEE add, sub, mul, div, sqrt, min, max — never fused multiply-add, never horizontal reductions in a different order than the scalar loop. Each lane computes exactly what one scalar iteration would, so SIMD and scalar results are bit-identical. A test enforces this for every kernel against its scalar twin with seeded random inputs.
- **Opt-in at build**: `simd128` is enabled for WASM through `RUSTFLAGS` in `scripts/build-site.sh` (and a `.cargo/config.toml` target section, new). A browser without SIMD (pre-2023 Safari) gets the scalar build, chosen by the existing JS loader with `WebAssembly.validate` on a tiny SIMD probe — so two `.wasm` files per bridge, both under the size budget in `site/pkg-budget.txt`.
- **Structure-of-arrays where it pays**: kernels convert hot `Vec<[f64;3]>` loops to SoA internally only where profiling shows gain; public APIs do not change.
- **Threads were considered and declined for now**: WASM threads need `SharedArrayBuffer`, which needs COOP/COEP response headers that GitHub Pages cannot send. A later plan can revisit with a service-worker shim.

## Implementation

### 1. SIMD types

**New file**: `crates/simbiguity-math/src/simd.rs`

`F64x2`, `F32x4` with `splat`, `load`, `store`, arithmetic, `sqrt`, `min`, `max`, `select`; per-target `cfg` blocks; a teaching module doc on what SIMD is and why FMA is excluded.

### 2. Hot kernels

**Files**: `crates/simbiguity-texture/src/noise.rs`, `crates/simbiguity-fluids/src/poisson.rs`, `crates/simbiguity-fluids/src/advect.rs`, `crates/simbiguity-physics/src/xpbd.rs`, `crates/simbiguity-physics/src/gjk.rs`

Vectorise: 2D noise over rows of texels; CG's dot products / axpy / Laplacian apply (the MIC(0) triangular solves stay scalar — they are sequential); semi-Lagrangian advection per row; XPBD distance-constraint projection in independent graph-coloured batches; GJK support-point search over hull points.

### 3. Build and loader

**Files**: `scripts/build-site.sh`, `site/pkg-budget.txt`

Build each bridge twice (SIMD and scalar); the loader in `site/js/` picks one. Budgets list both.

### 4. Benchmarks

**File**: `xtask/src/bench_fixtures.rs`

Add SIMD vs scalar pairs for each kernel and record speedup ratios (ratio budgets hold on any machine, as the round-6 speed checks established).

## Reused existing code

- `float` helpers from `crates/simbiguity-math/src/float.rs`
- `project_with_sources` from `crates/simbiguity-fluids/src/poisson.rs`
- `grain` and `wood` from `crates/simbiguity-texture/src/wood.rs`
- the ratio-budget bench gate in `xtask/src/bench.rs` (`check_bench`)
- the native-vs-WASM determinism hardening tests from the hardening plan

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `simd_kernels_bit_identical_to_scalar` | 0 | 0 | required | every kernel, 10 000 seeded inputs, compare bits |
| `simd_native_and_wasm_agree` | 0 | 0 | required | state hash after 600 steps of each engine |
| `wood_512_simd_speedup` | ≥ 1.6× | — | target | vs scalar, same machine |
| `poisson_64_cubed_simd_speedup` | ≥ 1.4× | — | target | one projection |
| `cloth_64x64_simd_speedup` | ≥ 1.3× | — | advisory | one second of simulation |

## Scenarios to Demonstrate

- Material library page: texture generation time readout before/after
- Fluids demo at a finer grid running in real time
- A browser without SIMD (forced scalar) producing the same picture