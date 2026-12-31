---
title: "A planet tilted 65 degrees to a distant companion star swings to eccentricity 0.838 and back, as Kozai and Lidov predict"
mode: backend
createdAt: "2026-12-31T20:59:13Z"
source: manual
---

## Summary

The orbits engine (`crates/simbiguity-orbits`) is checked against Kepler, vis-viva, Mercury's perihelion precession (`tests/perihelion_precession.rs`) and Trojan libration (`tests/trojan_libration.rs`). It has never been checked against the best-known secular effect of a distant third body: the **von Zeipel–Lidov–Kozai oscillation**. A planet on a circular orbit tilted more than 39.2° to the orbit of a distant companion star trades inclination for eccentricity. It swings to a large eccentricity and back on a timescale of thousands of orbits, conserving `√(1−e²)·cos i`. In the quadrupole, test-particle limit with a circular outer orbit, the peak eccentricity from `e₀ ≈ 0` is exact (Kozai 1962, *AJ* 67, 591; Lidov 1962, *Planet. Space Sci.* 9, 719; Naoz 2016, *ARA&A* 54, 441, §2):

```text
e_max = √(1 − (5/3)·cos² i₀),  for i₀ > i_crit = arccos √(3/5) = 39.2315°
```

At `i₀ = 65°`, `e_max = 0.83805`. At `i₀ = 50°`, `e_max = 0.55801`. At `i₀ = 35°` the orbit stays nearly circular. This plan runs that system in the existing N-body integrator and pins those numbers.

## Key Decisions

- **Setup.** Body 0 is a 1 M☉ star (`GM_SUN`). Body 1 is a 1 M☉ companion on a circular orbit of `a_out = 20 AU` in the xy-plane. The planet is a test particle (`System::add_test_particle`) at `a = 1 AU`, `e₀ = 0.01`, `ω₀ = 0`, tilted by `i₀` to the xy-plane. `particle_osculating_elements` gives `e` and `i` relative to body 0 in that plane. With `a/a_out = 0.05` and `e_out = 0`, the octupole term vanishes and higher orders are below 1%. The quadrupole formula is therefore the right reference, and the tolerance does not have to cover a different physical regime.
- **Timescale.** `t_K ≈ (16/30π)·(M_tot/m₃)·P_out²/P_in = 1 358 yr` (Naoz 2016 eq. 27 form, `P_out = 63.25 yr`). Starting from `e₀ = 0.01`, the first peak arrives after a few `t_K`. The test integrates 8 000 yr with `Integrator::Yoshida4` at 200 steps per inner orbit (1.6 M steps), which runs in seconds in release. `WisdomHolman` is checked too, because it is the integrator made for exactly this hierarchy.
- **What counts as the peak.** The maximum osculating `e` over the run, sampled every inner orbit. The inclination at that moment must sit at `i_crit` (the conserved `√(1−e²)·cos i` forces it there), and the conserved quantity must hold to 1% across the whole run. If the 65° peak misses ±0.02, the integrator or the frame is wrong. The tolerance stays.
- **Relativity off.** GR precession would damp the oscillation for a tighter orbit. At 1 AU around 1 M☉ it is about 1 000× slower than the Kozai precession here. The plan documents this, and the test uses the Newtonian integrator as it is.

## Implementation

### 1. Acceptance tests

**New file**: `crates/simbiguity-orbits/tests/kozai_lidov.rs`

A helper `kozai_run(i0_deg, integrator) -> KozaiTrace { e_max, i_at_e_max_deg, kozai_constant_drift }` builds the system above and steps it. The tests are listed in Acceptance Values. The 50° case also checks that the oscillation is periodic: a second peak within 2% of the first.

### 2. A preset and a readout

**Files**: `crates/simbiguity-orbits/src/presets.rs`, `crates/simbiguity-orbits-wasm/src/presets.rs`, `crates/simbiguity-orbits-wasm/src/readouts.rs`, `site/demos/orbits/`

Add a "Planet in a binary (Kozai)" preset with an inclination slider. The readout shows live `e`, `i`, the conserved `√(1−e²)·cos i`, and the predicted `e_max` from the formula, so the swing can be watched approaching it.

## Reused existing code

- `System::{new, add_body, add_test_particle, try_step, particle_osculating_elements}` (`crates/simbiguity-orbits/src/system.rs`)
- `elements_to_state`, `Elements` (`crates/simbiguity-orbits/src/kepler.rs`)
- `Integrator::{Yoshida4, WisdomHolman}` (`crates/simbiguity-orbits/src/integrate.rs`)
- `GM_SUN`, `AU`, `JULIAN_YEAR` (`crates/simbiguity-orbits/src/constants.rs`)
- `crates/simbiguity-orbits/tests/trojan_libration.rs` as the pattern for a long secular acceptance run

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `kozai_peak_eccentricity_at_65_degrees` | 0.83805 | ±0.02 | required | `√(1 − 5/3·cos²65°)` |
| `kozai_peak_eccentricity_at_50_degrees` | 0.55801 | ±0.02 | target | `√(1 − 5/3·cos²50°)` |
| `no_kozai_cycle_below_critical_inclination` | ≤ 0.05 | — | required | max `e` at `i₀ = 35°` over 8 000 yr |
| `kozai_inclination_at_peak_is_critical` | 39.23 | ±1.5 | target | degrees; `arccos √(3/5)` |
| `kozai_constant_conserved` | 0 | ±0.01 | target | relative drift of `√(1−e²)·cos i` |
| `kozai_peak_matches_with_wisdom_holman` | 0.83805 | ±0.02 | target | same 65° run, `Integrator::WisdomHolman` |

## Scenarios to Demonstrate

- The Kozai preset at 65°: the planet's orbit stretches into a thin ellipse (e ≈ 0.84) as it tips toward 39°, then returns to circular and tilted
- The same preset at 35°: the orbit stays circular and only precesses
- The inclination slider swept across 39.2°, where the readout's predicted peak eccentricity rises from zero