---
title: "Photographic surfaces: scanned CC0 materials, 1024 procedural bakes, detail maps and no visible tiling"
mode: ui
createdAt: "2026-12-17T14:08:25Z"
source: manual
dependsOn: ["realism-you-can-see-score-every-flagship-demo-at-full-resolution-against-a-high-sample-reference-including-detail-and"]
---

## Summary

Give every surface photographic detail. Today the material catalog bakes each procedural texture at 64×64 (`DEFAULT_TEXTURE_SIZE` in `crates/simbiguity-render/src/catalog_material.rs`) and wood tiles every 2 m, about 3 cm per texel, so walls look blotchy and floors look painted. Games at the Flight Simulator / GTA VI level use photo-scanned materials at 2–4K with detail maps and anti-tiling. This plan adds a scanned CC0 material library shipped with the site, raises procedural bakes to 1024, and adds the shader features that hide repetition and add close-up detail.

## Key Decisions

- Ship free public-domain (CC0) scanned texture sets (albedo, normal, roughness, height, AO) as site assets. The engine crates stay dependency-free: scans are data loaded by the site, not code. Every asset is listed in a license manifest with source URL, license and checksum, checked by a repo rule.
- Assets are pre-processed by an xtask into mip chains in a GPU-compressed format (ETC2/ASTC on mobile, BC on desktop, chosen at load) inside a simple hand-written container, so no transcoder library is needed. Size is capped per demo by the existing `site/pkg-budget/` ratchet.
- Procedural materials stay (they are the fallback and are tunable by simulations such as weathering), but bake at 1024 by default, off the main thread.
- Add detail maps (a second, fine-scale normal/roughness layer), stochastic texture sampling to break tiling, and macro variation (low-frequency tint and roughness noise) in `pbr.frag`. Texture-unit pressure (14 of 16 used) is relieved by packing channels (normal XY + roughness + AO in one texture).

## Implementation

### 1. Asset pipeline

**New file**: `xtask/src/assets.rs`

Fetch (reusing `xtask/src/fit_material_fetch.rs`), verify checksum, downscale, build mips, compress and write the container plus the license manifest.

### 2. Loader

**New file**: `site/js/texture-assets.js`

Stream mips coarse-to-fine so a demo opens immediately and sharpens as data arrives.

### 3. Catalog resolution and baking

**File**: `crates/simbiguity-render/src/catalog_material.rs`

Raise the default bake to 1024 and let a catalog entry name a scanned set instead of a procedural recipe.

### 4. Shader detail

**File**: `site/js/shaders/pbr.frag`

Detail layer, stochastic sampling, macro variation, channel packing.

### 5. Apply to the house and flagship room

Use scans for plaster, wood floor, fabric, brass and stone; re-measure on the realism board.

## Reused existing code

- `crates/simbiguity-render/src/catalog_material.rs` (`MaterialCache`, catalog entries)
- `crates/simbiguity-texture/src/lib.rs` (procedural library, sizes up to 4096)
- `xtask/src/fit_material_fetch.rs` (CC0 download), `xtask/src/fit_material.rs` (fitting procedural materials to scans)
- `site/pkg-budget/` and `site/pkg-baseline.txt` (download size ratchet)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `catalog_default_texture_size` | >= 1024 | — | target | procedural bake size |
| `scanned_asset_manifest_complete` | 0 | — | required | assets without license and checksum |
| `house_detail_energy_vs_reference` | ≤ 0.5 | — | target | fraction of reference detail missing (realism board) |
| `first_frame_before_full_textures` | ≤ 2 s | — | advisory | demo usable before full-resolution mips arrive |

## Scenarios to Demonstrate

- Flagship room close-up of the wood floor and plaster wall, before and after
- Large floor seen from standing height with no visible tiling
- Slow connection: demo opens with coarse textures that sharpen