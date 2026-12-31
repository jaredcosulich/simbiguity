---
title: "Finish "Spectral shading in the renderer" from Colour science: spectra, historical pigments, paint…"
mode: backend
createdAt: "2026-12-31T01:05:21Z"
source: proposed-plan
---

## Summary

An open item from the plan `colour-science-spectra-historical-pigments-paint-mixing-and-metamerism` ("Colour science: spectra, historical pigments, paint mixing and metamerism"): "4. Spectral shading in the renderer". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

**File**: `crates/simbiguity-render/src/scene.rs`
**File**: `crates/simbiguity-render/src/brdf.rs`

An optional 8-band spectrum on `LightSource` and on materials, the band-by-band shading path, and the conversion to linear sRGB. Register `simbiguity-colour` in the umbrella crate (feature `colour`) and in the architecture layer table as foundation data, if that plan has landed.

## Why it was left open

The reviewer found this only partly done: crates/simbiguity-render/src/spectral.rs:182

## Implementation

### 1. Finish "Spectral shading in the renderer"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.