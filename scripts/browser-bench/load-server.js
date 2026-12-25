// Instrumented local HTTP server, ready-signal MutationObserver init script,
// WebGL renderer probe, and deterministic `?still=1` pixel capture helpers
// used by `scripts/browser-bench/load.js`.

import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";

import { mimeTypeForPath, resolveSafeStaticPath } from "./server.js";

const PRELOAD_BLOCK_RE = /<!-- simbiguity:preload:begin -->[\s\S]*?<!-- simbiguity:preload:end -->\r?\n?/g;
const SOFTWARE_GL_RE = /swiftshader|llvmpipe|softpipe|mesa offscreen|microsoft basic render/i;

/** Returns true when a WebGL renderer string identifies a CPU software rasterizer. */
export function isSoftwareGlRenderer(renderer) {
  return typeof renderer === "string" && SOFTWARE_GL_RE.test(renderer);
}

/**
 * Starts a local HTTP/1.1 static server that counts transferred bytes and
 * `.wasm` requests, and strips generated preload blocks when `?early=0` is
 * requested so A/B comparisons measure true pre-preload cold loads.
 */
export async function startInstrumentedServer(rootDir) {
  let stats = { bytes: 0, wasmRequests: 0 };
  const server = http.createServer((req, res) => {
    const reqUrl = String(req.url || "/");
    const filePath = resolveSafeStaticPath(rootDir, reqUrl);
    if (!filePath || !fs.existsSync(filePath) || fs.statSync(filePath).isDirectory()) {
      res.writeHead(404);
      res.end("Not Found");
      return;
    }
    let body = fs.readFileSync(filePath);
    if (filePath.endsWith(".html") && /[?&]early=0(?:&|$)/.test(reqUrl)) {
      const stripped = body.toString("utf8").replace(PRELOAD_BLOCK_RE, "");
      body = Buffer.from(stripped, "utf8");
    }
    // Exclude asynchronous post-first-picture `.sbtex` texture streams whose
    // background arrival races with the `ready + 150ms` measurement cutoff.
    if (!/\.sbtex(?:[?#]|$)/i.test(reqUrl)) {
      stats.bytes += body.byteLength;
    }
    if (/\.wasm(?:[?#]|$)/i.test(reqUrl)) stats.wasmRequests += 1;
    res.writeHead(200, {
      "Content-Type": mimeTypeForPath(filePath),
      "Content-Length": String(body.byteLength),
    });
    res.end(body);
  });

  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  const addr = server.address();
  const port = typeof addr === "object" && addr ? addr.port : 0;
  return {
    port,
    resetStats: () => { stats = { bytes: 0, wasmRequests: 0 }; },
    readStats: () => ({ ...stats }),
    close: () => new Promise((resolve) => server.close(resolve)),
  };
}

/** Builds the `addInitScript` snippet that timestamps `document.body.dataset.ready`. */
export function buildReadyObserverInitScript() {
  return `(() => {
    window.__loadBenchReadyMs = null;
    const check = () => {
      if (window.__loadBenchReadyMs !== null) return;
      const ready = document.body && document.body.dataset && document.body.dataset.ready;
      if (ready === "true" || ready === "1") {
        window.__loadBenchReadyMs = performance.now();
      }
    };
    const obs = new MutationObserver(check);
    const start = () => {
      check();
      if (document.documentElement) {
        obs.observe(document.documentElement, {
          attributes: true,
          subtree: true,
          childList: true,
          attributeFilter: ["data-ready"],
        });
      }
    };
    if (document.documentElement) start();
    else document.addEventListener("DOMContentLoaded", start, { once: true });
  })();`;
}

/** Captures a deterministic `?still=1` canvas RGBA readback and SHA-256 hash. */
export async function captureStillFramePixels(browser, port, slug, early, timeoutMs) {
  const context = await browser.newContext({ viewport: { width: 960, height: 600 } });
  const page = await context.newPage();
  const query = early ? "?still=1" : "?early=0&still=1";
  const url = `http://127.0.0.1:${port}/site/demos/${slug}/index.html${query}#still=1`;
  try {
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: timeoutMs });
    await page.waitForFunction(() => document.body?.dataset?.ready === "true", { timeout: timeoutMs });
    await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
    const data = await page.evaluate(() => {
      const exec = globalThis.__simbiguityLastExecutor;
      if (exec && typeof exec.readCanvasRgba === "function") {
        const frame = exec.readCanvasRgba();
        return {
          width: frame.width,
          height: frame.height,
          rgba: Array.from(frame.rgba),
        };
      }
      const canvas = document.getElementById("view");
      if (!canvas) return null;
      return { dataUrl: canvas.toDataURL("image/png") };
    });
    if (!data) return { hash: null, pixels: null };
    if (Array.isArray(data.rgba)) {
      const buf = Buffer.from(data.rgba);
      const hash = crypto.createHash("sha256").update(buf).digest("hex");
      return { hash, width: data.width, height: data.height, buf };
    }
    const hash = crypto.createHash("sha256").update(String(data.dataUrl)).digest("hex");
    return { hash, buf: null };
  } finally {
    await context.close();
  }
}

/** Probes the active WebGL2 renderer string inside a fresh browser page. */
export async function probeBrowserGlRenderer(browser) {
  const context = await browser.newContext();
  const page = await context.newPage();
  try {
    const renderer = await page.evaluate(() => {
      const canvas = document.createElement("canvas");
      const gl = canvas.getContext("webgl2") || canvas.getContext("webgl");
      if (!gl) return "";
      const dbg = gl.getExtension("WEBGL_debug_renderer_info");
      if (dbg) {
        const unmasked = gl.getParameter(dbg.UNMASKED_RENDERER_WEBGL);
        if (typeof unmasked === "string" && unmasked.length > 0) return unmasked;
      }
      return String(gl.getParameter(gl.RENDERER) || "");
    });
    return {
      glRenderer: renderer || "unknown",
      softwareRenderer: isSoftwareGlRenderer(renderer),
    };
  } finally {
    await context.close();
  }
}

const UNUSED_PRELOAD_WARN_RE = /preloaded using link preload but not used/i;

/**
 * Loads every demo in `slugs` through headless Chromium (cache disabled,
 * bounded concurrency) and counts Chrome's "preloaded using link preload but
 * not used" console warnings across all pages.
 */
export async function measureUnusedPreloadWarnings(
  slugs,
  rootDir,
  { loadPlaywright, withLock, concurrency = 6, timeoutMs = 15000, settleMs = 200 } = {},
) {
  const { chromium } = loadPlaywright();
  const run = async () => {
    const server = await startInstrumentedServer(rootDir);
    const browser = await chromium.launch({
      headless: true,
      args: ["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"],
    });
    const byDemo = {};
    let nextIdx = 0;
    try {
      const workerCount = Math.max(1, Math.min(concurrency, slugs.length));
      const workers = Array.from({ length: workerCount }, async () => {
        while (nextIdx < slugs.length) {
          const slug = slugs[nextIdx++];
          const context = await browser.newContext({ viewport: { width: 640, height: 400 } });
          const page = await context.newPage();
          let warnings = 0;
          page.on("console", (msg) => {
            if (UNUSED_PRELOAD_WARN_RE.test(msg.text())) warnings += 1;
          });
          try {
            const cdp = await context.newCDPSession(page);
            await cdp.send("Network.enable");
            await cdp.send("Network.setCacheDisabled", { cacheDisabled: true });
            const url = `http://127.0.0.1:${server.port}/site/demos/${slug}/index.html`;
            await page.goto(url, { waitUntil: "load", timeout: timeoutMs }).catch(() => {});
            await page.waitForTimeout(settleMs);
          } finally {
            byDemo[slug] = warnings;
            await context.close();
          }
        }
      });
      await Promise.all(workers);
    } finally {
      await browser.close();
      await server.close();
    }
    const totalWarnings = Object.values(byDemo).reduce((a, b) => a + b, 0);
    return { demosChecked: slugs.length, totalWarnings, byDemo };
  };
  return typeof withLock === "function" ? withLock("exclusive", run) : run();
}
