---
title: "perf -- Photo versus render: a public gallery pairing licensed real photographs with matching renders, scored by exposure gap, colour statistics and FLIP"
mode: ui
createdAt: "2026-12-21T21:21:20Z"
prefix: "perf"
order: 39
source: manual
dependsOn: ["perf--every-demo-healthy-on-a-real-gpu-ready-signal-everywhere-blank-and-broken-readout-checks-and-frame-cost-during"]
---

## Summary

A new public page, **Photo versus render** (`site/compare/`), puts real photographs next to the simulator's picture of the same thing: a candle in a dark room, a swinging pendulum, a soap film in a wire loop, a glass of water on a sunlit table. Each pair shows:
- the photograph and the render side by side, with a wipe slider to drag between them;
- the camera settings both used (focal length, f-number, shutter, ISO, and the exposure value they add up to);
- a short score card: how many stops the render's exposure was off before matching, the colour difference after matching, the contrast and colourfulness of each, and a rough FLIP number;
- where the photo came from, who took it and under what licence;
- a "Open this view live" link that opens the demo at the same camera, lens and time.

Every number on the status page today compares the renderer with our own path tracer or with tabulated lab data. This page is the first that compares a whole scene with a real camera, so a visitor can judge "does it look real?" with their own eyes, and the scores track whether it is getting closer.

No photo is ever made up. A pair whose photograph has not been taken or licensed yet shows a "Photo wanted" card with the capture protocol below, never a stand-in. Nothing is added to any demo's download; the page loads its images lazily and sits inside a byte budget.

## Key Decisions

- **Build on, do not duplicate, `perf--checked-against-real-measurements-not-only-our-own-path-tracer-measured-gloss-from-epfl-a-second-colorchecker`.** That plan checks *materials* (measured BRDFs, ColorChecker L\*a\*b\*) against instruments. This plan checks *whole scenes* against cameras. The page links to its "Checked against the real world" rows, and reuses its approach to provenance: pinned SHA-256, licence recorded per file, no network in builds or tests.

- **Photos are shipped here, unlike the material scans.** `procedural-materials-fitted-to-photographs-cc0-scans-as-calibration-not-assets` deliberately never commits scans. A gallery has to show the photograph, so this plan ships small, re-encoded copies. It follows the precedent of `site/assets/materials/manifest.json`, which already ships CC0 scans with licence, source URL and SHA-256 audited by `repo_rules::scanned_assets::audit_scanned_assets`, plus byte budgets in `site/pkg-budget/assets/`.

- **Licensing: an allow-list, enforced by a repo rule.** The repo is `MIT OR Apache-2.0`; photos carry their own licence, shown under each pair.

  | Licence | Allowed | Why |
  |---|---|---|
  | CC0-1.0 | Yes | No conditions. Preferred. |
  | Public Domain Mark 1.0 (e.g. Wikimedia Commons `{{PD-self}}`, US-government works) | Yes | No conditions; the page still credits the source. |
  | CC-BY-4.0 | Yes, with the attribution string rendered under the photo | Cropping, resizing and exposure matching are permitted adaptations if credited and marked as changed ("cropped and resized"). |
  | CC-BY-SA (any version) | **No** | Share-alike attaches to the adapted image and would muddle what reusers of the repo may do with it. |
  | Any NC or ND licence | **No** | ND forbids the crop and resize; NC conflicts with an open source project anyone can reuse. |
  | Unsplash / Pexels / Pixabay licences, "found on the web", stock | **No** | Not open licences; they restrict redistribution in collections. |
  | AI-generated images | **No, ever** | The page claims these are real photographs. |
  | Project's own photos | Yes, as CC0-1.0 | The photographer adds a written CC0 dedication to the manifest entry (`dedication` field), and the commit adding it is theirs. |

  Wikimedia Commons is the main outside source. A file may only be chosen after its file page shows a CC0, PD or CC BY 4.0 template; the fetch step records the file-page URL, the licence template name, the author and the retrieval date, and pins the SHA-256 of the downloaded original. Commons photos rarely match a demo closely, so the realistic expectation is that most first-milestone pairs are **self-taken**.

- **Self-taken photos: the capture protocol.** Published on the page (a "How these photos were taken" section) and as the doc comment of `xtask/src/photo_pairs.rs`.
  1. **Camera.** Any camera or phone that has a manual ("pro") mode. Shoot RAW+JPEG if possible. Turn off HDR, Night mode, scene detection, beauty filters and any multi-frame merging; these make a photo that no single exposure produced.
  2. **Fix every dial and write it down.** Manual ISO, shutter and aperture; white balance fixed (5500 K for sun, 2700 K setting **off** for the candle so its true warmth shows, or "Daylight" everywhere). Focus manually on the subject. Record the focal length in 35 mm equivalent; phones report it in EXIF as `FocalLengthIn35mmFilm`.
  3. **Tripod and tape measure.** Measure camera-to-subject distance, camera height above the table and the downward tilt (a phone level app is fine). These become the demo's `cam=` pose.
  4. **Calibration frame.** Before the gallery frame, take one frame in the same light with an 18 % grey card (and a ColorChecker if available) where the subject will be, plus a ruler for scale. It is not published; it is used to check white balance and exposure.
  5. **Bracket.** Three frames at −2, 0 and +2 EV. The 0 EV frame is the gallery photo; the others allow an HDR merge later.
  6. **Scene and its numbers.** Plain matte background (black card for candle and soap film, mid-grey for the pendulum). Measure what the simulation needs: candle diameter and wick length; pendulum length and release angle (shutter 1/15 s so the blur is visible and comparable with `PhysicalCamera::blur_length`); soap-film frame size and the light behind it; glass diameter, water depth, and the date, time and latitude to 1° so the sun elevation can be computed.
  7. **Privacy.** No people, faces, windows showing a street, brands or labels. GPS is never committed: the ingest tool reads only the camera-setting EXIF tags and writes a fresh PNG with no metadata chunks, and a repo rule checks that.
  8. **Sidecar.** One `<pair>.toml` per photo holds the settings above, the crop rectangle, and the photographer's CC0 dedication.

  Example settings to aim for: candle at 0.6 m, 50 mm-equivalent, f/2.8, 1/60 s, ISO 800 (EV₁₀₀ ≈ 5.9); glass of water in sun, f/8, 1/250 s, ISO 100 (EV₁₀₀ ≈ 14).

- **Camera matching uses the physical camera that already exists.** `PhysicalCamera` (`crates/simbiguity-render/src/physical_camera.rs`) has `focal_length_mm`, `sensor_mm` (36 mm full-frame width), `f_number`, `shutter_s` and `iso`, and `fov_x()` = `2·atan((sensor/2)/focal)`. A 26 mm-equivalent phone lens therefore gives `fov_x = 2·atan(18/26)` = 69.39°. The photo's EV₁₀₀ comes from `simbiguity_render::tonemap::ev100(N, t, S)` = `log2(N²/t·100/S)`. The demo is rendered at that fixed EV₁₀₀ with auto-exposure off, so the "exposure gap" score shows how well the simulated light levels (candle luminance, sun irradiance) agree with reality *before* any matching.

- **Scoring: statistics first, FLIP last.** A photo and a simulation never line up pixel for pixel; the flame flickers differently and the pendulum is at a different phase. So:
  1. **Exposure gap (stops)** = `log2(median Y_photo / median Y_render)` over the sidecar's subject rectangle, in linear light (sRGB decoded). Reported before matching. This is the most physical number on the card.
  2. **Exposure match.** The render's pre-tone-map HDR frame (`SBF3`, already captured by `scripts/realism/capture-demo.js`) is scaled by `2^gap` and re-tone-mapped with `FloatImage::to_srgb_tonemapped`, so the match does not double-apply a display curve.
  3. **Colour statistics after matching:** CIEDE2000 between subject-region mean colours (`simbiguity_colour::difference::delta_e_2000`); mean a\*, b\* (colour cast); standard deviation of log luminance (contrast); 1-D earth mover's distance between log-luminance histograms; Hasler–Süsstrunk colourfulness.
  4. **FLIP** (`simbiguity_reference::flip::flip_with_ppd`) on both images cropped to the same framing and resized to 256 px wide, at a low 10 pixels per degree ("seen at a glance across a room"). It is labelled "rough: framing and moment differ", and its floors are advisory only.

- **Speed guard (this is a realism idea).**
  - 0 bytes are added to any demo: the gallery images live under `site/compare/` and a repo rule fails if any `site/demos/**` or `site/js/**` file references them.
  - Each shipped image (photo or render) is a PNG at most 640 px wide with a per-file budget ratcheted like the scanned materials (target ≤ 250 KB); the whole page ≤ 3 MB, images `loading="lazy"`.
  - Scoring runs only in `cargo xtask photo-pairs` and the `budgets` CI step, never in default `cargo test`; the statistics module has an interleaved ratio guard against `luminance_stats`.
  - The four demos only gain a `lens=` hash key; their frame cost is unchanged when it is absent.

- **Milestone scope.** Four pairs: candle (`flames`), pendulum (`smoothness`), soap film (`films`), glass of water in sun (`caustics`). Follow-ups, not in this milestone:
  - HDR merging of the bracket so the gap is measured on radiance, not on the camera's tone curve.
  - Using the calibration frame's grey card to remove the camera's white balance before scoring.
  - Poly Haven CC0 HDRIs (sky photographs) as the lighting for outdoor pairs.
  - A JPEG *encoder* to shrink the shipped images; PNG is used now because `RgbImage::encode_png` already exists.
  - More pairs (snow, a river, clouds) once outdoor demos land from `perf--real-outdoor-ground-everywhere-every-terrain-demo-uses-landscape-s-layered-materials-sky-and-haze-driven-by-its`.

- **Depends on the health sweep.** Capturing a render needs each demo's ready signal. `films` currently never reports ready (`readyMs: null` in the 2026-12-21 survey of all 78 demos), which `perf--every-demo-healthy-on-a-real-gpu-ready-signal-everywhere-blank-and-broken-readout-checks-and-frame-cost-during` fixes.

## Implementation

### 1. Read photographs: baseline JPEG decoder and EXIF camera settings

**New file**: `xtask/src/jpeg_decode.rs`

`pub(crate) fn decode_jpeg(data: &[u8]) -> Result<Image, String>`: a hand-written baseline (sequential, Huffman, 8-bit, 4:4:4 / 4:2:0) decoder with integer IDCT and YCbCr→RGB, returning the same `Image` that `xtask/src/png_decode.rs::decode_png` returns. Progressive JPEGs are refused with a clear error asking for a baseline export. The module doc teaches how a JPEG stores 8×8 blocks of cosine coefficients.

`pub(crate) fn read_exif_camera(data: &[u8]) -> Result<ExifCamera, String>`: reads the APP1 TIFF IFD for `FNumber`, `ExposureTime`, `ISOSpeedRatings`, `FocalLength` and `FocalLengthIn35mmFilm` only. Every other tag, including GPS, is skipped and never stored.

Tests use a 16×16 baseline fixture the project encodes itself (committed under `xtask/tests/fixtures/`, CC0 by construction) with known flat colours per quadrant, and a hand-built EXIF block.

### 2. Exposure matching and colour statistics

**New file**: `crates/simbiguity-reference/src/photo_match.rs`

`no_std` + `alloc`, registered in `crates/simbiguity-reference/src/lib.rs`:
- `pub fn exposure_gap_stops(photo: &RgbImage, render: &RgbImage, region: Rect) -> f64`;
- `pub fn match_exposure(render_hdr: &FloatImage, gap_stops: f64) -> RgbImage` (scales, then `to_srgb_tonemapped`);
- `pub fn colour_stats(image: &RgbImage, region: Rect) -> ColourStats { mean_lab, log_lum_std, colourfulness, log_lum_hist }`;
- `pub fn log_lum_emd(a: &[f64], b: &[f64]) -> f64`;
- `pub fn score_pair(...) -> PhotoPairScore { exposure_gap_stops, delta_e_mean, cast_ab, contrast_ratio, colourfulness_ratio, hist_emd, flip_glance }`.

Lab conversion reuses `ground_truth::linear_rgb_to_lab` (crate-internal) under D65. Worked-example tests: a linear image doubled gives exactly +1 stop; matching then removes it; a neutral grey has a\* = b\* = 0; a grey image has colourfulness 0; a histogram shifted by one bin of width 0.25 has EMD 0.25. Add `photo_match_stats_ratio` with `measure_interleaved_ratio` / `check_ratio_budget` against a `luminance_stats`-style loop and list it in the crate's `timing-inventory.toml`.

### 3. A `lens=` hash key in the four pair demos

**File**: `site/demos/flames/state.js`
**File**: `site/demos/smoothness/state.js`
**File**: `site/demos/films/state.js`
**File**: `site/demos/caustics/state.js`
**File**: `crates/simbiguity-chemistry-wasm/src/flame_view.rs`
**File**: `crates/simbiguity-physics-view/src/smooth.rs`
**File**: `crates/simbiguity-films-wasm/src/scene.rs`
**File**: `crates/simbiguity-optics-wasm/src/caustics_scene.rs`
**File**: `crates/simbiguity-optics-wasm/src/caustics_lens.rs`

`lens=<focal35mm>,<ev100>` (e.g. `#lens=26,5.9&cam=…&t=…&still=1`) is parsed alongside the existing `cam=` key and passed to the bridge. Where a bridge has no lens entry, add `set_lens(focal_35mm: f64, ev100: f64)` that sets the view's field of view from `PhysicalCamera { focal_length_mm, sensor_mm: 36.0, .. }.fov_y(aspect)` and fixes `scene.ev100`, switching auto-exposure off. The maths stays in Rust; JS only forwards two numbers. Tests: the key round-trips through `stateFromHash`/`hashFromState`, and a Rust bridge test shows 26 mm gives `fov_x` = 69.39°.

### 4. Reference photo manifest, licence rule and byte budgets

**New file**: `repo-rules/src/reference_photos.rs` (registered in `repo-rules/src/lib.rs`)

Parses `site/compare/manifest.json` with `crate::json`. Each pair entry has: `id`, `demo`, `hash`, `photo` (`path`, `sha256`, `bytes`, `source_url` or `"self"`, `original_sha256`, `license` from the allow-list, `license_url`, `author`, `attribution`, `dedication` when self-taken, `changes`), `render` (`path`, `sha256`, `bytes`), `camera` (focal 35 mm, N, t, ISO) and `score`. `status: "photo-wanted"` entries may omit the photo.

Audits:
- licence on the allow-list; `attribution` present for CC-BY-4.0; `dedication` present for `"self"`;
- SHA-256 matches each file (`crate::sha256::sha256_hex`);
- no PNG under `site/compare/` carries `eXIf`, `tEXt`, `iTXt` or `zTXt` chunks;
- no file under `site/demos/` or `site/js/` references `compare/`.

Budgets go in the new `site/pkg-budget/assets/reference_photos.txt`, checked with `crate::wasm_budget::check_ratchet` exactly like `scanned_materials.txt`.

### 5. `cargo xtask photo-pairs`: ingest, render, score

**New file**: `xtask/src/photo_pairs.rs` (wired into `xtask/src/main.rs`)

For each `site/compare/pairs/<id>.toml` sidecar:
1. Read the photo, either from a local path (self-taken) or by fetching the pinned Commons URL into a gitignored cache with `curl`, as `xtask/src/fit_material_fetch.rs` does, and refuse on hash mismatch.
2. Decode it (`decode_jpeg` or `decode_png`), take settings from EXIF and let the sidecar override, crop to the sidecar rectangle and resize to 640 px.
3. Capture the demo via `captureDemoGpuFrame` in `scripts/realism/capture-demo.js` at `#lens=…&cam=…&t=…&still=1`, keeping both the `SBF3` HDR target and the RGBA8 canvas.
4. Score with the new `score_pair` from step 2.
5. Write fresh PNGs with `RgbImage::encode_png` (no metadata) and update `site/compare/manifest.json`.

Advisory floors per pair go into `site/realism-floor.txt` as `photo-<id> gap`, `photo-<id> deltaE` and `photo-<id> flip`, checked by `xtask/src/realism_floors.rs::parse_floors`. The command is listed under the `budgets` step of `scripts/check-all.sh`, never in default `cargo test`. Its tests use a synthetic photo and render pair built in memory.

### 6. The gallery page and its links

**New file**: `site/compare/index.html`
**New file**: `site/compare/gallery.js`
**New file**: `site/compare/gallery.test.js`

`gallery.js` fetches `manifest.json` and renders, with no computation of its own:
- one card per pair: photo and render with a CSS-clipped wipe slider, camera settings, score rows with floors, credit line (author, licence link, "cropped and resized") and "Open this view live";
- "Photo wanted" cards showing the protocol checklist;
- the "How these photos were taken" and "How the scores work" sections.

Add links from the status page's realism section (`site/status/realism-section.js`) and the home page (`site/index.html`). `gallery.test.js` covers rendering a pair, a photo-wanted card, and the credit line for a CC-BY-4.0 entry.

## Reused existing code

- `crates/simbiguity-render/src/physical_camera.rs`: `PhysicalCamera`, `fov_x`, `fov_y`, `ev100`, `blur_length`.
- `crates/simbiguity-render/src/tonemap.rs`: `ev100(aperture, shutter, iso)`.
- `crates/simbiguity-reference/src/flip.rs`: `flip_with_ppd`, `srgb_to_linear`.
- `crates/simbiguity-reference/src/image.rs`: `RgbImage::from_rgba8`, `encode_png`, `FloatImage::decode_sbf3`, `to_srgb_tonemapped`.
- `crates/simbiguity-reference/src/ground_truth.rs`: `linear_rgb_to_lab`, `xyz_to_lab_scaled`.
- `crates/simbiguity-colour/src/difference.rs`: `delta_e_2000`.
- `xtask/src/realism_checks.rs`: `luminance_stats`, used as the ratio-guard reference.
- `xtask/src/png_decode.rs`: `decode_png`; `xtask/src/deflate.rs`.
- `xtask/src/fit_material_fetch.rs`: curl-into-cache pattern.
- `xtask/src/realism_builders.rs`: `demo_capture_spec`, `DemoCaptureSpec`; `scripts/realism/capture-demo.js`: `captureDemoGpuFrame`.
- `repo-rules/src/scanned_assets.rs`: `audit_scanned_assets`, `audit_asset_budgets` as the model for the licence and budget audit; `repo-rules/src/sha256.rs`; `crate::wasm_budget::check_ratchet`.
- The `cam=` hash convention in `site/demos/*/state.js` (e.g. `site/demos/circuit-3d/state.js`).
- `simbiguity_core::timing::{measure_interleaved_ratio, check_ratio_budget}`.
- Completed plans built on:
  - `hdr-rendering-with-physical-camera-exposure-filmic-tone-mapping-and-bloom`;
  - `a-camera-that-looks-like-footage-depth-of-field-motion-blur-vignetting-grain-and-grading-from-aperture-shutter-and-iso`;
  - `realism-you-can-measure-every-demo-scored-against-the-path-traced-reference-and-plausibility-checks`;
  - `photographic-surfaces-scanned-cc0-materials-1024-procedural-bakes-detail-maps-and-no-visible-tiling` (the shipped CC0 asset manifest precedent);
  - `procedural-materials-fitted-to-photographs-cc0-scans-as-calibration-not-assets`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| jpeg_decodes_baseline_fixture | ≤ 2 max channel error | exact | required | 16×16 self-encoded fixture with flat quadrants |
| jpeg_refuses_progressive | 1 error returned | exact | required | Clear message asking for a baseline export |
| exif_reads_camera_settings | 2.8, 0.016667, 400, 26 | exact | required | f-number, shutter, ISO, 35 mm focal; GPS tags ignored |
| exposure_gap_of_doubled_image_is_one_stop | 1.0 stops | ±1e-9 | required | Hand-computed worked example |
| matched_exposure_removes_gap | 0.0 stops | ±1e-6 | required | After `match_exposure` the gap re-measures as zero |
| neutral_grey_has_no_cast | 0.0 a\*, b\* | ±1e-6 | required | Grey must not read as tinted |
| colourfulness_of_grey_is_zero | 0.0 | ±1e-9 | required | Hasler–Süsstrunk M on a flat grey |
| log_lum_emd_of_one_bin_shift | 0.25 | ±1e-9 | required | Histogram moved one 0.25-wide bin |
| lens_26mm_gives_69_4_degrees | 69.39 degrees | ±0.05 | required | `2·atan(18/26)` with a 36 mm sensor |
| lens_hash_round_trips | 0 differences | exact | required | `lens=26,5.9` survives parse and format in all four demos |
| reference_photos_licensed_and_pinned | 0 violations | exact | required | Allow-list licence, attribution/dedication, SHA-256 |
| reference_photos_carry_no_metadata | 0 metadata chunks | exact | required | No eXIf/tEXt/iTXt/zTXt, so no GPS ever ships |
| compare_assets_not_loaded_by_demos | 0 references | exact | required | Speed guard: 0 bytes added to any demo |
| reference_photo_bytes | ≤ 250000 bytes per image | ±10% | target | Ratcheted in `site/pkg-budget/assets/reference_photos.txt` |
| compare_page_total_bytes | ≤ 3000000 bytes | ±10% | target | All images, lazy-loaded |
| photo_match_stats_ratio | ≤ 3.0 × luminance_stats loop | ±0.3 | target | Interleaved ratio guard, no wall-clock ms |
| photo_pair_exposure_gap | ≤ 1.0 stops per pair | ±0.25 | advisory | Physical light levels vs a real camera at the same EV₁₀₀ |
| photo_pair_delta_e | ≤ 10 mean ΔE00 per pair | ±10% | advisory | Subject-region mean colour after exposure match |
| photo_pair_flip_glance | ≤ 0.45 per pair | ±10% | advisory | 10 ppd; framing and moment differ, so rough only |

## Scenarios to Demonstrate

- **Gallery with a scored pair.** The candle pair: photo and render side by side, the wipe slider halfway, camera settings 50 mm-equivalent f/2.8 1/60 s ISO 800 (EV₁₀₀ 5.9) on both, an exposure gap of e.g. −0.4 stops, ΔE and FLIP rows against their floors, and the credit line "Photo: <author>, CC0 1.0, cropped and resized".
- **Photo wanted.** The soap-film pair before its photo exists: no image, a "Photo wanted" card with the capture-protocol checklist and the sidecar fields to fill in.
- **CC BY 4.0 credit.** A Commons-sourced pair showing the full attribution string, licence link and "changes: cropped, resized" note.
- **Over the floor.** A pair whose exposure gap exceeds its advisory floor, shown with an amber pill, for example the glass of water in sun rendered 1.6 stops too dark.
- **Open this view live.** The caustics demo opened from the gallery at `#lens=26,14&cam=…&still=1`, framed like the photo.
- **Status page link.** The status page realism section with a "Photo versus render" link beside the "Checked against the real world" rows.