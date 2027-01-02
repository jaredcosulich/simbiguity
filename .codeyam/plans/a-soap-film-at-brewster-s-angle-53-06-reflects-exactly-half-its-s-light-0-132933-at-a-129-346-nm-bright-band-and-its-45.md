---
title: "A soap film at Brewster's angle 53.06° reflects exactly half its s-light, 0.132933 at a 129.346 nm bright band, and its 45° band thickens to λ/(4n·cos θ_t) = 122.064 nm"
mode: backend
createdAt: "2027-01-02T06:08:22Z"
source: manual
---

## Summary

Soap-film colour in the films engine comes from `film_reflectance_nm` (`crates/simbiguity-films/src/interference.rs`), which calls the Airy thin-film sum `thin_film_reflectance_nm` in `crates/simbiguity-colour/src/fresnel.rs`. Its acceptance tests in `crates/simbiguity-films/tests/acceptance.rs` (`first_order_peak_thickness_550nm`, `peak_reflectance_free_film`, `black_film_reflects_almost_nothing`) all look **straight on** (`cos_theta = 1.0`). At normal incidence s and p polarisation are identical, so the p-polarised Fresnel coefficients, the refracted internal angle, and the cos θ₁ factor in the phase are never exercised. A bubble is seen at every angle across its face, so each of those reaches the picture. A sign slip in r_p, a phase that uses the outside angle, or a Snell step that forgets n would leave all three tests green.

The free-standing film has exact oblique answers:

- Snell inside the film: cos θ₁ = √(1 − sin²θ₀/n²). The first-order bright band moves to **d = λ/(4n·cos θ₁)**, thicker than λ/(4n).
- At **Brewster's angle θ_B = atan n** both faces are at Brewster (the inside angle is the complement), so **R_p = 0 at every thickness**. The unpolarised film reflects only half its s-light. Its brightest band is exactly **½·4r_s²/(1 + r_s²)²**, with |r_s| = (n² − 1)/(n² + 1).
- A film of twice the bright-band thickness reflects **zero** at that angle and wavelength (a full wave of round-trip phase).

For n = 1.33 (`SOAP_FILM_IOR`) and λ = 550 nm:

| Angle | Bright-band thickness | Unpolarised R at that thickness |
|---|---|---|
| 0° | 103.383 nm | 0.0771126 (existing test) |
| 45° | **122.064 nm** | **0.0999142** |
| θ_B = 53.0612° | **129.346 nm** | **0.132933** (s only: 0.265866, p: 0) |

## Investigation

- **Values** come from a scratch python3 check implementing the same Airy sum, with s and p coefficients for air / film / air. It reproduced the existing normal-incidence 0.0771126. A thickness scan at θ_B from 50 to 200 nm found the maximum, 0.132933, at 129.35 nm. At 2 × 129.346 nm it returned 3e-33.
- **The public API reaches it.** `film_reflectance_nm(wavelength_nm, n_film, thickness_nm, cos_theta)` takes the **outside** (air) angle cosine, as `thin_film_reflectance_nm` documents. cos θ_B = 1/√(1 + n²) = 0.600961.
- **The p-zero is observable through the unpolarised value.** The function returns ½(R_s + R_p). At θ_B that equals ½R_s only if R_p vanishes. If R_p were wrong the band would read brighter than 0.132933.
- **Not already covered.** No test in `crates/simbiguity-films` or `crates/simbiguity-colour` calls the thin-film reflectance at any angle but normal, and no plan under `.codeyam/plans/` or `.codeyam/plans/completed/` pins an oblique film value. `dielectric_brewster_angle_p_is_zero` in `fresnel.rs` covers a single bare interface, not the film.

## Key Decisions

- **The closed form is the target.** Each test computes its expected value from n, λ and the angle, not from a second Airy implementation.
- **The engine changes, not the expected value.** If a row misses, check the p coefficients, cos θ₁ and the phase in `thin_film_reflectance_nm` before touching a tolerance.
- **No existing check loosens.** The normal-incidence tests keep their limits.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-films/tests/oblique.rs` (new)

- `bright_band_thickens_by_one_over_cos_theta_t_at_45_degrees`: the thickness maximising `film_reflectance_nm(550.0, SOAP_FILM_IOR, d, cos 45°)` found by golden-section search over 80–180 nm.
- `bright_band_reflectance_at_45_degrees_matches_airy`: the reflectance at the analytic 122.064 nm.
- `brewster_film_reflects_only_half_its_s_light`: the reflectance at θ_B and d = λ/(4n·cos θ₁).
- `brewster_bright_band_sits_at_the_refracted_quarter_wave`: the golden-section maximiser at θ_B.
- `brewster_band_is_the_same_brightness_for_every_odd_order`: at d = 3λ/(4n·cos θ₁) the reflectance equals the first-order value.
- `full_wave_film_is_dark_at_brewster`: the reflectance at twice the bright-band thickness.

### 2. Fix, if the tests fail

**File**: `crates/simbiguity-colour/src/fresnel.rs` (`thin_film_reflectance_nm`)

### 3. Capability text

**File**: `crates/simbiguity-films/capabilities/interference-and-drainage.toml`

Add the oblique bright-band law and the Brewster-angle half-reflectance to `description`, and the new tests to `proves`.

## Reused existing code

- `film_reflectance_nm`, `SOAP_FILM_IOR` (`crates/simbiguity-films/src/interference.rs`)
- `thin_film_reflectance_nm` (`crates/simbiguity-colour/src/fresnel.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `bright_band_thickens_by_one_over_cos_theta_t_at_45_degrees` | 122.064 nm | ±0.05 nm | required | λ/(4n·cos θ₁), cos θ₁ = 0.846962 |
| `bright_band_reflectance_at_45_degrees_matches_airy` | 0.0999142 | ±1e-6 | required | ½(R_s + R_p) = ½(0.188944 + 0.0108844) |
| `brewster_film_reflects_only_half_its_s_light` | 0.132933 | ±1e-6 | required | ½·4r_s²/(1 + r_s²)², r_s = 0.277692 |
| `brewster_bright_band_sits_at_the_refracted_quarter_wave` | 129.346 nm | ±0.05 nm | required | cos θ₁ = sin θ_B = 0.799278 |
| `brewster_band_is_the_same_brightness_for_every_odd_order` | 0.132933 | ±1e-6 | required | third order, 388.038 nm |
| `full_wave_film_is_dark_at_brewster` | 0 | ≤ 1e-9 | required | 258.692 nm |

## Scenarios to Demonstrate

- The soap-bubble demo's colour bands: toward the rim, where the film is seen at a grazing angle, the same film thickness shows the colour of a thinner film than at the centre (its bands shift outward), and near 53° the brightest band reflects 13.3% instead of 7.7%, all of it s-polarised, because the p-light passes straight through.