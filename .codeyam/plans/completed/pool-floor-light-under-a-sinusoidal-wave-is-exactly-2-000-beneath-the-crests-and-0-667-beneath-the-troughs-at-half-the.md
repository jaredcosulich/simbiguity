---
title: "Pool-floor light under a sinusoidal wave is exactly 2.000 beneath the crests and 0.667 beneath the troughs at half the cusp depth n/((n−1)Ak²)"
mode: backend
createdAt: "2027-01-02T00:30:18Z"
source: manual
---

## Summary

The pool-floor caustic engine (`caustic_irradiance_grid`, `crates/simbiguity-optics/src/caustics.rs`, with refraction in `crates/simbiguity-optics/src/caustics_refract.rs` and splatting in `crates/simbiguity-optics/src/caustics_splat.rs`) refracts sunlight through a height field onto the floor. It is checked for energy conservation, for uniform light under a flat surface, and for one focal depth (`water_lens_focal_depth`: a 0.25 m spherical cap focusing at 1.00 m ± 5%, found by scanning depth in 3 cm steps). Nothing checks the *brightness* the floor receives. That brightness is what the caustics demo draws, and a wrong ray-map Jacobian or splat weight would be invisible to all the current tests.

A sinusoidal wave gives a closed form. With overhead sun on `h(x) = A cos(kx)`, a ray leaving the surface at x tilts by (1 − 1/n)·h′(x) for small slopes, so it lands at `X(x) = x − z(1 − 1/n) A k sin(kx)`. Energy flowing through each strip is conserved, so the floor irradiance relative to a flat surface is `1/|dX/dx|`:

E(x)/E_flat = 1 / (1 − (z/z_c) cos kx),  z_c = n / ((n − 1) A k²).

z_c is the depth of the caustic cusp under each crest (Lynch & Livingston, *Color and Light in Nature*, ch. 3; the same thin-lens result as `water_lens_focal_depth` with R = 1/(Ak²)). At half the cusp depth the floor beneath a crest receives exactly **2.000** times flat light and beneath a trough **0.6667**. At the cusp depth the trough receives **0.5000**.

For `n = 1.333` (`WATER_REFRACTIVE_INDEX`), λ = 0.128 m (k = 49.087 m⁻¹) and z_c = 2.000 m, the amplitude is **A = 0.8306 mm**, a slope of A·k = 0.041 rad.

## Investigation

- **Paraxial error.** The closed form drops terms of order (Ak)² ≈ 0.17%, and Fresnel transmittance varies by about 1e-5 across a 2.3° slope. Both are well inside ±1%.
- **Resolution.** The surface normal and the ray-map Jacobian come from finite differences on the vertex grid. At 64 vertices per wavelength (cell = 2 mm) the second-difference error is about (k·h)²·5/24 ≈ 0.2%. The floor bins average E over 2 mm, which changes the crest value by about (k·h)²/24 ≈ 0.04%. At 32 vertices per wavelength the error would approach 1%, which is why this plan uses 2 mm cells, not the 4 mm the existing test uses.
- **Exact bin check.** For z < z_c the ray map is monotonic, so the exact flux into floor bin [a, b] is X⁻¹(b) − X⁻¹(a). The diagnostic prints this alongside the engine's bin value, so a miss can be split into a Jacobian error and a splat error.
- **Periodicity.** A 256 × 8 grid at 2 mm spacing is 0.512 m wide, four whole wavelengths, so the periodic wrap in `caustics_splat.rs` sees a seamless surface. The surface is uniform along z, so the 8 rows must agree to 1e-12. That checks that nothing leaks between rows.

## Key Decisions

- **The engine changes, not the expected value.** z_c and A are computed in the test from the closed form and `WATER_REFRACTIVE_INDEX`, and checked against the table to 1e-6. If the floor values miss, fix refraction, the Jacobian or the splat weights. Never widen the band.
- **Point values, not peak hunting.** The required checks read the bins directly beneath a crest and a trough at two fixed depths. The depth of the brightest crest is kept as a target, because a binned caustic's peak is broad.
- **No existing check loosens.** `caustic_energy_conserved` (≤ 1e-9), `flat_surface_gives_uniform_light` (1e-12), `water_lens_focal_depth` (±5%) and the `multi_channel_odd_width_matches_single_channel_bit_for_bit` parity test keep their tolerances. The `caustics_budget.rs` timing budget must still hold.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-optics/tests/sine_caustic.rs` (new)

Heights are `A cos(2π i / 64)` on a 256 × 8 grid with 2 mm cells. The sun is `Vec3::Y`. The map is `caustic_irradiance_grid(..., depth, WATER_REFRACTIVE_INDEX)` and values are read with `CausticMap::ratio`.

- `sine_wave_crest_doubles_floor_light_at_half_cusp_depth`: the bin under a crest at z = 1.0 m.
- `sine_wave_trough_gets_two_thirds_light_at_half_cusp_depth`: the bin under a trough at z = 1.0 m.
- `sine_wave_trough_gets_half_light_at_cusp_depth`: the bin under a trough at z = 2.0 m.
- `sine_wave_crest_is_brightest_at_cusp_depth`: scan z from 1.5 to 2.5 m in 1 cm steps and find the depth of maximum crest brightness.
- `sine_wave_rows_are_identical`: the largest difference between rows.

### 2. Fix, if the tests fail

**Files**: `crates/simbiguity-optics/src/caustics_refract.rs`, `crates/simbiguity-optics/src/caustics_splat.rs`

Check, in order: the normal's finite-difference stencil, the refracted-ray floor intersection, and the adaptive subdivision weights. The RGB path (`crates/simbiguity-optics/src/spectral.rs`) shares the same kernels. `achromatic_spectral_matches_scalar_caustics` must still pass after any fix.

### 3. Capability text

**File**: `crates/simbiguity-optics/capabilities/pool-floor-caustics-from-refracted-sunlight.toml`

Add the sinusoidal-wave result, E = 1/(1 − (z/z_c) cos kx), to `description`, and add the new tests to `proves`.

## Reused existing code

- `caustic_irradiance_grid`, `CausticMap::{ratio, peak_ratio, flat_irradiance}`, `WATER_REFRACTIVE_INDEX`, `water_lens_focal_depth` (`crates/simbiguity-optics/src/caustics.rs`)
- `simbiguity_math::Vec3`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `sine_wave_crest_doubles_floor_light_at_half_cusp_depth` | 2.000 | ±1% | required | E/E_flat under a crest at z = z_c/2 = 1.0 m; 1/(1 − ½) |
| `sine_wave_trough_gets_two_thirds_light_at_half_cusp_depth` | 0.6667 | ±1% | required | under a trough at z = 1.0 m; 1/(1 + ½) |
| `sine_wave_trough_gets_half_light_at_cusp_depth` | 0.5000 | ±1% | required | under a trough at z = z_c = n/((n−1)Ak²) = 2.000 m |
| `sine_wave_crest_is_brightest_at_cusp_depth` | 2.000 | ±3% | target | m; depth of maximum crest brightness |
| `sine_wave_rows_are_identical` | 0 | ≤ 1e-12 | required | largest row-to-row difference for a surface uniform along z |

## Scenarios to Demonstrate

- The caustics demo with a single long swell: bright lines under the crests and dim bands under the troughs, with the lines sharpest when the floor depth is set to the cusp depth