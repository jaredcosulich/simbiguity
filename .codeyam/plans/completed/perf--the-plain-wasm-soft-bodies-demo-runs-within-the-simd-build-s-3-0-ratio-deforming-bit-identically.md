---
title: "perf -- The plain-wasm soft-bodies demo runs within the SIMD build's 3.0 ratio, deforming bit-identically"
mode: backend
createdAt: "2026-12-30T21:03:22Z"
prefix: "perf"
source: manual
---

## Summary

The soft-bodies demo (neo-Hookean XPBD rubber, jelly and plastic metal) is the clearest case of a plain-wasm build lagging its SIMD twin. `site/bench-budget.txt` allows `max_ratio softbodies 5.5` but `softbodies_simd 3.0`. The native gate, `rubber_ball_1000_tets_frame_cost` in `crates/simbiguity-physics/src/softbody_tests.rs`, still allows a same-run ratio of 5.0 against the reference work loop for five frames of a 1,080-tet ball at 8 substeps. This plan brings the plain build to the SIMD build's 3.0 ceiling and tightens the native ratio to match, with the deformation bit-identical.

## Key Decisions

- **Re-measure first.** Commit 38bf9a5d found that plain wasm32 emitted no `f64.sqrt` and ran a software sqrt about 75,000 times per tick. Its fix in `simbiguity-math`'s fallback sqrt applies crate-wide and may already have closed most of this gap, since the neo-Hookean constraint and the contact projection both take square roots. Re-run the browser bench for `softbodies` and `softbodies_simd`, and run `rubber_ball_1000_tets_frame_cost` on native, before writing code. If the gap is closed, tighten the two ceilings and stop.
- **If it is not closed, find the scalar-only cost with a disassembly count and stage timings**, as the weather plan did. Count `f64.sqrt` and calls to the software fallback in the plain `simbiguity_physics_wasm.wasm`, and time the tet-constraint pass (`softbody/kernel.rs`) apart from the contact pass (`softbody/contacts.rs`). Fix the hot pass, not the whole module.
- **Bit-identical deformation is the invariant**: centroid, volume and every vertex position after 300 frames must match before and after, in both builds.
- **The wasm size caps are not raised.** A fix that pushes `simbiguity_physics_wasm.wasm` over its cap in `site/pkg-baseline.txt` is the wrong fix.

## Implementation

### 1. Baseline and stage timings

**File**: `crates/simbiguity-physics/src/softbody_tests.rs`

Add `rubber_ball_stage_timings` (tet constraints vs contacts vs integration, p50 per stage). Register it in `crates/simbiguity-physics/timing-inventory.toml`. Record the browser baseline in the journal.

### 2. Fix the scalar hot pass

**Files**: `crates/simbiguity-physics/src/softbody/kernel.rs`, `crates/simbiguity-physics/src/softbody/contacts.rs`

Route the pass's square roots and normalisations through the native-sqrt helpers the cloth fix introduced in `crates/simbiguity-physics/src/xpbd.rs`. Hoist per-tet invariants (rest-shape inverse, volume) that are recomputed every substep.

### 3. Tighten the gates

**Files**: `site/bench-budget.txt`, `crates/simbiguity-physics/src/softbody_tests.rs`

Set `max_ratio softbodies` to 3.0 and lower `MAX_RATIO` in `rubber_ball_1000_tets_frame_cost` from 5.0 to 3.0.

## Reused existing code

- `TetMesh::sphere`, `SoftBody`, `SoftBodyMaterial` from `crates/simbiguity-physics/src/softbody.rs`
- `measure_interleaved_ratio`, `check_ratio_budget`, `reference_work_loop` from `simbiguity-core` timing, as used in `rubber_ball_1000_tets_frame_cost`
- The native-sqrt helpers in `crates/simbiguity-physics/src/xpbd.rs` from the weather fix

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `rubber_ball_1000_tets_frame_cost` | ≤ 3.0 | — | target | same-run ratio to the reference loop (was 5.0) |
| `softbodies_browser_ratio` | ≤ 3.0 | — | target | plain-wasm browser ratio (ceiling was 5.5) |
| `softbodies_simd_browser_ratio` | ≤ 3.0 | — | target | unchanged ceiling, must not regress |
| `rubber_ball_bit_identical_after_300_frames` | 0 | 0 | target | differing vertex bits, before vs after, both builds |
| `rubber_ball_stage_timings` | ≤ 1.5 | — | advisory | ratio of plain to SIMD build per stage |

## Scenarios to Demonstrate

- Soft-bodies demo, rubber ball dropped on the floor in the plain build: the same squash and bounce, with the status row's plain-build ratio at or under 3.0.
- Plastic metal bar bent past yield: the identical permanent set in both builds.