---
title: "Engine status captures that show an error page are caught"
mode: backend
createdAt: "2026-12-07T12:20:04Z"
source: proposed-plan
---

## Root cause

The status page fetches `site/bench.json`; scenarios whose mock for that request had no body rendered the JSON parse error page, and the scenarios were accepted as captured because nothing in the page or its tests treats a failed bench fetch as a broken render.

## Evidence

- fnd-7663980d13c5 (wrong-result).
- Status page bench section: `site/status/bench-section.js` consumes the bench JSON; its data source is produced at `scripts/check-budgets.sh:37`.

## Smallest fix

Make `site/status/bench-section.js` degrade to an inline 'benchmarks unavailable' note when the fetch or parse fails (with a test), and give every engine-status scenario's bench mock a real body under `.codeyam/`.

## Cost of leaving it

Screenshots meant to show the status page can show an error page and still count as evidence.