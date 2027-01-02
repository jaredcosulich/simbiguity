---
title: "A kicked leg falls back into step along the exact Adler curve tan(φ/2)=tan(φ0/2)e^(−Kt) (0.1475995 rad at 0.2 s) while the gait clock advances at exactly ω"
mode: backend
createdAt: "2027-01-02T09:13:46Z"
source: manual
---

## Summary

The walking animals' gait clock, `CentralPatternGenerator` in `crates/simbiguity-locomotion/src/cpg.rs`, is a ring of phase oscillators:

`θ̇_i = ω + (K/N)·Σ_{j≠i} sin(θ_j − θ_i − 2π(ψ_j − ψ_i))`

It is integrated with RK4 in substeps of at most 5 ms. The only test that exercises it (`presets_allometry_and_error_guards` in `crates/simbiguity-locomotion/tests/acceptance.rs`) checks that the phase stays finite after a 0.05 rad kick. Nothing checks **how fast a stumbling leg falls back into step**, although the model has an exact answer.

Write `δ_i = θ_i − 2πψ_i` for each leg's error from its target gait phase. Every pair term is then antisymmetric, so:

1. **Exact re-locking curve.** For a biped (N = 2), the phase error `φ = δ_1 − δ_0` obeys `φ̇ = −K·sin φ`. For a quadruped (N = 4) where one leg is kicked by φ0, the other three stay equal by symmetry and the kicked leg's error obeys the same `φ̇ = −K·sin φ`. Both integrate in closed form to **`tan(φ/2) = tan(φ0/2)·e^{−Kt}`** (the Adler equation; Strogatz, *Nonlinear Dynamics and Chaos*, §4.5). With K = 10 rad/s and φ0 = 1.0 rad, **φ(0.2 s) = 0.1475995 rad**, in both arrangements.
2. **The gait clock never drifts.** `Σ_i θ̇_i = N·ω` exactly, because the coupling terms cancel in pairs. So the mean phase advances by exactly `ω·t`: **1.884956 rad in 0.2 s at 1.5 Hz**, whatever the kick.
3. **Fourth-order convergence.** The step is classical RK4, so the φ(0.2 s) error must fall 16× per halving of h. A python emulation of `step` (same rhs, same 5 ms substep cap) gives errors 5.63e-9, 3.47e-10 and 2.15e-11 at h = 4, 2 and 1 ms, an observed order of 4.02 / 4.01.

## Key Decisions

- **Call `step(h, 1.5)` with h ≤ 5 ms so that one call is one RK4 substep.** `step` splits a call into `floor(dt/0.005)` substeps. Calling with dt = 4 ms, 2 ms, 1 ms and 0.5 ms therefore gives clean halvings of the actual step. Avoid dt = 10 ms: `0.01/0.005` can floor to 1 in floating point.
- **Unwrap the phases in the test.** `phase_rad` is wrapped to `[0, 2π)` after every substep. The test unwraps consecutive readings (add 2π whenever a phase drops by more than π) before it forms `φ` and the mean. Wrapping costs about 1e-15 per substep, well under every tolerance.
- **Use gait-independent geometry.** The biped test uses `Gait::Walk`. The quadruped test uses `Gait::Trot`, kicking leg 0 with `perturb_phase(0, 1.0)`. The closed form does not depend on the target offsets, and running two gaits proves it.
- **The large kick is deliberate.** At φ0 = 1 rad, `sin φ` is far from linear, so a linearised `e^{−Kt}` decay would give φ(0.2) = 0.1353, 8% off. The test distinguishes the exact Adler curve from the small-signal one.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-locomotion/tests/cpg_phase_locking.rs` (new)

Helpers: `unwrapped_phases(cpg, steps, dt, freq)` records `phase_rad(i)` after every call and unwraps. `adler_phase(phi0, k, t) = 2·atan(tan(phi0/2)·exp(−k t))`.

- `biped_phase_error_relocks_along_adler_curve`: `CentralPatternGenerator::new(LimbArrangement::Biped, Gait::Walk, 10.0)`, `perturb_phase(1, 1.0)`, 50 × `step(0.004, 1.5)`. Compare `δ_1 − δ_0` against 0.1475995.
- `quadruped_kicked_leg_relocks_along_adler_curve`: Quadruped / Trot / K = 10, `perturb_phase(0, 1.0)`, the same stepping. Compare `δ_0 − δ_1` against 0.1475995, and assert that legs 1, 2 and 3 stay mutually equal to 1e-12.
- `cpg_mean_phase_advances_at_exactly_omega`: after the quadruped run, the unwrapped mean of `δ_i` minus its initial value equals `2π·1.5·0.2`.
- `cpg_relock_error_converges_at_fourth_order`: biped runs at h = 4, 2, 1 and 0.5 ms. The median log2 ratio of |φ − adler| is 4. Reuse the `observed_order_from_halvings` pattern from `crates/simbiguity-physics/src/world_tests.rs`, written locally (the crates stay independent).
- `small_kick_relocks_at_rate_k`: φ0 = 0.01 rad. Then ln(φ(0.2)/φ0)/0.2 = −K to within 1e-4 relative (the linear limit of the same law).

### 2. Readout (optional)

**File**: `crates/simbiguity-locomotion/src/cpg.rs`

Add `CentralPatternGenerator::phase_error(leg) -> f64`, the wrapped `δ_leg − mean δ` in (−π, π], so the demo can plot the re-locking curve. Unit-test it against the same closed form.

## Reused existing code

- `CentralPatternGenerator::new`, `perturb_phase`, `step`, `phase_rad`, `set_gait` in `crates/simbiguity-locomotion/src/cpg.rs`
- `Gait::target_phase_offsets`, `LimbArrangement::leg_count` in `crates/simbiguity-locomotion/src/cpg.rs` and `crates/simbiguity-locomotion/src/allometry.rs`
- `crates/simbiguity-locomotion/tests/slip_vertical_hop.rs` (closed-form acceptance-test layout precedent)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `biped_phase_error_relocks_along_adler_curve` | 0.1475995 rad | ±1e-7 rad | required | 2·atan(tan(0.5)·e^{−2}), K = 10, t = 0.2 s |
| `quadruped_kicked_leg_relocks_along_adler_curve` | 0.1475995 rad | ±1e-7 rad | required | same law for N = 4 with a single kicked leg |
| `cpg_mean_phase_advances_at_exactly_omega` | 1.884956 rad | ±1e-12 rad | required | 2π·1.5 Hz·0.2 s; coupling cancels in pairs |
| `cpg_relock_error_converges_at_fourth_order` | 4.0 | ±0.2 | required | RK4, h = 4/2/1/0.5 ms |
| `small_kick_relocks_at_rate_k` | 10.0 s⁻¹ | ±1e-4 relative | target | linear limit φ ∝ e^{−Kt} |

## Scenarios to Demonstrate

- Walking-animals demo: a "stumble" button kicks the dog's front-left leg by 1 rad, and the live phase-error trace follows the dashed `2·atan(tan(φ0/2)e^{−Kt})` curve back into trot while the stride clock keeps ticking at exactly ω.