---
title: "Import Blender models as glb into a compact simbiguity mesh format"
mode: backend
createdAt: "2026-12-05T18:37:23Z"
dependsOn: ["shared-geometry-and-conventions-one-mesh-every-engine-and-the-renderer-accept"]
source: manual
---

## Summary

Beautiful rooms need modelled furniture, mouldings and fittings that no one should build in code. This plan lets artists model in Blender and export `.glb`, then imports it through an `xtask` command into a compact simbiguity mesh format (`.sbmesh`) that the renderer loads. The engine crates stay dependency-free: the glTF reader lives in the xtask, also hand-written.

## Key Decisions

- **Decode into the shared geometry crate.** The `.sbmesh` decoder lives in `simbiguity-geometry` and produces a `TriMesh` with per-triangle material ids, so the renderer, physics and acoustics all read the same imported file.
- **Material names map to the shared catalog.** A `.glb` material named after a `simbiguity-materials` id (`oak`, `brass`) is stored as that id in the `.sbmesh`, so imported models take their look, friction, heat and sound from the catalog. Unknown names are reported, with the nearest known id, and keep their glTF factors as a fallback.
- **Import offline, not at runtime.** `cargo run -p xtask -- import-mesh in.glb out.sbmesh` does the parsing. The browser only loads a simple binary format, so the game stays small and fast.
- **A minimal glTF subset.** Binary `.glb`, triangle meshes, positions, normals, UV0, indices, node transforms, and PBR metallic-roughness material factors. Anything else is reported clearly and skipped.
- **A hand-written JSON reader** in the xtask, small and tested, keeping the zero-dependency rule.
- **`.sbmesh` is documented and versioned** (magic, version, little-endian arrays), decoded by `simbiguity-render` with the same error style as `decode.rs`.

## Implementation

### 1. glTF reader and importer

**New files**: `xtask/src/json.rs`, `xtask/src/gltf.rs`, `xtask/src/import_mesh.rs`
**File**: `xtask/src/main.rs` (new `import-mesh` subcommand)

### 2. Mesh format

**New file**: `crates/simbiguity-render/src/sbmesh.rs`

Encode (used by the xtask) and decode (used at runtime) for `Mesh` plus material factors; errors for bad magic, version, and lengths.

### 3. Loader in the browser

**File**: `site/js/simbiguity-render.js`

Fetch `.sbmesh`, pass the bytes into WASM, register the mesh.

## Reused existing code

- `Mesh` from `crates/simbiguity-render/src/mesh.rs`
- `DecodeError` style from `crates/simbiguity-render/src/decode.rs`
- xtask command structure in `xtask/src/main.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `cube_glb_imports_24_vertices_12_triangles` | 12 | — | required | triangles in a flat-shaded cube |
| `sbmesh_round_trips` | 0 | ±0 | required | byte difference after encode → decode → encode |
| `bad_magic_is_an_error` | 1 | — | required | 1 = `BadMagic` returned |
| `chair_sbmesh_size` | ≤ 200 KB | — | advisory | typical furniture piece |

## Scenarios to Demonstrate

- A Blender-modelled chair imported and lit with PBR materials
- A `.glb` with an unsupported feature (skinning) imported with a clear warning
- A corrupt `.sbmesh` failing with a readable error, not a crash