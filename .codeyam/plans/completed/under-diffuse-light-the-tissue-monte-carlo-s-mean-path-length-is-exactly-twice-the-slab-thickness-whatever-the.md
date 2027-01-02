---
title: "Under diffuse light the tissue Monte Carlo's mean path length is exactly twice the slab thickness whatever the scattering (Blanco–Fournier 4V/S), and a pure absorber transmits exactly 2·E3(1)=0.219384"
mode: backend
createdAt: "2027-01-02T09:17:13Z"
source: manual
---

## Summary

The tissue-optics Monte Carlo (`run_monte_carlo` in `crates/simbiguity-turbid/src/monte_carlo.rs`, MCML-style) is benchmarked against van de Hulst's matched slab, Giovanelli's semi-infinite medium and Chandrasekhar's H-function albedo. All of them use a **normally incident pencil beam**. It has never been checked against the most striking exact result in transport theory, the **mean-path-length invariance** (Blanco & Fournier 2003, *Europhys. Lett.* 61:168; Bénichou et al. 2005, *Europhys. Lett.* 70:42). Under uniform, isotropic (Lambertian) illumination of a non-absorbing, index-matched body, the mean path length of the light inside it is **4V/S, whatever the scattering**: Cauchy's mean-chord formula survives multiple scattering. For an infinite slab of thickness d, 4V/S = **2d**. A Lambertian source also gives a second closed form:

1. **Invariance.** ⟨L⟩ = 2.000 d at μs·d = 2 (g = 0), at μs·d = 10 (g = 0), and at μs·d = 10 with Henyey–Greenstein g = 0.9. A vectorised python MC (2e5 photons each) gives 1.992 ± 0.004, 2.003 ± 0.007 and 1.996 ± 0.003 (in units of d). The result needs μa = 0 and matched refractive index, and is independent of μs and g.
2. **Lambertian pure-absorber transmittance.** With μs = 0, each photon crosses on a straight chord d/μ with μ drawn from the Lambertian density 2μ. So T = 2∫₀¹ μ·e^{−τ/μ} dμ = **2·E3(τ) = 0.219384 at τ = μa·d = 1** (exponential integral E3; Chandrasekhar, *Radiative Transfer*, §I.6), and 0.443209 at τ = 0.5.
3. **Energy closure under diffuse light.** R + T = 1 for every non-absorbing case. At μs·d = 2, the MC gives R = 0.610 and T = 0.390.

## Key Decisions

- **Add a Lambertian launch mode; keep the pencil beam as the default.** Add `MonteCarloConfig::with_lambertian_source()`: cos θ = √u, azimuth uniform, entry point at the origin (the slab is laterally infinite, so the entry position is irrelevant for slab totals). Skip the specular term, because the index is matched. The default pencil beam and every existing benchmark stay bit-identical.
- **Tally the path length over all exiting weight.** Add `MonteCarloResult::mean_path_length_m`, the weight-averaged total path length of every photon that leaves the slab (reflected or transmitted). MCML already accumulates step lengths for `mean_path_bins`, so reuse that accumulator and do not re-derive it.
- **Statistics.** The pure-chord case (μs = 0) has an infinite-variance path length (the L = d/μ tail). It is covered through the transmittance row, not the path-length row. With scattering the variance is finite: 2e5 photons give SE ≈ 0.2–0.4%, so ±2% is about 5σ. Transmittance SE = √(0.22·0.78/2e5) = 9e-4, so ±0.005.
- **Fix seeds and count truncation.** The tests assert `truncated_photons == 0` with `max_steps` raised to 100,000, so no long random walk is silently dropped, which would bias ⟨L⟩ low.

## Implementation

### 1. Lambertian source and path tally

**Files**: `crates/simbiguity-turbid/src/monte_carlo.rs`, `crates/simbiguity-turbid/src/tracer.rs`, `crates/simbiguity-turbid/src/tally.rs`

Add the launch mode to `MonteCarloConfig` (and validate it) and the launch branch in the tracer. Add `mean_path_length_m` to `MonteCarloResult`, summed in the tally.

### 2. Acceptance tests

**File**: `crates/simbiguity-turbid/src/monte_carlo_invariance_tests.rs` (new; register it beside `monte_carlo_chandrasekhar_tests`)

Slab: one layer of d = 1 mm, `OpticalMedium::new(0.0, mu_s, g, 1.4)`, with ambient n = 1.4 above and below (index matched).

- `lambertian_mean_path_is_twice_the_thickness_at_mus_d_2`
- `lambertian_mean_path_is_twice_the_thickness_at_mus_d_10`
- `lambertian_mean_path_is_twice_the_thickness_at_g_0_9`
- `lambertian_pure_absorber_transmittance_is_two_e3_of_one`: μa·d = 1, μs = 0.
- `lambertian_pure_absorber_transmittance_is_two_e3_of_half`: μa·d = 0.5.
- `lambertian_non_absorbing_slab_closes_energy`: R + T = 1 at μs·d = 2.
- `pencil_beam_default_is_unchanged`: the existing `matched_slab_*` results are bit-identical before and after (run the same seed and compare `total_diffuse_reflectance`).

## Reused existing code

- `run_monte_carlo`, `MonteCarloConfig`, `MonteCarloResult` in `crates/simbiguity-turbid/src/monte_carlo.rs`
- `sample_henyey_greenstein_cos` in `crates/simbiguity-turbid/src/tracer.rs`
- `OpticalMedium::new`, `LayeredSlab` in `crates/simbiguity-turbid/src/medium.rs`
- the benchmark layout in `crates/simbiguity-turbid/src/monte_carlo_benchmark_tests.rs` and `crates/simbiguity-turbid/src/monte_carlo_chandrasekhar_tests.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `lambertian_mean_path_is_twice_the_thickness_at_mus_d_2` | 2.000 mm | ±2% | required | 4V/S = 2d, Blanco–Fournier invariance |
| `lambertian_mean_path_is_twice_the_thickness_at_mus_d_10` | 2.000 mm | ±2% | required | same, 5× more scattering |
| `lambertian_mean_path_is_twice_the_thickness_at_g_0_9` | 2.000 mm | ±2% | required | independent of anisotropy |
| `lambertian_pure_absorber_transmittance_is_two_e3_of_one` | 0.219384 | ±0.005 | required | 2·E3(1) |
| `lambertian_pure_absorber_transmittance_is_two_e3_of_half` | 0.443209 | ±0.005 | required | 2·E3(0.5) |
| `lambertian_non_absorbing_slab_closes_energy` | 1.0 | ±1e-9 | required | R + T, μa = 0 |
| `pencil_beam_default_is_unchanged` | 0 | exact | target | bit-identical default path |

## Scenarios to Demonstrate

- Light-in-tissue demo, "diffuse light" toggle: as the scattering slider moves from clear to milky (μs·d 0 → 10, g 0 → 0.9), the photon paths tangle visibly, but the mean-path readout stays pinned at 2.00 × thickness next to the dashed 4V/S line.