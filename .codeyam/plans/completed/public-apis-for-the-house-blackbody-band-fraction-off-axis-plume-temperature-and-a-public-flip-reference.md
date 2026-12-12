---
title: "Public APIs for the house: blackbody band fraction, off-axis plume temperature, and a public FLIP and reference renderer"
mode: backend
createdAt: "2026-12-11T18:40:00Z"
source: manual
---

## Summary

The House of Ambiguity's upgrade to `v0.2.0` was held on 2026-12-11 because three things it needs aren't public in simbiguity. Until they are, the game keeps its own copies of physics, which breaks its rule that every simulation runs in simbiguity. It also can't check its rooms against path-traced references.

This plan adds the three APIs. They only add things, so they ship as `v0.2.1`. The house's plan `move-the-blank-letter-s-physics-into-simbiguity-and-check-every-room-against-its-reference` waits for them.

## Implementation

### 1. Blackbody band fraction (`simbiguity-colour`)

**File**: `crates/simbiguity-colour/src/blackbody.rs` (or `crates/simbiguity-colour/src/photometry.rs`)

`planck_relative`, `blackbody_efficacy` and the visible-only integrals exist, but the integration routine (`photometry::integrate_log`) is private. Add a public function that returns the fraction of a blackbody's emitted power between two wavelengths, for example `band_fraction(kelvin, lo_nm, hi_nm) -> Result<f64, ColourError>`. Also add whatever form an absorber needs, such as the share absorbed by glass opaque above a cutoff, which is what the house's `glass_absorbed_fraction` does.

Tests:
- the fractions over a partition of the spectrum sum to 1;
- the fraction below Wien's peak wavelength matches the closed-form series value (about 0.25 for 0 to λ_max);
- invalid input is refused rather than returning NaN.

### 2. Off-axis plume temperature (`simbiguity-chemistry`)

**File**: `crates/simbiguity-chemistry/src/flames.rs`

`Flame::plume_temperature`, `plume_excess_temperature`, `radiant_flux`, `virtual_origin`, `PLUME_TEMPERATURE_COEFFICIENT` and `FLAME_EXCESS_CAP` are public. Add:
- `PLUME_SPREAD_RATIO`, Heskestad's plume half-width growth with height, with its source;
- `Flame::plume_temperature_at(height, radial_offset, ambient)`, giving the Gaussian radial falloff around the centreline excess, `exp(−r² / b²)` with `b = spread · (z − z₀)` and a small minimum width near the flame.

Tests:
- on the axis it equals `plume_temperature`;
- it falls to 1/e at `r = b`;
- it never exceeds the McCaffrey cap.

Cite the source in the model card and `capabilities.toml`.

### 3. FLIP and reference rendering, public

**From**: `xtask/src/realism.rs` (`flip`, `flip_with_ppd`) and `xtask/src/realism_render.rs` (`render_live`, `render_reference_with_seed`, `render_reference_cached`)
**To**: a public library crate, either an existing one or a new `simbiguity-reference` that is `no_std` where it can be and has zero dependencies. Pick whatever fits the layer table, and say why.

Move the FLIP metric and the live and reference renderers into that crate, re-export it through the `simbiguity` facade behind a feature, and make `xtask` call the crate instead of its own copies. Behaviour must not change:
- `flagship_room_flip_vs_reference` (≤ 0.10);
- `flagship_reference_has_converged` (≤ 0.01);
- `walk_flip_vs_reference` (≤ 0.15).

All three must give the same values before and after.

### 4. Records

- Add `CHANGELOG.md` entries under `[Unreleased]` → **Added**, ready to fold into `[0.2.1]`.
- Add each new public item to `api/simbiguity.txt` and the docs.

## Rules

- Additions only. No public item renamed, removed or changed, so this can ship as a patch release, `0.2.1`. If something must break, stop and say so.
- Every new number in a doc comment or model card has a test that computes it.
- `Codeyam-Finalize: deferred` is expected on this commit.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `band_fractions_sum_to_one` | 1 | ±1e-6 | required | fractions over a partition of the spectrum |
| `band_fraction_below_wien_peak` | 0.250055 | ±0.001 | required | 0 to λ_max at several temperatures (closed-form Planck series) |
| `off_axis_plume_matches_centreline_on_axis` | 0 | ±1e-9 | required | difference from `plume_temperature` at r = 0 |
| `off_axis_plume_falls_to_one_over_e` | 1/e | ±1e-6 | required | excess ratio at r = b |
| `flip_values_unchanged_after_move` | 0 | ±1e-12 | required | differences in the three flagship/walk FLIP results before vs after the move |
| `house_can_call_flip_from_the_facade` | 1 | exact | required | a doc-test or example outside `xtask` computes FLIP between two images through `simbiguity` |
| `breaking_changes` | 0 | exact | required | public items renamed, removed or changed (`api/simbiguity.txt` diff only adds) |
