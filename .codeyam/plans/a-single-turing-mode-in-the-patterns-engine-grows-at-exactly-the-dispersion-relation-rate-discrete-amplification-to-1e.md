---
title: "A single Turing mode in the patterns engine grows at exactly the dispersion-relation rate: discrete amplification to 1e-9 and continuous lambda(k) within 1%"
mode: backend
createdAt: "2027-01-01T15:56:05Z"
source: manual
---

## Summary

The patterns engine (`crates/simbiguity-morphogenesis`) computes the Turing dispersion relation exactly: `growth_rate_at` in `crates/simbiguity-morphogenesis/src/stability.rs` solves `det(J − k² D − λ I) = 0`. But nothing checks that the **simulated PDE** grows modes at that rate. The only check that ties the solver to linear theory is `pattern_wavelength_matches_linear_theory` (`crates/simbiguity-morphogenesis/tests/acceptance.rs`). It compares the FFT wavelength of a *matured, nonlinear* leopard coat with `2π / k*` within **±10 %**. A stepper that grew every mode at the wrong rate, with the same ranking, would still pass it. So would a wrong `D_v / D_u` scaling in one ADI sweep direction, or a time-splitting error that slows growth by 20 %. `stable_parameters_decay_to_uniform` only checks that contrast ends up `≤ 1e-6`. It does not check how fast it decays.

This plan pins the engine's linear growth rate to the analytic dispersion relation. On a doubly periodic plane, a single small-amplitude Fourier mode `δ cos(k·x)`, seeded about the homogeneous steady state, must grow (or decay) as `exp(Re λ(k) t)`, with `λ(k)` from linear theory:

- against the **discrete** scheme's own amplification factor to round-off (this proves the stepper is the scheme it claims to be);
- against the **continuous** `λ(k)` within 1 % once `dx` and `dt` are refined, converging at the scheme's formal orders (second order in `dx` for the 5-point Laplacian, first order in `dt` for the delta-form ADI with explicit reaction).

## Investigation

- **Stepper.** `Pattern::step_dt` (`crates/simbiguity-morphogenesis/src/pattern.rs`) calls `step_adi` (`crates/simbiguity-morphogenesis/src/stepper.rs`). On a plane, `compute_delta_rhs_plane` forms the explicit delta `dt·(R(u,v) − dilution·c + D (L_x + L_y) c)` with 5-point stencils, and `adi_sweep_plane` applies the implicit x and y tridiagonal factors (`crates/simbiguity-morphogenesis/src/tridiag.rs`). Linearised about `(u*, v*)`, one Fourier mode of wavenumber `(k_x, k_y)` therefore evolves by a closed-form 2×2 amplification matrix `G(k, dx, dt)`. Its ingredients are the modified wavenumbers `k̂² = (4/dx²) sin²(k dx / 2)` and the Jacobian from `Model::jacobian` (`crates/simbiguity-morphogenesis/src/models.rs`). The dominant eigenvalue of `G` is the exact per-step growth factor the code must reproduce while the mode stays linear.
- **Continuous limit.** As `dx, dt → 0`, `ln(ρ(G)) / dt → Re λ(k)` from `growth_rate_at`. The leopard preset (`presets::leopard_model`, Schnakenberg `a = 0.1, b = 0.9, γ = 1, D_u = 1, D_v = 20`) has `λ* ≈ 12.4` (documented in `crates/simbiguity-morphogenesis/src/presets.rs`). On a `64 × 64` plane with `dx = 1`, the mode `m = 5` along x (`k = 2π·5/64`, wavelength 12.8) sits next to the fastest-growing band. `m = 1` (wavelength 64) lies below `k_min`, and `m = 16` (wavelength 4) lies above `k_max`, so both decay.
- **Seeding a single mode.** `Pattern::set_fields` accepts explicit `u, v` slices, so the test writes `u* + ε cos(k x)` (and the matching eigenvector component in `v`) directly, with `ε = 1e-7`. No new public API is needed. The amplitude is read back by projecting `u − u*` onto `cos(k x)`, so other modes never contaminate it. Over the measured window the amplitude stays below `1e-4`, so the quadratic Schnakenberg terms sit below round-off relative to the linear ones.
- **Oscillatory band.** Where `disc < 0`, `growth_rate_at` returns `Re λ = tr/2` with a non-zero `frequency`. One case uses a wavenumber in that regime and checks both the envelope decay rate and the oscillation period.

## Key Decisions

- **Exactness first, then physics.** The discrete check (measured per-step factor vs `ρ(G)`, relative error `≤ 1e-9`) separates "the code implements its scheme" from "the scheme converges to the PDE". If the discrete check fails, the stepper has a bug (a mis-scaled sweep, a wrong sign in the delta form, or a dilution term applied when growth is 0), and the code gets fixed. Tolerances are not loosened.
- **Continuous agreement is asserted at refinement, not at the demo grid.** At `dx = 1, dt = 0.05` the modified-wavenumber error alone is about `(k dx)²/12 ≈ 2 %`, so this plan does not claim 1 % there. It asserts 1 % at `dx = 0.25, dt = 0.005` (same physical domain, `256 × 256`), and asserts the observed orders. The demo-grid error is recorded as an advisory number.
- **No change to existing expectations.** `pattern_wavelength_matches_linear_theory` keeps its ±10 %. This plan adds tests and does not replace any.
- **Other models.** Gray–Scott and Gierer–Meinhardt get the discrete-exactness check too, at one unstable and one stable `k` each, because they share the same stepper path but have different Jacobians.

## Implementation

### 1. Reference amplification factor

**Files**: `crates/simbiguity-morphogenesis/tests/linear_growth.rs` (new), `crates/simbiguity-morphogenesis/tests/linear_growth_support/mod.rs` (new)

A test-only helper builds `G(k, dx, dt)` for the plane ADI scheme from `Model::jacobian`, `Model::diffusions` and the modified wavenumbers, and returns its dominant eigenvalue (modulus and argument). A unit test proves that as `dx, dt → 0` the helper's `ln ρ / dt` tends to `growth_rate_at` within `1e-6`. The helper is then trusted as the discrete reference.

### 2. Single-mode growth tests

**Files**: `crates/simbiguity-morphogenesis/tests/linear_growth.rs`

- `single_mode_growth_matches_discrete_amplification`: leopard model, `m = 5`, `64 × 64`, `dx = 1`, `dt = 0.05`, 40 steps. The measured per-step factor (least-squares slope of `ln |amp|`) must match `ρ(G)`.
- `single_mode_growth_matches_dispersion_relation`: same physical domain at `256 × 256`, `dx = 0.25`, `dt = 0.005`. The measured `Re λ` must match `growth_rate_at(k)` within 1 %.
- `out_of_band_modes_decay_at_dispersion_rate`: `m = 1` and `m = 16` decay at `Re λ < 0` to the same tolerances.
- `linear_growth_converges_second_order_in_dx_first_in_dt`: halving `dx` at fixed tiny `dt` gives an observed order of 2 ± 0.15. Halving `dt` at fine `dx` gives 1 ± 0.1.
- `oscillatory_mode_period_matches_imaginary_part`: the envelope rate and zero-crossing period match `tr/2` and `2π / frequency` within 1 %.
- `all_models_match_discrete_amplification`: Gray–Scott and Gierer–Meinhardt, one unstable and one stable `k` each.

### 3. Capability record

**Files**: `crates/simbiguity-morphogenesis/capabilities/morphogenesis-stability-dispersion.toml`

Add the new tests to `proves`.

## Reused existing code

- `growth_rate_at`, `unstable_band`, `fastest_wavenumber` (`crates/simbiguity-morphogenesis/src/stability.rs`)
- `Model::jacobian`, `Model::diffusions`, `Model::steady_state` (`crates/simbiguity-morphogenesis/src/models.rs`)
- `presets::leopard_model`, `presets::zebra_model`, `presets::gierer_meinhardt_spots_model` (`crates/simbiguity-morphogenesis/src/presets.rs`)
- `Domain::plane` (`crates/simbiguity-morphogenesis/src/domain.rs`), `Pattern::new`, `Pattern::set_fields`, `Pattern::step_dt`, `Pattern::u_field` (`crates/simbiguity-morphogenesis/src/pattern.rs`)

## Acceptance Values

Every row is the relative error between the measured quantity and its reference, except where the note says otherwise.

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `single_mode_growth_matches_discrete_amplification` | ≤ 1e-9 | — | required | measured per-step factor vs `ρ(G)`; leopard, `m = 5`, `64²`, `dx = 1`, `dt = 0.05` |
| `single_mode_growth_matches_dispersion_relation` | ≤ 0.01 | — | required | measured `Re λ` vs `growth_rate_at(k)`; `256²`, `dx = 0.25`, `dt = 0.005` |
| `out_of_band_modes_decay_at_dispersion_rate` | ≤ 0.01 | — | required | decay rate vs `Re λ < 0` at `m = 1` and `m = 16` (refined grid); also `≤ 1e-9` vs `ρ(G)` on the demo grid |
| `linear_growth_converges_second_order_in_dx_first_in_dt` | 2.0 | ± 0.15 | required | observed order in `dx`; the same test asserts order `1.0 ± 0.1` in `dt` |
| `oscillatory_mode_period_matches_imaginary_part` | ≤ 0.01 | — | required | envelope rate vs `tr/2` and period vs `2π / Im λ` |
| `all_models_match_discrete_amplification` | ≤ 1e-9 | — | required | Gray–Scott and Gierer–Meinhardt, one unstable and one stable `k` each |
| `demo_grid_growth_rate_error` | ≤ 0.03 | — | advisory | `dx = 1, dt = 0.05` vs continuous `λ(k)`; recorded, expected about 2–3 % from the modified wavenumber |

## Scenarios to Demonstrate

- A leopard-coat patch seeded with one faint stripe mode, brightening at exactly the rate the dispersion curve predicts before spots take over
- The same faint stripe at too long or too short a wavelength fading away at the predicted decay rate
- The patterns demo's dispersion chart with the measured growth rate plotted as points on the analytic curve