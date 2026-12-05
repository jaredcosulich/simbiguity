---
title: "Node runner results are not recorded as evidence"
mode: backend
createdAt: "2026-12-05T21:21:55Z"
source: proposed-plan
---

## Root cause
The editor or test runner configuration for node doesn't define a partition, so results are discarded in `refresh-tests`.

## Evidence
fnd-7b28d5a7a982, fnd-2a22dd662cdd, fnd-a396b9efb2f2, site/package.json:10

## Smallest fix
Add a partition mapping in `.codeyam/editor.json` or `.codeyam/test-cache` configuration for node tests.

## Cost of leaving it
The agent and user are incorrectly told that tests are owed or missing, triggering unnecessary full runs.