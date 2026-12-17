// Demo catalog discovery: reads every demo in site/demos/manifest.json and
// enriches with curated deterministic scenario hashes from site/js/home/featured.js.

import fs from "node:fs";

/** Extracts `slug -> scenarioHash` pairs from `site/js/home/featured.js` source text. */
export function parseFeaturedHashes(source) {
  const map = new Map();
  if (typeof source !== "string") return map;
  const blockRe = /\{[^{}]*slug:\s*"([^"]+)"[^{}]*scenarioHash:\s*"([^"]+)"[^{}]*\}/g;
  let match;
  while ((match = blockRe.exec(source)) !== null) {
    map.set(match[1], match[2]);
  }
  return map;
}

/**
 * Loads the full demo list from `manifestPath`, attaches any fixed scenario
 * hash from `featuredPath`, and optionally filters to `filterSlugs`.
 */
export function loadDemoCatalog(manifestPath, featuredPath = null, filterSlugs = []) {
  const raw = fs.readFileSync(manifestPath, "utf8");
  const manifest = JSON.parse(raw);
  if (!Array.isArray(manifest) || manifest.length === 0) {
    throw new Error(`manifest ${manifestPath} must contain a non-empty array of demos`);
  }

  let hashes = new Map();
  if (featuredPath && fs.existsSync(featuredPath)) {
    hashes = parseFeaturedHashes(fs.readFileSync(featuredPath, "utf8"));
  }

  const catalog = [];
  const seen = new Set();
  for (const entry of manifest) {
    if (!entry || typeof entry.slug !== "string" || entry.slug.length === 0) continue;
    if (seen.has(entry.slug)) continue;
    seen.add(entry.slug);
    catalog.push({
      slug: entry.slug,
      title: typeof entry.title === "string" ? entry.title : entry.slug,
      scenarioHash: hashes.get(entry.slug) ?? "#seed=42",
    });
  }

  if (catalog.length === 0) {
    throw new Error(`manifest ${manifestPath} contained no valid demo slugs`);
  }

  if (!Array.isArray(filterSlugs) || filterSlugs.length === 0) {
    return catalog;
  }

  const bySlug = new Map(catalog.map((d) => [d.slug, d]));
  const selected = [];
  for (const slug of filterSlugs) {
    const found = bySlug.get(slug);
    if (!found) {
      throw new Error(`unknown demo slug "${slug}" not in ${manifestPath}`);
    }
    selected.push(found);
  }
  return selected;
}
