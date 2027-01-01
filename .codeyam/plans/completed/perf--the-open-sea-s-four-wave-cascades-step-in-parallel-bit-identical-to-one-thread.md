---
title: "perf -- The open sea's four wave cascades step in parallel, bit-identical to one thread"
mode: backend
createdAt: "2026-12-29T23:18:38Z"
prefix: "perf"
source: manual
---

## Summary

The open-sea demo works out four layers of waves (long swell down to fine ripples) one after another on a single processor core, even though the four layers do not depend on each other. Its browser ratio ceiling is 75 (`sea` and `sea_simd` in `site/bench-budget.txt`). The repo's CPU ocean performance note in `CLAUDE.md` still records the original 2.0 ms ocean target as open, and that note sets no future plan. The fluids engine already proved the pattern: "Fluids on every core" runs the 64³ room on a `ThreadPool` behind the `Executor` trait, bit-identical to one thread, at ≥ 2.5× on four threads (`fluids_room_hash_identical_serial_vs_pool`). This plan gives the ocean cascades the same treatment: the four cascades of `OceanCascades4F32` step in parallel, natively and in the threaded WASM build, bit-identical to serial.

## Key Decisions

- **Parallelise across cascades first.** Each cascade owns its spectrum, phasors and output grids. Only the FFT plan and scratch buffers are shared, so each worker gets its own scratch. This is the coarsest seam, needs no change to the FFT, and keeps every float operation in the same order, so results stay bit-identical by construction.
- **Target the struct the demo actually steps.** The sea demo builds `OceanCascades4F32` at `LIVE_OCEAN_RES = 128` (`crates/simbiguity-waves-wasm/src/ocean_pack.rs`). The f64 `OceanCascades` used by `ocean_256_step_cost` gets the same executor seam only if it comes for free. No existing ratio test times the demo's struct, so this plan adds one.
- **Serial is the default and stays exactly as fast.** Without an executor, the step runs the current serial loop. The scalar/SIMD/f32 parity tests (`ocean_f32_matches_f64_reference_and_zero_chop_shortcut`, the phasor tests) stay untouched.
- **Threaded WASM reuses the fluids plumbing.** It uses `scripts/build-site-mt.sh`, `site/js/engines/wasm-threads.js`, and the service-worker cross-origin isolation already in place. When isolation is unavailable, the demo falls back to the serial build.
- **Speed rows are targets, not requirements.** Thread speedups depend on the host, so they are measured as same-run ratios like the fluids pool test.

## Implementation

### 1. Executor seam on the cascades

**File**: `crates/simbiguity-waves/src/cascades4.rs`

Add `set_executor(Arc<dyn Executor>)` (as in `crates/simbiguity-fluids/src/stable/step.rs`), plus per-cascade scratch, and make `step` dispatch the four cascade updates through the executor when one is set.

### 2. Bit-identity and speedup tests

**File**: `crates/simbiguity-waves/src/cascades4.rs`

Add `ocean4_hash_identical_serial_vs_pool`, which hashes displacement, normals and foam after 30 steps on a 4-thread `ThreadPool`. Add the ignored same-run ratio test `ocean4_128_pool_speedup` (pool vs serial), and list it in `crates/simbiguity-waves/timing-inventory.toml`. Add the ignored `ocean4_128_step_cost`, a serial ratio guard for the demo's struct.

### 3. Threaded sea bridge

**File**: `crates/simbiguity-waves-wasm/src/ocean_pack.rs`

On the threads target, attach a pool to the scene's cascades, mirroring `crates/simbiguity-fluids-wasm/src/threads.rs`. Add the waves bridge to `scripts/build-site-mt.sh`, and make the sea demo pick the threaded module when the page is cross-origin isolated.

### 4. Browser measurement and budgets

**File**: `site/bench-budget.txt`

Re-measure `sea` and `sea_simd` with `scripts/browser-bench-runner.js` and tighten the ceilings to the new numbers plus headroom. Update the ocean performance note in `CLAUDE.md` with the measured result.

## Reused existing code

- `Executor`, `ThreadPool` in `crates/simbiguity-core/src/parallel.rs` and `crates/simbiguity-core/src/parallel/pool.rs`
- The fluids pool wiring in `crates/simbiguity-fluids-wasm/src/threads.rs` and `Fluid::set_executor` in `crates/simbiguity-fluids/src/stable/step.rs`
- `OceanCascades4F32`, `DEFAULT_CASCADE_SIZES_4` in `crates/simbiguity-waves/src/cascades4.rs`
- `site/js/engines/wasm-threads.js`, `scripts/build-site-mt.sh`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `ocean4_hash_identical_serial_vs_pool` | 0 | 0 | required | differing bits, serial vs 4-thread pool |
| `ocean4_128_pool_speedup` | ≥ 2.5 | — | target | serial ÷ 4-thread step time, same run |
| `ocean4_128_step_cost` | ≤ 1.0 | — | advisory | serial step must not get slower (ratio vs its pre-change value) |
| `"sea"` | ≤ 35 | — | advisory | browser ratio ceiling after re-measure, threaded build (today 75) |

## Scenarios to Demonstrate

- The sea demo at default wind, serial and threaded, frame-identical
- The speedup table for 1, 2 and 4 threads
- A non-isolated page falling back to the serial build