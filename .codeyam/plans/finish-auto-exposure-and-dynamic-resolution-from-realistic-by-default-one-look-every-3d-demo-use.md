---
title: "Finish "Auto-exposure and dynamic resolution" from Realistic by default: one look every 3D demo use…"
mode: backend
createdAt: "2026-12-31T13:59:36Z"
source: proposed-plan
---

## Summary

An open item from the plan `realistic-by-default-one-look-every-3d-demo-uses-with-shadows-bounce-light-auto-exposure-and-dynamic-resolution` ("Realistic by default: one look every 3D demo uses, with shadows, bounce light, auto-exposure and dynamic resolution"): "3. Auto-exposure and dynamic resolution". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

**Files**: `crates/simbiguity-render/src/eye.rs`, `crates/simbiguity-render/src/taa.rs`

A histogram-reduction pass and exposure step; a render-scale governor whose JS side (`site/js/frame-pacer.js`) only reports timings.

## Why it was left open

The reviewer found this only partly done: site/demos/house/demo.js:39

## Implementation

### 1. Finish "Auto-exposure and dynamic resolution"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.