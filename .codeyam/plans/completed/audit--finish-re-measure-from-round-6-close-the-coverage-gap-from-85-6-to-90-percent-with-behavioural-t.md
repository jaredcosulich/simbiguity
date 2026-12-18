---
title: "audit -- Finish "Re-measure" from Round 6: close the coverage gap from 85.6 to 90 percent with behavioural t…"
mode: backend
createdAt: "2026-12-17T16:28:20Z"
prefix: "audit"
source: proposed-plan
---

## Summary

An open item from the plan `audit--round-6-close-the-coverage-gap-from-85-6-to-90-percent-with-behavioural-tests-new` ("Round 6: close the coverage gap from 85.6 to 90 percent with behavioural tests"): "4. Re-measure". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

Report the before and after figures, per crate and overall, ensuring the ledger agrees with the review. Follow strict acceptance rules (e.g., no loose tolerances like `< 10.0` or `|| true`, record exact numbers, and use real WASM loads).

## Why it was left open

Deferred as this iteration was restricted to closing test-coverage gaps on bench_fixtures.

## Implementation

### 1. Finish "Re-measure"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.