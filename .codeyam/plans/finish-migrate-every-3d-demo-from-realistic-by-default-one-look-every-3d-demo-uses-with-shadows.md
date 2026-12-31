---
title: "Finish "Migrate every 3D demo" from Realistic by default: one look every 3D demo uses, with shadows…"
mode: backend
createdAt: "2026-12-31T20:46:00Z"
source: proposed-plan
---

## Summary

An open item from the plan `realistic-by-default-one-look-every-3d-demo-uses-with-shadows-bounce-light-auto-exposure-and-dynamic-resolution` ("Realistic by default: one look every 3D demo uses, with shadows, bounce light, auto-exposure and dynamic resolution"): "4. Migrate every 3D demo". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

**Files**: `crates/simbiguity-walk-wasm/src/view.rs`, `crates/simbiguity-house-wasm/src/house_scene.rs`, `crates/simbiguity-physics-view/src/lib.rs`, `crates/simbiguity-circuits-view/src/look.rs`, `crates/simbiguity-render-wasm/src/materials_scene.rs`, `crates/simbiguity-render-wasm/src/gallery_scene.rs`

Switch each to the new realistic look. Single-effect demos (shadows, indirect, air) keep their effect toggles, now as opt-outs. Recapture all scenario screenshots.

## Why it was left open

The reviewer found this only partly done: crates/simbiguity-walk-wasm/src/view.rs:176

## Implementation

### 1. Finish "Migrate every 3D demo"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.