// repeat-visit-metrics.js — pure helpers for the `--repeat-visit` benchmark:
// manifest generation, SHA-256 hashing, PNG pixel diff, URL normalization,
// ratio summaries, and `bench.json` merging.

import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";

import { decodePngRgba } from "./picture-metrics.js";

/** Default throttled connection: 20 Mbps downstream/upstream, 60 ms RTT. */
export const REPEAT_VISIT_NETWORK = Object.freeze({
  downMbps: 20,
  rttMs: 60,
  downloadThroughput: (20 * 1000 * 1000) / 8,
  uploadThroughput: (20 * 1000 * 1000) / 8,
});

/** Computes the first 16 lowercase hex digits of SHA-256 for a Buffer/Uint8Array. */
export function sha256Hex16(buf) {
  return crypto.createHash("sha256").update(buf).digest("hex").slice(0, 16);
}

/**
 * Generates `sw-manifest.json` into `outPath` via `xtask site-manifest`.
 * Prefers an already-built `target/release/xtask` or `target/debug/xtask`
 * binary when present, falling back to `cargo run -p xtask -- site-manifest`.
 */
export function generateTempSiteManifest(rootDir, outPath) {
  const siteDir = path.join(rootDir, "site");
  const candidates = [
    path.join(rootDir, "target", "release", "xtask"),
    path.join(rootDir, "target", "debug", "xtask"),
  ];
  for (const bin of candidates) {
    if (fs.existsSync(bin)) {
      try {
        execFileSync(bin, ["site-manifest", "--site-dir", siteDir, "--out", outPath], {
          cwd: rootDir,
          stdio: "pipe",
        });
        return JSON.parse(fs.readFileSync(outPath, "utf8"));
      } catch {
        // Fall through to cargo run if cached binary is stale or lacks subcommand.
      }
    }
  }
  execFileSync(
    "cargo",
    ["run", "-q", "-p", "xtask", "--", "site-manifest", "--site-dir", siteDir, "--out", outPath],
    { cwd: rootDir, stdio: "pipe" },
  );
  return JSON.parse(fs.readFileSync(outPath, "utf8"));
}

/** Computes mean absolute RGB pixel difference (0–255) between two PNG buffers. */
export function computeMeanAbsPixelDiff(pngA, pngB) {
  const a = decodePngRgba(pngA);
  const b = decodePngRgba(pngB);
  if (a.width !== b.width || a.height !== b.height) {
    throw new Error(`PNG dimensions differ: ${a.width}x${a.height} vs ${b.width}x${b.height}`);
  }
  const pixels = a.width * a.height;
  if (pixels === 0) return 0;
  let sum = 0;
  for (let i = 0; i < pixels * 4; i += 4) {
    sum += Math.abs(a.rgba[i] - b.rgba[i]);
    sum += Math.abs(a.rgba[i + 1] - b.rgba[i + 1]);
    sum += Math.abs(a.rgba[i + 2] - b.rgba[i + 2]);
  }
  return sum / (pixels * 3);
}

/** Extracts the site-relative POSIX path from a full URL beneath `scopeHref`. */
export function relPathFromSiteUrl(rawUrl, scopeHref) {
  try {
    const u = new URL(rawUrl);
    const s = new URL(scopeHref);
    if (u.origin !== s.origin || !u.pathname.startsWith(s.pathname)) return null;
    let rel = decodeURIComponent(u.pathname.slice(s.pathname.length));
    if (rel === "" || rel.endsWith("/")) rel += "index.html";
    return rel;
  } catch {
    return null;
  }
}

/** Computes speedup and first-visit overhead ratios from measured visit timings. */
export function computeRepeatVisitRatios({
  coldReadyMs,
  firstVisitNoSwReadyMs,
  revalidateReadyMs,
  revalidateDomContentLoadedMs,
  warmReadyMs,
  warmDomContentLoadedMs,
}) {
  const speedupVsRevalidate =
    warmReadyMs > 0 ? Math.round((revalidateReadyMs / warmReadyMs) * 100) / 100 : null;
  const domContentLoadedSpeedup =
    warmDomContentLoadedMs > 0
      ? Math.round((revalidateDomContentLoadedMs / warmDomContentLoadedMs) * 100) / 100
      : null;
  const firstVisitOverheadRatio =
    firstVisitNoSwReadyMs > 0
      ? Math.round((coldReadyMs / firstVisitNoSwReadyMs) * 1000) / 1000
      : null;
  return { speedupVsRevalidate, domContentLoadedSpeedup, firstVisitOverheadRatio };
}

/**
 * Merges a `repeatVisit` summary row into an existing `bench.json` payload
 * (preserving all native and browser-demo entries and `isBenchEntry` validity).
 */
export function mergeRepeatVisitIntoBench(existing, repeatVisitSummary) {
  const base = Array.isArray(existing) ? existing.filter((e) => e?.name !== "repeatVisit") : [];
  const demoValues = Object.values(repeatVisitSummary.demos ?? {});
  const warmMsList = demoValues
    .map((d) => d.warmReadyMs)
    .filter((n) => typeof n === "number" && Number.isFinite(n))
    .sort((a, b) => a - b);
  const medianWarmUs =
    warmMsList.length > 0 ? Math.round(warmMsList[Math.floor(warmMsList.length / 2)] * 1000) : 0;
  const maxWarmUs = warmMsList.length > 0 ? Math.round(warmMsList[warmMsList.length - 1] * 1000) : 0;

  return [
    ...base,
    {
      name: "repeatVisit",
      kind: "repeat-visit",
      medianUs: medianWarmUs,
      p95Us: maxWarmUs,
      repeatVisit: repeatVisitSummary,
    },
  ];
}
