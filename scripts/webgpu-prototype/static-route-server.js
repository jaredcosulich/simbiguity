// Ephemeral localhost HTTP server combining exact in-memory routes with
// disk-backed static-directory mounts (zero npm dependencies).
//
// Used by headless Chromium WebGPU/WebGL2 harnesses to serve `site/js/`
// (including WGSL shaders) directly from disk instead of maintaining manual
// filename allowlists, alongside per-run binary or JSON fixture routes.

import fs from "node:fs";
import http from "node:http";
import path from "node:path";

/** MIME types for static files served from mounted site directories. */
export const STATIC_MIME_TYPES = Object.freeze({
  ".html": "text/html; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".mjs": "application/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".wasm": "application/wasm",
  ".wgsl": "text/plain; charset=utf-8",
  ".vert": "text/plain; charset=utf-8",
  ".frag": "text/plain; charset=utf-8",
  ".sbbake": "application/octet-stream",
  ".sbmesh": "application/octet-stream",
  ".sbtex": "application/octet-stream",
  ".bin": "application/octet-stream",
  ".png": "image/png",
  ".svg": "image/svg+xml",
  ".txt": "text/plain; charset=utf-8",
});

/** Resolves a MIME Content-Type for a static file path. */
export function contentTypeForStaticPath(filePath) {
  const ext = path.extname(filePath).toLowerCase();
  return STATIC_MIME_TYPES[ext] || "application/octet-stream";
}

/** Builds the standard `/js` static-directory mount for `site/js/` (including WGSL shaders). */
export function siteJsStaticDirs(repoRoot) {
  return { "/js": path.join(repoRoot, "site/js") };
}

/**
 * Normalizes a prefix-to-directory mount table (`{ "/js": "/repo/site/js" }`)
 * into `{ prefix, root }` entries sorted longest-prefix-first so more specific
 * mounts take precedence over catch-all mounts such as `"/"`.
 */
export function normalizeStaticMounts(staticDirs) {
  if (!staticDirs) return [];
  if (Array.isArray(staticDirs)) return staticDirs;
  return Object.entries(staticDirs)
    .map(([rawPrefix, dir]) => {
      const trimmed = rawPrefix.replace(/^\/+|\/+$/g, "");
      return { prefix: trimmed ? `/${trimmed}` : "/", root: path.resolve(dir) };
    })
    .sort((a, b) => b.prefix.length - a.prefix.length);
}

/**
 * Resolves a request `urlPath` against a prefix-to-directory mount table
 * (`{ "/js": "/repo/site/js" }`) or pre-normalized mount list, rejecting path
 * traversal, malformed URI encodings, NUL bytes, and directories.
 */
export function resolveStaticMountFile(urlPath, staticDirs) {
  if (typeof urlPath !== "string" || !urlPath) return null;
  const mounts = normalizeStaticMounts(staticDirs);
  if (mounts.length === 0) return null;
  let clean;
  try {
    clean = decodeURIComponent(urlPath);
  } catch {
    return null;
  }
  if (clean.includes("\0")) return null;

  for (const { prefix, root } of mounts) {
    let rel;
    if (prefix === "/") {
      if (!clean.startsWith("/")) continue;
      rel = clean.replace(/^\/+/, "");
    } else if (clean === prefix || clean.startsWith(`${prefix}/`)) {
      rel = clean.slice(prefix.length).replace(/^\/+/, "");
    } else {
      continue;
    }
    if (!rel || rel.endsWith("/")) rel += "index.html";
    if (rel.split(/[\\/]/).includes("..")) return null;
    const target = path.resolve(root, rel);
    if (target !== root && !target.startsWith(root + path.sep)) return null;
    if (fs.existsSync(target) && !fs.statSync(target).isDirectory()) return target;
  }
  return null;
}

/**
 * Starts a local `127.0.0.1` HTTP server exposing a static route map
 * (`route -> { contentType, body }`) and optional mounted disk directories
 * (`staticDirs: { "/js": ".../site/js" }`) so headless browsers load binary
 * scenes, ES modules, and WGSL shaders directly over `fetch()` on a secure origin.
 */
export async function startStaticRouteServer(routes = {}, { staticDirs = null, cors = false } = {}) {
  const baseHeaders = cors ? { "Access-Control-Allow-Origin": "*" } : {};
  const mounts = normalizeStaticMounts(staticDirs);
  const server = http.createServer((req, res) => {
    const urlPath = (req.url || "/").split("?")[0];
    const entry = Object.hasOwn(routes, urlPath) ? routes[urlPath] : null;
    if (entry) {
      const body = typeof entry.body === "function" ? entry.body() : entry.body;
      res.writeHead(200, {
        ...baseHeaders,
        "Content-Type": entry.contentType || "application/octet-stream",
        "Cache-Control": "no-store",
      });
      res.end(body);
      return;
    }
    const staticFile = resolveStaticMountFile(urlPath, mounts);
    if (staticFile) {
      res.writeHead(200, {
        ...baseHeaders,
        "Content-Type": contentTypeForStaticPath(staticFile),
        "Cache-Control": "no-store",
      });
      res.end(fs.readFileSync(staticFile));
      return;
    }
    res.writeHead(404, { ...baseHeaders, "Content-Type": "text/plain" });
    res.end(`Not found: ${urlPath}`);
  });
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  const addr = server.address();
  return {
    port: addr.port,
    origin: `http://127.0.0.1:${addr.port}`,
    close: () => new Promise((resolve) => server.close(resolve)),
  };
}
