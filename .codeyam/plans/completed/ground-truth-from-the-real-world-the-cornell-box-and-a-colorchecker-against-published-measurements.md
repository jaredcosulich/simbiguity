---
title: "Ground truth from the real world: the Cornell box and a ColorChecker against published measurements"
mode: backend
createdAt: "2026-12-11T19:30:00Z"
source: manual
---

## Summary

Every realism number simbiguity reports measures the live renderer against simbiguity's own path tracer, `pathtrace` and the `xtask` references. That shows the real-time frame agrees with the slow, careful one. It doesn't show that either agrees with the real world. If the path tracer, the material catalog or the spectra are wrong, every floor in `site/realism-floor.txt` can pass while the image is still wrong.

"Hyper-realism" needs at least one check against physical measurements made outside simbiguity. Two standard, published targets fit the existing code. `probes.rs` already builds a `cornell()` scene, and `night_scene.rs` and `scene.rs` already mention a Macbeth ColorChecker.

## Implementation

### 1. The Cornell box from its measured data

**Source**: the Cornell University Program of Computer Graphics' published Cornell box data (https://www.graphics.cornell.edu/online/box/data.html): geometry, the light's emission spectrum, and the surfaces' spectral reflectances. Check exactly what is published. If measured images or radiance values are available, use them. If only the inputs are, compare against independently published reference renders of the same data, and cite them.

Build the box from the measured geometry and spectra with `spectral` shading. Render it with the path tracer, and compare against the published measurements or references. Report:
- the radiance or colour error on the walls, floor and ceiling, as a mean and maximum in a stated unit (ΔE2000 for colour);
- the colour bleeding on the white walls next to the red and green walls, as a number.

### 2. A ColorChecker under a known illuminant

**Source**: published spectral reflectances of the 24 ColorChecker patches (for example from BabelColor or the manufacturer, cited) and the CIE illuminant spectra (D65, A).

Render the chart with the path tracer and the live renderer under CIE A, which is tungsten, like the game's lamp, and under D65. Compare each patch's rendered colour with its colour computed directly from the measured spectrum × illuminant × CIE 1931 colour-matching functions, in ΔE2000.

This also tests the linear-sRGB versus spectral simplification the render model card admits ("Colours are linear sRGB, not spectra"). Report how much the opt-in 8-band `spectral` path improves the saturated patches.

### 3. Keep it

Add both as tests with thresholds set from what's honestly achieved, and add rows to `site/realism-floor.txt` (for example `cornell-box deltaE` and `colorchecker-A deltaE`) so they ratchet like the others. Cite every source in `crates/simbiguity-render/capabilities.toml`.

## Rules

- Published data only, cited with links, and checked to be what the citation says. Don't type data from memory. If a dataset can't be fetched in the build environment, vendor it with its source and licence, or stop and say what's missing.
- Report what fails. A large error here is a finding, not a reason to loosen anything.
- `Codeyam-Finalize: deferred` is expected on this commit.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `cornell_box_matches_measurement` | measured | — | required | mean and max error against the published data, reported and pinned as a floor |
| `colorchecker_under_a_delta_e` | ≤ 2.0 mean | — | target | path tracer with spectral shading versus measured spectra under CIE A; report the live renderer too |
| `colorchecker_under_d65_delta_e` | ≤ 2.0 mean | — | target | same, under D65 |
| `sources_cited` | 0 | exact | required | datasets used without a cited source in the model card |
