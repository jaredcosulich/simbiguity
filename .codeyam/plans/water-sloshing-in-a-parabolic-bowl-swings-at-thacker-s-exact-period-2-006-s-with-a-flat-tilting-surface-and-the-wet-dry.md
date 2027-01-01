---
title: "Water sloshing in a parabolic bowl swings at Thacker's exact period 2.006 s with a flat tilting surface, and the wet-dry shoreline loses no volume"
mode: backend
createdAt: "2027-01-01T21:52:20Z"
source: manual
---

## Summary

The rivers engine's shallow-water solver (`RiverField`, `crates/simbiguity-rivers/src/field.rs`) uses HLL fluxes (`hll.rs`), minmod MUSCL with Audusse hydrostatic reconstruction (`reconstruct.rs`), and wet/dry handling (`wetdry.rs`). It is checked today against dam breaks:

- Ritter's dry-bed front at 2√(g h₀), in `field.rs` and `tests/validation.rs`.
- Stoker's wet-bed bore, in `tests/stoker_support/`.
- The Martin & Moyce surge front, in `validation/martin-moyce-1952-surge-front.toml`.

Each of those is a front running over a **flat** bed. None checks water moving over a **curved** bed with a shoreline that wets and dries both ways, over and over. That is what flood waves climbing a valley side do, and it is where the bed-slope source term and the wet/dry fix usually fail: spurious currents, a shoreline that lags, or mass lost at the front.

Thacker (1981, *J. Fluid Mech.* 107:499–508) gives an exact, frictionless solution for exactly that case. Take a parabolic bowl z(x) = h₀(x²/a² − 1). A lens of water h(x,t) = h₀[1 − (x − x*(t))²/a²] slides back and forth in it **rigidly**. The free surface stays a plane, and the velocity u(t) is uniform. The centre moves as x*(t) = −A cos ωt with **ω = √(2 g h₀) / a**. This is the 1D planar-surface case of the SWASHES benchmark set (Delestre et al. 2013, §4.2.1).

With g = 9.81 m/s² (`GRAVITY`, `wetdry.rs`), h₀ = 0.5 m, a = 1 m and A = 0.5 m:

- **ω = 3.132092 rad/s**
- **period T = 2.006067 s**
- peak speed Aω = 1.566 m/s

This plan adds that benchmark to the rivers acceptance suite.

## Investigation

- **Derivation (so the test can assert it).** A uniform u(t) and a planar surface η = z_s(t) + s(t)·x satisfy continuity exactly when s′ = 2h₀u/a² and z_s′ = −u·s. Momentum gives u′ = −g·s, so u″ = −(2gh₀/a²)·u. Choose u = Aω sin ωt, s = −(Aω²/g) cos ωt and z_s = −A²ω² cos²ωt / (2g). Then the depth is exactly the rigid lens above, with the shoreline at x* ± a. The test computes ω and T from g, h₀ and a, and asserts that they match the table to 1e-6.
- **Grid.** The domain is x ∈ [−2, 2] m with Δx = 0.01 m (400 cells), on a 400 × 4 strip with `Boundary::Closed` on every side. The bed is sampled at cell centres. Initial depth is the exact lens at x* = −A with zero velocity (`set_cell_state`), and Manning n = 0 in `RiverField::new`. The lens never reaches the walls: at its extremes it spans [−1.5, 0.5] and [−0.5, 1.5].
- **Watch for failures that compare poorly with Ritter.**
  - A friction path that is not exactly zero at n = 0 (`friction.rs`).
  - The `H_DRY = 1e-10` velocity cut-off stalling the thin edge of the lens.
  - The bed-slope source term not exactly balancing the flux at a wet/dry face, which would produce a spurious current in a lake at rest. The first test checks that lake-at-rest case on the same bowl.
- **Numerical damping is expected.** Minmod limiting and the dry fronts will damp the oscillation and smear the shorelines a little. The tolerances on amplitude and profile are set at the level a second-order well-balanced scheme reaches on SWASHES at this resolution. If the solver misses them, the fix goes in the solver.

## Key Decisions

- **The exact solution is computed in the test, not hard-coded.** ω, T, x*(t) and h(x,t) come from the formulas. The table values are asserted from those formulas to 1e-6 so a mistyped constant cannot slip through.
- **Period from the water's centroid.** x_c(t) = Σhx / Σh is the measure, with upward zero crossings linearly interpolated over three periods. It averages over the whole lens, so it is insensitive to shoreline smear.
- **Join the existing validation file.** The new tests go in `crates/simbiguity-rivers/tests/validation.rs` beside the Martin & Moyce check. `crates/simbiguity-rivers/capabilities/rivers-shallow-water-dam-break.toml` gains the Thacker reference and lists the tests in `proves`.

## Implementation

### 1. Lake at rest in the bowl

**File**: `crates/simbiguity-rivers/tests/validation.rs`

`thacker_bowl_lake_at_rest_stays_still`: fill the same bowl to η = 0 with `fill_to_surface(0.0)`, step 10 s, and take the max |u|.

### 2. The oscillating lens

**File**: `crates/simbiguity-rivers/tests/validation.rs`

Share one private driver that steps with `step_dt` and samples x_c, the volume and the depth profile.

- `thacker_planar_bowl_period`: mean crossing period over three periods, against T.
- `thacker_planar_bowl_centroid_after_one_period`: x_c at t = T, against −A.
- `thacker_planar_bowl_depth_profile_after_one_period`: mean |h − h_exact| at t = T over cells wet in either field.
- `thacker_planar_bowl_conserves_volume`: relative change of `water_volume()` after 3T.

### 3. Capability text

**File**: `crates/simbiguity-rivers/capabilities/rivers-shallow-water-dam-break.toml`

Add Thacker (1981) and SWASHES to `references`, describe the moving-shoreline check, and add the new tests to `proves`.

## Reused existing code

- `RiverField::new`, `set_boundaries`, `set_cell_state`, `fill_to_surface`, `step_dt` (`crates/simbiguity-rivers/src/field.rs`)
- `RiverState::depth`, `hu`, `bed`, `water_volume` (`crates/simbiguity-rivers/src/field.rs`)
- `GRAVITY`, `H_DRY`, `recover_velocity` (`crates/simbiguity-rivers/src/wetdry.rs`)
- `Boundary::Closed` (`crates/simbiguity-rivers/src/field.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `thacker_planar_bowl_period` | 2.006067 s | ±0.010 s | required | T = 2πa/√(2gh₀), g = 9.81, h₀ = 0.5 m, a = 1 m; centroid crossings over 3 periods, Δx = 0.01 m |
| `thacker_planar_bowl_conserves_volume` | 0 | ±1e-12 relative | required | `water_volume()` change after 3T, closed walls |
| `thacker_bowl_lake_at_rest_stays_still` | 0 m/s | ±1e-10 m/s | required | max \|u\| after 10 s with η = 0 in the bowl (well-balanced wet/dry) |
| `thacker_planar_bowl_centroid_after_one_period` | −0.5 m | ±0.01 m | target | x_c(T) = −A cos(2π) |
| `thacker_planar_bowl_depth_profile_after_one_period` | 0 m | ±0.005 m | target | mean \|h − h₀[1 − (x − x*)²/a²]\| at t = T |

## Scenarios to Demonstrate

- The validation run's printout: the lens centroid swinging between −0.5 m and +0.5 m every 2.006 s, its shoreline climbing one side of the bowl and then the other while the surface stays a tilting plane