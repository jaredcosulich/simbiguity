---
title: "Render a whole house: first-person camera, frustum and portal culling, level of detail"
mode: ui
createdAt: "2026-12-05T20:11:28Z"
source: manual
---

## Summary

A walkable house has many rooms, hundreds of objects and dozens of lights, seen from anywhere. simbiguity's renderer draws every node every frame and only has an `OrbitCamera` (`crates/simbiguity-render/src/camera.rs`). This plan adds what free movement needs: a first-person camera, frustum culling, room-and-portal visibility (only draw rooms you can see through doorways), light culling, and level-of-detail, so the house stays at 60 frames per second on an ordinary laptop.

## Key Decisions

- **`FirstPersonCamera`** with yaw/pitch, field of view, and an optional subtle head-bob that is off by default (motion comfort).
- **Rooms and portals.** A level is cells (rooms) joined by portal polygons (doorways, windows). Visibility recurses through portals clipped to the view frustum: the classic technique for indoor scenes, cheap and exact.
- **Per-cell light lists.** A light only shades the cells it can reach through portals, which also keeps the 8-lights-per-draw limit from the PBR plan comfortable.
- **LOD by screen size** for imported meshes (the glb importer can emit simplified levels).
- **All decisions in Rust;** JS still only replays commands.

## Implementation

### 1. Camera

**File**: `crates/simbiguity-render/src/camera.rs`

### 2. Culling and portals

**New files**: `crates/simbiguity-render/src/cull.rs`, `crates/simbiguity-render/src/portals.rs`
**File**: `crates/simbiguity-render/src/scene.rs` (cells, portals, per-node bounds)

### 3. LOD

**File**: `crates/simbiguity-render/src/scene.rs` (LOD chains on nodes)

## Reused existing code

- `Aabb` and `Ray` in `crates/simbiguity-render/src/pick.rs`
- `Scene` and `Node` in `crates/simbiguity-render/src/scene.rs`
- `OrbitCamera` in `crates/simbiguity-render/src/camera.rs` as the pattern

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `box_behind_camera_is_culled` | 0 | — | required | draws emitted |
| `room_behind_closed_door_is_not_drawn` | 0 | — | required | |
| `room_seen_through_doorway_is_drawn` | 1 | — | required | |
| `portal_culling_matches_brute_force_visibility` | 0 | — | required | missed visible nodes over 1,000 seeded views |
| `ten_room_house_frame_time` | ≤ 10 ms | — | advisory | 1080p, mid-range laptop |

## Scenarios to Demonstrate

- Walk through a ten-room test house at a steady frame rate
- Debug view: rooms drawn, portals traced, lights per room
- A door closing removes the room behind it from the draw list