import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

import {
  FALLBACK_SUBJECT,
  SUBJECT_BY_SLUG,
  SUBJECTS,
  categoryForSlug,
  groupDemos,
} from "./categories.js";

const SITE_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const MANIFEST_PATH = path.join(SITE_DIR, "demos", "manifest.json");

describe("categoryForSlug", () => {
  // Known slugs map to their expected canonical subject labels.
  it("maps known demo slugs to canonical subjects", () => {
    assert.equal(categoryForSlug("flagship-room"), "Light & rendering");
    assert.equal(categoryForSlug("lightning"), "Earth & sky");
    assert.equal(categoryForSlug("sea"), "Water");
    assert.equal(categoryForSlug("patterns"), "Life");
    assert.equal(categoryForSlug("bioelectric"), "Mind & body");
    assert.equal(categoryForSlug("physics"), "Physics & engineering");
    assert.equal(categoryForSlug("circuit-3d"), "Electricity");
    assert.equal(categoryForSlug("ciphers"), "Fun & puzzles");
  });

  // Unmapped, empty, or null slugs fall back to the More subject.
  it("falls back to More for unknown or empty slugs", () => {
    assert.equal(categoryForSlug("future-unmapped-demo"), FALLBACK_SUBJECT);
    assert.equal(categoryForSlug(""), FALLBACK_SUBJECT);
    assert.equal(categoryForSlug(null), FALLBACK_SUBJECT);
  });

  // Every slug in site/demos/manifest.json has an explicit canonical subject.
  it("categorizes every manifest demo into a canonical subject", () => {
    const manifest = JSON.parse(fs.readFileSync(MANIFEST_PATH, "utf-8"));
    const canonical = new Set(SUBJECTS);

    for (const [slug, subject] of Object.entries(SUBJECT_BY_SLUG)) {
      assert.ok(canonical.has(subject), `non-canonical subject for ${slug}: ${subject}`);
    }
    for (const demo of manifest) {
      const subject = categoryForSlug(demo.slug);
      assert.ok(
        canonical.has(subject),
        `manifest demo ${demo.slug} fell back to ${subject}`,
      );
    }
  });
});

describe("groupDemos", () => {
  // Groups demos in canonical SUBJECTS order while omitting empty subjects.
  it("groups demos in canonical subject order and omits empty buckets", () => {
    const groups = groupDemos([
      { slug: "ciphers", title: "Ciphers" },
      { slug: "sea", title: "Sea" },
      { slug: "flagship-room", title: "Room" },
      { slug: "caustics", title: "Caustics" },
    ]);
    assert.deepEqual(
      groups.map((g) => g.subject),
      ["Light & rendering", "Water", "Fun & puzzles"],
    );
    assert.deepEqual(
      groups[1].demos.map((d) => d.slug),
      ["sea", "caustics"],
    );
  });

  // Unmapped slugs collect into a trailing More group so new demos never vanish.
  it("places unmapped slugs in a trailing More group", () => {
    const groups = groupDemos([
      { slug: "brand-new-demo", title: "Brand New" },
      { slug: "sea", title: "Sea" },
    ]);
    assert.deepEqual(
      groups.map((g) => g.subject),
      ["Water", FALLBACK_SUBJECT],
    );
    assert.deepEqual(
      groups[1].demos.map((d) => d.slug),
      ["brand-new-demo"],
    );
  });

  // Empty or non-array manifests produce an empty list of groups.
  it("returns empty array for empty or non-array inputs", () => {
    assert.deepEqual(groupDemos([]), []);
    assert.deepEqual(groupDemos(null), []);
  });
});
