---
title: "Stalled lava grows its crust as the square root of time, as Hon et al. measured on Hawaiian pahoehoe"
mode: backend
createdAt: "2026-12-30T11:07:33Z"
source: manual
---

## Summary

Lava that has stopped moving should grow its solid crust like the square root of time, the way Hon et al. (1994) measured on Hawaiian pahoehoe (crust thickness `C ≈ 0.0779 √t`, `C` in metres, `t` in hours, so about 8 cm after one hour and 38 cm after a day). Today the lava engine grows crust from surface radiation alone, so a stalled sheet freezes far too fast in its first hour and then keeps thickening at a constant rate set by the 4% crack floor. No test checks crust growth against any reference. This plan adds that check and makes crust growth limited by heat conduction through the crust, the classic Stefan result.

## Investigation

- `crates/simbiguity-lava/src/cooling.rs` `cool_and_grow_crust` computes `d_crust = (q_rad + q_conv) · dt / (ρ (L + c_p (T − T_solidus)))`. Neither flux is limited by conduction through the crust. `radiative_heat_flux` mixes the open-crack fraction `open_crust_fraction` (`exp(−δ/0.14 m)` down to a 4% floor) with a skin temperature from `crust_surface_temp` (`1 + δ/0.08 m` insulation).
- Rough numbers for `LavaParams::basalt()` (ρ = 2600, L = 350 kJ/kg, 1440 K core): at δ ≈ 0.08 m the open fraction is about 0.58, so `q_rad` ≈ 1.3e5 W/m² and the crust grows about 0.5 m/h. Hon's fit gives 0.078 m after the whole first hour. Later, when the 4% crack floor dominates, `q_rad` stays near 9 kW/m² whatever the crust thickness. Growth then becomes roughly linear in time instead of `√t`.
- The only crust test, `cooling_fluxes_and_crust_growth_behave_physically` in `crates/simbiguity-lava/src/tests.rs`, checks signs and orderings only (stagnant crust grows faster than a fast channel's). It never checks a thickness against time.
- Callers: `crates/simbiguity-lava/src/solver.rs` (the live step and the stalled-cell path) both go through `cool_and_grow_crust`, so one fix covers both.

## Key Decisions

- **The reference is the Stefan-type conduction law, cross-checked against Hon et al. 1994.** With conduction through the crust, `dδ/dt = k (T_core − T_surface) / (δ · ρ L_eff)`, which gives `δ = √(2 k ΔT t / (ρ L_eff))`. For basalt (k = 1.5 W/m·K, ΔT ≈ 1100 K) that is about 0.11 m at one hour before sensible heat is counted, in the right range of Hon's 0.078 m. The exponent is physics, so it is `required`. The prefactor compares against a field fit, so it is a `target`.
- **Radiation still sets the surface temperature.** The fix limits crust growth by the smaller of the surface heat loss and the conductive flux through the crust. It does not delete the Crisp & Baloga radiative model, which still drives core cooling and the glow.
- **Fast channels still tear their crust.** The `shear_factor` and the bulk-solidification floor stay. The existing ordering test stays green unchanged.
- **Golden hashes are a deliberate change.** `determinism_golden_matches` in `crates/simbiguity-lava-wasm/src/determinism.rs` pins the old crust history. The build re-records it in the same commit and names the physics change in the commit message. No tolerance anywhere is loosened.

## Implementation

### 1. Reproduction test first

**File**: `crates/simbiguity-lava/src/tests.rs`

Add the test below. Confirm it is red for the reason stated. The 5 m stagnant sheet is a first guess. Confirm empirically that the bulk-solidification floor does not take over inside 16 hours. If it does, use a thicker sheet so that the test measures surface crust only.

### 2. Conduction-limited crust growth

**File**: `crates/simbiguity-lava/src/cooling.rs`

In `cool_and_grow_crust`, compute the conductive flux through the existing crust, `k (T − T_skin) / max(δ, δ_min)`, using `params.thermal_conductivity`. Grow the crust from `min(q_rad + q_conv, q_conductive)`. Give `δ_min` a documented value (about 1 cm) so a bare surface does not divide by zero. Keep `shear_factor` and `bulk_floor` as they are.

### 3. Re-record the lava golden and check the demo

**File**: `crates/simbiguity-lava-wasm/src/determinism.rs`

Re-record `determinism_golden_matches` for the intended change. Check that `lava_volume_conserved`, `higher_effusion_runs_farther` and `basalt_runs_farther_than_andesite` stay green. If a run-out test turns red, report it and do not adjust the test. Crust drives the yield stress, so run-out distance is the observable that may shift.

## Reused existing code

- `cool_and_grow_crust`, `crust_surface_temp`, `radiative_heat_flux`, `convective_heat_flux` in `crates/simbiguity-lava/src/cooling.rs`
- `LavaParams::basalt` (fields `thermal_conductivity`, `latent_heat`, `density`, `specific_heat`, `solidus_temp`)

## Reproduction Test

A stalled basalt sheet's crust grows far faster than `√t` and is several times thicker after one hour than Hon et al. measured.

**Target**: `crates/simbiguity-lava/src/tests.rs` — run with `codeyam-editor editor refresh-tests --test stalled_basalt_crust_grows_as_root_time`.

```rust
/// A stalled basalt sheet should freeze from the top like a Stefan problem:
/// crust thickness grows as √t (16 h is 4× the 1 h crust) and matches Hon
/// et al. 1994's Hawaiian fit C = 0.0779 √t_hours m within 30% at 1 h.
#[test]
fn stalled_basalt_crust_grows_as_root_time() {
    let p = LavaParams::basalt();
    let dt = 10.0;
    let thickness = 5.0;
    let (mut t, mut c) = (p.eruption_temp, 0.0);
    let mut at_1h = 0.0;
    for step in 1..=(16 * 360) {
        let next = cool_and_grow_crust(t, thickness, c, 0.0, dt, &p);
        t = next.0;
        c = next.1;
        if step == 360 {
            at_1h = c;
        }
    }
    let ratio = c / at_1h;
    assert!((ratio - 4.0).abs() <= 1.0, "16 h / 1 h crust ratio {ratio:.2}, expected 4 ± 1");
    let hon = 0.0779;
    assert!((at_1h - hon).abs() / hon <= 0.3, "1 h crust {at_1h:.3} m vs Hon 0.078 m");
}
```

Status: PROPOSED — confirm red at execution. Expected failure: the 1 h crust is several tenths of a metre, so the Hon assertion fails. The ratio is likely about 2–3, not 4.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `stalled_basalt_crust_grows_as_root_time` | 4.0 | ±1.0 | required | crust(16 h) / crust(1 h); √16 = 4 |
| `stalled_basalt_crust_grows_as_root_time` | 0.078 m | ±30% | target | crust at 1 h, Hon et al. 1994 |
| `cooling_fluxes_and_crust_growth_behave_physically` | 0 | 0 | required | failures; ordering checks unchanged |

## Scenarios to Demonstrate

- A stalled sheet's crust thickness over 1, 4 and 16 hours beside `0.0779 √t`
- A fast channel still carrying a thinner crust than a stagnant margin