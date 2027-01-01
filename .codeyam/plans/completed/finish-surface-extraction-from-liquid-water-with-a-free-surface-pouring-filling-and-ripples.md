---
title: "Finish "Surface extraction" from Liquid water with a free surface: pouring, filling and ripples"
mode: backend
createdAt: "2026-12-30T17:15:01Z"
source: proposed-plan
---

## Summary

An open item from the plan `liquid-water-with-a-free-surface-pouring-filling-and-ripples` ("Liquid water with a free surface: pouring, filling and ripples"): "3. Surface extraction". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

**New file**: `crates/simbiguity-fluids/src/surface.rs`

Marching cubes over a smoothed particle density, producing positions and normals for rendering.

## Why it was left open

The reviewer found this only partly done: crates/simbiguity-fluids/src/surface.rs:308

## Implementation

### 1. Finish "Surface extraction"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.