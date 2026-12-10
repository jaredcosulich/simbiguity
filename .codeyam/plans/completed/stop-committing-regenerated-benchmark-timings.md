---
title: "Stop committing regenerated benchmark timings"
mode: backend
createdAt: "2026-12-07T23:58:56Z"
source: proposed-plan
---

## Root cause
Runs rewrite site/bench.json with machine timings.

## Evidence
fnd-f71f0946f235, fnd-70bc703ac393; site/bench.json:1 dirty at 6876e1a.

## Smallest fix
Write timings to a gitignored file instead of site/bench.json.

## Cost of leaving it
Every session ends with an unexplained dirty tracked file.