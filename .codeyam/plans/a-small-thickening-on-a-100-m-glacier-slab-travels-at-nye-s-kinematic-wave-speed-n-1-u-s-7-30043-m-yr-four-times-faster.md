---
title: "A small thickening on a 100 m glacier slab travels at Nye's kinematic-wave speed (n+1)·u_s = 7.30043 m/yr, four times faster than the ice that carries it"
mode: backend
createdAt: "2027-01-02T06:50:07Z"
source: manual
---

## Summary

The shallow-ice glacier solver (`crates/simbiguity-glaciers/src/solver.rs`, `crates/simbiguity-glaciers/src/sia.rs`, `crates/simbiguity-glaciers/src/update.rs`) is checked for a **steady** inclined slab's surface speed (`slab_surface_velocity`), the steady Vialov ice-cap profile (`vialov_steady_profile`), the self-similar Halfar dome (`halfar_dome_spreads_at_the_analytic_rate`) and mass conservation (`ice_volume_matches_mass_balance`, all in `crates/simbiguity-glaciers/tests/acceptance.rs`). The slab test only reads the diagnostic velocity of a slab that is not stepped. Nothing checks **how a disturbance travels down a flowing glacier**, which is how a glacier carries a climate signal to its snout. A flux that is evaluated at the wrong face thickness, or an advective bias that moves thickness downstream too fast or too slow, would leave the unstepped slab-velocity test exactly green and barely move a symmetric dome spreading on a flat bed, while sending surges down a sloping valley at the wrong speed.

Nye (1960) kinematic-wave theory gives the answer. On a slab of thickness H and slope α the Glen (n = 3) ice flux is q = 2A/(n+2)·(ρg sin α)ⁿ·H^{n+2}, and the surface speed is u_s = 2A/(n+1)·(ρg sin α)ⁿ·H^{n+1}. A small thickening travels at **c = ∂q/∂H = (n+1)·u_s = 4·u_s**: four times faster than the ice that carries it. The centroid of a small bump moves at exactly c in the linear limit, because the diffusive part of the flux perturbation integrates to zero.

For the existing slab (H = 100 m, α = 5°, A = 2.4e-24 Pa⁻³ s⁻¹, ρ = 917 kg/m³, g = 9.81 m/s², 31 557 600 s per year): **u_s = 1.82511 m/yr** and **c = 7.30043 m/yr**, so over 100 years a bump moves **730.0 m** while the surface ice moves 182.5 m.

## Investigation

- **Values** come from a scratch python3 check of the closed forms. The same script ran a 1D explicit SIA (sin-slope flux, 100 m cells, 12 km slab, zero-flux head, outflow at the foot) twice, with and without a 0.2 m Gaussian bump (σ = 300 m) at 4 km, and tracked the centroid of the thickness difference: 7.3168 m/yr over 100 years (+0.23%, the amplitude's nonlinear correction; 7.3391 m/yr for a 0.5 m bump). The bump volume was conserved to 1.3e-11 relative. A tan-slope flux instead of sin-slope would read 1.15% high (1/cos³ 5°), still inside ±2%.
- **Subtracting a reference run** cancels the thinning wave that starts at the domain's head and the foot's outflow, so only the bump remains.
- **The API reaches it.** `Glacier::with_params(nx, nz, &bed, dx, GlacierParams::pure_sia())`, `set_boundary(Boundary::OpenEnds)` (zero-flux side walls for a 1D channel), `set_uniform_balance(Some(0.0))` for zero mass balance, `set_thickness`, stepping through the `Simulation` trait, and `thickness_at` / `surface_velocity_at` in `crates/simbiguity-glaciers/src/queries.rs`.
- **Not already covered.** No test in `crates/simbiguity-glaciers` and no plan under `.codeyam/plans/` or `.codeyam/plans/completed/` pins a kinematic-wave speed or the c = (n+1)·u_s ratio. The only kinematic-wave plan is the bedrock-river knickpoint one in the terrain crate.

## Key Decisions

- **Nye's c = (n+1)·u_s is the target**, computed in the test from A, ρ, g, α and H, never from a second simulation.
- **Keep the bump small.** 0.2 m on 100 m keeps the nonlinear correction near 0.2%, so ±2% tests the flux law, not the amplitude.
- **Fix the flux, not the tolerance.** If a required row misses, check the face thickness and exponent in the SIA diffusivity in `sia.rs` / `solver.rs`.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-glaciers/tests/kinematic_wave.rs` (new)

Helper `run_slab(bump_m) -> Vec<f64>`: 120×5 grid of 100 m cells on a 5° plane, `pure_sia()` parameters, `OpenEnds`, zero uniform balance, 100 m thick plus a Gaussian bump of `bump_m` (σ = 300 m) centred at x = 4 km, stepped 100 years; returns the centre-row thickness.

- `surge_bump_travels_at_nye_kinematic_wave_speed`: centroid speed of `run_slab(0.2) − run_slab(0.0)`.
- `surge_bump_outruns_the_ice_four_to_one`: that speed over `surface_velocity_at` of the undisturbed slab.
- `surge_bump_keeps_its_volume`: Σ of the thickness difference over the initial bump volume.
- `surge_bump_speed_does_not_depend_on_the_time_step`: the speed at the default step and at half of it.

### 2. Fix, if the tests fail

**Files**: `crates/simbiguity-glaciers/src/sia.rs`, `crates/simbiguity-glaciers/src/solver.rs`

### 3. Capability text

**File**: `crates/simbiguity-glaciers/capabilities/shallow-ice-approximation-sia-with-glens-flow-law.toml`

Add the Nye kinematic-wave speed to `description` and the new tests to `proves`.

## Reused existing code

- `Glacier::{with_params, set_boundary, set_uniform_balance, set_thickness, thickness_at, surface_velocity_at}`, `GlacierParams::pure_sia`, `Boundary::OpenEnds` (`crates/simbiguity-glaciers/src/glacier.rs`, `crates/simbiguity-glaciers/src/setters.rs`, `crates/simbiguity-glaciers/src/queries.rs`, `crates/simbiguity-glaciers/src/params.rs`)
- `TEMPERATE_A`, `SECONDS_PER_YEAR`, `slab_surface_velocity` (`crates/simbiguity-glaciers/src/sia.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `surge_bump_travels_at_nye_kinematic_wave_speed` | 7.30043 m/yr | ±2% | required | (n+1)·u_s; 1D scheme check 7.3168 m/yr |
| `surge_bump_outruns_the_ice_four_to_one` | 4.000 | ±2% | required | c / u_s = n + 1 |
| `surge_bump_keeps_its_volume` | 1.000000 | ≤ 1e-6 relative | required | zero balance; scheme check 1 − 1.3e-11 |
| `surge_bump_speed_does_not_depend_on_the_time_step` | 7.30043 m/yr | ±2% (both runs) | required | default step and half step |

## Scenarios to Demonstrate

- The glacier demo with a 100 m valley glacier on a 5° bed and a small thickening dropped on it: surface markers creep 18 m per decade while the thickening slides down-glacier at 73 m per decade.