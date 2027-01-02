---
title: "A lone Vicsek particle walks the exact correlated random walk: heading memory (sin(η/2)/(η/2))ⁿ and mean-square displacement 328.03 after 100 steps at η = 1"
mode: backend
createdAt: "2027-01-02T04:28:47Z"
source: manual
---

## Summary

The Vicsek model (`crates/simbiguity-flocks/src/vicsek.rs`) is checked only at its two extremes, in `crates/simbiguity-flocks/src/tests.rs`. Zero noise orders the flock (`vicsek_zero_noise_orders`, φ ≥ 0.99) and η = 2π melts it (`vicsek_max_noise_disordered`, φ ≤ 0.1). Neither pins the **noise itself**. A noise drawn from the wrong width (η instead of η/2 each side), the wrong distribution, or applied in the wrong order would pass both. The whole order–disorder curve between them depends on that noise.

A particle with no neighbours but itself is an exact **correlated random walk**. Each step turns it by Δθ ~ U(−η/2, η/2) and moves it ℓ = v₀ along the new heading. So:

- heading memory: **E[cos(θ_n − θ_0)] = cⁿ** with **c = sin(η/2)/(η/2)**
- mean-square displacement after n steps (step vectors correlated as ℓ²c^{|j−k|}):

  **⟨R²⟩ = ℓ²·[n(1 + c)/(1 − c) − 2c(1 − cⁿ)/(1 − c)²]**

  (Kareiva & Shigesada 1983, *Oecologia* 56:234; Codling, Plank & Benhamou 2008, *J. R. Soc. Interface* 5:813).

At η = 1.0 rad and ℓ = 0.3 (the `standard` speed): **c = 0.958851**, **c²⁰ = 0.431542**, and **⟨R²⟩ after 100 steps = 328.030**. That lies between the straight-line 900.0 and the uncorrelated 9.0. At η = 2π, c = 0 and ⟨R²⟩ = nℓ² = **9.000** exactly. At η = 0.5 rad, **⟨R²⟩₁₀₀ = 654.109**.

## Investigation

- **Values** come from a scratch python3 check of the closed forms. A 20,000-walker numpy simulation with the same update gave c²⁰ ≈ 0.4356 (exact 0.4315, standard error ~0.005) and ⟨R²⟩₁₀₀ = 326.66 (exact 328.03, relative standard error 0.44%).
- **The engine's update is the walk.** `VicsekSim::step_once` averages (cos, sin) over agents within `radius`, *including itself*. For a lone agent `atan2(sin θ, cos θ)` returns θ. It then adds `(rng.next_f64() − 0.5)·noise` and moves `speed` along the new heading. That is step-then-move, as in the derivation: step k uses θ_k.
- **Isolating the walker without a huge grid.** `PeriodicGrid2D` builds cells of size `radius`, so a tiny radius over a large box would allocate a huge grid. Use one agent per simulation instead: `VicsekSim::new(1, 1e-4, 1.0, 0.3, η, seed)` gives box L = 100 and a 100 × 100 grid. Run 20,000 seeds × 100 steps, 2 M agent-steps in all.
- **Unwrapping.** Positions wrap modulo L. The test accumulates each step's minimal-image displacement (|Δ| = 0.3 ≪ L/2 = 50). The unwrapped path is then exact. It starts from the initial `agents()[0]`.
- **Statistics.** Over 20,000 walkers ⟨R²⟩ has relative standard error ~0.5% and cⁿ an absolute standard error ~0.005. The bands below are about 5 standard errors. At η = 2π the walk is uncorrelated and R² is close to exponential, so the 9.000 row has the same ~0.7% error.

## Key Decisions

- **The engine changes, not the expected value.** c, cⁿ and ⟨R²⟩ are computed in the test from the closed forms. If a required row misses, check the noise draw `(rng.next_f64() − 0.5)·noise`, the self-inclusion in the neighbour sum and the step-then-move order in `step_once` before touching a band.
- **One-agent simulations, not a dilute crowd.** Any neighbour contact averages headings and lowers the effective noise. One agent per simulation removes that by construction.
- **No existing check loosens.** The zero-noise and max-noise order tests keep their limits.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-flocks/tests/vicsek_random_walk.rs` (new)

Helper `lone_walkers(eta: f64, walkers: u64, steps: usize) -> (f64, f64)` returns (mean cos(θ_n − θ_0) at n = 20, mean R² at n = `steps`), using per-step minimal-image unwrapping.

- `lone_vicsek_heading_memory_decays_as_sinc_power`: η = 1.0, 20,000 walkers, E[cos(θ₂₀ − θ₀)].
- `lone_vicsek_msd_at_eta_1_matches_correlated_random_walk`: η = 1.0, ⟨R²⟩ after 100 steps.
- `lone_vicsek_msd_at_eta_half_matches_correlated_random_walk`: η = 0.5.
- `lone_vicsek_msd_at_full_noise_is_n_l_squared`: η = 2π.
- `lone_vicsek_heading_never_changes_at_zero_noise`: η = 0. |R| after 100 steps equals 100·0.3 = 30 to 1e-9, with the heading bit-identical to its start.

### 2. Fix, if the tests fail

**File**: `crates/simbiguity-flocks/src/vicsek.rs` (`step_once`)

### 3. Capability text

**File**: `crates/simbiguity-flocks/capabilities/vicsek-phase-transition-order-parameter-vs-noise.toml`

Add the lone-particle correlated random walk (c = sin(η/2)/(η/2) and the ⟨R²⟩ closed form) to `description`, and the new tests to `proves`.

## Reused existing code

- `VicsekSim::{new, step_once, agents, box_size}`, `VicsekAgent` (`crates/simbiguity-flocks/src/vicsek.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `lone_vicsek_heading_memory_decays_as_sinc_power` | 0.431542 | ±0.025 | required | (sin(η/2)/(η/2))²⁰, η = 1.0 rad |
| `lone_vicsek_msd_at_eta_1_matches_correlated_random_walk` | 328.030 | ±3% | required | ℓ²[n(1 + c)/(1 − c) − 2c(1 − cⁿ)/(1 − c)²], ℓ = 0.3, n = 100 |
| `lone_vicsek_msd_at_eta_half_matches_correlated_random_walk` | 654.109 | ±3% | required | η = 0.5 rad |
| `lone_vicsek_msd_at_full_noise_is_n_l_squared` | 9.000 | ±4% | required | η = 2π: c = 0, uncorrelated walk |
| `lone_vicsek_heading_never_changes_at_zero_noise` | 30.000 | ±1e-9 | required | straight line nℓ |

## Scenarios to Demonstrate

- The flocks demo's Vicsek panel with a single particle trail at η = 1.0: a wandering path whose spread after 100 steps (RMS 18.1) sits between a straight line (30) and a drunkard's walk (3)