---
title: "Finish "Texture commands and material slots" from Textures and a procedural material library for wo…"
mode: backend
createdAt: "2026-12-17T16:28:34Z"
source: proposed-plan
---

## Summary

An open item from the plan `textures-and-a-procedural-material-library-for-wood-plaster-wallpaper-and-brass` ("Textures and a procedural material library for wood, plaster, wallpaper and brass"): "3. Texture commands and material slots". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

**Files**: `crates/simbiguity-render/src/commands.rs`, `crates/simbiguity-render/src/decode.rs`, `crates/simbiguity-render/src/scene.rs`

`Material` gains optional `albedo_map`, `roughness_map`, `normal_map` texture ids.

## Why it was left open

The reviewer found this only partly done: crates/simbiguity-render/src/commands.rs:176

## Implementation

### 1. Finish "Texture commands and material slots"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.