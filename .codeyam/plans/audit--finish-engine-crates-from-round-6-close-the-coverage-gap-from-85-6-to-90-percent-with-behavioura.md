---
title: "audit -- Finish "Engine crates" from Round 6: close the coverage gap from 85.6 to 90 percent with behavioura…"
mode: backend
createdAt: "2026-12-07T23:58:56Z"
prefix: "audit"
source: proposed-plan
---

## Summary

An open item from the plan `audit--round-6-close-the-coverage-gap-from-85-6-to-90-percent-with-behavioural-tests-new` ("Round 6: close the coverage gap from 85.6 to 90 percent with behavioural tests"): "2. Engine crates". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

**File**: `crates/simbiguity-circuits-view/src/board_layout.rs`
**File**: `crates/simbiguity-circuits/src/mna.rs`
**File**: `crates/simbiguity-circuits-puzzle/src/share.rs`
**File**: `crates/simbiguity-circuits-puzzle/src/lib.rs`
**File**: `crates/simbiguity-physics/src/world.rs`
**File**: `crates/simbiguity-circuits-view/src/board.rs`
**File**: `crates/simbiguity-circuits-view/src/lib.rs`

Cover the uncovered branches in the engine crates (`simbiguity-circuits`, `-physics`, `-math`, `-circuits-puzzle`, `-circuits-view`, `-plot`, `-render`). Focus on error paths and validation, such as:
- every `InvalidValue` branch;
- every `PhysicsError` variant;
- the parser's error lines.

## Why it was left open

Deferred as this iteration was restricted to closing test-coverage gaps on bench_fixtures.

## Implementation

### 1. Finish "Engine crates"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.