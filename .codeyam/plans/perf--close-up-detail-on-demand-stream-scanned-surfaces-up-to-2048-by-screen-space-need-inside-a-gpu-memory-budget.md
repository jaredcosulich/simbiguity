---
title: "perf -- Close-up detail on demand: stream scanned surfaces up to 2048 by screen-space need, inside a GPU memory budget"
mode: ui
createdAt: "2026-12-21T21:10:28Z"
prefix: "perf"
order: 23
source: manual
---

## Summary

When you open the flagship room or the house, the scanned wood floor, plaster and stone show up within about a tenth of a second as soft 64-pixel versions, and the textures sharpen to their full size as you walk up to them. Today every scanned surface stops at 512 × 512, which spreads one texel over about 4 mm of floorboard. The floor and walls stay soft however close you get. This plan streams sharper versions only for the surfaces that need them: up to 2048 × 2048 for the floor, walls and stone when you stand close, and smaller sizes for things that are far away or small on screen. A fixed GPU-memory budget keeps phones and integrated GPUs safe. Distant surfaces never download the large files. A stable camera always ends on the same picture, however slowly or out of order the data arrives.

## Key Decisions

- **Rust decides, JS fetches.** A new pure planner in `simbiguity-render` turns (scene nodes, camera, render size, texture bindings, memory budget) into one requested tier per binding. Each tier is a power of two from 64 to 2048. JS only fetches bytes and uploads them where the planner says. This follows "logic stays in Rust". The planner advances on encoded frames, never on wall-clock time, so its decisions are deterministic.
- **Screen-space need from texel density.** A binding's tile covers `tile_metres` (`TextureBinding::tile_metres`). At distance `d`, with vertical field of view `fov_y` and render height `H` pixels, one pixel covers `2·d·tan(fov_y/2)/H` metres. The texels needed across one tile are `need = tile_metres · H / (2·d·tan(fov_y/2))`. The planner requests the smallest power of two that is at least `need`, clamped to [64, the asset's top tier]. `d` is the closest distance from the eye to the world AABB of any visible node whose `Material::maps.albedo` is that binding's albedo id. AABBs come from the existing `mesh_bounds` cache. The planner ignores grazing angle, so its estimate is conservative and errs sharp.
- **Hand-computed anchors.** These use flagship `fov_y = 58°` (`tan 29° = 0.55431`) and `H = 1800` (900 CSS px × DPR 2), so one pixel covers 6.159e-4·d m.
  - Wood floor (`tile_metres = 2.0`) at d = 1.6 m, the floor beside your feet: need = 2029, so tier 2048.
  - The same floor at 4 m: need = 812, so tier 1024. At 10 m: 325, so tier 512.
  - Fabric (`tile_metres = 0.25`) at 1 m: need = 406, so tier 512.

  Fabric and brass have small tiles and never need 2K in practice. So **2048 ships only for plaster, wood-floor and stone**, and fabric and brass top out at 1024. The data, not taste, picks this.
- **GPU memory budget, counted in Rust.** BC3 and ASTC 4×4 cost 1 byte per texel, and a full mip chain costs 4/3 of that. Each material has two maps at tier T plus the 256² detail chain (87,376 B). That gives 786,416 B at T = 512, 2,883,568 B (2.75 MiB) at 1024, and 11,272,176 B (10.75 MiB) at 2048.
  - The flagship worst case is three materials at 2K plus two at 1K: 37.75 MiB.
  - Default budgets are 48 MiB on desktop with compressed formats, 16 MiB on mobile, and ×4 cost when the BC3→RGBA8 JS decode fallback runs. The fallback therefore settles around 1024 at most.
  - When requests overflow the budget, the planner demotes the binding with the smallest `need` first and breaks ties by ascending binding index. The demotion order is total and deterministic.
- **Hysteresis by frame count, not time.** A binding is promoted on the first planner frame where `need` exceeds its resident tier. It is demoted only after 30 consecutive planner frames with `need ≤ tier/2`, so walking back and forth does not thrash downloads. Demotions forced by the budget happen at once.
- **Final-image determinism.** Requested tiers are a pure function of the camera path and budget. Network order only changes *when* a level lands. The page sets `data-surfaces-settled="1"` once every requested tier is resident. At that point the resident texture bytes are a pure function of the asset files and the requested tiers, so settled frames do not depend on network order. Captures, the realism board and puzzle checks must wait for that new settled flag.
- **Two files per asset, not one huge one.** The existing `<id>.<fmt>.sbtex` (64→512, 786,816 B) stays as it is, so first paint costs the same. A new `<id>.<fmt>.hi.sbtex` holds only the 1024 levels, and then the 2048 levels where shipped, in the same v1 container. It is fetched only when the planner first asks for ≥ 1024. The 1024 level comes first in that file, so a 2K request sharpens in two steps.
  - Repo growth: 1024 hi files for the 5 room materials in BC3 + ASTC add 10 × 2.0 MiB. 2048 levels for plaster, wood-floor and stone in BC3 only add 3 × 8 MiB. ETC2 and mobile stay at ≤ 1024 because the 16 MiB budget cannot hold 2K anyway. That is about 44 MiB, every file ratcheted in `site/pkg-budget/assets/scanned_materials.txt`.
- **Allocate once, fill coarse to fine.** Today each tier deletes the GPU texture and re-uploads the whole chain (`replaceGlTexture` / `replaceWgpuTexture`), 5 times per channel. A 2K re-upload would mean 11 MB in one frame. Instead, the executors gain an allocate-at-target texture: WebGL2 `texStorage2D` with `TEXTURE_BASE_LEVEL` clamped, and WebGPU `mipLevelCount` with a `baseMipLevel` view. Levels are written finest-last with `compressedTexSubImage2D` / `writeTexture`. Uploads are paced at ≤ 4 MiB per frame, so a 2K level spans at most two frames.
- **Follow-ups (not in this milestone):** forest/landscape instance sets and terrain as planner inputs, deflate-raw hi files via the native `DecompressionStream`, a service-worker cache, and per-face anisotropy-aware need.

## Implementation

### 1. Texture residency planner (Rust, pure, deterministic)

**New file**: `crates/simbiguity-render/src/texture_residency.rs`

- `pub struct ResidencyBudget { bytes: u64, bytes_per_texel_x4: u32 }`. Compressed formats use 4 (1 B/texel), and RGBA8 decode uses 16.
- `pub fn tier_bytes(tier: u32, detail: u32, budget: &ResidencyBudget) -> u64`.
- `pub fn texel_need(tile_metres: f64, distance_m: f64, fov_y: f64, height_px: u32) -> f64`.
- `pub struct TextureResidency` holds per-binding `requested_tier`, `low_need_frames`, and `max_tier` (read from the binding). It has:
  - `step(&mut self, scene: &Scene, eye: Vec3, fov_y: f64, height_px: u32, bindings: &[TextureBinding], budget: &ResidencyBudget) -> &[u32]`. It computes need per binding from node AABBs, applies hysteresis, then applies budget demotion (smallest need first, then binding index).
  - `settled_target_bytes()`.

Use `crate::mesh_bounds` for the AABBs. Add `max_tier: u32` to `TextureBinding` in `crates/simbiguity-render/src/scanned_material.rs` and emit it in `format_texture_bindings_json` as `"maxTier"`: 2048 for plaster, wood-floor and stone, 1024 for fabric and brass, and 512 for bark, foliage and conifer. Register the module in `crates/simbiguity-render/src/lib.rs`.

Each test below gets a `///` worked example.
- `texel_need_wood_floor_at_standing_height`: 2029 ± 1 → tier 2048.
- `texel_need_wood_floor_at_four_metres`: 812 → 1024.
- `fabric_close_up_needs_only_512`.
- `budget_demotes_smallest_need_first`: three 2K requests with a 24 MiB budget give `[2048, 2048, 512]`, totalling 23,330,768 B ≤ 25,165,824 B.
- `demotion_waits_thirty_frames`.
- `same_camera_path_gives_identical_tiers`.

### 2. Bridge exports for the planner

**File**: `crates/simbiguity-render-wasm/src/flagship.rs`

`Flagship::encode` calls `TextureResidency::step` with the camera already used by `encode_frame` (fov 58°, render height). New C-ABI exports go in `crates/simbiguity-render-wasm/src/flagship_assets.rs`:
- `render_flagship_texture_needs_ptr(handle) -> *const u32` and `render_flagship_texture_needs_len(handle) -> i32`, one tier per binding in binding order.
- `render_flagship_set_texture_budget(handle, bytes_lo: u32, bytes_hi: u32, bytes_per_texel_x4: u32)`.

Mirror these as `house_texture_needs_ptr/len` and `house_set_texture_budget` in `crates/simbiguity-house-wasm/src/house.rs`, beside `house_texture_bindings_len`. Use only the C-mappable types in `repo-rules/src/bridge_headers.rs`. Regenerate with `cargo run -p xtask -- headers` and `-- exports`. Native unit tests call the exports directly.

### 3. 1024/2048 hi containers in the asset pipeline

**File**: `xtask/src/assets.rs`

- Add `SCANNED_HI_SIZE: u32 = 2048` and `SCANNED_MID_SIZE: u32 = 1024`, plus a per-spec `max_tier` on `ScannedAssetSpec` in `xtask/src/assets_manifest.rs`.
- Fetch 2k Poly Haven PNG sources when `max_tier == 2048`. To do that, generalise `extract_polyhaven_1k_png_url` in `xtask/src/fit_material_fetch.rs` to `extract_polyhaven_png_url(json, key, "1k" | "2k")`, keeping a 1k wrapper. Record the new source sha256s in the manifest.
- Build the chain once from the largest source with the existing linear-light `build_mip_chain` (normal-XY aware). Write the levels > 512 into `<id>.<fmt>.hi.sbtex`, 1024 first, through `encode_sbtex_bundle`. The ≤ 512 file must stay byte-identical, which the `assets --check` checksums prove.
- Append ratchet rows to `site/pkg-budget/assets/scanned_materials.txt`.

The repo-rule `audit_scanned_assets` (`repo-rules/src/scanned_assets.rs`) already requires a license and checksum for every container. Extend its file pattern to `*.hi.sbtex`.

### 4. Allocate-once streamed textures in both executors

**File**: `site/js/gl-ops.js`

Add `allocateStreamedCompressedTexture(gl, formatTag, srgb, topWidth, levelCount)` using `texStorage2D`, and `writeStreamedLevel(gl, tex, level, mip)` using `compressedTexSubImage2D`, which moves `TEXTURE_BASE_LEVEL` down when a finer level lands.

Expose these in `site/js/webgl2-executor.js` as `allocateStreamedTexture(id, formatTag, srgb, topDim, levels)`, `writeStreamedLevel(id, level, mip)` and `releaseStreamedTexture(id, keepTopDim)`. Give `site/js/webgpu-executor.js` the same three methods, backed by new helpers in `site/js/wgpu-resources.js`: `device.createTexture({ mipLevelCount })`, `queue.writeTexture` per level, and a cached view whose `baseMipLevel` follows the finest written level.

Executors stay dumb replay: no tier logic. The node tests in `site/js/webgl2-executor.test.js` and `site/js/webgpu-executor.test.js` check that a 64→2048 fill makes exactly one allocation per channel and no `deleteTexture` calls.

### 5. Demand-driven streamer in the site loader

**File**: `site/js/texture-assets.js`

- Extend `STREAM_TIERS` to 2048 and the `maxMip` clamp in `surfaceOptionsFromHash` to 2048.
- Add `createTextureResidency(exec, bindings, options)`. Each frame it receives the planner's `needs` array and:
  - opens `.hi.sbtex` fetches only for bindings whose request is ≥ 1024, aborting them through `AbortController` if the request drops before they arrive;
  - allocates at the requested top tier and writes levels finest-last at ≤ 4 MiB per frame;
  - keeps the ≤ 512 bytes in memory so a demotion re-allocates without a network trip;
  - sets two new body dataset flags, surfacesSettled and surfaceBytes, through `site/js/surface-controller.js`.

  The existing `streamSceneMaterials` stays as the coarse 64→512 path for demos without a planner (forest, landscape).
- Wire `needs` from the worker reply in `site/demos/flagship-room/room-worker.js` / `room-worker-client.js` and from `site/js/house-bridge.js`. Pass `pickTextureFormat`'s `uploadMode` so the budget uses ×4 for the decode fallback.
- Update `formatSurfaceReadout` to show the resident tiers and MiB, for example `CC0 2048/1024px · 24.1 MiB (BC3)`.

Node tests in `site/js/texture-assets.test.js` use a fake fetch with shuffled chunk order and check:
- the final `writeStreamedLevel` byte hashes are identical across orders;
- a request that drops to 512 aborts its hi fetch;
- uploads stay ≤ 4 MiB per frame.

### 6. Browser measurements: speed, realism and determinism guards

**New file**: `scripts/browser-bench/texture-stream.js`

This drives the flagship room through the existing real-GPU runner (`scripts/browser-bench/walk-runner.js`, `launchRealGpuBrowser`). It:
- records the time from the first presented frame to the first scanned 64px tier (`surfaceTier` ≥ 64 with `surfaceFormat` ≠ `procedural`);
- records the worst rAF interval during a 2K promotion;
- records the settled resident bytes;
- runs a close-up floor pose with `slowTex=0` and with `slowTex=96`, and compares the settled pre-tonemap HDR (`readPreTonemapHdr`) after TAA is disabled for the capture;
- compares close-up high-frequency detail energy against a 2K reference still, using the realism-board metric from the photographic-surfaces work.

Add the cases to `site/integration/flagship-scorecard.test.js`.

## Reused existing code

- `site/js/texture-assets.js` (`streamSbtexBundle`, `streamSceneMaterials`, `surfaceOptionsFromHash`, `formatSurfaceReadout`) and `site/js/sbtex-decode.js` (`parseSbtexHeader`, `extractTierMips`, `pickTextureFormat`, `decodeBc3ToRgba`), all from the completed plan `photographic-surfaces-scanned-cc0-materials-1024-procedural-bakes-detail-maps-and-no-visible-tiling`.
- `site/js/surface-controller.js` (`createSurfaceController`, the `#r-surfaces` readout and `data-surface-*` flags).
- `site/js/gl-ops.js` (`createCompressedTexture`, `probeGlCompressedFormats`), `site/js/wgpu-resources.js` (`createWgpuCompressedTexture`), and the executors' `supportedCompressedFormats` / `uploadCompressedTexture`.
- `crates/simbiguity-render/src/scanned_material.rs` (`TextureBinding`, `ScannedSet::tile_metres`, `format_texture_bindings_json`), `crates/simbiguity-render/src/frame.rs` (`encode_frame`, mesh-bounds cache), and `crates/simbiguity-render-wasm/src/flagship_assets.rs` (`render_flagship_texture_bindings_ptr`).
- `xtask/src/assets.rs`, `xtask/src/assets_compress.rs` (`build_mip_chain`, `encode_sbtex_bundle`, BC3/ETC2/ASTC encoders), `xtask/src/fit_material_fetch.rs`, `repo-rules/src/scanned_assets.rs` (`audit_scanned_assets`, `audit_asset_budgets`).
- `scripts/browser-bench/walk-runner.js` and `site/integration/flagship-scorecard.test.js`. These build on the queued `perf--scorecard-judges-the-picture-black-frozen-blurry-and-speckled-frames-caught-by-the-real-gpu-walk-runner`, whose blurry-frame check should start reading the new settled flag, and are complementary to `perf--real-rooms-everywhere-the-box-room-demos-get-furnished-finished-rooms-from-the-prop-kit`, whose rooms become new planner inputs for free.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `texel_need_wood_floor_at_standing_height` | 2029 | ± 1 | required | 2.0 m tile, d = 1.6 m, fov 58°, H = 1800, requests tier 2048 |
| `texel_need_wood_floor_at_four_metres` | 812 | ± 1 | required | requests tier 1024 |
| `budget_demotes_smallest_need_first` | 23330768 | 0 | required | bytes for tiers [2048, 2048, 512] under a 24 MiB budget |
| `same_camera_path_gives_identical_tiers` | 0 | 0 | required | differing tier entries across two runs of one camera path |
| `streamed_fill_allocates_once_per_channel` | 1 | 0 | required | allocations per channel for a 64→2048 fill; 0 `deleteTexture` |
| `settled_bytes_identical_across_chunk_orders` | 0 | 0 | required | differing uploaded-level hashes across shuffled network orders |
| `scanned_asset_manifest_complete` | 0 | — | required | hi containers without license/checksum |
| `first_scanned_tier_after_first_frame_ms` | ≤ 100 | — | target | scanned 64px visible after first frame, reference Mac |
| `hi_tier_promotion_max_frame_ms` | ≤ 33.4 | — | target | worst rAF interval while a 2K level uploads (no visible hitch) |
| `flagship_settled_texture_mib` | ≤ 48 | — | target | resident streamed material bytes, desktop compressed budget |
| `flagship_closeup_detail_energy_vs_2k_reference` | ≥ 0.9 | — | target | realism guard: close-up floor keeps 2K detail after settle |
| `settled_hdr_diff_fast_vs_slow_link` | ≤ 0.002 | — | advisory | mean abs pre-tonemap difference, TAA off, slowTex 0 vs 96 |
| `flagship_far_view_hi_bytes_fetched` | 0 | — | target | speed guard: a whole-room view at 10 m never fetches `.hi.sbtex` |

## Scenarios to Demonstrate

- The flagship room on a fresh load: soft scanned 64px surfaces almost at once, then sharpening as the stream lands, with the readout showing tiers and MiB.
- Walking from the doorway to kneel by the wood floor: the floor goes 512 → 1024 → 2048 with no hitch, and the boards' grain and gaps become crisp.
- Walking back out: after a short delay the floor drops back to 1024 and the resident MiB in the readout falls.
- Slow link (`#slowTex=96`) and fast link at the same close-up pose give the same settled picture.
- Mobile / decode-fallback budget: the same room settles at ≤ 1024 within 16 MiB and still looks right.