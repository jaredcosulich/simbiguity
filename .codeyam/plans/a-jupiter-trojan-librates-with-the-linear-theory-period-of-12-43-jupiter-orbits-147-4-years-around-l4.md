---
title: "A Jupiter Trojan librates with the linear-theory period of 12.43 Jupiter orbits (147.4 years) around L4"
mode: backend
createdAt: "2026-12-31T17:27:03Z"
source: manual
---

## Summary

The orbits engine checks that a Trojan near Jupiter's L4 *stays bound*: `jupiter_l4_trojan_stays_bound` in `crates/simbiguity-orbits/tests/acceptance.rs` allows ≤ 20° of drift over 1 000 orbits. It never checks *how* the Trojan moves. Linear stability theory of the circular restricted three-body problem predicts the motion exactly. Small displacements about L4 oscillate at two frequencies, the roots of `ω⁴ − ω² + (27/4)·μ(1−μ) = 0` (in units of the orbital mean motion `n`). The slow root is the tadpole libration (Murray & Dermott, *Solar System Dynamics*, 1999, §3.8, eqs. 3.142–3.146; Szebehely, *Theory of Orbits*, 1967, §5.3). For Sun–Jupiter with this repo's constants (`μ = GM_J/(GM_☉+GM_J) = 9.538812e-4`), that gives:

- long-period libration: `ω_l / n = 0.0804641`, i.e. **12.4279 Jupiter orbits = 147.42 years**. Real Trojans librate with periods of roughly 150 years.
- short-period (epicyclic) motion: `ω_s / n = 0.9967575`, i.e. **1.003253 Jupiter orbits**.

This plan measures both in the integrated N-body system and adds the libration-amplitude relation as a check.

## Investigation

- `common::make_sun_jupiter_barycentric()` in `crates/simbiguity-orbits/tests/acceptance_helpers.rs` builds a circular Sun–Jupiter pair (`a_J = JPL_J2000_PLANETS[4].a_au · AU` = 5.20288700 AU, Yoshida4) and returns `(System, a_j, omega, t_jup)`. `t_jup` = 11.86226 yr. The orbit is circular by construction, so the circular restricted problem's linear theory applies exactly in the limit of small amplitude.
- `measure_trojan_l4_max_dev_deg` places a test particle 0.01 AU radially outside L4 with a corrected speed and tracks `φ − (φ_J + 60°)`. The libration angle time series this plan needs is the same quantity, sampled every step instead of max-reduced.
- `crates/simbiguity-orbits/src/three_body.rs` has `routh_stable`, `lagrange_points`, `l1_distance_from_secondary` and `jacobi_constant`. There is no L4 frequency function yet.
- Amplitude: a 0.01 AU offset is `δr/a ≈ 1.92e-3`. For the slow mode, Kepler's third law gives `dΔφ/dt = −(3/2)·n·δa/a`. With `ω_l ≈ n·sqrt(27μ/4)` this yields `δa/a = sqrt(3μ)·Δφ`, so `Δφ ≈ 2.06°`. A check integration of the planar circular restricted problem for this plan (RK4, 400 steps/orbit, 130 orbits, the same start) measured a libration period of **12.4309** orbits (0.024% above linear theory) and an amplitude of **2.04°**. The nonlinear correction is negligible at this size. A smaller 0.002 AU start is kept as a fallback if the engine's period shows amplitude dependence above 0.2%.
- Cost: 48 steps/orbit × 125 orbits (10 libration periods) is 6 000 Yoshida4 steps for 2 bodies + 1 particle, milliseconds even in debug. The existing test already integrates 48 000 steps.

## Key Decisions

- **Analytic frequencies are `required`.** They are the exact linearised solution of the problem being integrated. The tolerances come from the measurement (zero-crossing timing over 10 libration cycles, ±0.3%), not from model error.
- **Separate the two frequencies by filtering, not FFT.** The libration period comes from upward zero crossings of the libration angle after a 1-orbit moving average, which removes the short-period wiggle. The short period comes from the zero crossings of the residual `r − r̄` over 100 orbits.
- **Add a library function**, `l4_libration_frequencies(mu) -> Result<(f64, f64), OrbitsError>` in `crates/simbiguity-orbits/src/three_body.rs`. It returns `(ω_long/n, ω_short/n)`, refuses `mu ≥ ROUTH_CRITICAL_MU` (complex roots, unstable), and is reused by the demo readout.
- **Keep `jupiter_l4_trojan_stays_bound` unchanged.**

## Implementation

### 1. Theory

**File**: `crates/simbiguity-orbits/src/three_body.rs`. Add `l4_libration_frequencies` with unit tests:

- `l4_frequencies_satisfy_their_quartic`: the residual is under 1e-15.
- `l4_frequencies_merge_at_routh_critical_mu`: both roots equal `1/√2` at `ROUTH_CRITICAL_MU`.
- `l4_frequencies_refuse_unstable_mass_ratio`.

### 2. Measurement helper

**File**: `crates/simbiguity-orbits/tests/acceptance_helpers.rs`. Add `trojan_libration_series(offset_au, orbits, steps_per_orbit) -> Vec<(f64 /*t*/, f64 /*libration angle rad*/, f64 /*r*/)>`, sharing the setup with `measure_trojan_l4_max_dev_deg`. Extract the common particle placement rather than copying it.

### 3. Acceptance tests (`crates/simbiguity-orbits/tests/acceptance.rs`)

- `jupiter_trojan_librates_with_the_linear_theory_period`
- `jupiter_trojan_libration_period_in_years`: the same run, reported in years against 147.42.
- `jupiter_trojan_epicycle_period_matches_short_root`
- `jupiter_trojan_amplitude_follows_tadpole_relation`: the measured `Δφ` against `δr/(a·sqrt(3μ))`.

### 4. Capability

Add Murray & Dermott §3.8 to the orbits capability TOML (`crates/simbiguity-orbits/capabilities/`), with the new tests in `proves`.

## Reused existing code

- `make_sun_jupiter_barycentric`, `measure_trojan_l4_max_dev_deg`, `unwrap_angle_delta` (`crates/simbiguity-orbits/tests/acceptance_helpers.rs`)
- `System::{add_test_particle, step, bodies, particles}`, `Integrator::Yoshida4` (`crates/simbiguity-orbits/src/system.rs`, `integrate.rs`)
- `ROUTH_CRITICAL_MU`, `routh_stable` (`crates/simbiguity-orbits/src/three_body.rs`)
- `GM_SUN`, `GM_JUPITER`, `JPL_J2000_PLANETS`, `JULIAN_YEAR` (`crates/simbiguity-orbits/src/constants.rs`)
- `least_squares_slope`-style zero-crossing interpolation, following `fit_unwrapped_varpi_rate` in `crates/simbiguity-orbits/tests/perihelion_precession.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `jupiter_trojan_librates_with_the_linear_theory_period` | 12.4279 | ±0.3% | required | Jupiter orbits; slow root of `ω⁴ − ω² + 27μ(1−μ)/4 = 0`, μ = 9.538812e-4 (Murray & Dermott §3.8); 0.01 AU start, 10 cycles |
| `jupiter_trojan_libration_period_in_years` | 147.42 | ±0.5 | required | years (12.4279 × 11.86226 yr) |
| `jupiter_trojan_epicycle_period_matches_short_root` | 1.003253 | ±0.1% | required | Jupiter orbits; fast root ω_s/n = 0.9967575 |
| `jupiter_trojan_amplitude_follows_tadpole_relation` | 2.06 | ±3% | target | degrees; `δa/a = sqrt(3μ)·Δφ` (Kepler III + slow root, leading order in μ), so a target, not required |
| `l4_frequencies_satisfy_their_quartic` | 0 | ≤ 1e-15 | required | residual |

`jupiter_l4_trojan_stays_bound` (≤ 20°) and `l1_parked_particle_escapes` keep their bounds unchanged.

## Scenarios to Demonstrate

- The orbits demo's Lagrange-point preset in the rotating frame. A Trojan traces its tadpole around L4, and a readout shows the measured libration period (in orbits and years) beside the theory value of 12.43 orbits / 147 years.
- The same preset with a time-lapse plot of the libration angle, showing about 8 slow swings per 100 Jupiter orbits with the small epicyclic ripple on top.