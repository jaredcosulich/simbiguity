---
title: "Finish "API habits" from Rust API ready for outside programs: docs, shared habits, examples and ver…"
mode: backend
createdAt: "2026-12-30T15:45:33Z"
source: proposed-plan
---

## Summary

An open item from the plan `rust-api-ready-for-outside-programs-docs-shared-habits-examples-and-versioning` ("Rust API ready for outside programs: docs, shared habits, examples and versioning"): "2. API habits". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

**File**: `crates/simbiguity-core/src/simulation.rs`

Make sure `Simulation` and `Snapshot` cover what outside programs need to step several engines together on one clock. Bring each engine crate in line with the habits above, with a test for the mechanical ones.

## Why it was left open

The reviewer found this only partly done: ARCHITECTURE.md:96

## Implementation

### 1. Finish "API habits"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.