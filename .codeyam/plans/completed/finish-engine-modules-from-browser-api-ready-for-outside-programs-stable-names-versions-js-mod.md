---
title: "Finish "Engine modules" from Browser API ready for outside programs: stable names, versions, JS mod…"
mode: backend
createdAt: "2026-12-17T16:28:55Z"
source: proposed-plan
---

## Summary

An open item from the plan `browser-api-ready-for-outside-programs-stable-names-versions-js-modules-and-releases` ("Browser API ready for outside programs: stable names, versions, JS modules and releases"): "3. Engine modules". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

**New file**: `site/js/engines/physics.js`

One module per bridge (circuits, physics, render, plus each future engine's bridge), each with a node test. Move the demos onto these modules and retire the ad-hoc helpers in `site/js/simbiguity.js` that they replace.

## Why it was left open

The reviewer found this only partly done: site/js/engines/physics.js:80

## Implementation

### 1. Finish "Engine modules"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.