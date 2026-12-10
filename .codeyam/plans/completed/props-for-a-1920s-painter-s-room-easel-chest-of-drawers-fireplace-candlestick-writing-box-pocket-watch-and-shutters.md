---
title: "Props for a 1920s painter's room: easel, chest of drawers, fireplace, candlestick, writing box, pocket watch and shutters"
mode: ui
createdAt: "2026-12-10T12:51:13Z"
source: manual
---

## Summary

simbiguity's procedural prop kit gains the objects a 1920s painter's bedroom-studio needs: an easel with a canvas, a chest of drawers, a fireplace with grate, fender and poker, a candlestick with a paraffin candle, a walnut writing box with a hinged lid, a pocket watch, and folding interior shutters for the sash window. The kit can already furnish a room with tables, chairs, shelves, beds, books, a desk lamp, doors and sash windows. But the House of Ambiguity's first room, the Painter's Room, is built around objects the kit lacks: Mira's easel and unfinished portrait, the walnut box, the candle that warms the blank letter, the dresser with her father's watch, the cold fireplace with its poker, and the north window's shutters. The house's first 3D plan ("The Painter's Room by moonlight") plans to use stand-in shapes until real props exist. This plan gives it real ones, at cited period sizes, in catalog materials, with physics colliders and the kit's deterministic wear. The desk lamp also gains a green cased-glass shade, so it can be the brass reading lamp the room describes.

## Key Decisions

- **Same rules as the rest of the kit.** Every prop:
  - rests on `y = 0`
  - takes a seed for its `Imperfection`
  - emits catalog materials and separate convex colliders
  - is `no_std`
  - gets its dimensions from cited sources, held as named constants in `dimensions.rs`

  The sources are period trade catalogues (for example, the Army & Navy Stores catalogue of 1907, or Heal's catalogues), museum collection records, or a standard. Each constant carries its citation.
- **Props that move are built in parts.** Several props have moving parts:
  - the writing box's lid
  - each drawer of the chest
  - each shutter leaf
  - the poker
  - the candle

  Each moving part comes out as its own `Prop` with a pivot or slide axis. A program can join it with `simbiguity-physics` joints (the house's walnut box opens with a hinge; its key-and-door puzzle uses the poker). The prop kit itself never simulates.
- **Two new catalog materials, both cited:** paraffin wax (for the candle, matching `simbiguity-chemistry`'s `PARAFFIN_WAX` fuel) and primed linen canvas (for the easel). The catalog has walnut, oak, brass, cast iron, glass, linen, silver and paper already.
- **The desk lamp change is additive.** `desk_lamp` keeps its signature. A new `desk_lamp_with(spec)` takes a `DeskLampSpec` that chooses the shade (linen or green cased glass), so nothing breaks.
- **No puzzle logic, and no story names.** The props are generic period objects (`easel`, `writing_box`). The house places them, names them and decides what they mean.

## Implementation

### 1. Furniture

**File**: `crates/simbiguity-props/src/furniture/casegoods.rs`
**New file**: `crates/simbiguity-props/src/furniture/easel.rs`

A chest of drawers with separable drawers. A studio easel, adjustable for canvas height, with a canvas on primed linen.

### 2. Fireplace

**New file**: `crates/simbiguity-props/src/room/fireplace.rs`

A bedroom fireplace surround and mantel sized to a cited opening, a cast-iron grate, a fender, and a poker as its own part.

### 3. Small objects

**File**: `crates/simbiguity-props/src/clutter.rs`
**File**: `crates/simbiguity-props/src/fixtures.rs`

- `candlestick` (chamberstick and saucer), with a candle as its own part. Its flame position is exposed so a program can place `simbiguity-chemistry`'s flame and a light there.
- `writing_box` with a hinged lid as its own part.
- `pocket_watch`, with the crystal, dial and hands as parts and the hands' pivot exposed.
- `desk_lamp_with` and `DeskLampSpec`.

### 4. Shutters

**File**: `crates/simbiguity-props/src/room/window.rs`

Folding interior shutters as an option on `WindowSpec`, with each leaf as its own part and hinge axis, closing into the window's reveal.

### 5. Materials, showcase and records

**File**: `crates/simbiguity-materials/src/catalog.rs`
**File**: `crates/simbiguity-render-wasm/src/flagship_scene/layout.rs`
**File**: `CHANGELOG.md`

- Add paraffin wax and primed canvas to the catalog.
- Add the new props to the flagship period room, so they are seen under its Moonlight and Evening Lamplight presets.
- Add an Unreleased **Added** entry.

## Reused existing code

- `Prop`, `PropPart`, `ConvexPart` and `Imperfection` in `crates/simbiguity-props/src/lib.rs`
- `table`, `shelf` and `bed` in `crates/simbiguity-props/src/furniture/casegoods.rs`, and `desk_lamp` in `crates/simbiguity-props/src/fixtures.rs`
- `window` and `WindowSpec` in `crates/simbiguity-props/src/room/window.rs`
- `TriMesh::lathe` and `TriMesh::sweep` in simbiguity-geometry, for turned candlesticks, lamp parts and mouldings
- `PARAFFIN_WAX` in `crates/simbiguity-chemistry/src/fuels.rs`, for the candle's size and its flame's place
- Nothing equivalent exists: the props kit has no easel, chest of drawers, fireplace, candlestick, writing box, watch or shutters (searched `crates/simbiguity-props/src` for each).

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `new_props_rest_on_the_floor` | 0 m | ±1e-6 | required | lowest vertex of every new prop at its default pose |
| `new_props_match_their_cited_sizes` | 0 | exact | required | count of props whose bounds differ from their cited dimensions by more than 2 % |
| `moving_parts_turn_about_their_axes` | 0 | exact | required | count of parts (lid, drawers, shutter leaves) whose collider leaves its frame's bounds when rotated or slid through its full range |
| `same_seed_same_prop` | 1 | exact | required | identical meshes from the same seed; different wear from different seeds |
| `candle_matches_the_paraffin_fuel` | 0.0225 m | ±5% | required | the candle's flame position sits at the wick, with the flame diameter of `PARAFFIN_WAX` |
| `desk_lamp_unchanged` | 1 | exact | required | `desk_lamp` output identical before and after |
| `flagship_room_frame_time_with_new_props` | ≤ 16.7 ms | — | target | reference machine, 1440p |

## Scenarios to Demonstrate

- The flagship room by Moonlight with the easel, the chest of drawers and the shuttered window
- Evening Lamplight with the green-shaded lamp and a lit candle on the chest
- The writing box with its lid open, and the chest with a drawer out
- Three seeds of the easel and the writing box side by side