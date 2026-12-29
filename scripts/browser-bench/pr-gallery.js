#!/usr/bin/env node
// PR real-GPU screenshot gallery builder and CLI entrypoint.
// Re-exports pure comparison, PNG encoding, and HTML/Markdown rendering helpers.

import fs from "node:fs";
import path from "node:path";

import { formatGpuProbeLabel } from "./gpu-probe.js";
import { decodePngRgba } from "./png-decode.js";
import { downsampleRgba, encodePngRgba } from "./png-encode.js";
import {
  GALLERY_THRESHOLDS,
  buildDiffThumbnailRgba,
  compareHealth,
  extractDemoList,
  pixelDiffFraction,
  summarizeGalleryCounts,
} from "./pr-gallery-compare.js";
import {
  renderGalleryHtml,
  renderSummaryMarkdown,
  resolveGpuHeader,
} from "./pr-gallery-render.js";
import { escapeHtml } from "./pr-gallery-template.js";

export {
  GALLERY_THRESHOLDS,
  buildDiffThumbnailRgba,
  compareHealth,
  downsampleRgba,
  encodePngRgba,
  escapeHtml,
  extractDemoList,
  pixelDiffFraction,
  renderGalleryHtml,
  renderSummaryMarkdown,
  resolveGpuHeader,
  summarizeGalleryCounts,
};

function readJsonIfExists(filePath) {
  if (!filePath || !fs.existsSync(filePath)) return null;
  try {
    return JSON.parse(fs.readFileSync(filePath, "utf8"));
  } catch {
    return null;
  }
}

function sumGalleryImageBytes(dirPath) {
  if (!dirPath || !fs.existsSync(dirPath)) return 0;
  let bytes = 0;
  for (const name of fs.readdirSync(dirPath)) {
    if (!/\.(jpe?g|png)$/i.test(name)) continue;
    const full = path.join(dirPath, name);
    try {
      const st = fs.statSync(full);
      if (st.isFile()) bytes += st.size;
    } catch {
      // Ignore unreadable entries.
    }
  }
  return bytes;
}

function buildDiffThumbnails(resolvedDir, beforeDir, afterDir, afterHealth) {
  const pixelDiffs = new Map();
  const beforeThumbsDir = path.join(beforeDir, "thumbs");
  const afterThumbsDir = path.join(afterDir, "thumbs");
  if (!fs.existsSync(beforeThumbsDir) || !fs.existsSync(afterThumbsDir)) {
    return pixelDiffs;
  }
  const diffDir = path.join(resolvedDir, "diff");
  fs.mkdirSync(diffDir, { recursive: true });
  for (const demo of extractDemoList(afterHealth)) {
    const beforeThumbPath = path.join(beforeThumbsDir, `${demo.slug}.png`);
    const afterThumbPath = path.join(afterThumbsDir, `${demo.slug}.png`);
    if (!fs.existsSync(beforeThumbPath) || !fs.existsSync(afterThumbPath)) continue;
    try {
      const a = decodePngRgba(fs.readFileSync(beforeThumbPath));
      const b = decodePngRgba(fs.readFileSync(afterThumbPath));
      if (a.width === b.width && a.height === b.height) {
        const fraction = pixelDiffFraction(a.rgba, b.rgba);
        const diffRgba = buildDiffThumbnailRgba(a.rgba, b.rgba, a.width, a.height);
        const diffPng = encodePngRgba(diffRgba, a.width, a.height);
        const diffRel = `diff/${demo.slug}.png`;
        fs.writeFileSync(path.join(resolvedDir, diffRel), diffPng);
        pixelDiffs.set(demo.slug, { fraction, diffImage: diffRel });
      }
    } catch {
      // Ignore malformed thumbnails for individual demos.
    }
  }
  return pixelDiffs;
}

/**
 * Builds diff thumbnails, `index.html`, and `summary.md` inside `galleryDir`
 * from `<galleryDir>/before/` (optional) and `<galleryDir>/after/`.
 */
export function buildPrGallery(galleryDir, options = {}) {
  const resolvedDir = path.resolve(galleryDir);
  const beforeDir = path.join(resolvedDir, "before");
  const afterDir = path.join(resolvedDir, "after");

  const beforeHealth = readJsonIfExists(path.join(beforeDir, "health.json"));
  const afterHealth = readJsonIfExists(path.join(afterDir, "health.json"));
  if (!afterHealth) {
    throw new Error(`Missing after health report at ${path.join(afterDir, "health.json")}`);
  }

  const probe = readJsonIfExists(
    options.probePath
      ? path.resolve(options.probePath)
      : path.join(resolvedDir, "gpu-probe.json"),
  );
  const beforeScorecard = readJsonIfExists(path.join(beforeDir, "flagship-scorecard.json"));
  const afterScorecard = readJsonIfExists(path.join(afterDir, "flagship-scorecard.json"));

  const gpuMode =
    options.gpuMode ||
    probe?.mode ||
    afterHealth.gpuMode ||
    (afterHealth.adapter?.software ? "software" : "hardware");

  const pixelDiffs = buildDiffThumbnails(resolvedDir, beforeDir, afterDir, afterHealth);
  const hasBaseline = Boolean(beforeHealth && extractDemoList(beforeHealth).length > 0);
  const rows = compareHealth(beforeHealth, afterHealth, { gpuMode, pixelDiffs });
  const screenshotBytes = sumGalleryImageBytes(afterDir);
  const screenshotMb = Math.round((screenshotBytes / (1024 * 1024)) * 100) / 100;

  const meta = {
    hasBaseline,
    gpuMode,
    probe,
    gpuLabel: options.gpuLabel || probe?.label || formatGpuProbeLabel(probe, gpuMode),
    artifactUrl: options.artifactUrl || null,
    prNumber: options.prNumber || null,
    isFork: Boolean(options.isFork),
    headSha: options.headSha || afterHealth.commit || null,
    baseSha: options.baseSha || beforeHealth?.commit || null,
    beforeScorecard,
    afterScorecard,
    screenshotMb,
  };

  const html = renderGalleryHtml(rows, meta);
  const markdown = renderSummaryMarkdown(rows, meta);

  fs.mkdirSync(resolvedDir, { recursive: true });
  fs.writeFileSync(path.join(resolvedDir, "index.html"), html);
  fs.writeFileSync(path.join(resolvedDir, "summary.md"), markdown);

  return {
    rows,
    counts: summarizeGalleryCounts(rows),
    meta,
    htmlPath: path.join(resolvedDir, "index.html"),
    summaryPath: path.join(resolvedDir, "summary.md"),
  };
}

/** Parses CLI arguments for `scripts/browser-bench/pr-gallery.js`. */
export function parsePrGalleryArgs(argv) {
  const opts = {
    gallery: null,
    probePath: null,
    gpuMode: null,
    gpuLabel: null,
    artifactUrl: null,
    prNumber: null,
    isFork: false,
    headSha: null,
    baseSha: null,
  };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    switch (arg) {
      case "--gallery":
        opts.gallery = argv[++i];
        if (!opts.gallery) throw new Error("--gallery requires a directory path");
        break;
      case "--probe":
        opts.probePath = argv[++i];
        break;
      case "--gpu-mode":
        opts.gpuMode = argv[++i];
        break;
      case "--gpu-label":
        opts.gpuLabel = argv[++i];
        break;
      case "--artifact-url":
        opts.artifactUrl = argv[++i];
        break;
      case "--pr-number":
        opts.prNumber = argv[++i];
        break;
      case "--is-fork":
        opts.isFork = true;
        break;
      case "--head-sha":
        opts.headSha = argv[++i];
        break;
      case "--base-sha":
        opts.baseSha = argv[++i];
        break;
      default:
        throw new Error(`unknown argument "${arg}"`);
    }
  }
  if (!opts.gallery) throw new Error("--gallery <dir> is required");
  return opts;
}

const isEntrypoint =
  process.argv[1] &&
  path.resolve(process.argv[1]) === path.resolve(new URL(import.meta.url).pathname);
if (isEntrypoint) {
  try {
    const opts = parsePrGalleryArgs(process.argv.slice(2));
    const result = buildPrGallery(opts.gallery, opts);
    console.log(
      `Built PR gallery: ${result.counts.total} demos (${result.counts.healthy} healthy, ${result.counts.newFailures} new failures, ${result.counts.slower} slower, ${result.counts.stutter} stutter, ${result.counts.skipped} skipped)`,
    );
  } catch (err) {
    console.error(err?.message ?? err);
    process.exit(1);
  }
}
