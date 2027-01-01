---
title: "Finish "Flagship room accuracy" from Finish the realism work: an eye that adapts in every 3D view,…"
mode: backend
createdAt: "2027-01-01T21:00:30Z"
source: proposed-plan
---

## Summary

An open item from the plan `finish-the-realism-work-an-eye-that-adapts-in-every-3d-view-every-demo-on-the-realistic-look-and-the-flagship-room-at` ("Finish the realism work: an eye that adapts in every 3D view, every demo on the realistic look, and the flagship room at its accuracy target"): "3. Flagship room accuracy". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

**File**: `crates/simbiguity-render/src/pathtrace.rs`
**File**: `xtask/src/realism.rs`
**File**: `site/realism-floor.txt`

Converge the reference, find the live renderer's largest remaining differences (indirect light on textured surfaces first), fix them, and tighten the floor.

## Why it was left open

The reviewer found this missing: absent

## Implementation

### 1. Finish "Flagship room accuracy"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.