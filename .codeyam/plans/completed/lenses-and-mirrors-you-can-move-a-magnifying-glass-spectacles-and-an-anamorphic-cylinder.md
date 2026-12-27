---
title: "Lenses and mirrors you can move: a magnifying glass, spectacles and an anamorphic cylinder"
mode: ui
createdAt: "2026-12-27T11:07:33Z"
source: manual
---

## Summary

`simbiguity-optics` can work out where a lens forms an image and how big it is, what a magnifying glass gives (5× relaxed, 6× at the near point for a 5 cm loupe), what reading or distance glasses an eye needs, and how a cylindrical mirror un-stretches an anamorphic picture. Its model cards say so. No page lets a learner try any of it. The lens and mirror capabilities either link to no demo or to the camera obscura, which is a pinhole and has no lens. The optics plan's two remaining scenarios were never built: "a magnifying glass over small engraved text: focus by moving it" and "an anamorphic smear made whole in a cylindrical mirror". This plan adds a **Lenses and mirrors** page with three benches: a magnifying glass, spectacles for a near- or far-sighted eye, and an anamorphic cylinder. Each is drawn as a ray diagram that the Rust engine computes. Each also shows the picture the eye actually sees.

## Investigation

- Engine functions that exist and are tested: `ThinLens::new`, `ThinLens::image` (with `Image::is_real` and `Image::is_inverted`), `magnifier`, `reading_glasses`, `distance_glasses` and `defocus_blur` in `crates/simbiguity-optics/src/lens.rs`; `CylinderMirror::table_point`, `ConeMirror::table_point` and `SphericalMirror::image` in `crates/simbiguity-optics/src/mirror.rs`; `trace` and `axis_crossing` for exact rays in `crates/simbiguity-optics/src/trace.rs`; `RayMatrix` in `crates/simbiguity-optics/src/ray_matrix.rs`.
- Model cards: `crates/simbiguity-optics/capabilities/where-a-lens-forms-an-image-and-how-big.toml` (`demo = "demos/obscura/"`, but the obscura has no lens). `crates/simbiguity-optics/capabilities/mirrors-plane-spherical-and-anamorphic-cylinders-and-cones.toml` and `crates/simbiguity-optics/capabilities/lens-systems-as-ray-transfer-matrices.toml` have no `demo` line.
- Pages that use optics today: `site/demos/obscura/` (pinhole) and `site/demos/caustics/` (pool-floor caustics). `grep -rln "magnif\|anamorph" site/demos` matches only perception files, which are unrelated.
- Bridge: `crates/simbiguity-optics-wasm/src/lib.rs` (633 lines, over budget) holds the caustics exports. New exports go in a new module.
- The unbuilt scenarios are listed in `.codeyam/plans/completed/optics-lenses-pinholes-and-mirrors-that-form-real-images.md` under "Scenarios to Demonstrate".

## Key Decisions

- **Ray diagrams first, drawn from Rust's numbers.** A textbook ray diagram (object, lens, the three principal rays, and the image, real or virtual) teaches thin-lens optics better than a 3D render. The bridge returns ray segments and the image's position, size and kind. The page only strokes lines on a 2D canvas, following the "every decision is made in Rust" rule the other demos keep.
- **Every bench also shows what the eye sees.** Next to each diagram, show the engraved text as it looks through the glass, scaled by the computed magnification and blurred by `defocus_blur` when it is out of focus. Spectacles show the page blurred for the uncorrected eye and sharp with the prescribed dioptres. The anamorphic bench shows a smeared picture on the table and the cylinder's reflection, which comes out whole. Both come from `CylinderMirror::table_point`, sampled per pixel in Rust.
- **One new page, not a tab on the obscura.** The obscura's lesson (a pinhole with no lens, brightness against sharpness) stays focused. This page gets its own `demo.toml`, gallery card and thumbnail.
- **Point the model cards at the new page.**

## Implementation

### 1. Bridge exports for the three benches

**New file**: `crates/simbiguity-optics-wasm/src/lenses.rs` (new)

A handle-based session with a bench selector (magnifier, spectacles, anamorphic), parameters (focal length, object distance, near/far point, cylinder radius), ray-segment output, image facts, and an RGBA buffer for "what the eye sees". Register the module from `lib.rs` and regenerate the export list and header (`cargo run -p xtask -- exports`, `-- headers`).

### 2. The page

**New file**: `site/demos/lenses/index.html` (new), with `demo.js`, `controls.js`, `state.js` and `readouts.js` (each with a `.test.js`), a `demo.toml`, and a `thumb.png`

URL-hash presets: `#bench=magnifier&u=0.04`, `#bench=spectacles&near=1.0`, `#bench=anamorphic`. The readouts show 1/u + 1/v = 1/f with the numbers filled in, the magnification, real or virtual, upright or inverted, and the prescription in dioptres.

### 3. Model cards and gallery

**File**: `crates/simbiguity-optics/capabilities/where-a-lens-forms-an-image-and-how-big.toml`

Set `demo = "demos/lenses/"`, and add the same line to the mirrors and ray-matrix cards. Regenerate the README and manifest with `cargo run -p xtask -- demos`.

## Reused existing code

- `ThinLens`, `magnifier`, `reading_glasses`, `distance_glasses` and `defocus_blur` from `crates/simbiguity-optics/src/lens.rs`
- `CylinderMirror` and `ConeMirror` from `crates/simbiguity-optics/src/mirror.rs`
- `site/demos/obscura/` as the page layout to copy (controls, state, readouts and tests)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `lenses_bench_magnifier_5cm_relaxed` | 5.0 | ±1e-9 | required | angular magnification, f = 0.05 m |
| `lenses_bench_reading_glasses_1m_near_point` | 3.0 | ±1e-9 | required | dioptres |
| `lenses_bench_image_04_lens_2m_object` | 0.5 | ±1e-9 | required | image distance (m) behind a 0.4 m lens |
| `lenses_bench_anamorphic_round_trip` | ≤ 1 | — | target | max pixel error (px) reflecting the smeared picture back |

## Scenarios to Demonstrate

- A magnifying glass held 4 cm over engraved text: the virtual, upright, enlarged image, with the ray diagram
- The same glass pulled past its focal length: the image flips and blurs
- A long-sighted eye (1 m near point) reading blurred, then sharp with +3 D glasses
- An anamorphic smear on the table, made whole in the cylinder