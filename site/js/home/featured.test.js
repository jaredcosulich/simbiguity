import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

import {
  HERO_SLUGS,
  PHOTOREAL,
  UNUSUAL,
  heroImageForSlug,
  resolveFeatured,
  selectHeroSlides,
} from "./featured.js";

const SITE_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const MANIFEST_PATH = path.join(SITE_DIR, "demos", "manifest.json");

describe("featured lists", () => {
  // Every curated photoreal and unusual slug exists in demos/manifest.json with a unique slug.
  it("lists unique slugs present in manifest json", () => {
    const manifest = JSON.parse(fs.readFileSync(MANIFEST_PATH, "utf-8"));
    const manifestSlugs = new Set(manifest.map((entry) => entry.slug));
    const all = [...PHOTOREAL, ...UNUSUAL];
    const seen = new Set();

    assert.equal(PHOTOREAL.length, 8);
    assert.equal(UNUSUAL.length, 8);
    assert.ok(HERO_SLUGS.length >= 4);

    for (const item of all) {
      assert.ok(!seen.has(item.slug), `duplicate featured slug ${item.slug}`);
      seen.add(item.slug);
      assert.ok(manifestSlugs.has(item.slug), `missing slug in manifest: ${item.slug}`);
      assert.ok(item.title && item.title.length > 0);
      assert.ok(item.caption && item.caption.length > 0);
    }

    const photorealSlugs = new Set(PHOTOREAL.map((item) => item.slug));
    for (const slug of HERO_SLUGS) {
      assert.ok(photorealSlugs.has(slug), `hero slug must be in PHOTOREAL: ${slug}`);
    }
  });

  // Every curated featured entry points to an existing non-empty hero.png on disk.
  it("resolves every curated hero image file on disk", () => {
    for (const item of [...PHOTOREAL, ...UNUSUAL]) {
      const fullPath = path.join(SITE_DIR, item.hero);
      assert.ok(fs.existsSync(fullPath), `missing hero image: ${item.hero}`);
      const stats = fs.statSync(fullPath);
      assert.ok(stats.size > 1024, `hero image unexpectedly tiny: ${item.hero}`);
    }
  });
});

describe("heroImageForSlug", () => {
  // Known photoreal and unusual slugs return their curated hero image paths.
  it("returns curated hero image path for featured slugs", () => {
    assert.equal(heroImageForSlug("flagship-room"), "demos/flagship-room/hero.png");
    assert.equal(heroImageForSlug("patterns"), "demos/patterns/hero.png");
  });

  // Unknown, empty, or null slugs return null so callers can fall back to thumbnails.
  it("returns null for unfeatured or missing slugs", () => {
    assert.equal(heroImageForSlug("nonexistent-demo"), null);
    assert.equal(heroImageForSlug(""), null);
    assert.equal(heroImageForSlug(null), null);
  });
});

describe("resolveFeatured", () => {
  const SAMPLE_MANIFEST = [
    { slug: "sea", title: "Open Sea", description: "Spectral ocean waves", thumbnail: "sea/thumb.png" },
    { slug: "patterns", title: "Coat Patterns", description: "Turing spots", thumbnail: "patterns/thumb.png" },
  ];

  // Curated entries join with manifest records and preserve custom titles and captions.
  it("joins curated entries with manifest records", () => {
    const warnings = [];
    const resolved = resolveFeatured(
      SAMPLE_MANIFEST,
      [{ slug: "sea", title: "Custom Sea", caption: "Custom caption", hero: "demos/sea/hero.png" }],
      (msg) => warnings.push(msg),
    );
    assert.equal(warnings.length, 0);
    assert.equal(resolved.length, 1);
    assert.equal(resolved[0].title, "Custom Sea");
    assert.equal(resolved[0].caption, "Custom caption");
    assert.equal(resolved[0].href, "demos/sea/");
    assert.equal(resolved[0].manifest.slug, "sea");
  });

  // Missing curated titles or captions fall back to the manifest title and description.
  it("falls back to manifest title and description when omitted", () => {
    const resolved = resolveFeatured(SAMPLE_MANIFEST, [
      { slug: "patterns", hero: "demos/patterns/hero.png" },
    ]);
    assert.equal(resolved[0].title, "Coat Patterns");
    assert.equal(resolved[0].caption, "Turing spots");
  });

  // Missing manifest slugs are dropped and reported through the warn callback.
  it("drops slugs missing from manifest with a warning", () => {
    const warnings = [];
    const resolved = resolveFeatured(
      SAMPLE_MANIFEST,
      [
        { slug: "sea", title: "Sea", caption: "Waves", hero: "demos/sea/hero.png" },
        { slug: "ghost", title: "Ghost", caption: "Missing", hero: "demos/ghost/hero.png" },
      ],
      (msg) => warnings.push(msg),
    );
    assert.equal(resolved.length, 1);
    assert.equal(resolved[0].slug, "sea");
    assert.equal(warnings.length, 1);
    assert.match(warnings[0], /ghost/);
  });

  // Non-array manifest or list inputs return an empty array without throwing.
  it("handles non-array inputs safely", () => {
    assert.deepEqual(resolveFeatured(null, PHOTOREAL, () => {}), []);
    assert.deepEqual(resolveFeatured(SAMPLE_MANIFEST, null, () => {}), []);
  });
});

describe("selectHeroSlides", () => {
  // Selects HERO_SLUGS in canonical display order from the full site manifest.
  it("selects rotating hero slides in canonical order", () => {
    const manifest = JSON.parse(fs.readFileSync(MANIFEST_PATH, "utf-8"));
    const warnings = [];
    const slides = selectHeroSlides(manifest, (msg) => warnings.push(msg));
    assert.deepEqual(
      slides.map((s) => s.slug),
      HERO_SLUGS,
    );
    assert.equal(warnings.length, 0);
  });

  // Missing hero slugs are omitted with warnings when manifest is partial or empty.
  it("omits missing hero slugs on partial manifests", () => {
    const warnings = [];
    const slides = selectHeroSlides(
      [{ slug: "sea", title: "Sea", description: "Waves" }],
      (msg) => warnings.push(msg),
    );
    assert.deepEqual(
      slides.map((s) => s.slug),
      ["sea"],
    );
    assert.equal(warnings.length, HERO_SLUGS.length - 1);
  });
});
