// Safe ephemeral static HTTP server for serving the simbiguity site to headless Chromium.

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

/** Starts a localhost static server on an ephemeral port and returns `{ server, port, close }`. */
export async function startStaticServer(rootDir) {
  const server = http.createServer((req, res) => {
    const filePath = resolveSafeStaticPath(rootDir, req.url);
    if (!filePath || !fs.existsSync(filePath) || fs.statSync(filePath).isDirectory()) {
      res.writeHead(404);
      res.end("Not Found");
      return;
    }
    res.writeHead(200, {
      "Content-Type": mimeTypeForPath(filePath),
      "Cross-Origin-Opener-Policy": "same-origin",
      "Cross-Origin-Embedder-Policy": "require-corp",
    });
    res.end(fs.readFileSync(filePath));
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
    close: () => new Promise((resolve) => server.close(resolve)),
  };
}
