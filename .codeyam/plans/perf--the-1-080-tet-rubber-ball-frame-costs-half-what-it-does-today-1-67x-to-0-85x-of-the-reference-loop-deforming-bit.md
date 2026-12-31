---
title: "perf -- The 1,080-tet rubber ball frame costs half what it does today (1.67x to 0.85x of the reference loop), deforming bit-identically"
mode: backend
createdAt: "2026-12-31T17:27:03Z"
prefix: "perf"
source: manual
---

## Summary

The 1 080-tet rubber ball is the soft-body engine's benchmark. Its frame (8 XPBD substeps, 1 iteration, plane contact) is measured by `rubber_ball_1000_tets_frame_cost` in `crates/simbiguity-physics/src/softbody_tests.rs`. The reference x86_64 survey in `crates/simbiguity-core/src/timing.rs` records it today at **~1.67× of `reference_work_loop(3_000_000)` (14 ms for 5 frames vs 8.4 ms), i.e. ≈ 2.8 ms per frame**, against a 3.0× ceiling. In the browser, the softbodies demo (`site/demos/softbodies/`) holds a p50 of 16.7 ms but has an **interaction p95 of 23.0 ms and p99 of 24.8 ms** (`site/status/demo-health.json`, recorded 2026-12-21 on the Apple Metal reference Mac). One frame in twenty misses 60 fps. This plan halves the soft-body frame cost and keeps the result bit-identical.

## Investigation

- `SoftBody::step_in_world` (`crates/simbiguity-physics/src/softbody/step.rs`) runs, per substep: `predict_positions` → `resolve_contacts` → `enforce_pins` → `solve_neo_hookean_constraints` → `resolve_contacts` **again** → `enforce_pins` → optional plasticity → `recover_velocities`. With 8 substeps that is 16 contact passes per frame over every surface vertex.
- `solve_neo_hookean_constraints` walks `tet_cache` in graph-coloured order (`graph_color_tets` in `crates/simbiguity-physics/src/softbody/kernel.rs`). Each tet is projected by `project_neo_hookean_tet`, which gathers 4 vertices through `t: [u32; 4]` from an AoS `Vec<Vec3>`. It builds `F = Ds·Q`, the cofactor, `C_D = sqrt(‖F‖² + J² − 4J)` and gradients, and scatters back. Within one colour no two tets share a vertex, so tets in a colour are independent. That is the precondition for two-lane `F64x2` batching to be bit-identical: each lane does exactly the scalar operations.
- `rubber_ball_stage_timings` (`#[ignore = "diagnostic"]`) already prints the p50 split of integration / constraints / contacts via `SoftBody::step_timed`. The first implementation step runs it and records the split in this plan's journal before any change.
- Determinism coverage today: `rubber_ball_bit_identical_after_300_frames` compares two runs **with each other**, and `softbody_deterministic` does the same. Neither pins a golden value, so an optimisation that changes the arithmetic would still pass. A golden state hash must be pinned *before* optimising, as `fluids_room_hash_unchanged_from_golden` and `murmuration_flight_hash_unchanged_from_golden` do for their engines.
- Precedent: the murmuration went from ~1.60× to ~0.24× with bit-identical flight (see the `timing.rs` table and the completed plan "perf -- A 5 000-bird murmuration steps in under 8 ms instead of 45 ms, flying exactly the same").

## Key Decisions

- **Golden first.** Add `rubber_ball_hash_unchanged_from_golden`, the `state_hash()` after 300 frames recorded from the current code. Every optimisation must keep it.
- **Colour-batched SoA kernel.** Repack each colour's tets into SoA arrays (`q`, `alpha`, `lambda`, vertex indices) once at construction. Project two tets per `F64x2` op in lane-wise scalar order, with a scalar tail for odd counts. Gathering and scattering stay scalar, so each vertex sees the same update as today. The order of tets within a colour does not change results, because they touch disjoint vertices. That is what makes this safe.
- **Contacts only where they can act.** Keep both contact passes (they are part of the algorithm and its golden), but test each vertex against the plane's bounding slab first. Interior vertices can never touch the plane, so `resolve_contacts` iterates a precomputed **surface-vertex list**, not all vertices. This is legal only if interior vertices provably never collide. If the stage timing shows contacts under 10% of the frame, skip this step.
- **No parallel threads here.** The fluids engine's pool path stays separate. This plan is single-thread arithmetic so the scalar `.wasm` benefits too.
- The ratio ceiling of 3.0 is unchanged. The new target is a second, tighter check, not a loosened one.

## Implementation

### 1. Pin the golden
**File**: `crates/simbiguity-physics/src/softbody_tests.rs`. Add `rubber_ball_hash_unchanged_from_golden`.

### 2. SoA colour batches
**Files**: `crates/simbiguity-physics/src/softbody/kernel.rs` (or a new `kernel_x2.rs` if kernel.rs passes ~300 lines) and `crates/simbiguity-physics/src/softbody.rs` (construction). Add `project_neo_hookean_pair` on `simbiguity_math::F64x2`, following the `impulse_fixed_x2.rs` / `xpbd_packed.rs` lane-wise patterns already in this crate. Add `kernel_pair_matches_scalar_bit_for_bit` across random tets, including degenerate `C_D ≈ 0` and inverted `J < 0` tets.

### 3. Surface-vertex contacts
**File**: `crates/simbiguity-physics/src/softbody/contacts.rs`. Build the surface vertex list from boundary faces, then `contacts_visit_only_surface_vertices`.

### 4. Record the new numbers
Update the `timing.rs` survey row and add a tighter same-run check `rubber_ball_frame_cost_halved` (`#[ignore = "same_run_ratio"]`).

## Reused existing code

- `SoftBody::{step, step_in_world, step_timed, state_hash}`, `TetMesh::sphere`, `SoftBodyMaterial::new` (`crates/simbiguity-physics/src/softbody.rs`, `softbody/`)
- `graph_color_tets`, `project_neo_hookean_tet`, `tet_gradients` (`crates/simbiguity-physics/src/softbody/kernel.rs`)
- `simbiguity_math::F64x2`, plus the lane-wise packing idioms in `crates/simbiguity-physics/src/xpbd_packed.rs` and `impulse_fixed_x2.rs`
- `simbiguity_core::timing::{measure_interleaved_ratio, reference_work_loop, check_ratio_budget}`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `rubber_ball_frame_cost_halved` | ≤ 0.85 | — | target | median ratio vs `reference_work_loop(3_000_000)`, 5 frames × 5 rounds; today ~1.67× (14 ms / 8.4 ms, `crates/simbiguity-core/src/timing.rs`) |
| `rubber_ball_hash_unchanged_from_golden` | 0 | 0 differing bits | required | 300-frame `state_hash` equals the pre-change golden |
| `kernel_pair_matches_scalar_bit_for_bit` | 0 | 0 differing bits | required | paired vs scalar projection, incl. inverted tets |
| `softbodies_demo_interaction_p95_ms` | ≤ 18.8 | — | advisory | browser, Apple Metal reference Mac; today 23.0 ms p95 / 24.8 ms p99 (`site/status/demo-health.json`, 2026-12-21) |
| `rubber_ball_constraints_stage_us` | ≤ 50% of today | — | advisory | p50 from `rubber_ball_stage_timings`, baseline recorded in step 1 |

`rubber_ball_1000_tets_frame_cost` keeps `MAX_RATIO = 3.0`. `rubber_ball_bit_identical_after_300_frames`, `uniaxial_stretch_recovers_youngs_modulus`, `rubber_volume_preserved_when_squashed` and the cantilever tests keep their tolerances.

## Scenarios to Demonstrate

- The softbodies demo dropping the rubber ball and the jelly cube: same deformation frame for frame (same golden hash), with the frame-time readout showing the lower p95.
- The demo's stats overlay showing the per-stage split (constraints / contacts / integration) before and after.