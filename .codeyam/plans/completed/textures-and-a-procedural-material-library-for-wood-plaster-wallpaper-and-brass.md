---
title: "Textures and a procedural material library for wood, plaster, wallpaper and brass"
mode: ui
createdAt: "2026-12-05T18:37:23Z"
source: manual
dependsOn: ["physically-based-materials-and-lights-in-real-units", "shared-material-catalog-one-cited-source-for-how-every-material-looks-moves-heats-and-sounds"]
---

## Summary

Flat colours cannot make an old house. This plan adds textures (UVs, mipmapped colour, roughness and normal maps) and a new zero-dependency crate, `simbiguity-texture`, that generates materials procedurally: wood grain, plaster, damask wallpaper, worn floorboards, brass patina. Procedural textures fit simbiguity's rules (no image libraries, deterministic, seeded) and are small to ship on a static site.

## Key Decisions

- **Recipes keyed by the shared material catalog.** Each procedural recipe is named by a `simbiguity-materials` id (`oak`, `brass`), and takes its base colour, roughness and metalness from that catalog entry, so the texture and every other system agree on what oak is. Don't keep a separate look table here.
- **Procedural first, images later.** Generators are seeded with `simbiguity-core`'s RNG, so the same seed gives bit-identical pixels. Tests pin pixel hashes.
- **Tileable by construction.** Noise is periodic over the tile, so wallpaper and floors repeat without seams.
- **Normal maps from height maps** with a Sobel filter, generated in Rust.
- **Textures upload once.** `Command::UploadTexture` sends RGBA8 pixels from WASM memory; mipmaps are generated on the GPU.
- **Mesh UVs and tangents.** Built-in shapes (`Mesh::cuboid`, `Mesh::cylinder`, `Mesh::sphere`) gain UVs; tangents are computed (MikkTSpace-compatible ordering) so normal maps light correctly.

## Implementation

### 1. Texture crate

**New file**: `crates/simbiguity-texture/src/lib.rs` (plus `noise.rs`, `wood.rs`, `plaster.rs`, `wallpaper.rs`, `metal.rs`, `normal.rs`)

Periodic value and gradient noise, fBm, domain warping; material generators returning colour, roughness and height layers.

### 2. UVs and tangents

**File**: `crates/simbiguity-render/src/mesh.rs`

### 3. Texture commands and material slots

**Files**: `crates/simbiguity-render/src/commands.rs`, `crates/simbiguity-render/src/decode.rs`, `crates/simbiguity-render/src/scene.rs`

`Material` gains optional `albedo_map`, `roughness_map`, `normal_map` texture ids.

### 4. Shader and executor

**Files**: `site/js/shaders/pbr.frag`, `site/js/shaders/mesh.vert`, `site/js/webgl2-executor.js`

### 5. A material gallery demo

**New file**: `site/demos/materials/index.html`

### 6. Register the new crate in the architecture

**File**: `crates/simbiguity/Cargo.toml`

- `simbiguity-texture` is an presentation (layer 4: may depend on `simbiguity-math` and other presentation crates, never on an engine). Add an umbrella feature `texture` (with its `std` pass-through) and a re-export in `crates/simbiguity/src/lib.rs`, and give it a `capabilities.toml`.

If the architecture plan (`architecture-that-stays-modular-documented-crate-layers-enforced-by-a-test`) has already landed, also add each crate to the layer table in `xtask/src/architecture_tests.rs` and to the diagram in `ARCHITECTURE.md`; the layering test fails until you do. If it hasn't landed yet, that plan registers the crate when it runs.

## Reused existing code

- `Rng` from `crates/simbiguity-core/src/rng.rs` (seeded randomness)
- FNV-1a hashing from `crates/simbiguity-circuits-wasm/src/golden.rs` for pixel hashes
- Mesh builders in `crates/simbiguity-render/src/mesh.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `noise_tiles_seamlessly` | 0 | ±1e-12 | required | left column vs right column + 1 period |
| `flat_height_gives_up_normal` | 1.0 | ±1e-9 | required | z component of the normal |
| `same_seed_same_pixels` | 1 | — | required | 1 = identical hashes across runs |
| `sphere_uv_tangents_are_orthonormal` | 0 | ±1e-6 | required | max |t·n| |
| `wood_512_generation_time` | ≤ 30 ms | — | advisory | WASM, one texture |

## Scenarios to Demonstrate

- Material gallery: oak, walnut, plaster, damask wallpaper, brass (new and tarnished), floorboards
- The same material with and without its normal map under a moving light
- Two seeds of the same wood: same character, different grain