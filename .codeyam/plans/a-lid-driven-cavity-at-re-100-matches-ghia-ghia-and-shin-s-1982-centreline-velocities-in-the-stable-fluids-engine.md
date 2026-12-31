---
title: "A lid-driven cavity at Re 100 matches Ghia, Ghia and Shin's 1982 centreline velocities in the stable-fluids engine"
mode: backend
createdAt: "2026-12-31T12:10:54Z"
source: manual
---

## Summary

The stable-fluids engine (`crates/simbiguity-fluids`, `Fluid` in `crates/simbiguity-fluids/src/stable.rs`) is checked against two analytic flows. Plane Poiseuille is covered by `channel_flow_settles_to_a_parabola` (`u_max/u_mean = 1.5`), and Taylor–Green decay by the completed Taylor–Green plan. Both have straight, parallel or periodic streamlines. Nothing checks a recirculating, wall-driven flow, though the smoke, kettle and room demos are full of them, and that is where semi-Lagrangian advection and the wall treatment are most likely to go wrong.

The standard published benchmark is the 2D lid-driven square cavity at Re = 100: U. Ghia, K. N. Ghia & C. T. Shin, "High-Re solutions for incompressible flow using the Navier–Stokes equations and a multigrid method", *J. Comput. Phys.* 48 (1982) 387–411, doi:10.1016/0021-9991(82)90058-4, Tables I and II. At Re = 100, Ghia's vertical-centreline `u` reaches its minimum `−0.21090` at `y = 0.4531`. The horizontal-centreline `v` has its maximum `0.17527` at `x = 0.2344` and its minimum `−0.24533` at `x = 0.8047`. This plan adds the moving-wall boundary the engine lacks, then tests the steady cavity flow against Ghia's tabulated centreline profiles.

## Investigation

- `Boundary` (`crates/simbiguity-fluids/src/grid.rs`) has `Wall`, `Open`, `Inflow(f64)` and `Periodic`. A wall can push fluid *in* (`Inflow`, normal speed), but no wall slides *along* itself, so a lid-driven cavity cannot be built today.
- Viscous diffusion (`crates/simbiguity-fluids/src/diffuse.rs`, `Stencil::for_velocity`) applies no-slip through an imaginary ghost `−q` beyond a wall (`diag[f] += 2.0 * c`). A wall sliding at tangential speed `U` is the same stencil with ghost `2U − q`. The diagonal is unchanged, and `2c·U` moves to the right-hand side through the existing `fixed_rhs` path. This is a small, local change.
- Face classification (`Grid::classify` in `crates/simbiguity-fluids/src/grid.rs`) returns `Face::Fixed(0.0)` for wall normals. A sliding wall still has zero normal velocity, so the pressure projection is untouched.
- `FluidParams::air(nx, ny, 1, h, dt)` builds a flat 2D box (nz = 1 is supported, as the Poiseuille test shows). `p.viscosity`, `p.gravity = 0`, `p.advection = Advection::MacCormack` (the opt-in second-order scheme with Selle et al. 2008 limiting, `crates/simbiguity-fluids/src/params.rs`) and `p.pressure_tolerance` are all settable.
- Advection samples faces semi-Lagrangianly. Near a wall, back-traced points are clamped to the interior. In the cavity, the lid's momentum enters through the viscous ghost. The plan's first step measures whether advection also needs the ghost; it is added only if the centreline error says so.
- Cost: Re = 100 with U = 1 and L = 1 m means ν = 0.01 m²/s. Steady state needs about t ≈ 30 L/U. At 64 × 64 with dt = 0.5·dx/U ≈ 0.0078 s that is about 3 800 steps on 4 096 cells, with the multigrid-preconditioned pressure solve. This is affordable in `crates/simbiguity-fluids/tests/validation.rs`, which already hosts the Martin–Moyce checks. The 128 × 128 refinement run is about 8× the work and is marked `#[ignore = "validation_slow"]` if the partition's budget needs it.

## Key Decisions

- **Add `Boundary::Sliding([f64; 3])`, a wall moving tangentially.** Construction validates that the component normal to its side is zero and that all components are finite, with a clear `FluidError::InvalidParameter`. Nothing else changes for existing boundaries, and every current golden hash (`fluids_room_hash_unchanged_from_golden`) must stay bit-identical.
- **Compare against Ghia's tabulated points, not a fitted curve.** The 17 published vertical-centreline points and 17 horizontal-centreline points are embedded as test data, citing table and row. Simulated profiles are read off the faces by linear interpolation at Ghia's coordinates.
- **MacCormack advection for the benchmark.** The first-order default is documented to be diffusive, which is the reason the opt-in exists. The benchmark measures the scheme a viewer would choose for accuracy. A printed (not asserted) first-order run is kept for the record.
- **Steady state by evidence.** Stop when `max |Δu|/dt < 1e-5 s⁻²` over a 1 s window, or at t = 40 s, whichever comes first. A run that hits the cap fails the test rather than being compared unsettled.
- **No tolerance is tuned after the fact.** If the 5 % rows fail, the fix goes into the wall stencil or the advection boundary handling.

## Implementation

### 1. Sliding-wall boundary

**Files**: `crates/simbiguity-fluids/src/grid.rs`, `crates/simbiguity-fluids/src/diffuse.rs`, `crates/simbiguity-fluids/src/params.rs` (validation)

Add the `Sliding` variant. In `Stencil::for_velocity`, the ghost for a tangential component on a sliding side contributes `2c·U_t` to `fixed_rhs`. Treat it as `Wall` everywhere a normal-velocity decision is made. Add unit tests for the rejected normal component and for "a sliding lid over still fluid drags the first interior row the right way at one step" (the sign check).

### 2. Ghia data and centreline sampling (test-local)

**File**: `crates/simbiguity-fluids/tests/validation.rs`

Add const arrays `GHIA_RE100_U` and `GHIA_RE100_V` (y or x, value), and helpers that sample `u` on `x = 0.5` and `v` on `y = 0.5` by bilinear interpolation of the MAC faces.

### 3. `lid_driven_cavity_re100_matches_ghia_1982`

Build a 64 × 64 box, walls on every side except the top, which is `Sliding([1, 0, 0])`. Set ν = 0.01, gravity 0, MacCormack advection and pressure tolerance 1e-10. Run to steady state, then assert the rows below and print the simulated and Ghia values side by side.

### 4. `lid_driven_cavity_error_shrinks_with_refinement`

Compare the RMS centreline-`u` error at 32 × 32 and at 64 × 64, plus 128 × 128 if it stays within budget.

### 5. Wiring

Register the tests. Add a capability file `crates/simbiguity-fluids/capabilities/lid-driven-cavity-ghia-1982.toml`, modelled on `viscous-channel-flow-plane-poiseuille.toml`, whose `proves` lists the two new tests. A cavity preset in the demo is optional and out of scope.

## Reused existing code

- `FluidParams::air`, `Fluid::{new, advance, fields, grid}` and `Grid::face`
- The `Advection::MacCormack` path in `crates/simbiguity-fluids/src/advect.rs` (`advect_faces_maccormack`)
- The no-slip ghost logic and `fixed_rhs` in `crates/simbiguity-fluids/src/diffuse.rs`
- The print-both validation style and helpers in `crates/simbiguity-fluids/tests/validation.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `lid_driven_cavity_re100_matches_ghia_1982` | −0.21090 | 5% | required | minimum of u on the vertical centreline (Ghia Table I, Re = 100) |
| `lid_driven_cavity_re100_matches_ghia_1982` | 0.17527 | 5% | required | maximum of v on the horizontal centreline (Ghia Table II) |
| `lid_driven_cavity_re100_matches_ghia_1982` | −0.24533 | 5% | required | minimum of v on the horizontal centreline (Ghia Table II) |
| `lid_driven_cavity_re100_matches_ghia_1982` | 0.4531 | 0.016 | target | y of the u minimum (one cell at 64 × 64) |
| `lid_driven_cavity_re100_matches_ghia_1982` | ≤ 0.015 | — | target | RMS u error over Ghia's 15 interior points |
| `lid_driven_cavity_error_shrinks_with_refinement` | ≥ 1.5 | — | target | RMS error at 32² ÷ RMS error at 64² |
| `fluids_room_hash_unchanged_from_golden` | 0 | — | required | differing bytes in the existing golden (no regression from the new boundary) |

## Scenarios to Demonstrate

- The steady Re = 100 cavity: the primary vortex just above centre and the two weak corner eddies, with smoke dye as the tracer
- Centreline u and v profiles drawn over Ghia's 1982 points (the test prints both)
- The same cavity at 32², 64² and 128², showing the profile converging