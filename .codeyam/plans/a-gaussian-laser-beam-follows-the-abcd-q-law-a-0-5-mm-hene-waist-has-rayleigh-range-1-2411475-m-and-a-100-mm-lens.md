---
title: "A Gaussian laser beam follows the ABCD q-law: a 0.5 mm HeNe waist has Rayleigh range 1.2411475 m, and a 100 mm lens refocuses it to a 40.155174 µm waist 99.355025 mm behind the lens"
mode: backend
createdAt: "2027-01-02T12:18:56Z"
source: manual
---

## Summary

The optics crate has ABCD ray-transfer matrices (`RayMatrix` in `crates/simbiguity-optics/src/ray_matrix.rs`: `gap`, `thin_lens`, `surface`, `system`) for geometric rays. It has no wave-optical beams, and no source mentions a Rayleigh range, a beam waist or the Gouy phase. Add Gaussian beams propagated by the same matrices through the complex beam parameter: `q' = (Aq + B)/(Cq + D)` with `1/q = 1/R − iλ/(πw²)` (Kogelnik & Li 1966, *Appl. Opt.* 5:1550; Siegman, *Lasers*, ch. 17–20). For a HeNe beam (λ = 632.8 nm) with a 0.5 mm waist the results are exact. The Rayleigh range is **z_R = πw₀²/λ = 1.2411475 m**. At z_R the radius is √2·w₀ = 0.7071068 mm, the wavefront radius is 2z_R = 2.4822951 m and the Gouy phase is π/4. The far-field half-angle is λ/(πw₀) = 4.0285299e-4 rad. A 100 mm thin lens at the waist refocuses it to **w₀′ = w₀f/√(z_R² + f²) = 40.155174 µm** at **f·z_R²/(z_R² + f²) = 99.355025 mm**, not at the geometric focus. The same lens 1 m downstream gives a 32.613301 µm waist 103.829059 mm behind it.

## Key Decisions

- **Reuse `RayMatrix` unchanged.** The q-law is exactly the ABCD algebra, so a beam crossing `RayMatrix::system(&[..])` must equal the beam stepped element by element. That equality is pinned to 1e-12.
- **Complex arithmetic as a local (re, im) pair.** Avoid a new dependency; the crate is `no_std`-style math through `simbiguity_math::float`.
- **Waist-shift is the headline.** The difference between 99.355 mm and the geometric 100 mm is what a ray model cannot produce.
- Reject non-physical beams (w ≤ 0, λ ≤ 0, non-finite) with `OpticsError`.

## Implementation

### 1. Gaussian beam type

**New file**: `crates/simbiguity-optics/src/gaussian_beam.rs`

`GaussianBeam { q_re, q_im, wavelength }` with `from_waist(w0, wavelength, z_from_waist)`, `through(&RayMatrix) -> GaussianBeam`, and readouts `radius()`, `wavefront_radius()` (∞ at a waist), `rayleigh_range()`, `waist_radius()`, `distance_to_waist()` (signed), `gouy_phase()`, `far_field_divergence()`.

### 2. Register

**File**: `crates/simbiguity-optics/src/lib.rs`

Add `pub mod gaussian_beam;` and re-export `GaussianBeam`.

### 3. Tests

**New file**: `crates/simbiguity-optics/tests/gaussian_beam.rs`

Each test carries a `///` description comment.

## Reused existing code

- `RayMatrix::gap`, `RayMatrix::thin_lens`, `RayMatrix::system` from `crates/simbiguity-optics/src/ray_matrix.rs`
- `OpticsError` from `crates/simbiguity-optics/src/error.rs`
- Nothing equivalent exists: `grep -rni "rayleigh_range\|gouy\|beam_waist" crates` is empty.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `hene_half_mm_waist_rayleigh_range` | 1.2411475 | ±1e-9 relative | required | metres, λ = 632.8 nm, w₀ = 0.5 mm |
| `beam_radius_at_rayleigh_range_is_root_two_waist` | 0.70710678 | ±1e-9 relative | required | mm |
| `wavefront_radius_at_rayleigh_range_is_twice_it` | 2.4822951 | ±1e-9 relative | required | metres |
| `gouy_phase_at_rayleigh_range_is_quarter_pi` | 0.78539816 | ±1e-12 | required | rad |
| `far_field_divergence_is_lambda_over_pi_w0` | 4.0285299e-4 | ±1e-9 relative | required | rad |
| `lens_at_waist_refocuses_to_40_155_microns` | 40.155174 | ±1e-6 relative | required | µm, f = 100 mm |
| `refocused_waist_sits_before_the_geometric_focus` | 99.355025 | ±1e-6 relative | required | mm behind the lens |
| `lens_one_metre_downstream_refocuses_to_32_613_microns` | 32.613301 | ±1e-6 relative | required | µm, waist 103.829059 mm behind |
| `system_matrix_equals_stepwise_propagation` | 0 | 1e-12 | required | relative difference in q |

## Scenarios to Demonstrate

- A HeNe beam expanding from its waist past the Rayleigh range
- Focusing with a 100 mm lens at the waist: the waist lands 0.645 mm short of the focal point
- The same lens 1 m downstream