// Cold-load critical-path benchmark with CDP network emulation and `?early=0`
// A/B comparison. Measures HTML, JS module graph, `.wasm` download/compile,
// shader fetches, time to first picture, transferred bytes, unused preload
// warnings, and deterministic `?still=1` pixel parity.

import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";

import { loadDemoCatalog } from "./catalog.js";
import { withChromiumLock } from "./chromium-lock.js";
import {
  DEFAULT_DOWNLOAD_BYTES_PER_SEC,
  DEFAULT_LATENCY_MS,
  NAMED_LOAD_DEMOS,
  STILL_PARITY_DEMOS,
  diffRgbaPixels,
  formatLoadTable,
  round2,
  summarizeLoadComparison,
  summarizeLoadEntries,
} from "./load-summary.js";
import { mimeTypeForPath, resolveSafeStaticPath } from "./server.js";

export {
  DEFAULT_DOWNLOAD_BYTES_PER_SEC,
  DEFAULT_LATENCY_MS,
  NAMED_LOAD_DEMOS,
  STILL_PARITY_DEMOS,
  diffRgbaPixels,
  formatLoadTable,
  summarizeLoadComparison,
  summarizeLoadEntries,
};

const UNUSED_PRELOAD_RE = /preloaded using link preload but not used/i;
const PRELOAD_BLOCK_RE = /<!-- simbiguity:preload:begin -->[\s\S]*?<!-- simbiguity:preload:end -->\r?\n?/g;

async function startInstrumentedServer(rootDir) {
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
    stats.bytes += body.byteLength;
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

function buildReadyObserverInitScript() {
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

async function measureSingleColdLoad(browser, server, demo, opts) {
  const context = await browser.newContext({ viewport: { width: 960, height: 600 } });
  const page = await context.newPage();
  const cdp = await context.newCDPSession(page);
  await cdp.send("Network.enable");
  await cdp.send("Network.setCacheDisabled", { cacheDisabled: true });
  if (opts.latencyMs > 0) {
    await cdp.send("Network.emulateNetworkConditions", {
      offline: false,
      latency: opts.latencyMs,
      downloadThroughput: opts.downloadBytesPerSec,
      uploadThroughput: opts.downloadBytesPerSec,
    });
  }

  let unusedPreloadWarnings = 0;
  page.on("console", (msg) => {
    if (UNUSED_PRELOAD_RE.test(msg.text())) unusedPreloadWarnings += 1;
  });

  await page.addInitScript(buildReadyObserverInitScript());
  const query = opts.early ? "" : "?early=0";
  const hash = demo.scenarioHash || "";
  const url = `http://127.0.0.1:${server.port}/site/demos/${demo.slug}/index.html${query}${hash}`;
  server.resetStats();

  try {
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: opts.timeoutMs });
    const readyTimeout = Math.min(opts.timeoutMs, 15000);
    await page
      .waitForFunction(
        () =>
          window.__loadBenchReadyMs !== null
          || performance.getEntriesByName("flagship:first-picture").length > 0
          || document.body?.dataset?.ready === "true",
        { timeout: readyTimeout },
      )
      .catch(() => {});
    // Brief settle so any late unused-preload console warnings or async fetches flush.
    await page.waitForTimeout(150);

    const raw = await page.evaluate(() => {
      const navEntry = performance.getEntriesByType("navigation")[0] || null;
      const nav = navEntry
        ? {
            name: navEntry.name,
            responseEnd: navEntry.responseEnd,
            transferSize: navEntry.transferSize || 0,
            encodedBodySize: navEntry.encodedBodySize || 0,
          }
        : null;
      const resources = performance.getEntriesByType("resource").map((r) => ({
        name: r.name,
        initiatorType: r.initiatorType,
        startTime: r.startTime,
        responseEnd: r.responseEnd,
        transferSize: r.transferSize || 0,
        encodedBodySize: r.encodedBodySize || 0,
      }));
      const marks = {};
      for (const m of performance.getEntriesByType("mark")) {
        if (!(m.name in marks)) marks[m.name] = m.startTime;
      }
      const readyMs =
        window.__loadBenchReadyMs
        ?? (document.body?.dataset?.ready === "true" ? performance.now() : null);
      return { nav, resources, marks, readyMs };
    });

    const srvStats = server.readStats();
    const summary = summarizeLoadEntries({
      ...raw,
      unusedPreloadWarnings,
      cdpBytes: srvStats.bytes,
      latencyMs: opts.latencyMs,
    });
    summary.serverWasmRequests = srvStats.wasmRequests;
    return summary;
  } finally {
    await context.close();
  }
}

async function captureStillFramePixels(browser, port, slug, early, timeoutMs) {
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

/** Runs the `--mode load` cold-load critical-path benchmark and writes JSON output. */
export async function runColdLoadBench(opts, rootDir = process.cwd(), { loadPlaywright } = {}) {
  const manifestPath = path.resolve(rootDir, opts.manifest);
  const featuredPath = path.resolve(rootDir, opts.featured);
  const outPath = path.resolve(rootDir, opts.out);
  const demos = loadDemoCatalog(manifestPath, featuredPath, opts.demos);
  const latencyMs = opts.latencyMs ?? DEFAULT_LATENCY_MS;
  const downloadBytesPerSec = opts.downloadBytesPerSec ?? DEFAULT_DOWNLOAD_BYTES_PER_SEC;
  const timeoutMs = Math.max(opts.timeoutMs ?? 15000, latencyMs > 0 ? 25000 : 15000);

  const { chromium } = loadPlaywright();
  const measured = await withChromiumLock("exclusive", async () => {
    const server = await startInstrumentedServer(rootDir);
    const { port, close } = server;
    const browser = await chromium.launch({
      headless: !opts.headed,
      args: ["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"],
    });
    const env = {
      browser: `Chromium ${browser.version()}`,
      machine: `${os.type()} ${os.arch()}`,
    };
    try {
      const results = [];
      for (const demo of demos) {
        const before = await measureSingleColdLoad(browser, server, demo, {
          early: false,
          latencyMs,
          downloadBytesPerSec,
          timeoutMs,
        });
        const after = await measureSingleColdLoad(browser, server, demo, {
          early: true,
          latencyMs,
          downloadBytesPerSec,
          timeoutMs,
        });
        const deltaMs =
          before.firstPicture !== null && after.firstPicture !== null
            ? round2(before.firstPicture - after.firstPicture)
            : null;
        const reductionPct =
          before.firstPicture && before.firstPicture > 0 && after.firstPicture !== null
            ? round2(((before.firstPicture - after.firstPicture) / before.firstPicture) * 100)
            : null;
        const bytesGrowthPct =
          before.bytes > 0 ? round2(((after.bytes - before.bytes) / before.bytes) * 100) : 0;
        results.push({
          slug: demo.slug,
          before,
          after,
          deltaMs,
          reductionPct,
          bytesGrowthPct,
        });
      }

      const stillParity = {};
      const selectedSlugs = new Set(demos.map((d) => d.slug));
      for (const slug of STILL_PARITY_DEMOS) {
        if (!selectedSlugs.has(slug)) continue;
        const off = await captureStillFramePixels(browser, port, slug, false, timeoutMs);
        const on = await captureStillFramePixels(browser, port, slug, true, timeoutMs);
        const differingPixels = diffRgbaPixels(off, on);
        stillParity[slug] = {
          earlyOffHash: off.hash,
          earlyOnHash: on.hash,
          differingPixels,
          matches: differingPixels === 0,
        };
      }

      return { env, results, stillParity };
    } finally {
      await browser.close();
      await close();
    }
  });

  const summary = summarizeLoadComparison(measured.results, { latencyMs });
  const report = {
    kind: "cold-load",
    recordedAt: new Date().toISOString(),
    env: measured.env,
    config: {
      latencyMs,
      downloadBytesPerSec,
    },
    summary,
    stillParity: measured.stillParity,
    demos: measured.results,
  };

  fs.mkdirSync(path.dirname(outPath), { recursive: true });
  fs.writeFileSync(outPath, `${JSON.stringify(report, null, 2)}\n`);
  console.log(formatLoadTable(report));
  return report;
}
