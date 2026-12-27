---
title: "Every gallery card has a picture: the eight missing demo thumbnails, and a rule that catches the next one"
mode: ui
createdAt: "2026-12-27T11:06:14Z"
source: manual
---

## Summary

Eight cards in the home page's "All demos" gallery show a broken image: analogies, hands, indirect, life, mechanisms, moisture, sandbox and smoothness. `site/demos/manifest.json` points each card at `<slug>/thumb.png`, the default `repo-rules` fills in, and none of those eight files exists. Nothing checks it. The manifest is regenerated and verified from `demo.toml`, but no rule asks whether the image it names is on disk. A learner browsing 79 simulations sees eight blank boxes, and some of them are among the most hands-on demos: hands, mechanisms, sandbox. This plan captures the eight thumbnails and adds a rule that fails when a manifest thumbnail is missing.

## Investigation

- Every demo directory with an `index.html` but no `thumb.png`: `site/demos/analogies/`, `site/demos/hands/`, `site/demos/indirect/`, `site/demos/life/`, `site/demos/mechanisms/`, `site/demos/moisture/`, `site/demos/sandbox/`, `site/demos/smoothness/`. All eight are listed in `site/demos/manifest.json` with `"thumbnail": "<slug>/thumb.png"`.
- `repo-rules/src/readme_demos_manifest.rs`, `push_manifest_entry`: an omitted `thumbnail` in `demo.toml` defaults to `<slug>/thumb.png`, and nothing checks that the path exists. `check_manifest` only compares the rendered JSON text.
- `site/js/home/gallery.js`: `demoImageSrc` returns the curated hero, when the slug is one of the 16 featured slugs in `site/js/home/featured.js`, or else `demos/${demo.thumbnail}`, and `renderDemoCard` renders it as a plain `<img>` with no fallback. None of the eight is featured, so all eight render broken.
- The existing thumbnails are 480 × 300 PNGs (for example `site/demos/sun/thumb.png`). A proposed follow-up already noticed one of these ("The Smoothness entry in site/demos/manifest.json has no thumb.png yet"), and it was never acted on.
- Demos have a chromeless `?embed` mode (`demoEmbedUrl` in `site/status/report-view.js`), which the landing-page plan used to capture canvas-only hero stills.

## Key Decisions

- **A rule, not just eight images.** The eight gaps accumulated over separate plans because nothing fails. Add the check to `repo-rules` next to `check_manifest`, so the next demo without a thumbnail is caught when it lands.
- **Capture from `?embed` at 480 × 300, at each demo's best-looking preset.** Use the `[realism]` pose or the scenario hash in each `demo.toml` where one exists, so the card shows the simulation and not the controls.
- **No runtime fallback image.** A placeholder in `renderDemoCard` would hide the gap that the rule now prevents. Keep the gallery code as it is.

## Implementation

### 1. Missing-thumbnail rule

**File**: `repo-rules/src/readme_demos_manifest.rs`

Add a check that, for every demo from `load_demos`, the resolved thumbnail path exists under `site/demos/`. The error names each missing slug and the expected path. Call it wherever `check_manifest` is enforced.

### 2. Capture the eight thumbnails

**New file**: `site/demos/hands/thumb.png` (and the same for analogies, indirect, life, mechanisms, moisture, sandbox, smoothness)

Capture each one with the project's scenario capture or Playwright from the `?embed` URL. Save it as a 480 × 300 PNG, compressed like the existing thumbnails.

## Reused existing code

- `load_demos` in `repo-rules/src/readme_demos.rs`: demo metadata including the resolved thumbnail
- `check_manifest` in `repo-rules/src/readme_demos_manifest.rs`: where the new check sits
- `demoEmbedUrl` in `site/status/report-view.js`: chromeless capture URL

## Reproduction Test

The gallery manifest names thumbnails that are not on disk, so eight cards render a broken image.

**Target**: `repo-rules/src/readme_demos_tests.rs` — run with `codeyam-editor editor refresh-tests --test every_manifest_thumbnail_exists`.

```rust
/// Every gallery card's image is a real file: a manifest thumbnail with no
/// PNG behind it renders as a broken image on the home page.
#[test]
fn every_manifest_thumbnail_exists() {
    let root = crate::repo_root();
    let missing: Vec<String> = crate::readme_demos::load_demos(&root)
        .expect("demos load")
        .iter()
        .map(|d| d.thumbnail.clone().unwrap_or_else(|| format!("{}/thumb.png", d.slug)))
        .filter(|t| !root.join("site/demos").join(t).exists())
        .collect();
    assert!(missing.is_empty(), "missing thumbnails: {missing:?}");
}
```

Status: PROPOSED — confirm red at execution. Expected failure: the eight `<slug>/thumb.png` paths listed above. Adjust the field access to `DemoMeta`'s actual `thumbnail` type.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `every_manifest_thumbnail_exists` | 0 | — | required | missing thumbnail files |

## Scenarios to Demonstrate

- The home page gallery filtered to "hands" (or any of the eight), showing its new card image
- The full gallery with no broken images