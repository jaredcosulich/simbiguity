---
title: "perf -- Compile the hot simulation crates for speed instead of size, and check LTO keeps the overrides"
mode: backend
createdAt: "2026-12-17T14:08:25Z"
prefix: "perf"
source: manual
dependsOn: ["perf--measure-every-demo-s-speed-in-the-browser-per-demo-step-encode-and-frame-time-gated-by-ratio-budgets"]
---

## Summary

Compile the hot simulation code for speed instead of size. The release profile in `Cargo.toml` is `opt-level = "z"` (smallest code), with `opt-level = 3` overrides for only 11 crates. The math library (FFT, trig, the SIMD layer), waves, optics, physics, rivers, wildfire, lightning, flocks, render and every bridge still ship size-optimised, which typically costs 1.3–2× on numeric loops. This plan moves the hot crates to speed optimisation and checks whether link-time optimisation through size-optimised bridges undoes the existing overrides.

## Key Decisions

- Measure first with the browser bench (prerequisite plan), crate by crate, and keep only overrides that win.
- Investigate the LTO interaction: with fat LTO, code inlined into a `z` bridge may be compiled at `z`. If so, compile bridges at 3 too, or move the hot loops behind non-inlined entry points.
- Accept the WASM size growth within the existing `site/pkg-budget/` ratchet, raising specific budgets only with the measured speed gain recorded next to them.
- Native C libraries already use `opt-level = 3` and are unaffected.

## Implementation

### 1. Profile overrides

**File**: `Cargo.toml`

Per-package `opt-level = 3` for the hot crates and bridges that measurably benefit.

### 2. LTO check

**File**: `scripts/build-site.sh`

Build variants and compare disassembly/timings to confirm the overrides reach the shipped code.

### 3. Size budgets

**File**: `site/pkg-baseline.txt`

Update baselines for the changed bridges, each with its measured speedup.

## Reused existing code

- `Cargo.toml` profile overrides (pattern already used for fluids, terrain, wind and others)
- `site/pkg-budget/` (size ratchet)
- browser bench from the measurement plan

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `ocean_step_speedup_from_opt_level` | >= 1.3 | — | target | browser bench, before vs after |
| `wasm_size_growth_per_bridge` | ≤ 15% | — | advisory | per changed bridge |

## Scenarios to Demonstrate

- Before/after browser bench table for each changed crate
- Size budget file showing each increase with its speedup