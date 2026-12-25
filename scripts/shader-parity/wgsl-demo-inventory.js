// wgsl-demo-inventory.js — Pure filesystem discovery and math helpers for the
// multi-demo WebGPU vs WebGL2 migration, inventory ratchet, and realism floor guards.

import fs from "node:fs";
import path from "node:path";

/** Bucket-E demos that intentionally stay WebGL2 in this milestone (multi-canvas / 2D board views). */
export const BUCKET_E_WEBGL2_ALLOWLIST = Object.freeze([
  "analogies",
  "circuit-lab",
  "circuit-puzzles",
  "physics",
  "rc-charging",
  "sandbox",
]);

function walkDemoJsFiles(dir, out = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      walkDemoJsFiles(full, out);
    } else if (entry.name.endsWith(".js") && !entry.name.endsWith(".test.js")) {
      out.push(full);
    }
  }
  return out;
}

/** Scans `site/demos/<slug>/` (excluding tests) and returns every demo slug using `pickExecutor`. */
export function discoverPickExecutorDemos(repoRoot) {
  const demosDir = path.join(repoRoot, "site", "demos");
  const slugs = [];
  for (const entry of fs.readdirSync(demosDir, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const files = walkDemoJsFiles(path.join(demosDir, entry.name));
    if (files.some((f) => /\bpickExecutor\b/.test(fs.readFileSync(f, "utf8")))) {
      slugs.push(entry.name);
    }
  }
  return slugs.sort();
}

/**
 * Scans `site/demos/<slug>/` (excluding tests) and returns every demo slug still
 * calling `WebGL2Executor.create(` or `getContext("webgl2"` directly.
 */
export function discoverDirectWebGl2Demos(repoRoot) {
  const demosDir = path.join(repoRoot, "site", "demos");
  const slugs = [];
  const pattern = /WebGL2Executor\.create\(|getContext\(\s*["']webgl2["']/;
  for (const entry of fs.readdirSync(demosDir, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const files = walkDemoJsFiles(path.join(demosDir, entry.name));
    if (files.some((f) => pattern.test(fs.readFileSync(f, "utf8")))) {
      slugs.push(entry.name);
    }
  }
  return slugs.sort();
}

/** Parses `<slug> flip <max>` entries from `site/realism-floor.txt`. */
export function parseRealismFlipFloors(repoRoot) {
  const floorPath = path.join(repoRoot, "site", "realism-floor.txt");
  const floors = new Map();
  for (const raw of fs.readFileSync(floorPath, "utf8").split(/\r?\n/)) {
    const line = raw.trim();
    if (!line || line.startsWith("#")) continue;
    const parts = line.split(/\s+/);
    if (parts.length >= 3 && parts[1] === "flip") {
      const val = Number.parseFloat(parts[2]);
      if (Number.isFinite(val)) floors.set(parts[0], val);
    }
  }
  return floors;
}

/** Computes the median of a numeric array, or `null` when empty. */
export function medianOf(nums) {
  if (!nums.length) return null;
  const sorted = [...nums].sort((a, b) => a - b);
  const mid = sorted.length >> 1;
  return sorted.length % 2 === 1 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) * 0.5;
}

/** Formats a demo URL on `origin` with query string and optional `#hash`. */
export function formatDemoUrl(origin, slug, query, hash) {
  const cleanHash = hash && !hash.startsWith("#") ? `#${hash}` : (hash || "");
  return `${origin}/demos/${slug}/${query}${cleanHash}`;
}
