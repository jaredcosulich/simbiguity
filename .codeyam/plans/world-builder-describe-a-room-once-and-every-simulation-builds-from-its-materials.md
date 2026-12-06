---
title: "World builder: describe a room once and every simulation builds from its materials"
mode: ui
createdAt: "2026-12-06T15:01:20Z"
source: manual
dependsOn: ["shared-material-catalog-one-cited-source-for-how-every-material-looks-moves-heats-and-sounds"]
---

## Summary

The goal is a game built on simbiguity whose world behaves like the real one. Today every system would have to be told separately about each surface: the renderer its colour, physics its collider and friction, the heat engine its thickness and conductivity, acoustics its absorption. That is slow to author and easy to get inconsistent. This plan adds a world builder, `simbiguity-world`: the game describes a room once ("a 5 × 4 m room, brick walls with lime plaster, oak floor, a glass window facing west, a brass lamp on an oak table") and the builder produces matching inputs for every system from the shared material catalog. Change the floor to marble and it looks, sounds, slides and feels colder accordingly, with no other edits.

## Key Decisions

- **One description, many outputs.** A world is rooms, surfaces (walls, floors, ceilings, with thickness), openings (doors, windows), objects (primitives or imported `.sbmesh` models) and lights. Each surface and object names a material id from `simbiguity-materials`. The builder turns it into a render scene, physics colliders with mass and friction, a thermal network of walls and rooms, an acoustic room with absorption, and the rooms and portals the whole-house rendering plan culls with.
- **A composition crate at the games layer.** `simbiguity-world` sits above the engines and presentation crates. It's the one place allowed to know about several engines, so the engines themselves never depend on each other. Update the architecture plan's layer table to name this "games and composition" layer.
- **One adapter per system, each behind a feature.** Render and physics adapters ship first, because those engines exist. The heat, acoustics, sky, weather and fluids adapters are added by the plans that create those engines, so this plan doesn't wait for all of them, and a game only compiles the systems it uses.
- **A plain-text world format, hand-parsed.** Following the puzzle crate's level format (`crates/simbiguity-circuits-puzzle/src/level_format.rs`): readable, diffable, and never panics on bad input. Models reference `.sbmesh` files from the Blender import plan, whose `.glb` material names map to catalog ids.
- **Deterministic.** The same description always builds bit-identical outputs, so worlds can be saved, shared and replayed.

## Implementation

### 1. The crate and the description

**New file**: `crates/simbiguity-world/src/lib.rs`

`#![no_std]` + `alloc`, a `WorldError` enum, and the world description types. Module docs explain the "describe once, simulate everywhere" idea.

### 2. Text format

**New file**: `crates/simbiguity-world/src/format.rs`

Parse and write the world format, with line-numbered errors and a fuzz test, modelled on the puzzle level format.

### 3. Render adapter

**New file**: `crates/simbiguity-world/src/render.rs`

Build a `Scene` from the description: meshes for surfaces and primitives, loaded models, and materials whose look comes from the catalog (procedural textures once the texture plan lands).

### 4. Physics adapter

**New file**: `crates/simbiguity-world/src/physics.rs`

Colliders for surfaces and objects, masses from catalog density × volume, and friction and bounciness from the catalog's pairs and finishes. Static room geometry uses the walkable-worlds mesh colliders once that plan lands, and a ground plane until then.

### 5. Adapter pattern for later engines

**File**: `crates/simbiguity/Cargo.toml`

Add a `world` umbrella feature, a `capabilities.toml`, and a short guide in the crate docs for adding an adapter. Add a matching "world adapter" step to the heat, acoustics, sky, weather and fluids plans, so each wires itself in when it lands.

### 6. Demo

A room on the site, built from a world file, with a material picker for the floor and walls. Changing a material visibly and audibly changes the room.

## Reused existing code

- `Scene` and `Material` in `crates/simbiguity-render/src/scene.rs`
- `World::add_ball` and the rigid-body setup in `crates/simbiguity-physics/src/world.rs`
- The parser style and fuzz tests in `crates/simbiguity-circuits-puzzle/src/level_format.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `table_top_mass_comes_from_its_material` | 12.5 kg | ±1e-9 | required | 0.5 × 0.5 × 0.05 m box of a 1000 kg/m³ test material |
| `room_reverb_time_from_its_surfaces` | 0.947 s | ±0.005 | required | 5 × 4 × 2.5 m room, absorption 0.1 everywhere: RT60 = 0.161 × 50 / 8.5 (acoustics adapter, added when that engine lands) |
| `wall_heat_flow_from_its_material` | 500 W | ±1e-9 | required | 4 × 2.5 m wall, 0.2 m thick, k = 1, ΔT = 10 K (heat adapter, added when that engine lands) |
| `same_description_builds_identical_worlds` | 0 differing bits | exact | required | determinism |
| `world_format_round_trips` | 0 differences | exact | required | parse → write → parse |

## Tests

- `one_material_flows_to_every_system`: an oak floor yields the catalog's oak colour in the render scene and oak's friction on its collider (and, once those adapters exist, oak's conductivity and absorption).
- `world_parser_never_panics_on_random_input`: fuzzed input returns errors, never panics.
- `unknown_material_is_a_clear_error`: a description naming a material not in the catalog fails with its line number and the nearest known id.

## Scenarios to Demonstrate

- A small study built from a world file: brick and plaster walls, an oak floor, a west window, a lamp on a table
- The same room with the floor switched from oak to marble: shinier, louder, more slippery
- A world file shown next to the room it builds