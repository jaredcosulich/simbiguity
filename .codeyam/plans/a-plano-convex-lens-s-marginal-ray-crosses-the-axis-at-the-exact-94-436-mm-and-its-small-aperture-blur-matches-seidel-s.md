---
title: "A plano-convex lens's marginal ray crosses the axis at the exact 94.436 mm and its small-aperture blur matches Seidel's 45.0 and 11.67 per metre squared"
mode: backend
createdAt: "2027-01-01T00:32:53Z"
source: manual
---

## Summary

The optics engine traces real rays exactly (`trace_surface`, `trace` and `axis_crossing` in `crates/simbiguity-optics/src/trace.rs`). Its only spherical-aberration check, `edge_rays_focus_short_spherical_aberration`, is one-sided: a 15 mm ray must land "more than 2 mm" short of the paraxial focus. Nothing pins *how much* short, so a tracer that bent rays by the wrong amount at large angles would still pass. This plan pins the exact number, checks the small-aperture limit against third-order (Seidel) aberration theory, and adds the textbook orientation and best-form lens results.

The lens is the one the existing test uses: plano-convex, n = 1.5, |R| = 50 mm, 5 mm thick, in air, with a collimated beam (f = R/(n−1) = 100 mm).

**Flat face first.** The ray does not bend at the flat face. It meets the sphere (centre on the axis at `z_c = t − |R|`) at height h with `sin θ₁ = h/|R|`, and leaves at `sin θ₂ = n·h/|R|`. It crosses the axis exactly at

```text
z(h) = z_c + √(R² − h²) + h / tan(θ₂ − θ₁)
```

so for h = 15 mm, **z = 94.4362 mm** against a paraxial focus of 105.0000 mm. Its third-order limit is the thin-lens Seidel result (Hecht, *Optics*, 5th ed., §6.3.1; Smith, *Modern Optical Engineering*, 4th ed., ch. 6). With object at infinity, position factor p = −1 and shape factor q = (r₂ + r₁)/(r₂ − r₁):

```text
LSA(h) ≈ h² / (8 f n (n−1)) · [ (n+2)/(n−1) q² + 4(n+1) p q + (3n+2)(n−1) p² + n³/(n−1) ]
```

That gives LSA/h² = **45.000 m⁻¹** for the flat-first lens (q = −1) and **11.667 m⁻¹** for the curved-first lens (q = +1). So turning the lens round cuts the blur by about 3.9×. The best-form singlet, q = −2(n²−1)p/(n+2) = 0.7143 (r₁ = 58.33 mm, r₂ = −350 mm), gives **10.714 m⁻¹**. These values were checked while writing this plan with an independent exact vector-Snell trace.

## Investigation

- `trace_surface` refracts with Snell's law in vector form and reports `OpticsError::TotalInternalReflection`. `axis_crossing` finds where a ray meets the axis by similar triangles. `Surface { z, radius, n_before, n_after }` uses a positive radius when the centre is at larger z.
- `RayMatrix::system`, `RayMatrix::surface`, `RayMatrix::gap` and `back_focal_distance` (`crates/simbiguity-optics/src/ray_matrix.rs`) give the paraxial focus the existing test compares against. `lensmaker` (`crates/simbiguity-optics/src/lens.rs`) gives f for a thick lens.
- An independent trace while writing this plan gave these values (flat-first and curved-first, paraxial focus at z = 105.0000 mm and 101.6667 mm from the first vertex):

| h (mm) | flat-first LSA (mm) | curved-first LSA (mm) | best-form LSA (mm) |
|---|---|---|---|
| 2 | 0.180126 | 0.046317 | 0.042129 |
| 5 | 1.129971 | 0.290180 | — |
| 10 | 4.582017 | 1.170902 | 1.064822 |
| 15 | 10.563759 | 2.674670 | — |

  The flat-first closed form above reproduces the trace to 1e-7 mm. At h = 2 mm, LSA/h² is 45.03 (Seidel 45.00) flat-first, 11.58 (Seidel 11.67, the 0.75% gap is lens thickness) curved-first, and 10.53 (Seidel 10.71) best-form.
- The lenses demo (`site/demos/lenses/`, bridge `crates/simbiguity-optics-wasm/src/lenses.rs`) draws paraxial ray diagrams. It shows no edge-ray blur.

## Key Decisions

- **The closed form is the reference for the flat-first lens, so the tolerance is tight.** Only one surface refracts, so any error beyond round-off is a bug in `trace_surface` or `axis_crossing`. The curved-first and best-form exact values are checked against a closed-form two-surface reference written in the test (the sphere first, then the flat face or second sphere), not against the engine itself.
- **Seidel is checked only where it applies.** Third-order theory is exact only as h → 0, so the Seidel rows use h = 2 mm and tolerances that allow for the 5 mm thickness. Those rows are `target`. The exact-trace rows are `required`.
- **No new optics physics.** The engine gains `longitudinal_spherical_aberration(surfaces, h)` (paraxial focus minus the marginal crossing) and `seidel_spherical_coefficient(n, f, q, p)`, a pure function. Both are small additions to `trace.rs`, or to `crates/simbiguity-optics/src/aberration.rs` (new) if `trace.rs` would pass its size budget.
- **The existing test stays.** `edge_rays_focus_short_spherical_aberration` keeps its assertions. The new tests sit beside it.

## Implementation

### 1. Aberration helpers

**File**: `crates/simbiguity-optics/src/trace.rs` (or `crates/simbiguity-optics/src/aberration.rs` (new))

- `longitudinal_spherical_aberration(surfaces: &[Surface], h: f64) -> Result<f64, OpticsError>`: the paraxial back focus from a `RayMatrix` built from the same surfaces, minus the exact crossing of a collimated ray at height h.
- `seidel_spherical_coefficient(n, focal_length, shape_q, position_p) -> f64`: the thin-lens formula above. Its unit tests check that it is symmetric under (q, p) → (−q, −p), that it has its minimum at q = −2(n²−1)p/(n+2), and that it is always positive for n > 1.
- `best_form_radii(n, focal_length) -> (f64, f64)`: radii for the minimum-aberration shape, from q_opt and the thin-lens maker's equation.

### 2. Acceptance tests

**File**: the `trace.rs` test module (or the `aberration.rs` test module)

These are the tests in Acceptance Values. Each one builds the surfaces explicitly and writes the closed-form reference in the test body.

### 3. Demo readout

**Files**: `crates/simbiguity-optics-wasm/src/lenses.rs`, `site/demos/lenses/diagram.js`, `site/demos/lenses/readouts.js`

Add an "edge rays" toggle to the lens diagram. It draws exact rays at five heights across the aperture and shows the longitudinal aberration beside the Seidel value, plus a "flip lens" button. Add `it()` cases in `site/demos/lenses/diagram.test.js` and `readouts.test.js` pinning that the toggle draws five marginal rays and that the readout formats millimetres.

## Reused existing code

- `Surface`, `ExactRay`, `trace_surface`, `trace`, `axis_crossing` (`crates/simbiguity-optics/src/trace.rs`)
- `RayMatrix::{system, surface, gap, back_focal_distance}` (`crates/simbiguity-optics/src/ray_matrix.rs`)
- `lensmaker` (`crates/simbiguity-optics/src/lens.rs`)
- The `flat(n1, n2)` and `close(a, b, tol)` test helpers in the `trace.rs` test module

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `flat_first_marginal_ray_crosses_at_closed_form_point` | 94.4362 | ±1e-6 mm | required | h = 15 mm; `z_c + √(R²−h²) + h/tan(θ₂−θ₁)` |
| `flat_first_lsa_at_10_mm_matches_closed_form` | 4.5820 | ±1e-6 mm | required | paraxial 105.0000 mm minus exact crossing |
| `curved_first_lsa_at_10_mm_matches_two_surface_reference` | 1.1709 | ±1e-6 mm | required | sphere then flat face, closed form in test |
| `flat_first_small_aperture_lsa_matches_seidel` | 45.000 | ±0.5% | target | LSA/h² at h = 2 mm, m⁻¹ (Hecht §6.3.1, q = −1) |
| `curved_first_small_aperture_lsa_matches_seidel` | 11.667 | ±1.5% | target | LSA/h² at h = 2 mm, q = +1; gap is thickness |
| `turning_the_lens_round_cuts_aberration_by_seidel_ratio` | 3.857 | ±2% | target | flat-first ÷ curved-first LSA at h = 2 mm |
| `best_form_singlet_has_least_aberration` | 10.714 | ±3% | target | LSA/h² at h = 2 mm for r₁ = 58.33 mm, r₂ = −350 mm; must also be below the curved-first value |

## Scenarios to Demonstrate

- The lenses demo with edge rays on and the plano-convex lens flat side first: 4.6 mm of blur at a 10 mm ray height, with the Seidel value beside it
- The same lens turned round (curved side toward the light): the blur drops to 1.2 mm
- The best-form singlet: slightly less again, showing why camera lenses are bent the way they are