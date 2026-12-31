---
title: "Monte Carlo light transport reproduces the MCML benchmark tables: van de Hulst slab Rd 0.09739 and Tt 0.66096, Giovanelli semi-infinite Rd 0.2600"
mode: backend
createdAt: "2026-12-31T17:27:03Z"
source: manual
---

## Summary

`crates/simbiguity-turbid/src/monte_carlo.rs` is a port of MCML (Wang, Jacques & Zheng 1995). Its only accuracy check, `diffusion_matches_monte_carlo`, compares it with diffusion theory within ±10%. Diffusion theory is itself an approximation, so a 5% bug in the transport code can hide inside that band. MCML's own verification is the standard published benchmark, Table 6.1 and 6.2 of the MCML manual (Wang & Jacques, *Monte Carlo Modeling of Light Transport in Multi-layered Tissues in Standard C*, 1992, chapter 6), and the port should reproduce it:

- **Table 6.1**: matched slab, `n = 1`, `μa = 10 cm⁻¹`, `μs = 90 cm⁻¹`, `g = 0.75`, `d = 0.02 cm`. van de Hulst (1980, *Multiple Light Scattering* vol. II) exact radiative transfer gives total diffuse reflectance **Rd = 0.09739** and total transmittance **Tt = 0.66096**. Tt includes the unscattered `exp(−2) = 0.13534`, so the diffuse transmittance is 0.52562. MCML itself got 0.09734 ± 0.00035 and 0.66096 ± 0.00020 with 10 × 50 000 packets.
- **Table 6.2**: semi-infinite medium, `n = 1.5` under air, `μa = 10 cm⁻¹`, `μs = 90 cm⁻¹`, `g = 0`. Giovanelli (1955, *Optica Acta* 2:153) gives **Rd = 0.2600**. MCML: 0.25907 ± 0.00170.

## Investigation

- `run_monte_carlo(&LayeredSlab, MonteCarloConfig) -> MonteCarloResult` reports `specular_reflectance`, `total_diffuse_reflectance`, `total_transmittance` and `total_absorption` (`crates/simbiguity-turbid/src/monte_carlo.rs`). `total_t` accumulates every packet's exit weight at the bottom (line ~297), unscattered packets included, which is MCML's Tt definition. The first implementation step confirms this by checking `Tt − Td_from_scattered == exp(−μt·d)` on a run.
- Units are SI: `OpticalMedium::new(mu_a /*m⁻¹*/, mu_s, g, n)` (`crates/simbiguity-turbid/src/medium.rs`). So Table 6.1 is `new(1000.0, 9000.0, 0.75, 1.0)` with `LayeredSlab::finite_slab("hulst", 0.0002, ..)`, and Table 6.2 is `LayeredSlab::semi_infinite(new(1000.0, 9000.0, 0.0, 1.5))`. `n ≥ 1.0` is accepted.
- `MonteCarloConfig::new(photons, seed)` defaults to `max_steps = 2_000`. Table 6.2 (albedo 0.9, semi-infinite) terminates by roulette long before that. The step cap must be raised or checked so that no packet is cut off with weight left. Truncated weight would otherwise bias Rd low. The test asserts the energy-sum closure `R_sp + Rd + Tt + A = 1` to 1e-9 to catch this.
- The existing `finite_slab_conserves_photon_energy_and_hg_stays_bounded` checks closure only to 0.02, with 3 000 photons.
- Statistical resolution: 10⁶ packets give a standard error ≈ 0.0002 on Rd (MCML's 5×10⁵ gave 0.00035). The tolerances below are about 4σ on top of the reference's own rounding.

## Key Decisions

- **Exact references, not diffusion.** van de Hulst's adding-doubling tables and Giovanelli's semi-infinite solution are exact radiative-transfer answers. The rows are `required`, and the tolerances are set from the Monte Carlo standard error at the chosen photon count, not from model error.
- **Fixed seeds, one run per row.** The engine is bit-deterministic (PCG32), so each test is reproducible. The tolerance still covers the estimator's spread, so it holds under any seed. A second test re-runs Table 6.1 with three other seeds and asserts all three within the same band. That proves the agreement does not depend on one lucky seed.
- **Runtime.** Table 6.1 at 10⁶ packets is about 10 scatterings per packet (optical depth 2), so it is fast. Table 6.2 at 2×10⁵ packets (albedo 0.9, so the weight falls ×0.9 per interaction) takes roughly 90 interactions per packet before roulette. Both run in the default test partition. If either takes more than about 2 s in debug, it moves behind `#[ignore = "slow"]` with the photon count unchanged.
- The `diffusion_matches_monte_carlo` ±10% bound is unchanged.

## Implementation

### 1. Benchmark tests

**File**: `crates/simbiguity-turbid/src/monte_carlo_benchmark_tests.rs` (new; declared in `crates/simbiguity-turbid/src/lib.rs` beside `monte_carlo_tests`)

- `matched_slab_diffuse_reflectance_matches_van_de_hulst`
- `matched_slab_total_transmittance_matches_van_de_hulst`
- `matched_slab_unscattered_transmittance_is_exp_minus_two`: the same 0.02 cm slab made a pure absorber (`μa = 100 cm⁻¹`, `μs = 0`), so every packet is ballistic and `Tt` must equal `exp(−μt·d) = exp(−2)`. This pins the ballistic part of Table 6.1's Tt on its own.
- `matched_slab_agrees_across_seeds`
- `semi_infinite_index_matched_1_5_reflectance_matches_giovanelli`
- `benchmark_runs_close_their_energy_budget`: `R_sp + Rd + Tt + A = 1`.

### 2. Step-cap guard

If closure fails because `max_steps` truncates packets, the fix is in `crates/simbiguity-turbid/src/tracer.rs`. Truncated packets must have their remaining weight counted as absorbed, and an error-free "truncated count" field added to `MonteCarloResult`. Weight must never be silently dropped.

### 3. Capability

**File**: `crates/simbiguity-turbid/capabilities/seeded-multi-layer-monte-carlo-photon-transport-mcml.toml`. Add the MCML manual (https://omlc.org/software/mc/), van de Hulst 1980 and Giovanelli 1955 references, and the new tests in `proves`.

## Reused existing code

- `run_monte_carlo`, `MonteCarloConfig::{new, with_max_steps, with_record_paths, with_radial_grid}` (`crates/simbiguity-turbid/src/monte_carlo.rs`)
- `OpticalMedium::new`, `LayeredSlab::{finite_slab, semi_infinite}` (`crates/simbiguity-turbid/src/medium.rs`)
- `specular_reflectance` (`crates/simbiguity-turbid/src/diffusion.rs`): `R_sp = 0.04` for `n = 1.5`
- `trace_single_photon`, `sample_henyey_greenstein_cos` (`crates/simbiguity-turbid/src/tracer.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `matched_slab_diffuse_reflectance_matches_van_de_hulst` | 0.09739 | ±0.0010 | required | n=1, μa=10, μs=90 cm⁻¹, g=0.75, d=0.02 cm, 10⁶ packets; MCML manual Table 6.1 |
| `matched_slab_total_transmittance_matches_van_de_hulst` | 0.66096 | ±0.0010 | required | same slab; Tt includes unscattered light |
| `matched_slab_unscattered_transmittance_is_exp_minus_two` | 0.13534 | ±0.0015 | required | `exp(−μt·d)`, pure absorber μa=100 cm⁻¹, d=0.02 cm, 10⁶ packets (binomial σ ≈ 0.00034) |
| `semi_infinite_index_matched_1_5_reflectance_matches_giovanelli` | 0.2600 | ±0.0030 | required | n=1.5, μa=10, μs=90 cm⁻¹, g=0, 2×10⁵ packets; Table 6.2 (Giovanelli 1955) |
| `matched_slab_agrees_across_seeds` | 0.09739 | ±0.0010 | target | Rd for three further seeds |
| `benchmark_runs_close_their_energy_budget` | 1.0 | ±1e-9 | required | `R_sp + Rd + Tt + A` |

The existing `diffusion_matches_monte_carlo` (≤10%), `short_channel_sees_only_scalp` (≥90%) and energy-closure test (0.02) keep their bounds unchanged.

## Scenarios to Demonstrate

- The turbid demo with a "benchmark" preset: a 0.2 mm slab with the Table 6.1 optics shows its measured Rd and Tt beside van de Hulst's 0.09739 and 0.66096, and the photon count can be dialled up to watch the error shrink as 1/√N.
- A semi-infinite n = 1.5 block showing measured Rd beside Giovanelli's 0.2600 and the 4% specular glint.