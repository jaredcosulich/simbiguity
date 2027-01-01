---
title: "Wave set-up on a planar beach climbs at Bowen's slope K = 0.1858 times the beach slope, not the 0.228 a still-water force balance gives"
mode: backend
createdAt: "2027-01-01T21:52:26Z"
source: manual
---

## Summary

The surf engine's wave-averaged circulation (`crates/simbiguity-surf/src/circulation.rs`, driven by `compute_radiation_forcing` in `crates/simbiguity-surf/src/currents.rs` and the cross-shore march in `crates/simbiguity-surf/src/wave_field.rs`) raises the mean water level inside the surf zone. This is wave set-up. Its capability text (`crates/simbiguity-surf/capabilities/radiation-stress-wave-setup-and-rip-currents.toml`) claims wave set-up, but nothing checks how much. The acceptance tests (`crates/simbiguity-surf/tests/acceptance.rs`) pin dispersion limits, Iribarren classes, McCowan's H_b/h_b = 0.78 at breaking onset, and a ≥ 0.5 m/s rip jet. `tests/unit.rs` only asserts `max_setup > 0`.

There is a classic closed form for set-up on a planar beach. Bowen, Inman & Simmons (1968, *J. Geophys. Res.* 73(8):2569–2577) assume saturated breaking, H = γ(h + η̄), and balance the shallow-water radiation-stress gradient against the pressure gradient of the total depth. That gives a set-up slope proportional to the beach slope:

dη̄/dx = −K · dh/dx, with K = 1 / (1 + 8/(3γ²)).

At the engine's default γ = 0.78 (`MCCOWAN_GAMMA`, `crates/simbiguity-surf/src/breaking.rs`), **K = 0.1858**.

The engine very likely overshoots that. In `compute_radiation_forcing`, the force is `−(∂S_xx/∂x)/(ρ · d_eff)` with `d_eff = (−bed).max(0.35)`, the *still-water* depth. The wave march also caps height at `mccowan_max_height(depth, γ)` on the still-water depth. Balancing those linearised terms gives K = 3γ²/8 = **0.2282**, which is 23% above Bowen's value, before the finite-depth n < 1 correction. This plan pins the set-up slope to Bowen's closed form and fixes the engine until it matches.

## Investigation

- **Saturation really holds on the default beach, so the closed form applies.** A rough check on `SurfZone::planar(SurfParams::default())` (64 × 48 cells of 1.25 m, tan β = 0.08, H₀ = 1.5 m, T = 10 s): per cell, the depth-limited flux γ²h²·√(gh) has to drop about 11%. Battjes–Janssen (`battjes_janssen_dissipation`, α = `DEFAULT_BJ_ALPHA`) removes only about 700 of roughly 19,000 W/m per cell. So the `h_diss.min(h_max)` clamp in `wave_field.rs` is what binds, and H = γh across the inner surf zone. The first test measures this directly rather than assuming it.
- **Where the excess comes from.** There are three suspects, in order: (1) `d_eff` uses still-water depth instead of h + η̄; (2) the McCowan cap uses still-water depth instead of h + η̄; (3) the `.clamp(-6.0, 6.0)` on the force, the `max(0.35)` depth floor near the shoreline, and the "gentle free-surface smoothing" in `crates/simbiguity-surf/src/continuity.rs` may each bend the slope. The fit window below keeps away from the shoreline floor. Investigation logs K under each change on its own before committing to a fix.
- **Finite depth.** Bowen's K uses shallow-water S_xx = (3/16)ρgH². At kh ≈ 0.3 near the break point (T = 10 s), n ≈ 0.975, so S_xx is about 3% lower. That error sits inside the tolerance below, which is why the tolerance is ±0.015 and not tighter.
- **Steady state.** Shore-normal swell on an alongshore-uniform planar beach has no steady mean flow. Cross-shore u → 0 once the set-up has filled in. The test runs until the alongshore-mean η̄ changes by less than 1e-6 m per simulated second, then fits.

## Key Decisions

- **The engine changes, not the expected value.** K = 0.1858 comes from Bowen's formula, computed in the test from `MCCOWAN_GAMMA` and asserted equal to the table value to 1e-4. If the fix means carrying h + η̄ into the force depth and the breaking cap, that is the fix.
- **No existing check loosens.** `rip_channel_generates_offshore_jet` stays ≥ 0.5 m/s, `breaking_depth_matches_mccowan_ratio` stays 0.78 ± 0.03, and `surf_zone_128x128_step` stays ≤ 3.0 ms. `surf_step_scalar_matches_step_bit_for_bit` (`sim.rs`) must still hold, so any change to `compute_radiation_forcing` goes into both its SIMD pair path and its scalar path.
- **The measurement is a fit, not two points.** The fit is a least-squares line of the alongshore-mean η̄ against x, over wet cells with 0.2 h_b ≤ h ≤ 0.8 h_b. The break depth h_b is where `breaker_intensity` first goes non-zero. The slope is divided by tan β.

## Implementation

### 1. Pin the closed form

**File**: `crates/simbiguity-surf/tests/acceptance.rs`

- `planar_surf_zone_is_depth_saturated`: at steady state, the mean of `wave_height()[i] / (−bed()[i])` over the fit window.
- `planar_surf_zone_setup_slope_matches_bowen`: fitted (dη̄/dx) / tan β, taken from `setup()`, against K = 1/(1 + 8/(3γ²)).
- `planar_beach_steady_setup_has_no_cross_shore_current`: max |`vel_x()`| over wet cells at steady state.

### 2. Fix the force balance

**Files**: `crates/simbiguity-surf/src/currents.rs`, `crates/simbiguity-surf/src/wave_field.rs`, `crates/simbiguity-surf/src/sim.rs`

Use total depth h + η̄ in `compute_radiation_forcing` and in the McCowan cap, passing the current `setup` field where `recompute_wave_field` runs. Then review the force clamp and the shoreline floor against the log from the investigation.

### 3. Capability text

**File**: `crates/simbiguity-surf/capabilities/radiation-stress-wave-setup-and-rip-currents.toml`

Add Bowen, Inman & Simmons (1968) to `references`, put K = 0.1858 at γ = 0.78 in `description`, and add the new tests to `proves`.

## Reused existing code

- `SurfZone::planar`, `SurfZone::recompute_wave_field` (`crates/simbiguity-surf/src/sim.rs`); `planar_beach` (`crates/simbiguity-surf/src/bathymetry.rs`)
- `SurfZone::setup`, `wave_height`, `bed`, `vel_x`, `breaker_intensity` (`crates/simbiguity-surf/src/queries.rs`)
- `MCCOWAN_GAMMA`, `mccowan_max_height`, `battjes_janssen_dissipation` (`crates/simbiguity-surf/src/breaking.rs`)
- `radiation_stress`, `compute_radiation_forcing` (`crates/simbiguity-surf/src/currents.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `planar_surf_zone_setup_slope_matches_bowen` | 0.1858 | ±0.015 | required | (dη̄/dx)/tan β over 0.2–0.8 h_b, default planar beach; K = 1/(1 + 8/(3·0.78²)) |
| `planar_surf_zone_is_depth_saturated` | 0.78 | ±0.02 | required | mean H/h over the same window (saturated breaking, Bowen's premise) |
| `planar_beach_steady_setup_has_no_cross_shore_current` | 0 | ±0.02 m/s | target | max cross-shore mean current at steady state |
| `rip_channel_generates_offshore_jet` | ≥ 0.5 | — | required | existing floor in m/s, unchanged |

## Scenarios to Demonstrate

- The surf demo's planar beach with the mean-water-level readout: the set-up rising shoreward through the breakers at about a fifth of the beach slope