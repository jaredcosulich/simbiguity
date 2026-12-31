---
title: "Follow up: The 'ids are newtypes' habit is documented in ARCHITECTURE.md but not applied: physics…"
mode: backend
createdAt: "2026-12-31T13:59:36Z"
source: proposed-plan
---

## Summary

The cycle that built plan `rust-api-ready-for-outside-programs-docs-shared-habits-examples-and-versioning` closed with this follow-up open on a file it changed:

> The 'ids are newtypes' habit is documented in ARCHITECTURE.md but not applied: physics and audio still hand out bare usize indices (World::add_particle returns usize). Changing them breaks every caller, so it belongs in its own…

Re-read the completed plan and the current code before planning: the rest of that plan has shipped.