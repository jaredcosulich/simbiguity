---
title: "A point R/n inside a glass sphere images to the aplanatic point n·R = 15.000 mm with zero spherical aberration at every angle from 5° to 85°, and exit slopes of exactly sin u/n"
mode: backend
createdAt: "2027-01-02T07:40:27Z"
source: manual
---

## Summary

The exact ray tracer (`crates/simbiguity-optics/src/trace.rs`, used by `crates/simbiguity-optics/src/aberration.rs`) is checked on rays that **start in air and enter a lens**: flat-first and curved-first plano-convex lenses, their marginal crossings, longitudinal spherical aberration and the Seidel small-aperture limit. Every one of those shows *some* aberration, and every one refracts from low index into high at the first face. Nothing checks a ray that **starts inside glass and leaves through a concave-from-inside face**, or an arrangement whose exact answer is *zero* aberration at every angle. That is the **aplanatic point of a sphere**, the principle behind the front lens of every oil-immersion microscope objective (Amici, Abbe). It exercises the `radius < 0` far-crossing branch of `trace_surface`, the normal flip for a ray arriving from inside, and Snell's law from n = 1.5 into air at internal incidence angles right up to the critical angle asin(1/n) = 41.81°. A sign slip in the far-root choice or the normal flip would leave every plano-convex test green.

For a sphere of radius R and index n in air, a point source inside the glass at distance **R/n** from the centre is imaged with no spherical aberration at all, by exact Snell's law and not just paraxially (Born & Wolf §4.2.3; Hecht §6.3.5):

- every ray that leaves the surface appears to come from the single virtual point at distance **n·R** from the centre, on the same side
- the ray slopes obey **sin u′ = sin u / n** exactly (the sine condition, so the image is also free of coma), and the lateral magnification is n²

For a **10 mm glass sphere with n = 1.5** and the source 6.6667 mm from the centre: the virtual image sits at **15.0000 mm** from the centre, for every launch angle from 5° to 89.9°, and every exit slope is **2/3** of the launch slope.

## Investigation

- **Values** come from a scratch python3 trace using the same vector Snell refraction and the same far-root sphere intersection as `trace_surface` (`refract_direction`, `t = −b + √disc` for a negative radius, normal flipped to face the ray). Launching at 5°, 20°, 30°, 40°, 60°, 85° and 89.9° from z = −R/n toward the exit vertex at z = +R, every back-extended axis crossing landed at −15.000000 mm to within **1.6e-12 mm**, and every sin u′ / sin u equalled 0.666667 to within 7e-14. No ray met total internal reflection (the internal incidence obeys sin i = sin u / n, so it approaches the 41.81° critical angle only as the launch angle approaches 90°, reaching 41.8102° at 89.9°, a hair under the 41.8103° limit). As a contrast, a source at +R/n (the mirror position, not aplanatic) traced to crossings spread from 7.505 mm at 5° to 8.697 mm at 60°.
- **The API reaches it.** `Surface { z: R, radius: −R, n_before: 1.5, n_after: 1.0 }`, `ExactRay { origin: Vec2::new(−R/1.5, 0.0), direction }`, `trace_surface` and `axis_crossing` in `trace.rs` are public through `crate::trace`. `axis_crossing` already returns the back-extended crossing of a diverging ray.
- **Not already covered.** No test in `crates/simbiguity-optics` and no plan under `.codeyam/plans/` or `.codeyam/plans/completed/` mentions an aplanatic point, the sine condition, a ray launched inside glass, or a zero-aberration result. The exact-trace plan in `.codeyam/plans/completed/` covers plano-convex lenses only.

## Key Decisions

- **The closed form is the target.** Expected values are n·R and 1/n, not a re-trace.
- **Many angles, one number.** Pin the crossing at 5°, 30°, 60° and 85°: a tracer that is right only near the axis would pass at 5° and fail at 60°.
- **Fix the tracer, not the tolerance.** If a required row misses, check the `radius < 0` root choice and the normal orientation in `trace_surface`.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-optics/src/aplanatic_tests.rs` (new; add `#[cfg(test)] mod aplanatic_tests;` in `crates/simbiguity-optics/src/lib.rs`)

Helper `exit_ray(angle_deg) -> ExactRay`: launch from (−R/n, 0) at `angle_deg` and trace through the exit surface.

- `aplanatic_rays_at_five_degrees_appear_from_n_times_r`
- `aplanatic_rays_at_thirty_degrees_appear_from_n_times_r`
- `aplanatic_rays_at_sixty_degrees_appear_from_n_times_r`
- `aplanatic_rays_at_eighty_five_degrees_appear_from_n_times_r`
- `aplanatic_exit_slopes_obey_the_sine_condition`: sin u′/sin u at all four angles.
- `mirror_point_is_not_aplanatic`: the +R/n source at 5° and 60° crosses more than 1 mm apart.

### 2. Fix, if the tests fail

**File**: `crates/simbiguity-optics/src/trace.rs`

### 3. Capability text

**File**: `crates/simbiguity-optics/capabilities/exact-ray-tracing-snells-law-and-spherical-aberration.toml`

Add the aplanatic sphere (zero spherical aberration at every angle, sine condition) to `description` and the new tests to `proves`.

## Reused existing code

- `trace_surface`, `axis_crossing`, `Surface`, `ExactRay` (`crates/simbiguity-optics/src/trace.rs`)
- `Vec2` (`simbiguity-math`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `aplanatic_rays_at_five_degrees_appear_from_n_times_r` | −15.000000 mm | ±1e-9 mm | required | −n·R from the centre |
| `aplanatic_rays_at_thirty_degrees_appear_from_n_times_r` | −15.000000 mm | ±1e-9 mm | required | trace check 4e-15 mm off |
| `aplanatic_rays_at_sixty_degrees_appear_from_n_times_r` | −15.000000 mm | ±1e-9 mm | required | a plano-convex lens would show mm of aberration here |
| `aplanatic_rays_at_eighty_five_degrees_appear_from_n_times_r` | −15.000000 mm | ±1e-9 mm | required | trace check 2.5e-14 mm off |
| `aplanatic_exit_slopes_obey_the_sine_condition` | 0.666667 | ±1e-12 | required | 1/n, all four angles |
| `mirror_point_is_not_aplanatic` | 1.19 mm | ±0.05 mm | advisory | spread of crossings 5° vs 60° for the +R/n source |

## Scenarios to Demonstrate

- The lens demo with a glass bead and a glowing point inside it two thirds of the way from the centre to the back: every ray fans out of the front as if it came from one sharp point 15 mm behind the bead's centre, with no blur at any angle, while the same point moved to the front side smears its image over more than a millimetre.