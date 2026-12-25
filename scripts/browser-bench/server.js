// Safe ephemeral static HTTP server for serving the simbiguity site to headless Chromium.

import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";

const MIME_TYPES = Object.freeze({
  ".css": "text/css; charset=utf-8",
  ".html": "text/html; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".mjs": "application/javascript; charset=utf-8",
  ".png": "image/png",
  ".sbbake": "application/octet-stream",
  ".sbmesh": "application/octet-stream",
  ".sbtex": "application/octet-stream",
  ".svg": "image/svg+xml",
  ".txt": "text/plain; charset=utf-8",
  ".wasm": "application/wasm",
});

/** Resolves the HTTP Content-Type header for a static file path. */
export function mimeTypeForPath(filePath) {
  const ext = path.extname(filePath).toLowerCase();
  return MIME_TYPES[ext] ?? "application/octet-stream";
}

/**
 * Resolves a request URL path safely beneath `rootDir`, returning `null` if
 * the resolved path escapes `rootDir` (path traversal guard).
 */
export function resolveSafeStaticPath(rootDir, urlPath) {
  const cleanUrl = String(urlPath || "/").split("?")[0].split("#")[0];
  let decoded;
  try {
    decoded = decodeURIComponent(cleanUrl);
  } catch {
    return null;
  }
  const rel = decoded.replace(/^\/+/, "");
  const candidate = path.resolve(rootDir, rel || "index.html");
  const normalizedRoot = path.resolve(rootDir);
  if (candidate !== normalizedRoot && !candidate.startsWith(`${normalizedRoot}${path.sep}`)) {
    return null;
  }
  if (fs.existsSync(candidate) && fs.statSync(candidate).isDirectory()) {
    return path.join(candidate, "index.html");
  }
  return candidate;
}

/**
 * Starts a localhost static server on an ephemeral port and returns
 * `{ server, port, close, setCacheControl }`.
 *
 * When `options.pagesHeaders` is `true`, serves GitHub Pages-style
 * `Cache-Control` (default `max-age=600`) and strong SHA-256 `ETag` headers,
 * replying `304 Not Modified` on matching `If-None-Match`.
 */
export async function startStaticServer(rootDir, options = {}) {
  const pagesHeaders = Boolean(options.pagesHeaders);
  const isolate = options.isolate !== false;
  let cacheControl = options.cacheControl ?? "max-age=600";
  const etagCache = new Map();
  const stats = { total: 0, status200: 0, status304: 0, status404: 0 };

  const server = http.createServer((req, res) => {
    stats.total += 1;
    const filePath = resolveSafeStaticPath(rootDir, req.url);
    if (!filePath || !fs.existsSync(filePath) || fs.statSync(filePath).isDirectory()) {
      stats.status404 += 1;
      res.writeHead(404);
      res.end("Not Found");
      return;
    }

    const baseHeaders = {
      "Content-Type": mimeTypeForPath(filePath),
    };
    if (isolate) {
      baseHeaders["Cross-Origin-Opener-Policy"] = "same-origin";
      baseHeaders["Cross-Origin-Embedder-Policy"] = "require-corp";
      baseHeaders["Cross-Origin-Resource-Policy"] = "same-origin";
    }

    const body = fs.readFileSync(filePath);
    if (pagesHeaders) {
      let etag = etagCache.get(filePath);
      if (!etag) {
        const digest = crypto.createHash("sha256").update(body).digest("hex").slice(0, 16);
        etag = `"${digest}"`;
        etagCache.set(filePath, etag);
      }
      baseHeaders["Cache-Control"] = cacheControl;
      baseHeaders.ETag = etag;
      const inm = req.headers["if-none-match"];
      if (inm && inm.split(",").map((s) => s.trim()).includes(etag)) {
        stats.status304 += 1;
        res.writeHead(304, baseHeaders);
        res.end();
        return;
      }
    }

    stats.status200 += 1;
    res.writeHead(200, baseHeaders);
    res.end(body);
  });

  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  const addr = server.address();
  const port = typeof addr === "object" && addr ? addr.port : 0;
  return {
    server,
    port,
    setCacheControl: (next) => {
      cacheControl = next;
    },
    getStats: () => ({ ...stats }),
    resetStats: () => {
      stats.total = 0;
      stats.status200 = 0;
      stats.status304 = 0;
      stats.status404 = 0;
    },
    close: () => new Promise((resolve) => server.close(resolve)),
  };
}
