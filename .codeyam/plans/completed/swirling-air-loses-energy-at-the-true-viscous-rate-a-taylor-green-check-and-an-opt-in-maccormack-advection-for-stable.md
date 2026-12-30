---
title: "Swirling air loses energy at the true viscous rate: a Taylor-Green check and an opt-in MacCormack advection for stable fluids"
mode: backend
createdAt: "2026-12-29T23:18:30Z"
source: manual
---

## Summary

A smooth swirl of air should slow down only because of the air's own stickiness (its viscosity), and for one classic swirl pattern, the Taylor–Green vortex, the exact slowdown is known: its energy falls as `exp(−4νk²t)`. The smoke and air engine (`simbiguity-fluids`, "stable fluids") moves velocity with first-order semi-Lagrangian advection. That method is known to smear swirls away much faster than real viscosity does, and nothing in the repo measures how much. The nearest checks are `smoke_mass_is_nearly_conserved_by_advection` and `channel_flow_settles_to_a_parabola`, and neither measures energy loss over time. This plan adds the Taylor–Green check, measures the extra numerical decay of the current scheme, and adds an opt-in second-order advection (MacCormack with the Selle et al. 2008 clamp) that meets an error bound against the exact decay.

## Key Decisions

- **Taylor–Green on a periodic box.** `u = U sin(kx) cos(ky)`, `v = −U cos(kx) sin(ky)` with `k = 2π/L` is an exact solution of the incompressible Navier–Stokes equations, and it needs no walls. The grid already supports periodic sides (`Grid::periodic`, `periodic_sides_must_come_in_pairs`). Set gravity, buoyancy and `vorticity` confinement to zero so viscosity is the only physical loss.
- **Choose ν so that the exact energy halves over the run.** Then a scheme that adds as much numerical viscosity as the physical viscosity misses by a clearly visible factor. The scheme cannot hide inside a nearly-flat curve.
- **The new scheme is opt-in, and the default stays bit-identical.** Add an `advection` field to `FluidParams` that defaults to the current semi-Lagrangian scheme. `fluids_room_hash_unchanged_from_golden`, `fluids_room_hash_identical_serial_vs_pool` and every demo keep their exact bytes. A later plan can switch demos over once this plan has proven the new scheme.
- **MacCormack with the min/max clamp, not BFECC.** It costs one extra backward trace per sample and reuses `advect_into`. The clamp keeps it unconditionally stable, which is the property stable fluids exists for. Where the clamp trips, the scheme falls back to the semi-Lagrangian value.
- **The baseline is measured, not judged.** The semi-Lagrangian error is recorded in the test output and the capability card as an honest number. Only the new scheme has to meet the bound.
- **No tolerance is loosened.** The 2% smoke-mass bound must also hold under the new scheme.

## Implementation

### 1. Advection selector in params

**File**: `crates/simbiguity-fluids/src/params.rs`

Add `pub advection: Advection` (`SemiLagrangian` by default, plus `MacCormack`), validated like the other fields. Every constructor keeps the default.

### 2. MacCormack advection kernel

**File**: `crates/simbiguity-fluids/src/advect.rs`

Add `advect_maccormack_into` for cell fields and the matching face-velocity variant. Each does a forward trace, then a backward trace, then the error-corrected value clamped to the min/max of the stencil it sampled. Reuse the existing scratch buffers so `warm_step_allocates_nothing` stays green. Add unit tests: a uniform field is unchanged, a whole-cell shift is exact, and the clamp never creates a new extreme.

### 3. Wire the selector into the step

**File**: `crates/simbiguity-fluids/src/stable/step.rs`

Stage 1 dispatches on `params.advection`. Add the SIMD and pool paths only if the scalar version is bit-identical to them, using the existing `*_matches_scalar_bit_for_bit` pattern. Otherwise the new scheme stays scalar-only in this plan.

### 4. Taylor–Green tests

**File**: `crates/simbiguity-fluids/src/stable.rs`

Add a test-only (or public, documented) way to set the initial face velocities from a function. Then add `taylor_green_decays_at_the_viscous_rate` (64×64, periodic, MacCormack) and `taylor_green_error_shrinks_with_grid_refinement` (32² vs 64²). Also add `semi_lagrangian_taylor_green_numerical_decay_is_reported`, which only prints the baseline excess decay and asserts nothing beyond it being finite. Each test needs a `///` comment written for a learner.

### 5. Model card

**File**: `crates/simbiguity-fluids/capabilities/incompressible-flow-by-pressure-projection.toml`

Record the Taylor–Green benchmark, the baseline numerical decay and the MacCormack result in this capability's validation list.

## Reused existing code

- `advect_into`, `advect_pair_into` in `crates/simbiguity-fluids/src/advect.rs`
- `Fluid::kinetic_energy`, `Fluid::new` in `crates/simbiguity-fluids/src/stable.rs`
- `Grid::periodic` in `crates/simbiguity-fluids/src/grid.rs`
- The bit-identity test pattern of `simd_advection_matches_scalar_bit_for_bit`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `taylor_green_decays_at_the_viscous_rate` | 1.0 | 5% | target | E_sim(T)/E_exact(T), MacCormack, 64², exact decay to 0.5 |
| `taylor_green_error_shrinks_with_grid_refinement` | ≥ 2.0 | — | target | decay error at 32² ÷ error at 64² (MacCormack) |
| `taylor_green_decays_at_the_viscous_rate` | 0 | 1e-6 | required | max divergence after projection, every step |
| `smoke_mass_is_nearly_conserved_by_advection` | 1.0 | 2% | required | existing bound, must also hold with MacCormack |
| `semi_lagrangian_taylor_green_numerical_decay_is_reported` | ≥ 0 | — | advisory | baseline excess decay, recorded only |

## Scenarios to Demonstrate

- Energy over time against the exact exponential for both schemes on one chart
- 32² vs 64² showing the error shrinking
- The default scheme: the golden room hash unchanged