// Zero-dependency per-demo WASM download and ten-demo 3D tour measurement.
// Uses only Node built-ins (`node:fs`, `node:path`, `node:zlib`) plus the
// repository's own `analyzeWasmFile` for optional unstripped renderer bytes.

import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import { analyzeWasmFile } from "./analyze.js";

/** Fixed ten-demo 3D tour tracked across frame-module migrations. */
export const TEN_DEMO_3D_TOUR = Object.freeze([
  "glaciers",
  "lava",
  "dunes",
  "winter",
  "frozen-lake",
  "wind",
  "avalanche",
  "aurora",
  "orbits",
  "films",
]);

const WASM_URL_RE =
  /new\s+URL\(\s*["'][^"']*pkg\/(simbiguity_[a-z0-9_]+_wasm(?:\.simd)?\.wasm)["']\s*,\s*import\.meta\.url\s*\)/g;
const REL_IMPORT_RE = /\bfrom\s+["'](\.[^"']+\.js)["']/g;

/** Extracts canonical `.wasm` basenames loaded via `new URL("…/pkg/…wasm", import.meta.url)`. */
export function extractWasmFilesFromSource(source) {
  const found = new Set();
  for (const match of String(source).matchAll(WASM_URL_RE)) {
    found.add(match[1].replace(/\.simd\.wasm$/, ".wasm"));
  }
  return [...found].sort();
}

/** Maps a canonical `.wasm` filename to its `.simd.wasm` sibling. */
export function simdFilenameFor(file) {
  return file.endsWith(".simd.wasm") ? file : file.replace(/\.wasm$/, ".simd.wasm");
}

/** Discovers the canonical `.wasm` files loaded by one demo directory. */
export function discoverDemoWasmFiles(demoDir, siteRoot) {
  if (!fs.existsSync(demoDir)) return [];
  const files = new Set();
  const visited = new Set();

  const resolvedDemoDir = path.resolve(demoDir);
  const enginesDir = siteRoot ? path.resolve(siteRoot, "js", "engines") : "";

  const scanFile = (filePath, depth) => {
    const resolved = path.resolve(filePath);
    if (visited.has(resolved) || !fs.existsSync(resolved)) return;
    visited.add(resolved);
    const src = fs.readFileSync(resolved, "utf8");
    for (const f of extractWasmFilesFromSource(src)) {
      files.add(f);
    }
    if (depth >= 2) return;
    for (const m of src.matchAll(REL_IMPORT_RE)) {
      const target = path.resolve(path.dirname(resolved), m[1]);
      const inSameDemo = target.startsWith(resolvedDemoDir + path.sep);
      const inEngines = Boolean(enginesDir) && target.startsWith(enginesDir + path.sep);
      if (!inSameDemo && !inEngines) continue;
      if (target.endsWith("/bridge.js")) continue;
      scanFile(target, depth + 1);
    }
  };

  for (const entry of fs.readdirSync(demoDir, { withFileTypes: true })) {
    if (entry.isFile() && entry.name.endsWith(".js") && !entry.name.endsWith(".test.js")) {
      scanFile(path.join(demoDir, entry.name), 0);
    }
  }
  return [...files].sort();
}

/**
 * Pure aggregation computing per-demo cold download sizes, cumulative ten-demo
 * 3D tour totals (counting every shared `.wasm` file once by URL), and optional
 * per-bridge `simbiguity_render` code bytes.
 *
 * @param {{
 *   manifest: Array<{ slug: string, title?: string }>,
 *   demoWasmMap: Record<string, string[]> | Map<string, string[]>,
 *   fileSizes: Record<string, { rawBytes: number, gzipBytes: number, simdFile?: string }> | Map<string, { rawBytes: number, gzipBytes: number, simdFile?: string }>,
 *   renderCodeBytes?: Record<string, number> | Map<string, number>,
 *   tourSlugs?: readonly string[],
 *   measuredAt?: string,
 * }} input
 */
function lookupEntry(source, key) {
  return source instanceof Map ? source.get(key) : source?.[key];
}

function buildDemoRow(entry, demoWasmMap, fileSizes, renderCodeBytes) {
  const slug = entry.slug;
  const uniqueFiles = [...new Set(lookupEntry(demoWasmMap, slug) || [])].sort();

  let coldRawBytes = 0;
  let coldGzipBytes = 0;
  let totalRenderBytes = 0;
  let hasRenderData = false;
  const fileDetails = [];

  for (const file of uniqueFiles) {
    const simdFile = simdFilenameFor(file);
    const size = lookupEntry(fileSizes, simdFile) ?? lookupEntry(fileSizes, file) ?? null;
    const rawBytes = size?.rawBytes ?? 0;
    const gzipBytes = size?.gzipBytes ?? 0;
    const renderBytes =
      lookupEntry(renderCodeBytes, simdFile) ?? lookupEntry(renderCodeBytes, file) ?? null;
    if (typeof renderBytes === "number" && Number.isFinite(renderBytes)) {
      totalRenderBytes += renderBytes;
      hasRenderData = true;
    }
    coldRawBytes += rawBytes;
    coldGzipBytes += gzipBytes;
    fileDetails.push({
      file,
      simdFile: size?.simdFile ?? simdFile,
      rawBytes,
      gzipBytes,
      renderCodeBytes: typeof renderBytes === "number" ? renderBytes : null,
    });
  }

  return {
    slug,
    title: entry.title || slug,
    files: fileDetails,
    coldRawBytes,
    coldGzipBytes,
    renderCodeBytes: hasRenderData ? totalRenderBytes : null,
  };
}

function computeTourSteps(tourSlugs, demoBySlug) {
  const seen = new Set();
  const steps = [];
  let cumulativeGzipBytes = 0;
  let uncachedGzipBytes = 0;

  for (const slug of tourSlugs) {
    const demo = demoBySlug.get(slug);
    const files = demo ? demo.files : [];
    let incrementalGzipBytes = 0;
    let savedByCacheGzipBytes = 0;
    const downloadedFiles = [];
    const cachedFiles = [];

    for (const f of files) {
      const cacheKey = f.simdFile || f.file;
      if (seen.has(cacheKey)) {
        savedByCacheGzipBytes += f.gzipBytes;
        cachedFiles.push(cacheKey);
      } else {
        seen.add(cacheKey);
        incrementalGzipBytes += f.gzipBytes;
        downloadedFiles.push(cacheKey);
      }
    }
    cumulativeGzipBytes += incrementalGzipBytes;
    uncachedGzipBytes += demo ? demo.coldGzipBytes : 0;
    steps.push({
      slug,
      title: demo?.title || slug,
      coldGzipBytes: demo?.coldGzipBytes ?? 0,
      incrementalGzipBytes,
      savedByCacheGzipBytes,
      cumulativeGzipBytes,
      downloadedFiles,
      cachedFiles,
    });
  }

  return {
    slugs: [...tourSlugs],
    steps,
    totalGzipBytes: cumulativeGzipBytes,
    uncachedGzipBytes,
    savedBySharingGzipBytes: uncachedGzipBytes - cumulativeGzipBytes,
    uniqueFileCount: seen.size,
  };
}

function collectUniqueBridges(demos) {
  const bridges = [];
  const seen = new Set();
  for (const demo of demos) {
    for (const f of demo.files) {
      if (seen.has(f.simdFile)) continue;
      seen.add(f.simdFile);
      bridges.push({
        file: f.file,
        simdFile: f.simdFile,
        rawBytes: f.rawBytes,
        gzipBytes: f.gzipBytes,
        renderCodeBytes: f.renderCodeBytes,
      });
    }
  }
  bridges.sort(
    (a, b) => (b.renderCodeBytes ?? 0) - (a.renderCodeBytes ?? 0) || b.gzipBytes - a.gzipBytes,
  );
  return bridges;
}

export function computeTourReport({
  manifest,
  demoWasmMap,
  fileSizes,
  renderCodeBytes = {},
  tourSlugs = TEN_DEMO_3D_TOUR,
  measuredAt = new Date().toISOString().slice(0, 10),
}) {
  const demos = [];
  const demoBySlug = new Map();

  for (const entry of manifest) {
    const row = buildDemoRow(entry, demoWasmMap, fileSizes, renderCodeBytes);
    demos.push(row);
    demoBySlug.set(row.slug, row);
  }

  return {
    measuredAt,
    variant: "simd",
    demoCount: demos.length,
    tour: computeTourSteps(tourSlugs, demoBySlug),
    demos,
    bridges: collectUniqueBridges(demos),
  };
}

/** Measures real per-demo WASM downloads from `site/demos/manifest.json` and `site/pkg`. */
export function measureWasmTour({
  manifestPath = "site/demos/manifest.json",
  demosDir = "site/demos",
  siteRoot = "site",
  pkgDir = "site/pkg",
  unstrippedSimdDir = "",
  tourSlugs = TEN_DEMO_3D_TOUR,
} = {}) {
  const manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
  const demoWasmMap = new Map();
  const allFiles = new Set();

  for (const entry of manifest) {
    const found = discoverDemoWasmFiles(path.join(demosDir, entry.slug), siteRoot);
    demoWasmMap.set(entry.slug, found);
    for (const f of found) allFiles.add(f);
  }

  const fileSizes = new Map();
  const renderCodeBytes = new Map();

  for (const file of allFiles) {
    const simdFile = simdFilenameFor(file);
    const simdPath = path.join(pkgDir, simdFile);
    const scalarPath = path.join(pkgDir, file);
    const actualPath = fs.existsSync(simdPath) ? simdPath : scalarPath;
    if (fs.existsSync(actualPath)) {
      const buf = fs.readFileSync(actualPath);
      const gz = zlib.gzipSync(buf, { level: 9 });
      fileSizes.set(simdFile, {
        simdFile: path.basename(actualPath),
        rawBytes: buf.byteLength,
        gzipBytes: gz.byteLength,
      });
    }
    if (unstrippedSimdDir) {
      const unstrippedPath = path.join(unstrippedSimdDir, file);
      if (fs.existsSync(unstrippedPath)) {
        const analysis = analyzeWasmFile(unstrippedPath);
        const renderEntry = analysis.crates.find((c) => c.crate === "simbiguity_render");
        renderCodeBytes.set(simdFile, renderEntry ? renderEntry.bytes : 0);
      }
    }
  }

  return computeTourReport({
    manifest,
    demoWasmMap,
    fileSizes,
    renderCodeBytes,
    tourSlugs,
  });
}
