---
title: "A raindrop traced ray by ray bends sunlight into Descartes' rainbow at 42.03 degrees, red 42.37 outside blue 41.07, with the secondary bow and Alexander's band 9.63 degrees wide"
mode: backend
createdAt: "2027-01-01T06:50:09Z"
source: manual
---

## Summary

The exact ray tracer in `crates/simbiguity-optics/src/trace.rs` refracts rays through spherical surfaces with Snell's law, and it is checked for lenses: `exact_refraction_at_a_flat_face_obeys_snell`, `steep_rays_are_totally_internally_reflected` and `edge_rays_focus_short_spherical_aberration`. The same tracer, with one internal reflection added, can bend sunlight through a raindrop. That gives one of the oldest quantitative results in optics: **Descartes' rainbow** (*Les Météores*, 1637; Newton, *Opticks*, 1704, book I part II prop. IX).

A ray entering a sphere of index n at incidence i refracts to r (sin i = n·sin r). After k internal reflections it has turned through

```text
D_k(i) = k·180° + 2i − 2(k + 1)·r
dD/di = 0   →   cos² i = (n² − 1) / (k(k + 2))
Primary bow (k = 1):   angle from the antisolar point θ₁ = 180° − D₁,min
Secondary bow (k = 2): θ₂ = D₂,min − 180°
```

Rays pile up at the minimum deviation, which is why the bow is bright there. Using the water indices the engine already carries (`WATER_DISPERSION_RGB` = [1.331, 1.335, 1.340] for 656 / 546 / 450 nm, `crates/simbiguity-optics/src/spectral.rs`), the values below were computed while writing this plan:

| n | primary θ₁ | impact b/R | secondary θ₂ | Alexander's band θ₂ − θ₁ |
|---|---|---|---|---|
| 4/3 (textbook) | **42.0297°** | 0.860663 | 50.9781° | 8.9484° |
| 1.331 (red) | **42.3698°** | 0.861866 | 50.3651° | 7.9953° |
| 1.335 (green) | **41.7882°** | 0.859801 | 51.4136° | 9.6255° |
| 1.340 (blue) | **41.0710°** | 0.857205 | 52.7088° | 11.6378° |

So red sits outside blue in the primary bow (42.37° against 41.07°, 1.30° wide). The order reverses in the secondary (red 50.37° inside blue 52.71°), and the sky between the two bows, Alexander's dark band, is about 9° wide. A brute-force scan of D₁(b) over 200,000 impact parameters at n = 1.335 reproduces the minimum 138.21184° at b/R = 0.8598.

This plan traces rays through a droplet and shows that the tracer produces these numbers.

## Investigation

- **Entry refraction is already exact.** A unit droplet centred at the origin has its front face at `Surface { z: -1.0, radius: 1.0, .. }`: `trace_surface` puts the centre at `z + radius` = 0 and takes the near crossing for r > 0. A ray `ExactRay` at height b travelling +z refracts in correctly, total internal reflection is reported as `OpticsError::TotalInternalReflection`, and a miss as `OpticsError::RayMissed`.
- **Two gaps.** First, `trace_surface` has no reflection. Second, a ray already *inside* the sphere must take the far root (t = −b + √disc), and today the r > 0 branch picks −b − √disc, which is negative from inside and reads as `RayMissed`. The droplet tracer therefore needs its own inside-chord step: advance to the far crossing, then either reflect (d − 2(d·n)n) or refract out with the same vector Snell form `trace_surface` uses.
- **Deviation from the traced ray.** The deviation is the angle between the incoming direction (+z) and the outgoing direction, unwrapped by k·180° as above. Comparing the traced D(b) with the closed form at every b checks the tracer ray by ray, not only at the minimum.
- **Brightness peak.** With impact parameters spaced uniformly in b² (uniform illumination of the droplet's disc), the histogram of primary exit angles in 0.05° bins has its densest bin at θ₁. That is the caustic, and it is what the eye sees.

## Key Decisions

- **The textbook primary angle is `required`.** A rainbow at the wrong angle is plainly wrong optics, and the tracer is exact up to floating point, so ±0.01° is generous. The RGB and secondary values are `target`.
- **Reuse, do not fork, the Snell step.** The droplet tracer calls `trace_surface` for entry, and factors the vector-Snell refraction used for exit into a shared private helper in `trace.rs`, so both paths run the same arithmetic.
- **Geometry stays meridional.** A sphere is symmetric about the ray's plane of incidence, so the existing 2D `ExactRay` / `Vec2` representation covers every ray. No 3D tracer is needed.
- **No existing expectations change.**

## Implementation

### 1. Reflection and inside-chord helpers

**File**: `crates/simbiguity-optics/src/trace.rs`

Factor the vector Snell refraction at the end of `trace_surface` into a private `refract_direction(d, n, eta) -> Result<Vec2, OpticsError>`, with `trace_surface` calling it so its behaviour is unchanged. Add `reflect_direction(d, n) -> Vec2`.

### 2. Droplet tracer

**New file**: `crates/simbiguity-optics/src/droplet.rs`

Add `trace_droplet(impact: f64, n: f64, internal_reflections: u32) -> Result<f64, OpticsError>`, which returns the deviation in degrees, plus `descartes_deviation(impact, n, k)` (the closed form), `rainbow_angle(n, k)` (from cos² i = (n² − 1)/(k(k + 2))) and `rainbow_histogram(n, k, rays, bin_deg) -> Vec<u32>`. Register it with `pub mod droplet;` in `crates/simbiguity-optics/src/lib.rs`. Unit tests in the module cover: impact 0 comes straight back (D₁ = 180°), impact ≥ 1 is refused, and n ≤ 1 is refused.

### 3. Acceptance tests

**New file**: `crates/simbiguity-optics/tests/rainbow.rs`

These are the tests in Acceptance Values. The minimum is found by golden-section search on `trace_droplet` over b ∈ (0, 1), not on the closed form.

### 4. Capability card and demo

**Files**: `crates/simbiguity-optics/capabilities/exact-ray-tracing-snells-law-and-spherical-aberration.toml`, `site/demos/lenses/`

Add Descartes' rainbow to the card's `proves` and references. The lenses demo gains a "raindrop" view: a droplet cross-section with a fan of traced rays in red, green and blue, with the exit rays bunching at 42.4°, 41.8° and 41.1° and the readout "primary 41.79° (Descartes: 41.79°)".

## Reused existing code

- `trace_surface`, `Surface`, `ExactRay` (`crates/simbiguity-optics/src/trace.rs`)
- `OpticsError::TotalInternalReflection`, `OpticsError::RayMissed` (`crates/simbiguity-optics/src/error.rs`)
- `WATER_DISPERSION_RGB`, `water_dispersion_indices` (`crates/simbiguity-optics/src/spectral.rs`)
- `reflect` in `crates/simbiguity-optics/src/mirror.rs`, the 3D form of the mirror reflection the droplet needs in 2D

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `primary_rainbow_at_descartes_angle` | 42.0297 | ±0.01 | required | degrees from the antisolar point, n = 4/3, traced minimum deviation |
| `red_primary_rainbow_angle` | 42.3698 | ±0.01 | target | degrees, n = 1.331 (656 nm) |
| `green_primary_rainbow_angle` | 41.7882 | ±0.01 | target | degrees, n = 1.335 (546 nm) |
| `blue_primary_rainbow_angle` | 41.0710 | ±0.01 | target | degrees, n = 1.340 (450 nm) |
| `green_secondary_rainbow_angle` | 51.4136 | ±0.01 | target | degrees, two internal reflections, n = 1.335 |
| `alexanders_dark_band_width` | 9.6255 | ±0.02 | target | degrees, θ₂ − θ₁ at n = 1.335 |
| `rainbow_ray_enters_at_descartes_impact` | 0.859801 | ±1e-4 | target | b/R of the minimum-deviation ray, n = 1.335 |
| `traced_deviation_matches_descartes_formula` | 0 | 1e-9 | target | max \|D_traced − D_formula\| in degrees over 1,000 impact parameters, k = 1 and 2 |
| `brightest_exit_angle_is_the_rainbow` | 41.7882 | ±0.05 | target | degrees, centre of the densest 0.05° bin, 200,000 rays uniform in b², n = 1.335 |

## Scenarios to Demonstrate

- The lenses demo's raindrop view: a fan of white-light rays through a droplet, with the red, green and blue exit rays bunching at 42.4°, 41.8° and 41.1°
- The same droplet with two internal reflections, showing the fainter secondary bow at 50.4–52.7° with its colours reversed
- A sky strip drawn from the histograms: the bright primary, the darker Alexander's band 9.6° wide, and the secondary beyond it