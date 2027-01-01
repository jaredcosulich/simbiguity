---
title: "Finish "Migrate the remaining demos" from Finish the realism work: an eye that adapts in every 3D v…"
mode: backend
createdAt: "2027-01-01T19:47:52Z"
source: proposed-plan
---

## Summary

An open item from the plan `finish-the-realism-work-an-eye-that-adapts-in-every-3d-view-every-demo-on-the-realistic-look-and-the-flagship-room-at` ("Finish the realism work: an eye that adapts in every 3D view, every demo on the realistic look, and the flagship room at its accuracy target"): "2. Migrate the remaining demos". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

**File**: `crates/simbiguity-circuits-view/src/look.rs`
**File**: `crates/simbiguity-render-wasm/src/materials_scene.rs`
**File**: `crates/simbiguity-render-wasm/src/gallery_scene.rs`

Switch each to `Look::realistic()`, keeping effect toggles as opt-outs, and recapture their scenarios.

## Why it was left open

The reviewer found this missing: absent

## Implementation

### 1. Finish "Migrate the remaining demos"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.