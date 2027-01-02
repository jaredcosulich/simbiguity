---
title: "An isotropic half-space at albedo 0.9 reflects Chandrasekhar's exact 1 − H(1)√(1−a) = 0.41495 of a normal beam in the photon Monte Carlo"
mode: backend
createdAt: "2027-01-02T03:09:29Z"
source: manual
---

## Summary

The turbid-media Monte Carlo (`run_monte_carlo`, `crates/simbiguity-turbid/src/monte_carlo.rs`) is checked against two published MCML benchmarks (`crates/simbiguity-turbid/src/monte_carlo_benchmark_tests.rs`): the van de Hulst matched *finite* slab at g = 0.75, and the Giovanelli semi-infinite medium at n = 1.5 under air. Neither is an exact closed form: both are tabulated numbers, and the Giovanelli case mixes the scattering answer with Fresnel boundary reflections. There is no check against an exact result for the simplest semi-infinite problem.

That problem has one. For a collimated beam at normal incidence on an index-matched, semi-infinite medium with isotropic scattering and single-scattering albedo a, Chandrasekhar's H-function gives the total reflectance (plane albedo) exactly:

R(μ₀ = 1) = 1 − H(1; a) · √(1 − a)

(Chandrasekhar, *Radiative Transfer*, 1950, §§ 29 and 69; van de Hulst, *Multiple Light Scattering*, 1980, vol. 1). Solving H(μ) = 1 / (1 − (a/2) μ ∫₀¹ H(μ′)/(μ + μ′) dμ′) by iteration:

| a | H(1) | R = 1 − H(1)√(1 − a) |
|---|---|---|
| 0.5 | 1.25126 | **0.11523** |
| 0.9 | 1.85010 | **0.41495** |
| 0.99 | 2.47279 | **0.75272** |

## Investigation

- **The values were computed** in a scratch python3 check: 400-point Gauss–Legendre on [0, 1], fixed-point iteration to 1e-14. As an independent check, the zeroth moment ∫₀¹ H dμ matched the exact identity 2(1 − √(1 − a))/a to 1e-15 at all three albedos (1.17157, 1.51949, 1.81818). H(1; 0.9) = 1.8501 agrees with Chandrasekhar's tables.
- **Setup.** `OpticalMedium::new(μ_a, μ_s, 0.0, 1.0)` with μ_t = μ_a + μ_s = 10 000 m⁻¹ and μ_s = a·μ_t, then `LayeredSlab::semi_infinite`. With n = 1 on both sides, `specular_reflectance` is 0 and every escaping packet is diffuse, so `total_diffuse_reflectance` is the plane albedo directly. g = 0 makes Henyey–Greenstein isotropic.
- **Statistics.** With 10⁶ packets the standard error of R is about √(R(1 − R)/N) ≤ 5e-4. The ±0.0020 band is four standard errors. The a = 0.99 case has long random walks (mean ~100 scatterings, long tail), so `with_max_steps(200_000)` and the row asserts `truncated_photons == 0`.
- **Why three albedos.** a = 0.5 is dominated by single scattering, a = 0.99 by deep diffusion. A phase-function or step-length bug shows at one end and not the other.

## Key Decisions

- **The Monte Carlo changes, not the expected value.** The H-function values are hardcoded in the test from the table above, with the formula and source in its doc comment. If a row misses, check the isotropic branch of the Henyey–Greenstein sampler and the free-path sampling before touching a band.
- **Exact, not tabulated.** This is the first turbid check against a closed-form result, so the capability text can say the transport is exact to sampling noise, not only that it matches another code.
- **No existing check loosens.** `matched_slab_diffuse_reflectance_matches_van_de_hulst`, `semi_infinite_index_matched_1_5_reflectance_matches_giovanelli` and `benchmark_runs_close_their_energy_budget` keep their limits.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-turbid/src/monte_carlo_chandrasekhar_tests.rs` (new, registered next to `monte_carlo_benchmark_tests` in `crates/simbiguity-turbid/src/lib.rs`)

Helper `matched_isotropic_half_space(albedo) -> LayeredSlab`. Each test runs `run_monte_carlo` with `MonteCarloConfig::new(1_000_000, seed).with_max_steps(200_000).with_record_paths(0)`.

- `isotropic_half_space_albedo_half_matches_chandrasekhar`
- `isotropic_half_space_albedo_0_9_matches_chandrasekhar`
- `isotropic_half_space_albedo_0_99_matches_chandrasekhar`
- `isotropic_half_space_closes_its_energy_budget`: R_d + A = 1 with zero transmittance and zero truncation at a = 0.9.

### 2. Fix, if the tests fail

**Files**: `crates/simbiguity-turbid/src/tracer.rs`, `crates/simbiguity-turbid/src/monte_carlo.rs`

Check the g = 0 branch of direction sampling (uniform cos θ on [−1, 1]), the −ln(ξ)/μ_t step length, and the absorption weight fraction μ_a/μ_t per interaction.

### 3. Capability text

**File**: `crates/simbiguity-turbid/capabilities/seeded-multi-layer-monte-carlo-photon-transport-mcml.toml`

Add the exact Chandrasekhar plane-albedo check (R = 0.41495 at a = 0.9) to `description` and the new tests to `proves`.

## Reused existing code

- `OpticalMedium::new`, `LayeredSlab::semi_infinite` (`crates/simbiguity-turbid/src/medium.rs`)
- `run_monte_carlo`, `MonteCarloConfig::{new, with_max_steps, with_record_paths}`, `MonteCarloResult::{total_diffuse_reflectance, specular_reflectance, total_transmittance, truncated_photons}` (`crates/simbiguity-turbid/src/monte_carlo.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `isotropic_half_space_albedo_half_matches_chandrasekhar` | 0.11523 | ±0.0020 | required | 1 − H(1)√(1 − a), a = 0.5, n = 1, g = 0, 10⁶ packets |
| `isotropic_half_space_albedo_0_9_matches_chandrasekhar` | 0.41495 | ±0.0020 | required | a = 0.9 |
| `isotropic_half_space_albedo_0_99_matches_chandrasekhar` | 0.75272 | ±0.0020 | required | a = 0.99; zero truncated packets |
| `isotropic_half_space_closes_its_energy_budget` | 1.0 | ±1e-9 | required | R_d + A + T_t at a = 0.9, T_t = 0 |

## Scenarios to Demonstrate

- The turbid-media demo with a matched, isotropic half-space at albedo 0.9: photon paths fanning back out of the surface, and a readout of measured reflectance beside Chandrasekhar's 0.415