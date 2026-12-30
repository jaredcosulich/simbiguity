---
title: "Finish "Substeps and the stepping loop" from Small, fast and thin: continuous collision so keys, co…"
mode: backend
createdAt: "2026-12-30T23:15:50Z"
source: proposed-plan
---

## Summary

An open item from the plan `small-fast-and-thin-continuous-collision-so-keys-coins-and-paper-never-pass-through-each-other` ("Small, fast and thin: continuous collision so keys, coins and paper never pass through each other"): "3. Substeps and the stepping loop". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

**File**: `crates/simbiguity-physics/src/world.rs`

A declared substep count and the "small and fast" flag on bodies; the capabilities manifest gains the CCD capability and its stated limits.

## Why it was left open

The reviewer found this only partly done: crates/simbiguity-physics/src/solver.rs:234

## Implementation

### 1. Finish "Substeps and the stepping loop"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.