---
title: "The Holland surface wind's vorticity is the exact 0.85·cos 20°·(V′ + V/r) = 9.3886e-4 s⁻¹ at R_m, the radial inflow adds no curl, and translation adds 0.55·T/R_m inside the eye"
mode: backend
createdAt: "2027-01-02T04:59:31Z"
source: manual
---

## Summary

`HollandVortex::relative_vorticity_at` (`crates/simbiguity-hurricanes/src/vortex.rs`) takes the curl of the 10 m surface wind field by central differences. The only test that reads it, `southern_hemisphere_spins_clockwise` in `crates/simbiguity-hurricanes/tests/acceptance.rs`, checks its **sign** at R_m. Vorticity is what the demo's spin shading and the storm's inertial stability are drawn from. A wrong inflow rotation, a translation term that is not curl-consistent, or a dropped surface-reduction factor would all keep the sign right.

The surface field has a closed-form curl. `surface_wind_at` builds the wind in three parts:

- the gradient wind V(r), scaled by the surface factor s = 0.85;
- that scaled wind turned inward by α = 20°, giving a tangential part s·cos α·V(r) and a radial part −s·sin α·V(r);
- a translation term w(r)·T with w = 0.55·min(r/R_m, 1).

A purely radial axisymmetric field has **zero** curl. So:

  **ζ = s·cos α·(dV/dr + V/r) + (∇w × T)·ẑ**,  with ∇w × T = (0.55/R_m)·(r̂ × T)·ẑ inside the eye and 0 outside.

The Holland gradient wind V = √(P + r²f²/4) − rf/2, with P = (B/ρ)·Δp·x·e^{−x} and x = (R_m/r)^B, has the exact derivative dV/dr = (P′ + rf²/2) / (2√(P + r²f²/4)) − f/2, where P′ = (B/ρ)·Δp·e^{−x}·(1 − x)·(−Bx/r).

For the acceptance-test storm (p_c = 950 hPa, p_n = 1000 hPa, R_m = 40 km, B = 1.5, φ = 20° N, ρ = 1.15, so f = 4.98810e-5 s⁻¹) and s·cos α = 0.798739:

| r | V (m/s) | dV/dr (s⁻¹) | ζ (s⁻¹) |
|---|---|---|---|
| R_m/2 = 20 km | 32.5243 | 2.23919e-3 | **3.08745e-3** |
| R_m = 40 km | 47.9943 | −2.44326e-5 | **9.38858e-4** |
| 2R_m = 80 km | 38.2922 | −2.67266e-4 | **1.68842e-4** |
| 4R_m = 160 km | 23.1269 | −1.30085e-4 | **1.15478e-5** |

At 4R_m the storm's relative vorticity has fallen to 0.23·f. The outer vortex is weak enough that Earth's rotation dominates, and this is the inertially stable outer region into which the inflow spirals. A northward translation of 5 m/s adds exactly 0.55·5/R_m = **6.875e-5 s⁻¹** at (R_m/2, 0), and nothing at (2R_m, 0), where the taper is flat.

## Investigation

- **Values** come from a scratch python3 check. It computed V and the analytic dV/dr above, and checked dV/dr against a 1 mm central difference of V: they agree to 1e-10 relative at every radius. V(R_m) = 47.9943 and V(2R_m) = 38.2922 reproduce the existing `holland_gradient_wind_at_rmax_20n` and `holland_gradient_wind_at_two_rmax` values.
- **The inflow angle cannot change ζ.** The inward part of the wind is −s·sin α·V(r)·r̂. A field of the form g(r)·r̂ is curl-free, so ζ scales with cos α alone. The test checks this directly: at α = 0, ζ must be ζ(20°)/cos 20°.
- **Finite-difference error is negligible at the chosen step.** The central difference with half-step 100 m has a truncation error of order (100 m / r)², below 3e-5 relative at r ≥ 20 km. The tolerance is set at 0.1%.
- **The taper kink is avoided.** w(r) = 0.55·min(r/R_m, 1) has a kink at R_m, so the translation row samples R_m/2 (where ∇w = 0.55/R_m·r̂) and 2R_m (where ∇w = 0). Neither stencil crosses R_m.
- **Not already covered.** No test or plan under `.codeyam/plans/` or `.codeyam/plans/completed/` pins a vorticity value for the hurricanes crate. The two completed hurricane plans pin V, p, PI, surge and decay.

## Key Decisions

- **The analytic curl is the target.** The test computes ζ from the closed-form V and dV/dr, not from another finite difference of `surface_wind_at`.
- **The engine changes, not the expected value.** If a row misses, check the tangential and inflow rotation in `surface_wind_at`, the eye taper and `translation_factor`, and the stencil in `relative_vorticity_at` before touching a tolerance.
- **No existing check loosens.** `southern_hemisphere_spins_clockwise` keeps its sign checks. The new tests add magnitudes.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-hurricanes/tests/vorticity.rs` (new)

Helpers: `holland_v(r)` and `holland_dv_dr(r)` implement the formulas above for the test storm. `analytic_surface_zeta(r) = 0.85·cos 20°·(dV/dr + V/r)`.

Storm: `HollandVortex::new(950.0, 1000.0, 40_000.0, 1.5, 20.0)`. Each reading is `relative_vorticity_at(r, 0.0, Vec2::ZERO, 100.0)`.

- `surface_vorticity_at_half_rmax_matches_analytic_curl`: r = 20 km.
- `surface_vorticity_at_rmax_matches_analytic_curl`: r = 40 km.
- `surface_vorticity_at_two_rmax_matches_analytic_curl`: r = 80 km.
- `surface_vorticity_at_four_rmax_matches_analytic_curl`: r = 160 km. Also asserts ζ < f.
- `inflow_angle_scales_vorticity_by_cos_alpha_only`: the same storm with `inflow_angle_deg = 0.0`. ζ(0°)/ζ(20°) at r = 80 km.
- `northward_translation_adds_taper_curl_inside_the_eye`: ζ at (20 km, 0) with T = (0, 5) minus ζ with T = 0.
- `translation_adds_no_curl_outside_the_eye`: the same difference at (80 km, 0).
- `holland_dv_dr_helper_matches_fine_difference`: the analytic dV/dr equals a 1 mm central difference of `gradient_wind_at` to 1e-6 relative at all four radii. This guards the test's own derivative.

### 2. Fix, if the tests fail

**File**: `crates/simbiguity-hurricanes/src/vortex.rs` (`surface_wind_at`, `relative_vorticity_at`)

### 3. Capability text

**File**: `crates/simbiguity-hurricanes/capabilities/gradient-wind-holland-vortex.toml`

Add the surface-wind curl ζ = s·cos α·(dV/dr + V/r) + (∇w × T)·ẑ to `description`, and the new tests to `proves`.

## Reused existing code

- `HollandVortex::{new, gradient_wind_at, surface_wind_at, relative_vorticity_at, coriolis_parameter}` and the fields `inflow_angle_deg`, `surface_reduction`, `translation_factor` (`crates/simbiguity-hurricanes/src/vortex.rs`)
- `coriolis_parameter`, `OMEGA_EARTH`, `DEFAULT_AIR_DENSITY` (`crates/simbiguity-hurricanes/src/balance.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `surface_vorticity_at_half_rmax_matches_analytic_curl` | 3.08745e-3 s⁻¹ | ±0.1% | required | 0.85·cos 20°·(dV/dr + V/r), r = 20 km |
| `surface_vorticity_at_rmax_matches_analytic_curl` | 9.38858e-4 s⁻¹ | ±0.1% | required | r = 40 km |
| `surface_vorticity_at_two_rmax_matches_analytic_curl` | 1.68842e-4 s⁻¹ | ±0.1% | required | r = 80 km |
| `surface_vorticity_at_four_rmax_matches_analytic_curl` | 1.15478e-5 s⁻¹ | ±0.1% | required | r = 160 km, below f = 4.98810e-5 |
| `inflow_angle_scales_vorticity_by_cos_alpha_only` | 1.064178 | ±1e-6 | required | 1/cos 20°; the radial inflow is curl-free |
| `northward_translation_adds_taper_curl_inside_the_eye` | 6.875e-5 s⁻¹ | ±0.1% | required | 0.55·5/R_m |
| `translation_adds_no_curl_outside_the_eye` | 0 s⁻¹ | ≤ 1e-10 s⁻¹ | required | w flat beyond R_m |
| `holland_dv_dr_helper_matches_fine_difference` | 0 | ≤ 1e-6 relative | required | guards the test's own derivative |

## Scenarios to Demonstrate

- The hurricanes demo's vorticity shading on the default storm: the spin is strongest just inside the eyewall (about 3.1e-3 s⁻¹ at R_m/2) and falls below Earth's own rotation f beyond about 3R_m (2.97R_m = 119 km)