---
title: "perf -- SIMD builds of the surf, avalanche and rivers demos run no slower than their plain builds"
mode: backend
createdAt: "2026-12-29T23:18:54Z"
prefix: "perf"
source: manual
---

## Summary

Every demo ships in two builds: a plain build, and a SIMD build that is supposed to be faster because it does two numbers at once. For the surf, avalanche and rivers demos, the browser speed budgets say the SIMD build is *slower*. In `site/bench-budget.txt` these ceilings are browser ratios (time in WebAssembly ÷ a same-page reference loop), set from measurement with headroom: `surf` 350 vs `surf_simd` 1600 (4.6× worse), `avalanche` 95 vs `avalanche_simd` 150 (1.6×), and `rivers` 30 vs `rivers_simd` 40 (1.3×). Natively the same kernels are faster with SIMD: `surf_128_simd_speedup`, `avalanche_128_simd_speedup` and their siblings are gated at ≥ 1.2× in `xtask/src/bench_fixtures.rs`. So the slowdown appears only in the browser. Surf and avalanche both build their hot loops from `simbiguity_math::simd::F64x2`, so a shared cause in how `F64x2` lowers to wasm `simd128` is the leading suspect. This plan measures the inversion in the browser, finds the cause, and fixes it so each SIMD build is at least as fast as its plain build, with states that stay bit-identical.

## Key Decisions

- **Measure first, because the premise rests on ceilings.** The ceilings were set from a measured sweep with headroom ("Measured across all 78 demos in headless Chromium (scalar .wasm and .simd.wasm) with headroom" in `site/bench-budget.txt`), but the raw sweep is not committed. Step 1 re-measures per-export step time and encode time for both variants. If the inversion is in encode, not step, follow it there. If it does not reproduce, record the numbers, tighten the stale ceilings, and stop.
- **One plan for the three demos.** Two of them share the `F64x2` seam, and one profile of `surf_simd` is likely to explain the others. If the causes turn out to be unrelated per crate, fix each in this plan only when its fix is local; otherwise report it.
- **Likely causes to check in order:** `F64x2` methods not inlined across the crate boundary in the wasm build (a call per lane-op); lane extract/replace round-trips inside hot loops; branchy `select`/`min`/`max` paths that V8 scalarises; and the SIMD `.wasm` built with a different `opt-level` or LTO setting than the plain build (see the completed plan "Compile the hot simulation crates for speed instead of size").
- **Bit-identity is non-negotiable.** `surf_step_scalar_matches_step_bit_for_bit` and `avalanche_step_scalar_matches_step_bit_for_bit` must stay green. A fix that changes results is not a speed fix.
- **Budgets only get tighter.** After the fix, lower each `_simd` ceiling to the new measurement plus the file's usual headroom. No ceiling is raised.

## Implementation

### 1. Reproduce and break down the inversion

**File**: `scripts/browser-bench-runner.js`

Run with `--demo surf --variants scalar,simd` (then avalanche and rivers) and record the step and encode ms per variant from the probe's `pendingStep`/`pendingEncode` split. Put the table in the plan's journal. If the split is not already printed per variant, add that output to the runner (`scripts/browser-bench/probe.js` already separates the two).

### 2. Find the cause in the SIMD build

**File**: `crates/simbiguity-math/src/simd.rs`

Compare the two `.wasm` builds of `simbiguity_surf_wasm` (function sizes, call counts into `F64x2` helpers, `opt-level` in the built profile). Confirm or rule out the causes listed above, starting with `crates/simbiguity-surf/src/circulation.rs`.

### 3. Fix the cause

**File**: `crates/simbiguity-math/src/simd.rs`

Apply the fix at the narrowest point that explains every affected demo. That could be `#[inline(always)]` on wasm `F64x2` ops, removing lane round-trips in the hot loop, or aligning the SIMD build's profile with the plain build in `scripts/build-site.sh`. Keep the scalar twins and the bit-identity tests unchanged.

### 4. Tighten the ceilings and add a native guard

**File**: `site/bench-budget.txt`

Lower `surf_simd`, `avalanche_simd` and `rivers_simd` to their new measurements plus headroom. In `site/integration/browser-bench.test.js`, add the browser test titled simd_builds_step_no_slower_than_plain_builds for these three demos. It compares the median step ms of the two variants in the same run, with a `//` description comment above it. If the cause was in `F64x2` lowering, add a native-side regression test in `crates/simbiguity-math/src/simd.rs` that would catch it (for example a check that the hot op compiles without a call, or a ratio test).

## Reused existing code

- `scripts/browser-bench-runner.js` and `scripts/browser-bench/probe.js` (per-export step/encode timing with the same-page reference loop)
- `F64x2` in `crates/simbiguity-math/src/simd.rs`
- `SIMD_SPEEDUP_PAIRS` in `xtask/src/bench_fixtures.rs`
- `surf_step_scalar_matches_step_bit_for_bit` (`crates/simbiguity-surf/src/sim.rs`), `avalanche_step_scalar_matches_step_bit_for_bit` (`crates/simbiguity-avalanche/src/sim.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `surf_step_scalar_matches_step_bit_for_bit` | 0 | 0 | required | differing bits between SIMD and scalar states |
| `avalanche_step_scalar_matches_step_bit_for_bit` | 0 | 0 | required | differing bits between SIMD and scalar states |
| `simd_builds_step_no_slower_than_plain_builds` | ≤ 1.0 | — | target | browser step ms, SIMD ÷ scalar (today ≈ 4.6 by ceilings) |
| `simd_builds_step_no_slower_than_plain_builds` | ≤ 1.0 | — | target | browser step ms, SIMD ÷ scalar (today ≈ 1.6) |
| `simd_builds_step_no_slower_than_plain_builds` | ≤ 1.0 | — | target | browser step ms, SIMD ÷ scalar (today ≈ 1.3) |
| `simd_builds_step_no_slower_than_plain_builds` | ≤ 0.8 | — | advisory | the SIMD build actually earns a speedup |
| `surf_zone_128x128_step` | ≤ 3.0 ms | — | target | existing native budget still holds |

## Scenarios to Demonstrate

- A before/after table of scalar vs SIMD step ms for surf, avalanche and rivers
- Bit-identical states after the fix
- Tightened ceilings in `site/bench-budget.txt`