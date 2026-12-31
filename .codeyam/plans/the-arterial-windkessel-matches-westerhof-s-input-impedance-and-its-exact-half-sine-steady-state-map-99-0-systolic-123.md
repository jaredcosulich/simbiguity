---
title: "The arterial Windkessel matches Westerhof's input impedance and its exact half-sine steady state: MAP 99.0, systolic 123.26, diastolic 78.71 mmHg"
mode: backend
createdAt: "2026-12-31T17:27:03Z"
source: manual
---

## Summary

The arterial Windkessel (`crates/simbiguity-hemodynamics/src/windkessel.rs`) is a linear ODE, `C·dP_c/dt = Q_in − (P_c − P_v)/R` with `P_a = P_c + Z_c·Q_in`, so its periodic steady state and frequency response have exact closed forms. Today only one closed form is checked: the diastolic decay `τ = R·C` in `tests::windkessel_diastolic_decay`. `tests::windkessel_stiff_artery_doubles_pulse_pressure` accepts a pulse-pressure ratio anywhere in `(1.8, 2.6)` and a MAP shift under 4 mmHg. That is a band, not an answer. This plan pins three exact answers.

1. **Westerhof input impedance.** Under sinusoidal inflow, `|P_a/Q| = |Z_c + R/(1 + iωRC)|`, from Westerhof, Lankhaar & Westerhof, "The arterial Windkessel", *Med. Biol. Eng. Comput.* 47:131–141 (2009), eq. for the three-element model. Equivalently Westerhof et al., *J. Biomech.* 4 (1971).
2. **Mean arterial pressure.** Integrating the ODE over one beat gives `MAP = P_v + (R + Z_c)·SV/T` exactly, whatever the wave shape.
3. **Half-sine periodic steady state.** For the repo's own half-sine ejection, the linear ODE solves in closed form (forced sinusoid plus exponential, with periodic matching at the end of systole). That gives exact systolic and diastolic pressures.

## Investigation

- `WindkesselParams::three_element_compliant()` = `R 1.05, C 1.5, Z_c 0.05, P_v 0`. `three_element_stiff()` = `R 1.05, C 0.70, Z_c 0.08`. `CardiacWave::resting_adult()` = 72 bpm, SV 75 mL, systolic fraction 0.35. All are in `crates/simbiguity-hemodynamics/src/windkessel.rs`.
- `Windkessel::steady_pulse_summary(params, wave, warmup_cycles, dt_s)` already runs warm-up beats and records one cycle's systolic, diastolic and mean pressures (sampled at RK4 step ends).
- The inflow source is either `Some(CardiacWave)` or a constant `manual_inflow`; see `inflow_at` and `WindkesselInput::{SetInflowMlPerS, SetCardiacWave}`. **No sinusoidal source exists**, so the impedance check cannot be driven without zero-order-hold error. Driving it by calling `SetInflowMlPerS` every step would put piecewise-constant inflow into RK4's midpoint stages, an O(dt) error.
- Closed-form values, computed for this plan from the exact periodic solution:
  - compliant: systolic **123.2649**, diastolic **78.7137**, MAP **99.0000** mmHg (`(1.05 + 0.05)·90 mL/s`).
  - stiff: systolic **150.2214**, diastolic **62.2306**, MAP **101.7000**. The pulse-pressure ratio is exactly 87.9908 / 44.5512 = **1.9751**.
  - `|Z|` for the compliant preset: 0.2 Hz → **0.49806** (phase −58.054°), 1.2 Hz → **0.104892** (phase −56.827°), 2.4 Hz → **0.068094** (phase −40.398°) mmHg·s/mL.
- The capability card `crates/simbiguity-hemodynamics/capabilities/arterial-windkessel-pulse-pressure.toml` cites only Wikipedia.

## Key Decisions

- **Add a sinusoidal inflow source.** It is `CardiacWave`'s sibling, not a test hack: `InflowSource::{Constant, Cardiac(CardiacWave), Sinusoid { mean, amplitude, frequency_hz }}` behind a new `WindkesselInput::SetSinusoidalInflow { .. }`. RK4 then sees the exact `Q(t)` at its stage times. Existing variants keep their behaviour, so snapshot replay tests stay green.
- **Measure gain and phase by projection.** After ≥ 10 τ of warm-up, project `P_a − mean` onto `sin ωt` and `cos ωt` over an integer number of periods. This avoids peak-picking error.
- **The half-sine values are `required`.** They are an exact solution of the very ODE the engine integrates, so the only error is RK4's truncation plus step-end sampling of the peak. The tolerance is 0.05 mmHg at `dt = 0.0005 s`. The peak-sampling error is bounded by `dt²·|P''|/8`, which is well under that.
- **Keep the existing band test** as is. Never loosen it. The new exact pulse-pressure-ratio test sits beside it.

## Implementation

### 1. Sinusoidal inflow

**File**: `crates/simbiguity-hemodynamics/src/windkessel.rs`. Replace the `wave: Option<CardiacWave>` / `manual_inflow` pair with a private `InflowSource` enum. Add `WindkesselInput::SetSinusoidalInflow { mean_ml_per_s, amplitude_ml_per_s, frequency_hz }`, validated with the existing `check_positive_param`. Add `pub fn input_impedance(params, frequency_hz) -> (f64 /*|Z|*/, f64 /*phase rad*/)` as the closed-form reference. If `windkessel.rs` passes ~300 lines, move it into a new `crates/simbiguity-hemodynamics/src/impedance.rs`.

### 2. Closed-form steady state

**File**: `crates/simbiguity-hemodynamics/src/impedance.rs` (or a sibling `steady_state.rs`). `pub fn half_sine_steady_state(params, wave) -> PulseSummary` evaluates the analytic periodic solution on a dense grid. It is used as the reference in tests and exported for the demo's "theory" readout.

### 3. Tests (`crates/simbiguity-hemodynamics/src/tests.rs`, or a new `windkessel_exact_tests.rs` if tests.rs is past its size seam)

- `windkessel_impedance_matches_westerhof_at_heart_rate`: compliant, 1.2 Hz.
- `windkessel_impedance_phase_matches_westerhof_at_heart_rate`.
- `windkessel_impedance_matches_westerhof_at_low_frequency`: 0.2 Hz.
- `windkessel_impedance_matches_westerhof_at_second_harmonic`: 2.4 Hz.
- `windkessel_mean_pressure_is_r_plus_zc_times_mean_flow`: compliant and stiff.
- `windkessel_half_sine_systolic_matches_closed_form` and `windkessel_half_sine_diastolic_matches_closed_form`: compliant.
- `windkessel_stiff_pulse_pressure_ratio_matches_closed_form`.

### 4. Capability

Add the Westerhof 2009 reference (https://doi.org/10.1007/s11517-008-0359-2) and the new tests to `proves`.

## Reused existing code

- `Windkessel::try_new`, `steady_pulse_summary`, `rk4_step`, `max_stable_dt` (`crates/simbiguity-hemodynamics/src/windkessel.rs`)
- `CardiacWave::flow_ml_per_s`, `period_s`
- `check_positive_param` / `HemodynamicsError` (`crates/simbiguity-hemodynamics/src/error.rs`)
- `simbiguity_math::float` for sin/cos/exp, as the existing tests use

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `windkessel_impedance_matches_westerhof_at_heart_rate` | 0.104892 | ±0.5% | required | mmHg·s/mL; `|Z_c + R/(1+iωRC)|`, compliant preset, 1.2 Hz (Westerhof et al. 2009) |
| `windkessel_impedance_phase_matches_westerhof_at_heart_rate` | -56.827 | ±0.3 | required | degrees, compliant, 1.2 Hz |
| `windkessel_impedance_matches_westerhof_at_low_frequency` | 0.49806 | ±0.5% | required | mmHg·s/mL, 0.2 Hz |
| `windkessel_impedance_matches_westerhof_at_second_harmonic` | 0.068094 | ±0.5% | required | mmHg·s/mL, 2.4 Hz |
| `windkessel_mean_pressure_is_r_plus_zc_times_mean_flow` | 99.000 | ±0.05 | required | mmHg; `(R+Z_c)·SV/T`, compliant, resting adult wave (the stiff 101.700 is asserted in the same test) |
| `windkessel_half_sine_systolic_matches_closed_form` | 123.2649 | ±0.05 | required | mmHg, compliant, exact periodic solution |
| `windkessel_half_sine_diastolic_matches_closed_form` | 78.7137 | ±0.05 | required | mmHg, compliant |
| `windkessel_stiff_pulse_pressure_ratio_matches_closed_form` | 1.9751 | ±0.002 | required | 87.9908 / 44.5512 |

`windkessel_diastolic_decay` (±0.5%) and `windkessel_stiff_artery_doubles_pulse_pressure` keep their bounds unchanged.

## Scenarios to Demonstrate

- The hemodynamics demo's Windkessel panel with a "sine drive" toggle. A frequency slider shows the measured pressure/flow amplitude ratio tracking the Westerhof curve, which falls from `R + Z_c` at DC toward `Z_c` at high frequency.
- The resting-adult preset with a "theory" overlay. The closed-form systolic, diastolic and MAP values sit beside the simulated ones, for both the compliant and the stiff artery.