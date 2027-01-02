---
title: "A stably stratified box of air sways at the Brunt–Väisälä internal-wave frequency ω = N·kx/|k| = 0.7087 rad/s in the stable-fluids engine"
mode: backend
createdAt: "2027-01-02T00:30:32Z"
source: manual
---

## Summary

The stable-fluids engine (`crates/simbiguity-fluids/src/stable.rs`, buoyancy in `add_buoyancy_and_body_force`, `crates/simbiguity-fluids/src/stable/forces.rs`) pushes air up with `g·β·(T − T_ambient)` under the Boussinesq approximation. The capability text (`crates/simbiguity-fluids/capabilities/hot-air-rises-smoke-and-steam-by-buoyancy.toml`) claims this, but the only proof is `stable::tests`, which checks that a warm blob rises. Nothing checks how hard buoyancy pushes.

A stably stratified fluid gives a closed-form check. If temperature rises with height at `Γ = dT/dy`, a displaced parcel is pulled back at the Brunt–Väisälä frequency `N = √(g·β·Γ)`. A standing internal gravity wave with horizontal wavenumber `k_x` and vertical wavenumber `k_y` oscillates at

ω = N · k_x / √(k_x² + k_y²)

(Tritton, *Physical Fluid Dynamics*, 2nd ed., ch. 14; Gill, *Atmosphere–Ocean Dynamics*, 1982, §6.5). This tests the buoyancy force, the temperature advection and the pressure projection together. If buoyancy is too weak or too strong by any factor, or the projection leaks the hydrostatic part, the period is wrong.

Default air (`FluidParams::air`: `g = 9.81` from `GRAVITY`, `β = 1/293`) with `Γ = 30 K/m` gives `N = 1.002216 rad/s`. In a 2 m × 1 m box with x periodic and walls at the floor and ceiling, the lowest mode (`k_x = π`, `k_y = π`) has **ω₁ = 0.708674 rad/s (period 8.8661 s)**. The next mode (`k_x = 2π`, `k_y = π`) has **ω₂ = 0.896409 rad/s**, so ω₂/ω₁ = 2/√5 · √2 = **1.264911**.

## Investigation

- **The background must stay still.** With `T = T_amb + Γ·(y − H/2)`, buoyancy `g·β·Γ·(y − H/2)` is a pure gradient, so the projection should cancel it and leave the air at rest. This is checked first, because if it fails every other number is meaningless. Semi-Lagrangian advection interpolates linearly, so it carries a linear temperature field exactly. If the rest state drifts, look at how temperature is sampled onto the y faces in `forces.rs` and at the wall rows.
- **Discrete dispersion.** On the MAC grid each wavenumber becomes `k̃ = (2/h)·sin(k·h/2)`. For mode 1, `k_x = k_y`, so the modification cancels in the ratio and ω₁ is unchanged. For mode 2 at h = 1/32 m the shift is below 0.1%. The time splitting (buoyancy, then advection, then projection) adds O((ω·dt)²) ≈ 5e-5 at dt = 0.01 s. Neither is close to the tolerance, so a miss of more than 1% is a real error in the force or the projection.
- **Small amplitude.** Peak `|v|` starts at 1e-3 m/s. A parcel then moves about 1.4 mm, well under the 31 mm cell, so advection stays linear and numerical damping is negligible over three periods.
- **There is no temperature setter yet.** `Fluid::set_velocity_field` (`crates/simbiguity-fluids/src/stable/inputs.rs`) sets the velocity mode, but nothing sets an initial temperature field. This plan adds one.

## Key Decisions

- **The engine changes, not the expected value.** ω comes from the closed form, computed in the test from `params.gravity`, `params.thermal_expansion` and Γ, and checked against the table values to 1e-5. If the measured ω misses, fix the buoyancy or the projection. Never widen the band.
- **Measure the mode, not one probe.** The mode amplitude `a(t)` is the projection of `u[1]` onto `cos(k_x x)·sin(π y/H)` over the y faces. ω is found from linearly interpolated zero crossings of `a(t)` over at least three periods. It reuses `upward_zero_crossings` (`crates/simbiguity-fluids/src/wake.rs`), which the Kármán Strouhal tests already use.
- **No other check loosens.** `stable::tests`, the Ghia cavity, the Kármán Strouhal tests and the Taylor–Green decay keep their tolerances. The new setter does not change the default step path. `parallel_determinism.rs` must still pass bit for bit.

## Implementation

### 1. Temperature setter

**File**: `crates/simbiguity-fluids/src/stable/inputs.rs`

Add `pub fn set_temperature_field(&mut self, temperature: impl FnMut([f64; 3]) -> f64)`, evaluated at each cell centre, with solid cells kept at ambient as in `after_solids_changed`. Give it a unit test next to `set_velocity_field_populates_faces_and_respects_walls`.

### 2. Acceptance tests

**File**: `crates/simbiguity-fluids/tests/stratified.rs` (new)

Set up a 64 × 32 × 1 grid with `cell_size = 1/32` m and `dt = 0.01` s. Boundaries are `x: [Periodic; 2]`, `y: [Wall; 2]`. Start from `FluidParams::air`, with viscosity, vorticity, cooling and smoke weight all 0. The streamfunction is `ψ = ψ₀ sin(k_x x) sin(π y/H)`, so `u = ∂ψ/∂y` and `v = −∂ψ/∂x`.

- `stratified_box_at_rest_stays_at_rest`: no perturbation, 10 s, max |u| over all faces.
- `internal_wave_mode_1_oscillates_at_brunt_vaisala_dispersion`: ω₁ measured as above.
- `internal_wave_mode_2_over_mode_1_frequency_ratio`: ω₂/ω₁.
- `internal_wave_mode_1_frequency_within_tight_band`: the same ω₁ measurement against the ±0.2% target band.
- `internal_wave_keeps_its_amplitude`: |a| at the third peak over |a(0)|.

### 3. Capability text

**File**: `crates/simbiguity-fluids/capabilities/hot-air-rises-smoke-and-steam-by-buoyancy.toml`

Add Gill (1982) to `references`, add the stratified-box result to `description`, and add the new tests to `proves`.

## Reused existing code

- `Fluid::new`, `advance`, `fields`, `set_velocity_field` (`crates/simbiguity-fluids/src/stable.rs`, `crates/simbiguity-fluids/src/stable/inputs.rs`)
- `FluidParams::air`, `GRAVITY` (`crates/simbiguity-fluids/src/params.rs`)
- `Boundaries`, `Boundary::Periodic`, `Boundary::Wall` (`crates/simbiguity-fluids/src/grid/boundary.rs`)
- `FluidState::{u, temperature}` (`crates/simbiguity-fluids/src/stable/types.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `internal_wave_mode_1_oscillates_at_brunt_vaisala_dispersion` | 0.708674 | ±1% | required | rad/s; N·π/√(2π²), N = √(9.81·30/293) = 1.002216 rad/s |
| `internal_wave_mode_2_over_mode_1_frequency_ratio` | 1.264911 | ±1% | required | (2/√5)/(1/√2); shows the k_x/\|k\| dispersion and not a single buoyancy constant |
| `stratified_box_at_rest_stays_at_rest` | 0 | ≤ 1e-9 m/s | required | max \|u\| after 10 s; the hydrostatic part is fully projected out |
| `internal_wave_mode_1_frequency_within_tight_band` | 0.708674 | ±0.2% | target | same run as mode 1, tighter band |
| `internal_wave_keeps_its_amplitude` | ≥ 0.9 | — | advisory | mode amplitude ratio after three periods |

## Scenarios to Demonstrate

- The fluids demo's smoke box with a warm ceiling and cool floor: a nudge sets the smoke swaying up and down at a slow, steady period instead of rising