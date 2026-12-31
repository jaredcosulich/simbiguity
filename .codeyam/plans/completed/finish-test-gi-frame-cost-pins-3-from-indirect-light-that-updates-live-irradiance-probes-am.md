---
title: "Finish "Test `gi_frame_cost` pins ≤ 3" from Indirect light that updates live: irradiance probes, am…"
mode: backend
createdAt: "2026-12-31T08:29:37Z"
source: proposed-plan
---

## Summary

An open item from the plan `indirect-light-that-updates-live-irradiance-probes-ambient-occlusion-and-reflections` ("Indirect light that updates live: irradiance probes, ambient occlusion and reflections"): "Test `gi_frame_cost` pins ≤ 3". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

The plan's `### Test `gi_frame_cost` pins ≤ 3` section could not be found in its Implementation section, so it is not quoted here. Read the plan at `.codeyam/plans/completed/indirect-light-that-updates-live-irradiance-probes-ambient-occlusion-and-reflections.md`.

## Why it was left open

The reviewer found this only partly done: crates/simbiguity-render-wasm/src/indirect.rs:611

## Implementation

### 1. Finish "Test `gi_frame_cost` pins ≤ 3"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.