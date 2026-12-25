// demo-manifest.js — Zero-dependency `[realism]` manifest parser and capture
// hash helper reading `site/demos/<slug>/demo.toml` for the derived 3D realism
// board.

import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";

/** Computes a deterministic SHA-256 hex digest over capture bytes. */
export function computeCaptureHash(bytes) {
  return crypto.createHash("sha256").update(bytes).digest("hex");
}

function stripTomlComment(line) {
  let inStr = false;
  let escaped = false;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i];
    if (ch === "\\" && inStr) {
      escaped = !escaped;
      continue;
    }
    if (ch === '"' && !escaped) {
      inStr = !inStr;
    } else if (ch === "#" && !inStr) {
      return line.slice(0, i);
    }
    escaped = false;
  }
  return line;
}

function parseTomlString(raw) {
  const s = raw.trim();
  if (!s.startsWith('"') || !s.endsWith('"')) {
    throw new Error(`Expected quoted string in demo.toml, got: ${raw}`);
  }
  return s.slice(1, -1).replace(/\\(["\\nt])/g, (_, c) => {
    if (c === "n") return "\n";
    if (c === "t") return "\t";
    return c;
  });
}

/**
 * Parses the `[realism]` table from a `site/demos/<slug>/demo.toml` file
 * (zero dependencies). Returns `null` when the manifest has no `[realism]`
 * table or `view_3d` is not `true`.
 */
export function parseDemoRealismToml(slug, tomlText) {
  let inRealism = false;
  let sawRealism = false;
  const spec = {
    slug,
    route: `demos/${slug}/`,
    view3d: false,
    pose: "default",
    hash: "",
    seed: 0,
    time: 0,
    settleFrames: 12,
    stabilityFrames: 8,
  };
  for (const rawLine of String(tomlText).split(/\r?\n/)) {
    const line = stripTomlComment(rawLine).trim();
    if (!line) continue;
    if (line.startsWith("[") && line.endsWith("]")) {
      inRealism = line === "[realism]";
      if (inRealism) sawRealism = true;
      continue;
    }
    if (!inRealism) continue;
    const eq = line.indexOf("=");
    if (eq < 0) continue;
    const key = line.slice(0, eq).trim();
    const val = line.slice(eq + 1).trim();
    if (key === "view_3d") spec.view3d = val === "true";
    else if (key === "pose") spec.pose = parseTomlString(val);
    else if (key === "hash") spec.hash = parseTomlString(val);
    else if (key === "seed") spec.seed = Number.parseInt(val, 10) || 0;
    else if (key === "time") spec.time = Number.parseFloat(val) || 0;
    else if (key === "settle_frames") spec.settleFrames = Number.parseInt(val, 10) || 12;
    else if (key === "stability_frames") spec.stabilityFrames = Number.parseInt(val, 10) || 8;
  }
  return sawRealism && spec.view3d ? spec : null;
}

/**
 * Reads a demo's deterministic capture pose, hash, seed, and time from
 * `site/demos/<slug>/demo.toml`. Returns `null` when not declared as a 3D view.
 */
export function loadDemoCaptureSpec(repoRoot, slug) {
  if (!slug) return null;
  const canonical = slug === "gallery" ? "material-library" : slug;
  const tomlPath = path.join(repoRoot, "site", "demos", canonical, "demo.toml");
  if (!fs.existsSync(tomlPath)) return null;
  const spec = parseDemoRealismToml(canonical, fs.readFileSync(tomlPath, "utf8"));
  if (!spec) return null;
  return { ...spec, tomlPath };
}

/**
 * Derives every 3D demo capture specification by scanning each demo's
 * `site/demos/<slug>/demo.toml` for `[realism] view_3d = true`, sorted
 * deterministically by slug.
 */
export function loadAll3dDemoSpecs(repoRoot) {
  const demosDir = path.join(repoRoot, "site", "demos");
  if (!fs.existsSync(demosDir)) return [];
  const entries = fs.readdirSync(demosDir, { withFileTypes: true });
  const specs = [];
  for (const entry of entries) {
    if (!entry.isDirectory()) continue;
    const spec = loadDemoCaptureSpec(repoRoot, entry.name);
    if (spec) specs.push(spec);
  }
  specs.sort((a, b) => a.slug.localeCompare(b.slug));
  return specs;
}
