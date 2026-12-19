---
title: "audit -- Finish "WASM bridges" from Round 6: close the coverage gap from 85.6 to 90 percent with behavioural…"
mode: backend
createdAt: "2026-12-17T16:28:38Z"
prefix: "audit"
source: proposed-plan
---

## Summary

An open item from the plan `audit--round-6-close-the-coverage-gap-from-85-6-to-90-percent-with-behavioural-tests-new` ("Round 6: close the coverage gap from 85.6 to 90 percent with behavioural tests"): "3. WASM bridges". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

**File**: `crates/simbiguity-circuits-wasm/src/lib.rs`
**File**: `crates/simbiguity-physics-wasm/src/lib.rs`
**File**: `crates/simbiguity-render-wasm/src/lib.rs`
**File**: `crates/simbiguity-render-wasm/src/puzzle.rs`
**File**: `crates/simbiguity-render-wasm/src/sandbox.rs`

Cover the WASM bridges. Every `#[no_mangle]` export gets a success test and an error-status test.

## Why it was left open

Deferred as this iteration was restricted to closing test-coverage gaps on bench_fixtures.

## Implementation

### 1. Finish "WASM bridges"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.