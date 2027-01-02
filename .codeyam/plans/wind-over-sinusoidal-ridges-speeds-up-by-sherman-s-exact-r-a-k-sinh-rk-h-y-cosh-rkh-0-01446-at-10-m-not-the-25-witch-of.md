---
title: "Wind over sinusoidal ridges speeds up by Sherman's exact r·a·k·sinh(rk(H−y))/cosh(rkH) = 0.01446 at 10 m, not the ±25% Witch-of-Agnesi band"
mode: backend
createdAt: "2027-01-02T01:50:01Z"
source: manual
---

## Summary

The wind engine's mass-consistent solver (`crates/simbiguity-wind/src/mass_consistent.rs`, with fluxes in `crates/simbiguity-wind/src/mass_consistent/fluxes.rs` and the MGPCG Poisson solve in `crates/simbiguity-wind/src/mass_consistent/poisson.rs`) follows Sherman (1978). It adds the smallest correction ∇λ that makes the approach wind divergence-free and stops flow through the ground. Its module docs claim a ridge speed-up ΔS ≈ (α₂/α₁)·H/L. The only check is `ridge_crest_speed_up` in `crates/simbiguity-wind/src/lib.rs`: one Witch-of-Agnesi hill under a log-law wind, expecting ΔS = 0.32 ± 0.08, a ±25% band. A solver that got the anisotropy or the ground condition wrong by 20% passes it.

For a sinusoidal ridge h = a·cos(kx) under a *uniform* approach wind U, Sherman's variational problem has an exact linear solution. With precision ratio r = α₂/α₁, the adjustment obeys ∂²λ/∂x² + r⁻²·∂²λ/∂y² = 0, with no flux through the ground and λ = 0 at the lid height H. The solution is λ ∝ sin(kx)·sinh(rk(H − y)), which gives the speed-up above a crest

ΔS(y) = r·a·k · sinh(rk(H − y)) / cosh(rkH),

and the same slow-down, with opposite sign, above a trough. This is the anisotropic form of Jackson & Hunt's (1975) inviscid outer-layer speed-up ak, and it makes the docstring's (α₂/α₁)·H/L exact. For a = 2 m, λ = 1,000 m (k = 6.2832e-3 m⁻¹), H = 400 m and the shipped `DEFAULT_ALPHA_RATIO` r = 1.25, the speed-up 10 m above a crest is **0.014463**. At 100 m it has fallen to **0.4898** of that. Changing r from 1.25 to 1.0 scales the 10 m value by exactly **1.2428**.

## Investigation

- **Why a uniform approach wind.** `populate_x_fluxes` and `populate_z_fluxes` build u₀ from `log_law_speed` and then multiply lee faces by `lee_shelter_factor`. The log-law shear and the lee heuristic each break the closed form: the shear adds a source term, and the heuristic breaks crest/trough symmetry. The test needs an internal switch that fills the initial fluxes with a uniform horizontal U and no shelter factor. It is threaded through `MassConsistentField::solve_in_place` only, and the public `WindField` paths and their defaults stay untouched.
- **Boundaries.** λ = 0 on the lateral faces. With a whole number of wavelengths along x and crests on the x-faces, the exact λ already vanishes there. Along the span (z) the exact λ does not vanish, so the edge disturbance decays into the interior as exp(−k·d). With a spanwise width of 3λ, the centre row is 1.5λ from each edge, and exp(−3π) ≈ 8e-5.
- **Lid insensitivity.** rkH = π, so tanh(π) = 0.9963 and the lid moves the 10 m value by under 0.4%. The domain height is measured above the highest peak, so the lid sits 4 m higher over troughs than over crests. That changes the value by under 0.1%.
- **Nonlinear remainder.** ak = 0.0126. Second-order terms shift ΔS by about ak/2 ≈ 0.6% of itself, inside ±5%.
- **Resolution.** 25 m cells give 40 per wavelength horizontally. Use 32 stretched η-layers (`DEFAULT_VERTICAL_STRETCH`) so several layers lie below 20 m. Sample with `mean_wind_at` at 10 m and 100 m above ground.

## Key Decisions

- **The solver changes, not the expected value.** The test computes ΔS from a, k, H and r. If it misses, check the ground condition in `populate_eta_fluxes`, the k_v = 1/r² weighting in `project_fluxes` and the metric terms of the terrain-following Poisson operator. Never widen a band.
- **The uniform-wind switch is test scaffolding, not a feature.** It stays crate-private and the default solve does not change. So `ridge_crest_speed_up`, `flat_terrain_preserves_log_law_with_zero_divergence` and the `wind_field_128x128x16_step` budget keep their numbers bit-for-bit unless a real solver bug is fixed. Any such fix is named in the commit.
- **Test r scaling directly.** The r = 1.25 / r = 1.0 ratio checks the anisotropy on its own, independent of the normalisation.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-wind/src/mass_consistent/sinusoid_tests.rs` (new, a `#[cfg(test)]` module of `crates/simbiguity-wind/src/mass_consistent.rs`)

The grid is 160 × 120 cells at 25 m (4λ along x, 3λ across) with 32 layers and H = 400 m. Heights are h = 2·cos(2πx/1000). U = 10 m/s blows along +x with the uniform-approach switch on.

- `sinusoid_crest_speed_up_matches_sherman_linear_theory`: (u − U)/U at 10 m above a crest on the centre row, averaged over the two interior crests.
- `sinusoid_trough_slow_down_matches_sherman_linear_theory`: the same above a trough.
- `sinusoid_speed_up_decays_as_sinh_with_height`: ΔS(100 m)/ΔS(10 m) above a crest.
- `sinusoid_speed_up_scales_with_precision_ratio`: ΔS(10 m) at r = 1.25 divided by ΔS(10 m) at r = 1.0.
- `sinusoid_adjusted_field_is_divergence_free`: the solver's reported maximum divergence.

### 2. Fix, if the tests fail

**Files**: `crates/simbiguity-wind/src/mass_consistent/fluxes.rs`, `crates/simbiguity-wind/src/mass_consistent/poisson.rs`, `crates/simbiguity-wind/src/mass_consistent/level.rs`

Check, in order: the contravariant ground flux W = 0, the k_v weighting on vertical faces (it must appear in both the operator and the projection), and the slope metric terms in the η-face fluxes.

### 3. Capability text

**File**: `crates/simbiguity-wind/capabilities/mass-consistent-3d-wind-projection-over-hills-and-valleys.toml`

Replace the approximate "ΔS ≈ (α₂/α₁)·H/L" with the exact sinusoidal result, and add the new tests to `proves`.

## Reused existing code

- `MassConsistentField::solve_in_place`, `MassConsistentScratch`, `DEFAULT_ALPHA_RATIO`, `DEFAULT_VERTICAL_STRETCH` (`crates/simbiguity-wind/src/mass_consistent.rs`)
- `stretched_eta_faces` (`crates/simbiguity-wind/src/profile.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `sinusoid_crest_speed_up_matches_sherman_linear_theory` | 0.014463 | ±5% | required | r·a·k·sinh(rk(H − y))/cosh(rkH) at y = 10 m; r = 1.25, a = 2 m, k = 2π/1000 m⁻¹, H = 400 m |
| `sinusoid_trough_slow_down_matches_sherman_linear_theory` | -0.014463 | ±5% | required | same magnitude, opposite sign, at linear order |
| `sinusoid_speed_up_decays_as_sinh_with_height` | 0.4898 | ±5% | required | sinh(rk·300)/sinh(rk·390) |
| `sinusoid_speed_up_scales_with_precision_ratio` | 1.2428 | ±3% | required | ΔS(r = 1.25)/ΔS(r = 1.0) at 10 m |
| `sinusoid_adjusted_field_is_divergence_free` | 0 | ≤ 1e-6 s⁻¹ | required | maximum discrete divergence after the solve |

## Scenarios to Demonstrate

- The wind demo over a field of gentle parallel ridges: streamlines bunch over every crest and spread over every trough by the same amount, with the speed-up readout at 10 m matching r·a·k