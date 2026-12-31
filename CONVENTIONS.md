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
- **Determinism contract.** Every browser bridge crate exports
  `<engine>_fingerprint`, `<engine>_det_probe(scenario, seed, steps) -> u64`,
  and `<engine>_det_replay(scenario, seed, steps, k) -> u64`, backed by
  `simbiguity_core::determinism::Fingerprint` (canonical byte-wise FNV-1a 64
  with canonicalised NaNs and distinct `-0.0`) and a per-bridge
  `determinism.toml` golden verified natively and in Node against both
  scalar and SIMD WebAssembly builds.

## Adding a new engine

Start every new engine with one command:

```sh
cargo xtask new-engine <name> [--title "<Title>"] [--blurb "<one line>"] [--dry-run]
```

(`cargo run -p xtask -- new-engine …` is identical; `.cargo/config.toml` defines the `xtask` alias.)

**Name rules.** `<name>` must match `^[a-z][a-z0-9]{1,23}$` (lowercase ASCII letters and digits only — no hyphens or underscores, which collide with `-wasm`/`-view` suffixes and `<name>_` export prefixes), must not be a reserved layer word (`core`, `math`, `render`, `view`, `wasm`, `anim`, `plot`), and must not already exist.

**What it generates.**

- Engine crate `crates/simbiguity-<name>/`: `#![no_std]` crate with workspace-inherited publish metadata, `src/lib.rs` (starter 1D drift-plus-jitter particle implementing `Simulation` and `Snapshot`, plus a runnable `//! # Quickstart` doctest), `src/error.rs`, `src/tests.rs` (learner-facing `///` tests), `capabilities/<name>-starter-model.toml`, `timing-inventory.toml`, `examples/<name>_quickstart.rs`, and generated `README.md`.
- Bridge crate `crates/simbiguity-<name>-wasm/`: `cdylib`/`rlib` bridge exporting `<name>_abi_version`, `<name>_last_error_ptr`/`_len`, `<name>_new`, `<name>_free`, `<name>_step`, `<name>_fingerprint`, `<name>_readouts`, `<name>_text_ptr`, native unit tests, and generated C header `include/simbiguity_<name>.h`.
- Browser and demo files: `site/js/engines/<name>.js` (plus generated `<name>.exports.js` and `<name>.test.js`), `site/integration/<name>-wasm.test.js`, `site/demos/<name>/index.html`, `demo.js`, `demo.toml`.
- Per-entry registry files: `changelog.d/<name>.md` and `site/pkg-budget/simbiguity_<name>_wasm.txt` (starter 60 000 B scalar/SIMD budget).

**How central lists are handled.**

- *Derived from the tree* (never edited): `bridges` in `scripts/build-site.sh`, `ALL_SITE_BRIDGES` in `repo-rules/src/check_budgets_tests.rs`, workspace membership (`members = ["crates/*", …]`), and `realtime_budget_crates`.
- *Regenerated in-process*: `site/js/engines/<name>.exports.js`, `crates/simbiguity-<name>-wasm/include/simbiguity_<name>.h`, `api/*.txt`, `crates/simbiguity-<name>/README.md`, `README.md`, `CHANGELOG.md`, and `site/demos/manifest.json`.
- *Edited in sorted position* (guarded by `repo-rules` sorted-list tests): `LAYER_TABLE` in `repo-rules/src/layers.rs`, `ARCHITECTURE.md` diagram and layer table cells, `crates/simbiguity/Cargo.toml` (`[features]`, `std`, `[dependencies]`), `crates/simbiguity/src/lib.rs`, and `site/docs/browser-api.md`.

**What the author still does.** Replace the starter drift-plus-jitter model with the engine's real physics, tighten the starter WASM size budget in `site/pkg-budget/simbiguity_<name>_wasm.txt` after the first `scripts/build-site.sh` run, capture `site/demos/<name>/thumb.png`, and update the capability model card text.

**Idempotency and rollback.** `new-engine` validates every target path and registry entry before touching disk and computes all edits in memory (`--dry-run` prints the full plan without writing). Running it twice refuses with `already exists: …` and leaves the working tree byte-for-byte unchanged; if a write fails partway, every previously written file is restored.

## Where it is checked

| Convention                                | Test                                                                 |
| ----------------------------------------- | -------------------------------------------------------------------- |
| Builders face outward, counter-clockwise  | `every_builder_faces_outward` in `crates/simbiguity-geometry/src/shapes.rs` |
| A room faces inward                       | `room_shell_faces_inward` in `crates/simbiguity-geometry/src/room.rs` |
| Areas and volumes are in m² and m³        | `unit_cube_has_area_six`, `unit_cube_encloses_one_cubic_metre`, `room_shell_area_per_material` |
| Distances along a ray are metres          | `ray_hits_unit_cube_four_and_a_half_metres_away` in `crates/simbiguity-geometry/src/bvh.rs` |
| The renderer draws the shared shapes      | `render_meshes_unchanged_by_the_move` in `crates/simbiguity-render/src/mesh.rs` |
| One room mesh drawn and collided with     | `crates/simbiguity/examples/shared_room_mesh.rs` (wired into `crates/simbiguity/tests/examples.rs`) |
| Determinism                               | `every_bridge_has_a_determinism_contract`, per-bridge `determinism_golden_matches`, and `site/integration/determinism.test.js` |
| New-engine scaffold obeys repo rules      | `new_engine_scaffold_passes_repo_rules_in_temp_tree` in `xtask/src/new_engine_tests.rs` |

The shared types themselves (`TriMesh`, `Aabb`, `Ray`, `Transform`, `Bvh`)
live in [`crates/simbiguity-geometry`](crates/simbiguity-geometry).
