---
title: "Finish "Auto-exposure in every first-person view" from Finish the realism work: an eye that adapts…"
mode: backend
createdAt: "2027-01-01T09:00:09Z"
source: proposed-plan
---

## Summary

An open item from the plan `finish-the-realism-work-an-eye-that-adapts-in-every-3d-view-every-demo-on-the-realistic-look-and-the-flagship-room-at` ("Finish the realism work: an eye that adapts in every 3D view, every demo on the realistic look, and the flagship room at its accuracy target"): "1. Auto-exposure in every first-person view". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

**File**: `crates/simbiguity-walk-wasm/src/view.rs`
**File**: `crates/simbiguity-house-wasm/src/house.rs`
**File**: `site/demos/house/demo.js`
**File**: `crates/simbiguity-render/src/look.rs`

Step exposure each frame with the real frame time, and expose the eye's adaptation luminance and EV as readouts so a page can show them. Confirm per view where it is already wired, and wire it where it isn't.

## Why it was left open

The reviewer found this missing: absent

## Implementation

### 1. Finish "Auto-exposure in every first-person view"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.