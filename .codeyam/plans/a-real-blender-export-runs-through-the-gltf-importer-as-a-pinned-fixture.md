---
title: "A real Blender export runs through the glTF importer as a pinned fixture"
mode: backend
createdAt: "2026-12-26T22:44:49Z"
source: manual
---

## Summary

The glTF importer (`cargo xtask import-mesh`) has only ever read files that this repo generated itself (obs-ca90392c55b1). The three sample models in `assets/models/` (cube, chair and skinned) are written by `xtask/src/glb_write.rs` because "this machine has no Blender". Every importer test builds its glTF in memory the same way. So nothing shows that a real Blender export survives the importer. That leaves Blender's quirks untested: its Y-up conversion node, its `KHR_materials_*` extensions, multiple primitives per mesh, interleaved or sparse accessors, and its `asset.generator` string. The demo shows synthetic models only. This plan adds a small, licence-clean, real Blender-exported `.glb` as a committed fixture, plus a file-reading importer test that pins what it produces, and it shows that model in the importer demo.

## Investigation

- **The importer:** `xtask/src/import_mesh.rs` converts a glTF scene graph to `.sbmesh` and skips unsupported features with warnings. The parser is `xtask/src/gltf.rs`.
- **The samples:** `assets/models/cube.glb` (about 1.7 KB), `assets/models/chair.glb` (about 26 KB) and `assets/models/skinned.glb` (about 2.8 KB). The header of `xtask/src/glb_write.rs` explains that they are generated in code.
- **The tests:** `xtask/src/import_mesh_tests.rs` and `xtask/src/main_tests.rs` (around lines 94–140) use in-memory `glb_write` documents only.
- **Real models arrive through another path that keeps no glTF:** `xtask/src/import_cc0_models.rs` fetches Poly Haven CC0 glTF into `site/models/*.sbmesh`. It records provenance in `.import.txt` files and in a manifest with licence and SHA-256, but the source glTF is not kept. So that path never pins importer behaviour on a real export either.
- **Constraints:** the package size limit in `repo-rules/src/publish_files.rs`, and asset ownership rules in `repo-rules/src/test_ownership_tests.rs`.

## Key Decisions

- **Source a real Blender export; do not fake one.** The build machine has no Blender, so it fetches a small CC0 model whose `asset.generator` names the Khronos glTF Blender I/O exporter. Candidates are the Khronos glTF-Sample-Assets entries marked CC0 or CC-BY 4.0 that were exported from Blender, or a Poly Haven model's glTF. Keep it under about 100 KB, and record the URL, licence, generator string and SHA-256 next to it. If no fetch is possible from the build machine, stop and report it. Do not substitute a generated file, which would repeat the gap this plan closes.
- **Pin observed values, not guessed ones.** Run the importer on the fixture once, read off the vertex count, triangle count, material slots and warnings, and pin those numbers. The table below gives the shape of the checks, not values to hard-code before they are observed.
- **The importer changes only if the fixture exposes a bug.** If a real export trips the importer (for example a missing Y-up handling or an unhandled extension), fix it in this plan, because that is the point of the fixture. Report each such fix in the plan's Review.

## Implementation

### 1. The fixture

**New file**: `assets/models/blender/<name>.glb`

**New file**: `assets/models/blender/<name>.import.txt`

The `.import.txt` holds the source URL, licence, `asset.generator`, Blender version and SHA-256, in the same shape as the CC0 pipeline's provenance files.

### 2. File-reading importer test

**File**: `xtask/src/import_mesh_tests.rs`

- `blender_export_imports_with_pinned_counts`: reads the fixture from disk, imports it, and asserts the vertex, triangle and material counts, the up axis (the bounding box's tallest extent is on +Y), and that the warning list matches the exact expected list.
- A second test asserts that the provenance file's SHA-256 matches the bytes.

### 3. Show it

**Files**: the importer demo under `site/` that lists imported models

Add the Blender model beside the synthetic ones, labelled as a real Blender export.

## Reused existing code

- `xtask/src/import_mesh.rs` and `xtask/src/gltf.rs`
- The provenance format of `xtask/src/import_cc0_models.rs` (`.import.txt`)
- The existing tests in `xtask/src/import_mesh_tests.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `blender_export_imports_with_pinned_counts` | ≥ 1 | — | required | materials imported; pin exact counts once observed |
| `blender_fixture_provenance_matches_bytes` | 0 | — | required | SHA-256 mismatches |

## Scenarios to Demonstrate

- The importer demo shows the Blender model upright, with its materials.
- The import report lists the real-export warnings, if any.