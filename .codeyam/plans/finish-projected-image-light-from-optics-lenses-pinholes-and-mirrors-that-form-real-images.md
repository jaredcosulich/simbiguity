---
title: "Finish "Projected-image light" from Optics: lenses, pinholes and mirrors that form real images"
mode: backend
createdAt: "2026-12-30T18:17:56Z"
source: proposed-plan
---

## Summary

An open item from the plan `optics-lenses-pinholes-and-mirrors-that-form-real-images` ("Optics: lenses, pinholes and mirrors that form real images"): "2. Projected-image light". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

**File**: `crates/simbiguity-render/src/scene.rs`

A `LightSource` variant (or a light attachment) that projects a texture into a frustum with a given illuminance and blur radius, drawn through the PBR and spectral paths and shadowed by the shadow plan's maps when present.

## Why it was left open

The reviewer found this only partly done: crates/simbiguity-render/capabilities.toml:67

## Implementation

### 1. Finish "Projected-image light"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.