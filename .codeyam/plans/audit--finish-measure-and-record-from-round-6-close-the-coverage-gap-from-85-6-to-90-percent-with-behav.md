---
title: "audit -- Finish "Measure and Record" from Round 6: close the coverage gap from 85.6 to 90 percent with behav…"
mode: backend
createdAt: "2026-12-17T16:28:26Z"
prefix: "audit"
source: proposed-plan
---

## Summary

An open item from the plan `audit--round-6-close-the-coverage-gap-from-85-6-to-90-percent-with-behavioural-tests-new` ("Round 6: close the coverage gap from 85.6 to 90 percent with behavioural tests"): "1. Measure and Record". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

**File**: `.git/COMMIT_EDITMSG`

Run the coverage measurement and record the per-file coverage in the commit body. Based on initial measurement, the top engine and WASM files to target include:
- `crates/simbiguity-render-wasm/src/puzzle.rs`
- `crates/simbiguity-circuits-view/src/board_layout.rs`
- `crates/simbiguity-render-wasm/src/sandbox.rs`
- `crates/simbiguity-circuits/src/mna.rs`
- `crates/simbiguity-circuits-puzzle/src/share.rs`
- `crates/simbiguity-render-wasm/src/lib.rs`
- `crates/simbiguity-circuits-puzzle/src/lib.rs`
- `crates/simbiguity-circuits-view/src/board.rs`
- `crates/simbiguity-physics-wasm/src/lib.rs`
- `crates/simbiguity-circuits-wasm/src/lib.rs`
- `crates/simbiguity-physics/src/world.rs`
- `crates/simbiguity-circuits-view/src/lib.rs`

## Why it was left open

Deferred as this iteration was restricted to closing test-coverage gaps on bench_fixtures.

## Implementation

### 1. Finish "Measure and Record"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.