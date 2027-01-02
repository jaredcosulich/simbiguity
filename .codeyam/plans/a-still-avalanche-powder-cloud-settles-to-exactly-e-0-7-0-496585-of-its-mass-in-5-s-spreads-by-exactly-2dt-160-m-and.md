---
title: "A still avalanche powder cloud settles to exactly e^(−0.7)=0.496585 of its mass in 5 s, spreads by exactly 2Dt=160 m², and drifts the exact drag-decayed 20.1045 m from 10 m/s"
mode: backend
createdAt: "2027-01-02T09:18:05Z"
source: manual
---

## Summary

The avalanche engine's suspended powder-snow cloud (`step_powder_cloud` in `crates/simbiguity-avalanche/src/powder.rs`, stepped by `AvalancheSim` in `crates/simbiguity-avalanche/src/sim.rs`) advects, diffuses, settles and drags a column density ρ_p with explicit kernels. The avalanche tests pin the dense Voellmy–Salm core (tanh spin-up, runout stopping, Coulomb pile) but **nothing checks the powder cloud quantitatively**. Each of its kernels has an exact answer on a quiescent cloud (no dense flow under it, so no entrainment):

1. **Settling.** Every step multiplies ρ_p by `exp(−k·dt)` after transport. The cloud's total mass therefore decays as `M(t) = M0·e^{−kt}`: with the default k = 0.14 s⁻¹, **M(5 s)/M0 = e^{−0.7} = 0.496585**.
2. **Turbulent spreading.** The 5-point explicit step `ρ += (D·dt/dx²)·∇²ρ` raises each axis's second moment by exactly `2·D·dt` per step (a discrete identity for a conservative FTCS stencil). With the default D = 16 m²/s, a still puff's variance grows by **2Dt = 160 m² in 5 s** (dx = 5 m, dt = 0.05 s, D·dt/dx² = 0.032, below the 0.22 clamp).
3. **Drag-decelerated drift.** With no dense core, cloud velocity decays by `exp(−0.45·dt)` each step. The donor-cell upwind transport moves the mass centroid by exactly `u_n·dt` per step. From u0 = 10 m/s the centroid travels **Σ_{n<100} 10·0.05·e^{−0.0225n} = 20.1045 m in 5 s**, and the speed falls to **10·e^{−2.25} = 1.05399 m/s**. The continuum value is 10(1 − e^{−2.25})/0.45 = 19.880 m, so the discrete sum is the right reference.

A numpy emulation of the same kernels (the 160² grid, a Gaussian puff with peak 5–7 and σ = 20 m, the 1e-4 density cutoff and the 8.0 cap) gives M ratio 0.496311 (−0.06%), variance growth 157.5 m² (−1.6%, the 1e-4 cutoff trimming the tails), centroid travel 20.0836 m (−0.1%) and speed 1.05399 m/s (exact).

## Key Decisions

- **No dense snow under the cloud.** Set depth h = 0 everywhere (`set_depth` with zeros) so `apply_powder_entrainment_cell` returns at once. `row_is_quiet` would zero the velocity of rows with no powder. Setting a uniform cloud velocity on every cell keeps every row active, so the velocity field stays exactly uniform while it decays.
- **Separate the kernels.** The settling row runs with the default k = 0.14 and zero velocity. The spreading row sets `settling_rate = 0` and zero velocity, so the cutoff trims less. The drift row sets `settling_rate = 0` and u0 = 10 m/s. Each expected value is then one closed form.
- **Tolerances come from the emulation, with the cutoff effect stated.** The density floor `new_rho < 1e-4 → 0` is engine behaviour that removes Gaussian tails step after step. It costs 0.06% of mass and 1.6% of variance over 5 s. Tolerances: ±0.5% on mass, ±3% on variance, ±0.5% on centroid travel, 1e-9 relative on speed (pure multiplication).
- **Flat bed, interior puff.** A 160 × 160 grid, dx = 5 m, puff centred at (80, 80) cells, σ = 20 m. The 5 s drift (20 m = 4 cells) and 4σ spread stay well inside the clamped-edge stencil.

## Implementation

### 1. Powder initialiser and moments

**File**: `crates/simbiguity-avalanche/src/sim.rs`

Add `AvalancheSim::set_powder_cloud(density: &[f64], velocity: (f64, f64)) -> Result<(), AvalancheError>`, which validates length and finiteness, writes `powder_density`, and fills `powder_vx` / `powder_vz` uniformly. Add `AvalancheSim::set_powder_params(PowderParams)`, following `set_params`. Add `AvalancheSim::powder_moments() -> (f64, f64, f64, f64, f64)` (mass, centroid x/z in metres, variance x/z in m²) and `powder_velocity_at(ix, iz)`. Keep every existing golden fingerprint unchanged: the new setters are only called by tests and demos.

### 2. Acceptance tests

**File**: `crates/simbiguity-avalanche/tests/powder_cloud.rs` (new)

- `powder_cloud_mass_settles_as_exp_minus_k_t`: peak 7, k = 0.14, 100 × `try_step(0.05)`. M/M0 against 0.496585.
- `powder_cloud_variance_grows_by_two_d_t`: peak 5, k = 0. Δσx² and Δσz² against 160 m².
- `powder_cloud_centroid_drifts_by_drag_decayed_sum`: u0 = 10, k = 0. Centroid Δx against 20.1045 m.
- `powder_cloud_speed_decays_as_exp_minus_0_45_t`: the same run. Cell speed against 1.05399 m/s.
- `powder_cloud_diffusion_number_is_clamped_at_0_22`: D = 1000 gives an effective per-step variance gain of 2·0.22·dx² and stays stable (no negative densities).
- `powder_scalar_and_simd_paths_agree_bit_for_bit`: `step_scalar` and `try_step` give equal fingerprints on the drift run.

## Reused existing code

- `PowderParams`, `PowderCoeffs`, `step_powder_cloud`, `row_is_quiet`, `apply_powder_entrainment_cell` in `crates/simbiguity-avalanche/src/powder.rs`
- `AvalancheSim::new`, `set_depth`, `set_params`, `try_step`, `step_scalar`, `fingerprint` in `crates/simbiguity-avalanche/src/sim.rs`
- `crates/simbiguity-avalanche/tests/voellmy_transients.rs` and `crates/simbiguity-avalanche/tests/common` (harness and flat-bed helpers)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `powder_cloud_mass_settles_as_exp_minus_k_t` | 0.496585 | ±0.5% | required | e^{−0.14·5} |
| `powder_cloud_variance_grows_by_two_d_t` | 160 m² | ±3% | required | 2·16·5; emulated 157.5 with the 1e-4 floor |
| `powder_cloud_centroid_drifts_by_drag_decayed_sum` | 20.1045 m | ±0.5% | required | Σ u0·dt·e^{−0.45 n dt}, 100 steps |
| `powder_cloud_speed_decays_as_exp_minus_0_45_t` | 1.05399 m/s | ±1e-9 relative | required | 10·e^{−2.25} |
| `powder_cloud_diffusion_number_is_clamped_at_0_22` | 0.22 | ±1e-12 | target | effective D·dt/dx² |
| `powder_scalar_and_simd_paths_agree_bit_for_bit` | 0 | exact | target | fingerprint difference |

## Scenarios to Demonstrate

- Avalanche demo, "powder cloud only" preset: a released puff drifts across the flat runout, slows on the dashed e^{−0.45t} curve, thins to half its mass in 5 s, and spreads by exactly 2Dt, with the moment readouts beside the closed forms.