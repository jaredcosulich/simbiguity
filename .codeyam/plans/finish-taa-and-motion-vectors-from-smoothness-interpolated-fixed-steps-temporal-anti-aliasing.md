---
title: "Finish "TAA and motion vectors" from Smoothness: interpolated fixed steps, temporal anti-aliasing,…"
mode: backend
createdAt: "2026-12-17T16:28:53Z"
source: proposed-plan
---

## Summary

An open item from the plan `smoothness-interpolated-fixed-steps-temporal-anti-aliasing-frame-pacing-and-enforced-budgets` ("Smoothness: interpolated fixed steps, temporal anti-aliasing, frame pacing and enforced budgets"): "2. TAA and motion vectors". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

**New file**: `site/js/shaders/taa.frag`
The TAA pass slots into the frame pipeline that the HDR plan creates.

## Why it was left open

The reviewer found this only partly done: crates/simbiguity-render/src/taa.rs:135

## Implementation

### 1. Finish "TAA and motion vectors"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.