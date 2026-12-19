---
title: "Finish "Interpolation" from Smoothness: interpolated fixed steps, temporal anti-aliasing, frame pac…"
mode: backend
createdAt: "2026-12-17T16:28:50Z"
source: proposed-plan
---

## Summary

An open item from the plan `smoothness-interpolated-fixed-steps-temporal-anti-aliasing-frame-pacing-and-enforced-budgets` ("Smoothness: interpolated fixed steps, temporal anti-aliasing, frame pacing and enforced budgets"): "1. Interpolation". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

**File**: `crates/simbiguity-core/src/clock.rs` (alpha for the current frame)
**File**: `crates/simbiguity-render/src/scene.rs` (previous and current transforms per node)

## Why it was left open

The reviewer found this only partly done: crates/simbiguity-physics-view/src/smooth.rs:377

## Implementation

### 1. Finish "Interpolation"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.