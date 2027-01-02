---
title: "A boat's deep-water wake opens at Kelvin's exact half-angle arcsin(1/3) = 19.471221° at every speed, with transverse crests 2πU²/g = 16.017665 m apart at 5 m/s"
mode: backend
createdAt: "2027-01-02T12:18:56Z"
source: manual
---

## Summary

The waves crate has deep- and finite-depth dispersion (`dispersion_omega` in `crates/simbiguity-waves/src/spectrum.rs`), an FFT ocean and a ripple tank, but nothing produces the wake of a moving source. No source in the workspace mentions a Kelvin wake. Add a ship-wake model built only from the existing dispersion relation. Kelvin's (1887) result is exact: in deep water the wake is confined to a wedge of half-angle **arcsin(1/3) = 19.471221°**, whatever the speed. The transverse crests behind the boat are **λ = 2πU²/g** apart: **16.017665 m at U = 5 m/s** and 64.070659 m at 10 m/s with the crate's `GRAVITY = 9.80665`. On the cusp line the waves travel at θ = arctan(1/√2) = 35.264390° to the track, with wavelength exactly ⅔ of the transverse one: **10.678443 m** at 5 m/s (Lighthill, *Waves in Fluids*, §3.10; Lamb, *Hydrodynamics*, §256).

## Key Decisions

- **Derive the wedge from the dispersion relation; do not hard-code 19.47°.** A wave component travelling at angle θ to the track is steady in the boat frame when its phase speed equals U·cos θ, so `k(θ) = g/(U² cos²θ)` in deep water. Stationary phase then gives the ray angle `tan α = tan θ/(1 + 2tan²θ)`. The wedge is the maximum of α over θ. The test finds that maximum numerically from `dispersion_omega`, so the angle comes out of the physics.
- **Field by the Havelock integral.** The surface `η(x, y) = Re ∫_{−π/2}^{π/2} A(θ)·exp(i k(θ)(x cos θ + y sin θ)) dθ` is evaluated by quadrature for a point pressure source. That gives a picture and a second, independent measurement: the cusp-line amplitude maximum sits on the 19.47° ray far behind the boat (a target row, since finite distance and quadrature blur it).
- **Deep water only in this plan.** The depth-Froude-number widening of the wedge is a follow-up; an infinite-depth call through `dispersion_omega` is the only dispersion used.
- `backend` mode: a pure engine module plus tests. A demo scene can follow separately.

## Implementation

### 1. Wake module

**New file**: `crates/simbiguity-waves/src/wake.rs`

`KelvinWake { speed, gravity }` with `new(..) -> Result<_, WaveError>` (speed > 0 and finite), `wavenumber_at(theta)`, `ray_angle(theta)`, `wedge_half_angle()` (golden-section maximisation of `ray_angle`), `transverse_wavelength()`, `cusp_wavelength()`, and `elevation(x, y, quadrature_points)` evaluating the Havelock integral, with a small Rayleigh damping for convergence. All wavenumbers come from `spectrum::dispersion_omega` / `GRAVITY`.

### 2. Register

**File**: `crates/simbiguity-waves/src/lib.rs`

Add `pub mod wake;` and re-export `KelvinWake`.

### 3. Tests

**New file**: `crates/simbiguity-waves/tests/kelvin_wake.rs`

Include `///` description comments. The cusp-ray test samples |η| along arcs at 40 λ behind the source and finds the angle of the amplitude maximum.

## Reused existing code

- `dispersion_omega`, `GRAVITY` from `crates/simbiguity-waves/src/spectrum.rs`
- `WaveError` from `crates/simbiguity-waves/src/error.rs`
- Nothing equivalent exists: `grep -rni "kelvin" crates/simbiguity-waves` is empty.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `kelvin_wedge_half_angle_is_arcsin_one_third` | 19.471221 | ±1e-6 | required | degrees, from the dispersion relation |
| `kelvin_wedge_angle_is_independent_of_speed` | 0 | 1e-9 | required | spread of the half-angle over U = 1, 5, 10, 20 m/s (degrees) |
| `transverse_wavelength_is_two_pi_u_squared_over_g` | 16.017665 | ±1e-6 relative | required | metres, U = 5 m/s |
| `cusp_waves_travel_at_arctan_inverse_root_two` | 35.264390 | ±1e-6 | required | degrees to the track |
| `cusp_wavelength_is_two_thirds_of_transverse` | 10.678443 | ±1e-6 relative | required | metres, U = 5 m/s |
| `havelock_field_amplitude_peaks_on_the_kelvin_ray` | 19.47 | ±0.5 | target | degrees, measured at 40 λ behind |
| `wake_field_256_squared_evaluates_fast` | ≤ 200 ms | — | advisory | release, 256² grid, 512-point quadrature |

## Scenarios to Demonstrate

- A 5 m/s boat: wedge, transverse and diverging crests
- The same wake at 10 m/s: four times longer crests, same 19.47° wedge
- Amplitude along an arc showing the cusp peak at the Kelvin angle