---
title: "A drifting sea-ice patch moves exactly u·t (13,019.57 m east, 6,071.13 m south in a day) and the donor-cell grid smears it by exactly C(1−C)·dx² per step"
mode: backend
createdAt: "2027-01-02T09:13:38Z"
source: manual
---

## Summary

The sea-ice pack (`IcePack` in `crates/simbiguity-ice/src/pack.rs`) moves ice by free drift and a conservative donor-cell (first-order upwind) transport in `crates/simbiguity-ice/src/pack_advect.rs`. Its tests pin the free-drift wind factor (0.01663), ridging volume conservation and lead opening. Nothing checks **where a drifting floe patch ends up or how much the grid smears it**. Both have exact answers under uniform free drift:

1. **Centroid drift.** With wind `(10, 0) m/s`, default drag constants and the 25° Ekman angle, every cell drifts at `u = wf·10·cos25° = 0.150689 m/s`, `v = −wf·10·sin25° = −0.070268 m/s` (wf = 0.0166267, Nansen's 2% rule). The volume-weighted centroid of a patch must move exactly `(u, v)·t`: **13,019.57 m east and 6,071.13 m south after 24 h**.
2. **Numerical diffusion.** Donor-cell transport at Courant number `C` convolves the field with a two-point Bernoulli(C) kernel every sweep. So the centroid moves exactly `C·dx` per step and the variance grows by exactly **`C(1 − C)·dx²` per step per axis**. That is the modified-equation diffusivity `D = u·dx·(1 − C)/2` (Roache; LeVeque, *Finite Volume Methods*, §8.6). At `dx = 500 m`, `dt = 600 s` (Cx = 0.180827, |Cy| = 0.084321, one substep), 144 steps add **5.33264e6 m² in x and 2.77960e6 m² in y**.
3. **First order in dx.** If `dx` and `dt` are both halved (so Courant stays fixed), the same 24 h adds exactly half that variance, **2.66632e6 m² in x**: the smearing is first order in the grid.

A python emulation of the X-then-Y donor-cell sweep on a Gaussian patch (160² cells, σ = 4 cells) reproduces all three numbers to 1e-9 relative. Mass is conserved to 2e-16.

## Key Decisions

- **Keep concentration well below 1 everywhere.** `ridge_cell_scalar` only acts when the advected concentration exceeds 1. A Gaussian patch with peak concentration 0.5 and thickness 1 m on open water (background 0) never ridges, so transport is pure donor-cell. Set `refreeze_leads: false` so the thermodynamic lead refreeze does not add ice.
- **Uniform wind, no divergence.** `compute_drift_velocities_scalar` adds `wind_divergence_x · xn`. With `wind_divergence_x = 0` every cell drifts at the same `(u, v)`. The face CFL `0.5(u_l + u_r)·dt/dx` then equals the cell CFL, and `cfl_total = (|u| + |v|)·dt/dx = 0.26515 < 0.45` gives exactly one substep.
- **Keep the patch away from the edges.** Put the patch centre at (40, 110) cells on a 160 × 160 grid (dx = 500 m). After 24 h it has moved 26 cells east and 12 cells south, and its 4σ radius (about 17 cells) stays more than 20 cells from every edge, so boundary fluxes never touch it.
- **Measure on volume (`A·h`).** Moments are taken over `state().volume`, the conserved quantity the fluxes carry. The concentration field follows the same kernel and gives the same moments.
- **Expected values are exact discrete identities, not continuum approximations.** So the tolerances are round-off sized: 1e-6 relative on the centroid and 1e-6 relative on the variance growth.

## Implementation

### 1. Field initialiser

**File**: `crates/simbiguity-ice/src/pack.rs`

Add `IcePack::set_cell(x, y, concentration, thickness_m) -> Result<(), IceError>`. It validates `0 ≤ A ≤ 1` and `h ≥ 0`, writes `concentration`, `thickness` and `volume = A·h` into `PackState`, and keeps the scratch buffers consistent. A test can then lay a Gaussian patch onto a pack built with `IcePack::new(160, 160, 0.0, 0.0, PackParams::default())`. If `new` rejects zero concentration, build at a tiny background (1e-12) and overwrite it. Also add `PackState::volume_moments() -> (f64, f64, f64, f64, f64)`, returning total, centroid x/y (metres) and variance x/y (m²) over `volume`. The `pack_state.rs` query helpers are the precedent.

### 2. Acceptance tests

**File**: `crates/simbiguity-ice/tests/free_drift_transport.rs` (new)

A helper builds the 160² pack and lays on the patch with peak A = 0.5, h = 1 m, σ = 4 cells, centre (40, 110). It then steps 144 × `step_with_forcing_scalar(600.0, PackForcing { wind_u: 10.0, wind_v: 0.0, wind_divergence_x: 0.0, air_temp_c: -10.0, refreeze_leads: false })`.

- `free_drift_patch_centroid_moves_u_t_east`: centroid Δx against `wf·10·cos25°·86,400`.
- `free_drift_patch_centroid_moves_v_t_south`: centroid Δy against `−wf·10·sin25°·86,400`.
- `donor_cell_variance_grows_by_c_one_minus_c_in_x`: Δσx² against `144·Cx(1 − Cx)·dx²`.
- `donor_cell_variance_grows_by_c_one_minus_c_in_y`: Δσy² against `144·|Cy|(1 − |Cy|)·dx²`.
- `halving_dx_and_dt_halves_numerical_diffusion`: the same patch at 320², dx = 250 m, σ = 8 cells, 288 steps of 300 s. Δσx² must equal 2.66632e6 m².
- `free_drift_transport_conserves_volume`: total volume after 24 h equals the initial total.
- `simd_and_scalar_transport_agree_bit_for_bit`: the same run through `step_with_forcing` gives an identical fingerprint.

Each test computes its expected value from `free_drift_wind_factor` and the default constants, not from a hard-coded literal, and asserts against the literal as well.

## Reused existing code

- `free_drift_wind_factor`, `free_drift_velocity`, `IcePack::step_with_forcing`, `IcePack::step_with_forcing_scalar`, `IcePack::fingerprint` in `crates/simbiguity-ice/src/pack.rs`
- `PackForcing`, `PackParams`, `DEFAULT_EKMAN_ANGLE_DEG` in `crates/simbiguity-ice/src/pack_state.rs`
- `IcePack::compute_drift_velocities_scalar` in `crates/simbiguity-ice/src/pack_forcing.rs`
- the `free_drift_wind_factor` and `ridging_conserves_ice_volume` tests in `crates/simbiguity-ice/tests/acceptance.rs` (setup precedent)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `free_drift_patch_centroid_moves_u_t_east` | 13019.57 m | ±1e-6 relative | required | u = 0.150689 m/s × 86,400 s |
| `free_drift_patch_centroid_moves_v_t_south` | -6071.13 m | ±1e-6 relative | required | v = −0.070268 m/s × 86,400 s |
| `donor_cell_variance_grows_by_c_one_minus_c_in_x` | 5.33264e6 m² | ±1e-6 relative | required | 144·Cx(1−Cx)·dx², Cx = 0.180827 |
| `donor_cell_variance_grows_by_c_one_minus_c_in_y` | 2.77960e6 m² | ±1e-6 relative | required | 144·Cy(1−Cy)·dx², Cy = 0.084321 |
| `halving_dx_and_dt_halves_numerical_diffusion` | 2.66632e6 m² | ±1e-6 relative | required | dx = 250 m, dt = 300 s: exactly half |
| `free_drift_transport_conserves_volume` | 0 | ±1e-12 relative | required | conservative fluxes, no ridging |
| `simd_and_scalar_transport_agree_bit_for_bit` | 0 | exact | target | fingerprint difference |

## Scenarios to Demonstrate

- Frozen-lake / sea-ice demo, 10 m/s westerly: a marked floe patch drifts 13.0 km east and 6.1 km south in a day, 25° right of the wind, and a "grid smear" readout shows its spread growing by the donor-cell C(1 − C)·dx² law.