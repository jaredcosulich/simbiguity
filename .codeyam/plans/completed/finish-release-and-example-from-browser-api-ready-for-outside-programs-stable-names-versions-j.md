---
title: "Finish "Release and example" from Browser API ready for outside programs: stable names, versions, J…"
mode: backend
createdAt: "2026-12-30T10:15:28Z"
source: proposed-plan
---

## Summary

An open item from the plan `browser-api-ready-for-outside-programs-stable-names-versions-js-modules-and-releases` ("Browser API ready for outside programs: stable names, versions, JS modules and releases"): "5. Release and example". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

**File**: `.github/workflows/pages.yml`

On a version tag, attach every `.wasm` and ES module to a GitHub release. Add a standalone example page that loads physics, the renderer and the material catalog's values together, as an outside game would.

## Why it was left open

The reviewer found this only partly done: site/examples/box-drop/main.js:21

## Implementation

### 1. Finish "Release and example"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.