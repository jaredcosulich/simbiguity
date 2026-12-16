---
title: "A real landing page: hero, featured photoreal and unusual simulations, how to use it, and a full filterable demo gallery"
mode: ui
createdAt: "2026-12-15T14:17:53Z"
source: manual
---

## Summary

The home page (`site/index.html`) has not kept up with the project. It is a narrow 44rem text column showing a title, a tagline, a link to the status page, **four** demo cards (`hello-circuit`, `circuit-3d`, `physics`, `waves`, hard-coded in an inline `included` array), and a realism table. Two of those four thumbnails are a blank page and a plain grid of rings, while 65 other demos, including a photorealistic period room, open sea at sunset, terrain stretching to the horizon, a night lightning storm, pool caustics, forests growing over centuries, Turing coat patterns, slime-mould networks and EEG/MEG of the head, never appear on it. A first-time visitor can't tell what simbiguity is, what it can do, or how to use it.

This plan rebuilds the home page as a real landing page. It gets a full-width hero showing the best visual, a short "what it is" section built on the project's real selling points, a **Featured** showcase of the most impressive photorealistic and unusual simulations, a **How to use it** section (Rust crates, the browser/WASM API, learning and teaching), and a full gallery of all ~69 demos grouped by subject and filterable. It stays a hand-written static page with handwritten ES modules and no npm or bundler, like the rest of `site/`.

## Key Decisions

- **Showcase canvas-only "hero" images, not the current thumbnails.** The contact sheet of `site/demos/*/thumb.png` shows that roughly half are full-page screenshots of the demo UI (tiny text, sliders, charts), and several are blank or near-blank (`acoustics`, `physics`, `hello-circuit`, `rc-charging`, `circuit-lab`). Featured cards and the hero need canvas-only stills. Every demo already supports a chromeless `?embed` mode (`demoEmbedUrl` in `site/status/report-view.js`), so capture `site/demos/<slug>/hero.png` (16:10, about 1600×1000, compressed) from `?embed` for each featured demo. Use the scenario that looks best, such as `sea-sunset-buoy`, `lightning-night-storm-over-a-village`, `landscape-sunset-aerial-perspective` or `flagship-room-golden-hour`. Keep `thumb.png` for the full gallery, and use `hero.png` there too when one exists. Re-shooting all 69 thumbnails is out of scope.
- **Curate Featured by hand in one small module (new `site/js/home/featured.js`), not in each demo's toml file.** The queued plan `generate-site-demos-manifest-json-from-demo-toml-and-require-demo-toml-for-every-demo` is about to change `demo.toml` and `manifest.json`. A home-page-owned list avoids conflicting with it. The list names slugs that must exist in `manifest.json`, which a test enforces. Each entry has a short punchy caption, because manifest titles like "Perception: Weber, Signal Detection, Reaction Times & V1 Retinotopy" are too long for a showcase card.
- **Two featured rows: "Photoreal" and "Strange and wonderful".** Photoreal starting set: `flagship-room`, `sea`, `landscape`, `lightning`, `caustics`, `forest`, `house`, `materials`. Strange and wonderful starting set: `patterns` (Turing coats), `ants` (ant trails and slime-mould networks), `fireflies` (synchrony), `bioelectric` (EEG/MEG and the silent source), `dunes`, `glaciers`, `wildfire`, `quakes`. Swap any whose `?embed` capture turns out weak at execution.
- **The hero is a still with a "Play live" button.** Loading a WebGL demo above the fold on every visit is heavy and fragile. The hero shows one large `hero.png` with a fade-rotating set of 4–5 photoreal stills. "Play live" swaps in the `?embed` iframe on demand. Lazy loading follows the pattern in `site/status/lazy-demos.js`.
- **Show live numbers from `status/report.json` when they're available.** Show engine count, test count and "0 external dependencies" from `report.totals` and `report.crates`. Hide the stat strip if the fetch fails. Never hard-code the numbers, because they go stale.
- **Move the realism table off the front page.** Replace it with a one-line "Checked against references" teaser that keeps the side-by-side live-vs-path-traced comparisons (reusing `renderRealismComparisons`) and links to `status/#realism`. The full FLIP table stays on the status page.
- **No logic in inline `<script>`.** Move the current inline module into `site/js/home/*.js`, with pure functions such as grouping, filtering and featured resolution that can be unit-tested with `node --test` like the other `site/**/*.test.js` files.

## Implementation

### 1. Restructure the landing page

**File**: `site/index.html`

Replace the 44rem column with a full-width layout that works in dark and light modes and keeps the `color-scheme: light dark` support. It has these sections, in order:

1. **Header/nav**: wordmark, links to Demos, Use it, Status (`status/`), Docs (`docs/`), GitHub.
2. **Hero**: large rotating still with the headline "Simulations you can read, run and build on", a one-sentence subhead (small, from-scratch Rust crates for physics, light, life and earth, running natively and in the browser), CTAs "Explore the demos" and "Use the engines", and a "Play live" button on the image.
3. **What it is**: 4 short value tiles, written for learners and builders, not engine developers. They are *From scratch* (zero dependencies, a hand-built WebGL2 renderer), *Take only what you need* (one crate per engine), *Deterministic* (same inputs give bit-identical results, so puzzles, replay and undo work) and *Checked* (textbook answers in the tests, real-world validation, path-traced references). Then the live stat strip.
4. **Featured: Photoreal** and **Featured: Strange and wonderful** rows, with large image cards, short captions and the subject behind each one.
5. **How to use it**: three columns, each with a tiny code snippet and a link. **In Rust** has the `Cargo.toml` features line and a link to `crates/simbiguity/examples/room_with_a_falling_book.rs`. **In the browser or a game** links `docs/` (browser-api.md) and `examples/box-drop/`. **To teach and learn** explains that every demo is interactive, tests double as worked examples, and links the status page.
6. **All demos**: the full gallery with subject filter chips and a text search.
7. **Footer**: The Ambiguity Project, license, repo link.

Keep everything in one stylesheet block or a new `site/home.css` (new). Add `loading="lazy"` on every image below the hero.

### 2. Home modules

**New file**: `site/js/home/featured.js` holds the curated `PHOTOREAL` and `UNUSUAL` lists (`{ slug, caption, hero }`) plus `resolveFeatured(manifest, list)`, which joins each entry to its manifest record and drops, with a console warning, any slug that is missing.

**New file**: `site/js/home/categories.js` maps each slug to a subject: Light & rendering, Earth & sky, Water, Life, Mind & body, Physics & engineering, Electricity, Fun & puzzles. `groupDemos(manifest)` puts any unmapped slug in "More", so a new demo never disappears.

**New file**: `site/js/home/gallery.js` holds `filterDemos(demos, { category, query })` (pure) and the DOM rendering for cards. It reuses the `el` helper from `site/status/dom.js`, not `innerHTML`, because manifest text is inserted.

**New file**: `site/js/home/hero.js` rotates the stills, honors `prefers-reduced-motion`, and swaps the iframe in on "Play live".

**New file**: `site/js/home/stats.js` has `summariseReport(report)`, which returns `{ engines, tests, externalDependencies }` or `null`.

**New file**: `site/js/home/home.js` is the entry point. It fetches `demos/manifest.json` and `status/report.json` in parallel and renders each section. If the report fails to load, the stats and realism teaser are skipped and the page still renders.

### 3. Hero images for featured demos

**New files**: `site/demos/<slug>/hero.png` for each featured slug, each captured from `demos/<slug>/?embed` in its most striking scenario. Keep each file to about 400 KB or less. Check the existing `site/pkg-budget` and size-budget rules, and the `testInputs` globs in `.codeyam/editor.json`, which already cover `site/demos/**/*.png`.

### 4. Tests

**New files**: `site/js/home/featured.test.js`, `categories.test.js`, `gallery.test.js` and `stats.test.js`. Each `test()` has a `//` description comment above it. They check that every featured slug exists in `site/demos/manifest.json` and has a `hero.png` on disk, that every manifest slug is placed in a category (or "More"), that filtering by category and by query is case-insensitive and matches title and description, and that `summariseReport` handles a missing or partial report. Extend `site/smoke.test.js` (or add a case) so the imports of `site/index.html` resolve on disk, the way demo pages are already checked.

### 5. Scenarios

**File**: `.codeyam/scenarios/landing-demos.json`

Update its description to the new landing page and give it a realistic `report.json` mock with `totals` and `crates`. Add scenarios for the cases listed below.

## Reused existing code

- `demoEmbedUrl` from `site/status/report-view.js`: chromeless `?embed` URL for "Play live" and hero capture
- `observeDemo` from `site/status/lazy-demos.js`: lazy-load iframes only when visible
- `el` from `site/status/dom.js`: safe DOM construction
- `loadRealism`, `renderRealismComparisons` from `site/status/realism-section.js`: realism teaser
- `site/demos/manifest.json`: gallery source of truth (to be generated from each demo's toml by the queued manifest plan; this plan only reads it)
- Existing scenarios for hero captures: `.codeyam/scenarios/sea-sunset-buoy.json`, `.codeyam/scenarios/lightning-night-storm-over-a-village.json`, `.codeyam/scenarios/landscape-sunset-aerial-perspective.json`, `.codeyam/scenarios/flagship-room-golden-hour.json`, `.codeyam/scenarios/caustics-gentle-ripples.json`, `.codeyam/scenarios/forest-beech-climax-succession.json`, `.codeyam/scenarios/fireflies-dusk-random-flickering-becoming-unison.json`, `.codeyam/scenarios/dunes-sand-sea-to-barchans.json`, `.codeyam/scenarios/glaciers-carving-a-u-shaped-valley.json`, `.codeyam/scenarios/wildfire-hillside-landscape-with-wind-grass-chaparral-and-timber.json`
- `README.md` "Use it from your own Rust program" section: source for the Use-it snippets (keep the two in step)

## Scenarios to Demonstrate

- Landing, desktop: hero, value tiles with live stats, both featured rows, how-to-use, full gallery
- Landing, mobile width: hero and cards stack, filter chips wrap, no horizontal scroll
- Gallery filtered to one subject (e.g. "Earth & sky")
- Gallery search with no matches: friendly empty state with a "clear filters" link
- `status/report.json` fails (500): stats strip and realism teaser hidden, rest of page intact
- Dark mode vs light mode