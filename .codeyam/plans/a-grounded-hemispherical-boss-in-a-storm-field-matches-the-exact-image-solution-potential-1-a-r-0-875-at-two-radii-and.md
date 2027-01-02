---
title: "A grounded hemispherical boss in a storm field matches the exact image solution: potential 1 − a³/r³ = 0.875 at two radii and a 3× tip field"
mode: backend
createdAt: "2027-01-02T01:50:01Z"
source: manual
---

## Summary

The lightning engine's 3-D Laplace solver (`LaplaceGrid3d`, `crates/simbiguity-lightning/src/laplace/grid3d.rs`, solved by MGPCG in `crates/simbiguity-lightning/src/laplace/multigrid3d.rs`) drives the dielectric-breakdown growth and the tall-mast strike preference (`tall_mast_attracts_strikes`, `crates/simbiguity-lightning/src/strike.rs`). It is checked against separable sin·sin·sinh potentials in a box (`crates/simbiguity-lightning/src/laplace/exact_tests.rs`). Those tests have no conductor *inside* the domain. But a grounded object poking into the storm field is what matters for lightning: it concentrates the field at its tip and shields the ground around it. No test checks that effect against physics.

The textbook case is a grounded hemispherical boss of radius a on a grounded plane in a uniform vertical field E₀. By the method of images it is the same problem as a conducting sphere in a uniform field (Jackson, *Classical Electrodynamics*, 3rd ed., §2.5; the "hemispherical boss" model of lightning-rod field enhancement, e.g. Rakov & Uman, *Lightning: Physics and Effects*, §17). The exact potential is

φ = E₀·y·(1 − a³/r³),

so:

- on any ray, φ/(E₀y) = 1 − a³/r³, which is **0.8750** at r = 2a whatever the angle
- the vertical field on the axis is E₀(1 + 2a³/r³), which is **1.2500 E₀** at r = 2a
- the field at the ground beside the boss is E₀(1 − a³/ρ³), which is **0.8750 E₀** at ρ = 2a. This is the shielding a lightning rod gives
- the field at the tip is exactly **3 E₀**

## Investigation

- **Domain truncation is removed.** All six outer faces are fixed to the exact φ, the floor and the boss cells (r ≤ a) to 0. So the only errors are discretisation and the staircase sphere.
- **Staircase error is first order.** A scratch SciPy 7-point CG solve of this exact setup (a in cells, domain ±4a × 4a × ±4a) gave:

  | a (cells) | φ ratio at r = 2a (axis) | 45° ray, r ≈ 2a | E_y at 2a | ground field at ρ = 2a |
  |---|---|---|---|---|
  | 12 | +1.22% | +1.15% | −2.03% | +1.11% |
  | 16 | +0.86% | +0.76% | −1.45% | +0.78% |

  The errors fall as 1/a (ratio 0.70–0.72 from a = 12 to 16, against 12/16 = 0.75). This is the voxelised boss looking slightly smaller than a. The bands below are set at a = 16 with about 1.7× headroom. The tip field is where the staircase hurts most: the replay read 3.90 at the node just above the tip. So the tip row is a target with a wide band, not a required row.
- **Grid sizes.** At a = 16 the grid is 129 × 65 × 129 (1.08 M cells), which suits the multigrid's 2ᵏ + 1 sizes. The a = 12 run for the convergence row is 97 × 49 × 97.
- **Sign convention.** `field_at_cell` returns −∇φ by central differences, so with φ increasing upward, E_y reads −E₀(1 + 2a³/r³). The test compares magnitudes.

## Key Decisions

- **The solver changes, not the expected value.** 1 − a³/r³, 1 + 2a³/r³ and 3 are computed in the test. If a required row misses, check the fixed-cell handling in the MGPCG operator and the red-black sweep. Never widen the band.
- **Convergence is part of the claim.** A staircase check alone could pass for the wrong reason. The convergence row shows the error shrinks at first order in 1/a, the rate a voxelised conductor should give.
- **No existing check loosens.** `laplace_3d_matches_discrete_sin_sin_sinh`, `laplace_3d_converges_at_second_order`, `solve_laplace_3d_mgpcg_converges_fast_with_internal_electrode` (≤ 20 iterations) and the `crates/simbiguity-lightning/tests/realtime_budget.rs` timings keep their limits.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-lightning/tests/grounded_boss.rs` (new)

Build `LaplaceGrid3d::new(8a+1, 4a+1, 8a+1)` with y vertical and the boss centred on the floor. `set_fixed` the floor, the r ≤ a cells and the outer faces, with E₀ = 1 per cell. Then `solve(1e-10, 200)`.

- `boss_potential_at_two_radii_on_axis_is_seven_eighths`: φ(0, 2a, 0)/(2a) at a = 16.
- `boss_potential_at_two_radii_on_a_45_degree_ray_matches`: φ at the node (m, m, 0) with m = round(2a/√2), divided by y·(1 − a³/r³) at that node's exact r.
- `boss_axis_field_at_two_radii_is_one_and_a_quarter`: |`field_at_cell`(centre, 2a, centre).y|.
- `boss_shields_the_ground_to_seven_eighths_at_two_radii`: φ at (2a, 1, 0), divided by the exact φ there.
- `boss_error_shrinks_at_first_order`: the axis-potential error at a = 16 divided by the error at a = 12.
- `boss_tip_field_is_three_times_the_storm_field`: φ at the node just above the tip, divided by dx.

### 2. Fix, if the tests fail

**Files**: `crates/simbiguity-lightning/src/laplace/grid3d.rs`, `crates/simbiguity-lightning/src/laplace/multigrid3d.rs`, `crates/simbiguity-lightning/src/laplace/multigrid3d_ops.rs`

Check that fixed interior cells are treated as Dirichlet in the operator and in every coarse level's restriction, and that the residual is taken over free cells only.

### 3. Capability text

**File**: `crates/simbiguity-lightning/capabilities/lightning-laplace-solver.toml`

Add the grounded-boss result, φ = E₀y(1 − a³/r³) with 3E₀ at the tip and 0.875 E₀ at the ground two radii out, to `description`, and add the new tests to `proves`.

## Reused existing code

- `LaplaceGrid3d::{new, set_fixed, solve, get, field_at_cell}` (`crates/simbiguity-lightning/src/laplace/grid3d.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `boss_potential_at_two_radii_on_axis_is_seven_eighths` | 0.8750 | ±1.5% | required | φ/(E₀y) = 1 − a³/r³ at r = 2a, a = 16 cells |
| `boss_potential_at_two_radii_on_a_45_degree_ray_matches` | 1.000 | ±1.5% | required | grid φ / exact φ at the 45° node near r = 2a |
| `boss_axis_field_at_two_radii_is_one_and_a_quarter` | 1.2500 | ±2.5% | required | E/E₀ = 1 + 2a³/r³ at r = 2a |
| `boss_shields_the_ground_to_seven_eighths_at_two_radii` | 1.000 | ±1.5% | required | grid φ / exact φ at ρ = 2a, one cell above the ground (exact E ≈ 0.875 E₀) |
| `boss_error_shrinks_at_first_order` | 0.75 | ±0.10 | target | error(a = 16)/error(a = 12); first order gives 12/16 |
| `boss_tip_field_is_three_times_the_storm_field` | 3.000 | ±35% | target | E/E₀ at the tip; a staircase sphere over-reads it |

## Scenarios to Demonstrate

- The lightning-rod demo with a rounded boss on flat ground under a uniform storm field: field-line crowding at its tip, and a readout showing the ground two radii away at seven-eighths of the open-field strength