# Conventions

Every simbiguity crate measures the world the same way, so a room built for
the renderer can be handed to physics or acoustics without converting
anything. This page is the whole list.

## Units: SI throughout

| Quantity    | Unit             | Note                                         |
| ----------- | ---------------- | -------------------------------------------- |
| length      | metre (m)        | a door is about 0.9 m × 2.0 m                |
| mass        | kilogram (kg)    |                                              |
| time        | second (s)       |                                              |
| temperature | kelvin (K)       | internally; show °C or °F only at the edges  |
| angle       | radian (rad)     | degrees only in user-facing text             |
| area        | m²               | e.g. `TriMesh::area`                         |
| volume      | m³               | e.g. `TriMesh::signed_volume`                |

Numbers are `f64` in every engine. The renderer narrows to `f32` only at
the GPU boundary.

## Axes: right-handed, Y up, −Z forward

```text
            +Y (up)
             │
             │
             │
             o────────── +X (right)
            ╱
           ╱
         +Z (toward you; forward is −Z)
```

Stand at the origin looking down −Z: +X is to your right and +Y is up.
`X × Y = Z` (right-handed). This is the frame of WebGL and glTF, so models
imported from Blender's `.glb` need no axis swap. The floor of a room is
`y = 0`.

## Winding: counter-clockwise front faces

Seen from the side a surface faces, a triangle's corners `a → b → c` run
counter-clockwise, so `(b − a) × (c − a)` points the way its normal does.

- Closed solids (box, cylinder, sphere, capsule) face **outward**: their
  normals point away from their centroid, and their signed volume is
  positive.
- A room shell, seen from inside, faces **inward**: its signed volume is
  negative, which is how a program can tell.

## Time steps and randomness

- **Fixed time steps.** Every simulation advances by a fixed `dt` in
  seconds, never by wall-clock time, so the same inputs give the same
  states.
- **Seeded randomness.** Randomness comes only from an explicitly seeded
  RNG (`simbiguity-core`), never from a global or the clock. Same seed,
  same steps: bit-identical results (puzzle checks, undo, replay and tests
  depend on it).

## Where it is checked

| Convention                                | Test                                                                 |
| ----------------------------------------- | -------------------------------------------------------------------- |
| Builders face outward, counter-clockwise  | `every_builder_faces_outward` in `crates/simbiguity-geometry/src/shapes.rs` |
| A room faces inward                       | `room_shell_faces_inward` in `crates/simbiguity-geometry/src/room.rs` |
| Areas and volumes are in m² and m³        | `unit_cube_has_area_six`, `unit_cube_encloses_one_cubic_metre`, `room_shell_area_per_material` |
| Distances along a ray are metres          | `ray_hits_unit_cube_four_and_a_half_metres_away` in `crates/simbiguity-geometry/src/bvh.rs` |
| The renderer draws the shared shapes      | `render_meshes_unchanged_by_the_move` in `crates/simbiguity-render/src/mesh.rs` |
| Determinism                               | each engine's replay tests, and `bvh_matches_brute_force`            |

The shared types themselves (`TriMesh`, `Aabb`, `Ray`, `Transform`, `Bvh`)
live in [`crates/simbiguity-geometry`](crates/simbiguity-geometry).
