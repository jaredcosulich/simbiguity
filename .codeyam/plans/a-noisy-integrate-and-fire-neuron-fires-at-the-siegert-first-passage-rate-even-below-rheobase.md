---
title: "A noisy integrate-and-fire neuron fires at the Siegert first-passage rate, even below rheobase"
mode: backend
createdAt: "2026-12-31T07:42:20Z"
source: manual
---

## Summary

The leaky integrate-and-fire neuron (`crates/simbiguity-neurons/src/lif.rs`) is checked only when its input is **noiseless**. `lif_rheobase` and `lif_rate_at_two_nanoamps` test the deterministic f–I curve `T = t_ref + τ·ln((V∞ − V_reset)/(V∞ − V_th))`, and `lif_subthreshold_follows_rc_charging_curve` tests subthreshold charging. The engine also has a seeded Gaussian current-noise input (`Lif::with_noise`, `LifInput::SetNoiseStdNa`), and the only test of it is `lif_snapshot_restore_with_noise_is_bit_identical`. Nothing checks whether a noisy neuron fires at the right **rate**. That rate has an exact published answer. For `τ·dV/dt = μ − V + σ·sqrt(τ)·η(t)` with white noise `η`, the mean first-passage rate is the Siegert formula, in Brunel's form:

`1/ν = t_ref + τ·sqrt(π)·∫_{(V_reset−μ)/σ}^{(V_th−μ)/σ} e^{u²}·(1 + erf u) du`

(Siegert, *Phys. Rev.* 81 (1951) 617, doi:10.1103/PhysRev.81.617; Brunel, *J. Comput. Neurosci.* 8 (2000) 183–208, doi:10.1023/A:1008925309027; Ricciardi, *Diffusion Processes and Related Topics in Biology*, 1977). This is the result that lets noise make a neuron fire **below** rheobase, the defining behaviour of cortical neurons in the fluctuation-driven regime. This plan checks the engine against it.

## Investigation

- `step_ms_unchecked` draws `noise = σ_I·N(0,1)/sqrt(dt)`, holds it constant through the step, and integrates **exactly** (exponential relaxation to `V∞ = V_rest + R·(I + noise)`), with exact threshold-crossing time inside the step. So the integrated charge per step has variance `σ_I²·dt`: white current noise of intensity `σ_I²` (nA²·ms).
- Mapping to Siegert's form: `σ_V = R·σ_I/sqrt(τ)` (mV). For `LifParams::textbook()` (`V_rest = V_reset = −70`, `V_th = −55`, `R = 10 MΩ`, `τ = 10 ms`, `t_ref = 0`), `σ_V = 5 mV` means `σ_I = 1.58114 nA·sqrt(ms)`.
- Siegert rates were evaluated here by quadrature (`e^{u²}(1+erf u) = erfcx(−u)`) at `σ_V = 5 mV`:
  - `t_ref = 0`: I = 1.0 nA → **17.342 Hz**; 1.3 → **34.620**; 1.5 (rheobase) → **47.480**; 2.0 → **80.921** (deterministic 72.135)
  - `t_ref = 2 ms`: I = 1.0 → **16.760**; 1.5 → **43.362**; 2.0 → **69.649** (deterministic 63.040)
- **The known discretisation bias.** Holding the noise constant over a step hides the Brownian path's excursions between steps. That under-counts threshold crossings by an amount that scales as `sqrt(dt/τ)` (Hansel, Mato, Meunier & Neltner, *Neural Comput.* 10 (1998) 467–483). The rate therefore converges to Siegert from below as `dt → 0`, and the tolerance has to be stated at a named `dt`.

## Key Decisions

- **Rates are `required` against Siegert at `dt = 0.005 ms` (`dt/τ = 5e-4`)**, within ±3% plus a 3-standard-error allowance for spike-count statistics. Each run is long enough for ≥ 20,000 spikes. Seeds are fixed, so the test is deterministic.
- **A convergence check makes the bias visible rather than hidden.** Across `dt = 0.04, 0.02, 0.01, 0.005 ms` the relative error must fall monotonically, with a fitted slope of `|error|` against `sqrt(dt)` that is positive. If a fix ever adds the Brownian-bridge crossing correction, tighten the tolerance. Never loosen it.
- **Sub-rheobase firing is the headline.** At `I = 1.0 nA` the deterministic neuron never fires. The noisy one must fire at 17.3 Hz.
- **The noise scaling itself is pinned.** The subthreshold membrane's stationary std must equal `σ_V/sqrt(2)` (Ornstein–Uhlenbeck: 3.5355 mV at `σ_V = 5`). An error in the `1/sqrt(dt)` scaling then fails a direct check, not only through the rate.
- No source changes are expected. The engine already integrates exactly. If a test fails, the cause is fixed in `lif.rs`, never in the expectation.

## Implementation

### 1. Siegert reference

**File**: `crates/simbiguity-neurons/tests/lif_siegert.rs` (new integration test, alongside `crates/simbiguity-neurons/tests/hh_bifurcation.rs`)

`siegert_rate_hz(params, mu_mv, sigma_v_mv)` uses adaptive Simpson on `erfcx(−u)`. Implement `erfcx` with the standard continued-fraction / Chebyshev split, or integrate `e^{u²}(1+erf u)` directly with `simbiguity_math` `exp` / `erf` if available. Add a unit check against the tabulated values above to 1e-4.

### 2. Tests

- `siegert_reference_rate_at_1_5_na`: the helper reproduces the whole table to ±1e-4 relative.
- `noisy_lif_rate_at_1_3_na_matches_siegert`, `noisy_lif_rate_at_2_0_na_matches_siegert`, `noisy_lif_rate_with_refractory_matches_siegert`: `σ_V = 5 mV`, `dt = 0.005 ms`.
- `noise_drives_firing_below_rheobase`: at I = 1.0 nA, zero spikes with no noise, Siegert's 17.3 Hz with noise.
- `noisy_lif_rate_converges_to_siegert_as_dt_shrinks`: the dt ladder above. Errors decrease monotonically, and the final error ≤ 3%.
- `subthreshold_voltage_std_matches_ornstein_uhlenbeck`: with the threshold raised out of reach, the stationary std of V is `σ_V/sqrt(2)` within ±2%.

### 3. Capability

**File**: `crates/simbiguity-neurons/capabilities/leaky-integrate-and-fire-membrane-and-f-i-curve.toml`. Add the Siegert / Brunel references and the new tests to `proves`, and an assumption line stating the `sqrt(dt)` crossing bias.

## Reused existing code

- `Lif`, `LifParams::textbook`, `Lif::with_noise`, `try_step_ms`, `LifState::spike_count`, `analytic_firing_rate_hz` from `crates/simbiguity-neurons/src/lif.rs`
- `simbiguity_core::rng::Rng::normal` (Box–Muller) via `Lif::with_noise`
- The integration-test layout of `crates/simbiguity-neurons/tests/hh_bifurcation.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `siegert_reference_rate_at_1_5_na` | 47.480 | ±1e-4 relative | required | Hz; quadrature reference, σ_V = 5 mV, t_ref = 0 (Siegert 1951 doi:10.1103/PhysRev.81.617; Brunel 2000 doi:10.1023/A:1008925309027). The other tabulated rates are asserted in the same test. |
| `noisy_lif_rate_at_1_3_na_matches_siegert` | 34.620 | ±3% | required | Hz; σ_I = 1.58114 nA·√ms, dt = 0.005 ms, ≥ 20k spikes, plus a 3-SE allowance |
| `noisy_lif_rate_at_2_0_na_matches_siegert` | 80.921 | ±3% | required | Hz; the deterministic rate would be 72.135 |
| `noisy_lif_rate_with_refractory_matches_siegert` | 69.649 | ±3% | required | Hz; I = 2.0 nA, t_ref = 2 ms |
| `noise_drives_firing_below_rheobase` | 17.342 | ±3% | required | Hz at I = 1.0 nA (< 1.5 nA rheobase); 0 spikes without noise |
| `noisy_lif_rate_converges_to_siegert_as_dt_shrinks` | ≤ 3 | — | target | % final error at dt = 0.005 ms; \|error\| decreases monotonically over dt = 0.04 → 0.005 ms (bias ∝ sqrt(dt), Hansel et al. 1998) |
| `subthreshold_voltage_std_matches_ornstein_uhlenbeck` | 3.5355 | ±2% | required | mV; stationary OU std σ_V/√2 |

The existing `lif_rate_at_two_nanoamps` and `lif_rheobase` keep their tolerances unchanged.

## Scenarios to Demonstrate

- The neurons demo's LIF panel with the noise slider raised at a current below rheobase. The cell fires irregularly, and a readout shows the measured rate beside Siegert's prediction.
- The f–I curve plotted twice, noiseless (sharp onset at 1.5 nA) and noisy (smooth onset), with the Siegert curve overlaid.