// repeat-visit.js — measures service-worker repeat-visit speed, offline ready,
// network bytes before ready, response hash integrity, first-visit overhead,
// and still-frame pixel parity under GitHub Pages headers + throttled network.

import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { withChromiumLock } from "./chromium-lock.js";
import {
  REPEAT_VISIT_NETWORK,
  computeMeanAbsPixelDiff,
  computeRepeatVisitRatios,
  generateTempSiteManifest,
  mergeRepeatVisitIntoBench,
  relPathFromSiteUrl,
  sha256Hex16,
} from "./repeat-visit-metrics.js";
import {
  applyNetworkConditions,
  installManifestRoute,
  measureStillFrameParity,
  verifyCacheHashesInContext,
  waitForDemoReady,
} from "./repeat-visit-verify.js";
import { startStaticServer } from "./server.js";

export {
  REPEAT_VISIT_NETWORK,
  computeMeanAbsPixelDiff,
  generateTempSiteManifest,
  mergeRepeatVisitIntoBench,
};

async function measureFirstVisitNoSw(browser, port, slug, manifestJson, timeoutMs) {
  const context = await browser.newContext({ viewport: { width: 960, height: 600 } });
  const page = await context.newPage();
  await installManifestRoute(page, port, manifestJson);
  const cdp = await context.newCDPSession(page);
  await applyNetworkConditions(cdp, { offline: false, throttled: true });
  const url = `http://127.0.0.1:${port}/site/demos/${slug}/index.html?sw=0`;
  try {
    const t0 = performance.now();
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: timeoutMs });
    await waitForDemoReady(page, timeoutMs);
    return Math.round((performance.now() - t0) * 10) / 10;
  } finally {
    await context.close();
  }
}

async function measureRevalidatingVisit(browser, serverHandle, port, slug, timeoutMs) {
  const context = await browser.newContext({ viewport: { width: 960, height: 600 } });
  const url = `http://127.0.0.1:${port}/site/demos/${slug}/index.html?sw=0`;
  try {
    // Prime HTTP cache with `no-cache` + ETag so the second visit must revalidate
    // every cached file via conditional `If-None-Match` -> `304 Not Modified`,
    // matching GitHub Pages after its 10-minute `max-age=600` expires.
    serverHandle.setCacheControl("no-cache");
    const primePage = await context.newPage();
    await primePage.goto(url, { waitUntil: "domcontentloaded", timeout: timeoutMs });
    await waitForDemoReady(primePage, timeoutMs);
    await primePage.close();

    serverHandle.resetStats();
    const page = await context.newPage();
    const cdp = await context.newCDPSession(page);
    await applyNetworkConditions(cdp, { offline: false, throttled: true });

    const t0 = performance.now();
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: timeoutMs });
    const revalidateDomContentLoadedMs = Math.round((performance.now() - t0) * 10) / 10;
    await waitForDemoReady(page, timeoutMs);
    const revalidateReadyMs = Math.round((performance.now() - t0) * 10) / 10;
    const revalidated304Count = serverHandle.getStats().status304;
    await page.close();
    return { revalidateReadyMs, revalidateDomContentLoadedMs, revalidated304Count };
  } finally {
    serverHandle.setCacheControl("max-age=600");
    await context.close();
  }
}

async function measureSwLifecycleForDemo(browser, port, slug, manifest, manifestJson, timeoutMs) {
  const scopeHref = `http://127.0.0.1:${port}/site/`;
  const url = `${scopeHref}demos/${slug}/index.html`;
  const context = await browser.newContext({ viewport: { width: 960, height: 600 } });
  await context.addInitScript(() => {
    globalThis.__SIMBIGUITY_SW__ = true;
  });

  try {
    // 1. Cold visit (first visit with SW enabled; SW registers after dataset.ready).
    const coldPage = await context.newPage();
    await installManifestRoute(coldPage, port, manifestJson);
    const coldCdp = await context.newCDPSession(coldPage);
    await applyNetworkConditions(coldCdp, { offline: false, throttled: true });

    const tCold0 = performance.now();
    await coldPage.goto(url, { waitUntil: "domcontentloaded", timeout: timeoutMs });
    await waitForDemoReady(coldPage, timeoutMs);
    const coldReadyMs = Math.round((performance.now() - tCold0) * 10) / 10;

    // Unthrottle briefly so background warming finishes quickly before we test warm/offline.
    await applyNetworkConditions(coldCdp, { offline: false, throttled: false });
    await coldPage.evaluate(() => globalThis.__simbiguitySwReady);
    await coldPage.close();

    // 2. Warm visit (HTTP browser cache cleared, throttled 20 Mbps / 60 ms RTT).
    const warmPage = await context.newPage();
    await installManifestRoute(warmPage, port, manifestJson);
    const warmCdp = await context.newCDPSession(warmPage);
    await warmCdp.send("Network.enable");
    await warmCdp.send("Network.clearBrowserCache");
    await applyNetworkConditions(warmCdp, { offline: false, throttled: true });

    const requestMeta = new Map();
    const swServedIds = [];
    let recordingBytes = true;
    let networkBytesBeforeReady = 0;

    warmCdp.on("Network.responseReceived", (ev) => {
      const fromSw = Boolean(ev.response?.fromServiceWorker);
      const fromCache = Boolean(ev.response?.fromDiskCache || ev.response?.fromPrefetchCache);
      requestMeta.set(ev.requestId, {
        url: ev.response?.url ?? "",
        fromSw,
        fromCache,
      });
      if (fromSw) {
        swServedIds.push({ requestId: ev.requestId, url: ev.response?.url ?? "" });
      }
    });

    warmCdp.on("Network.loadingFinished", (ev) => {
      if (!recordingBytes) return;
      const meta = requestMeta.get(ev.requestId);
      if (!meta || (!meta.fromSw && !meta.fromCache)) {
        networkBytesBeforeReady += Math.max(0, Number(ev.encodedDataLength) || 0);
      }
    });

    const tWarm0 = performance.now();
    await warmPage.goto(url, { waitUntil: "domcontentloaded", timeout: timeoutMs });
    const warmDomContentLoadedMs = Math.round((performance.now() - tWarm0) * 10) / 10;
    await waitForDemoReady(warmPage, timeoutMs);
    const warmReadyMs = Math.round((performance.now() - tWarm0) * 10) / 10;
    recordingBytes = false;

    // Re-hash every response the worker served against the manifest.
    let swServedChecked = 0;
    const swServedMismatches = [];
    for (const item of swServedIds) {
      const rel = relPathFromSiteUrl(item.url, scopeHref);
      if (!rel || !manifest.files[rel]) continue;
      try {
        const bodyRes = await warmCdp.send("Network.getResponseBody", {
          requestId: item.requestId,
        });
        const buf = bodyRes.base64Encoded
          ? Buffer.from(bodyRes.body, "base64")
          : Buffer.from(bodyRes.body, "utf8");
        const actualHash = sha256Hex16(buf);
        const expectedHash = manifest.files[rel][0];
        swServedChecked += 1;
        if (actualHash !== expectedHash) {
          swServedMismatches.push({ rel, expectedHash, actualHash });
        }
      } catch {
        // Response body evicted from DevTools buffer; still verified via Cache Storage below.
      }
    }

    const cacheVerify = await verifyCacheHashesInContext(warmPage, manifest, scopeHref);
    await warmPage.evaluate(() => globalThis.__simbiguitySwReady);
    await warmPage.close();

    // 3. Offline visit (context offline, browser HTTP cache cleared).
    const offlinePage = await context.newPage();
    const offlineCdp = await context.newCDPSession(offlinePage);
    await offlineCdp.send("Network.enable");
    await offlineCdp.send("Network.clearBrowserCache");
    await context.setOffline(true);

    let offlineReady = false;
    let offlineReadyMs = null;
    try {
      const tOff0 = performance.now();
      await offlinePage.goto(url, { waitUntil: "domcontentloaded", timeout: timeoutMs });
      await waitForDemoReady(offlinePage, timeoutMs);
      offlineReadyMs = Math.round((performance.now() - tOff0) * 10) / 10;
      offlineReady = true;
    } catch {
      offlineReady = false;
    } finally {
      await context.setOffline(false);
      await offlinePage.close();
    }

    const servedBytesMatchManifest =
      cacheVerify.checked > 0 &&
      cacheVerify.mismatches.length === 0 &&
      swServedMismatches.length === 0;

    return {
      coldReadyMs,
      warmReadyMs,
      warmDomContentLoadedMs,
      offlineReady,
      offlineReadyMs,
      networkBytesBeforeReady,
      networkMbBeforeReady: Math.round((networkBytesBeforeReady / (1024 * 1024)) * 10000) / 10000,
      swServedResponsesChecked: swServedChecked,
      cacheEntriesChecked: cacheVerify.checked,
      servedBytesMatchManifest,
      hashMismatches: [...swServedMismatches, ...cacheVerify.mismatches],
    };
  } finally {
    await context.close();
  }
}

/**
 * Runs the `--repeat-visit <demo,...>` benchmark mode and writes results under
 * `repeatVisit` in `opts.out` (default `site/status/bench.json`).
 */
export async function runRepeatVisitBench(opts, rootDir = process.cwd(), { loadPlaywright } = {}) {
  const slugs = opts.repeatVisitDemos?.length ? opts.repeatVisitDemos : ["flagship-room", "dunes"];
  const timeoutMs = Math.max(opts.timeoutMs ?? 15000, 30000);
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "simbiguity-sw-bench-"));
  const manifestPath = path.join(tmpDir, "sw-manifest.json");

  try {
    const manifest = generateTempSiteManifest(rootDir, manifestPath);
    const manifestJson = fs.readFileSync(manifestPath, "utf8");
    const { chromium } = loadPlaywright();

    const summary = await withChromiumLock("exclusive", async () => {
      const serverHandle = await startStaticServer(rootDir, { pagesHeaders: true });
      const browser = await chromium.launch({
        headless: !opts.headed,
        args: ["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"],
      });

      const demosOut = {};
      try {
        for (const slug of slugs) {
          const firstVisitNoSwReadyMs = await measureFirstVisitNoSw(
            browser,
            serverHandle.port,
            slug,
            manifestJson,
            timeoutMs,
          );
          const {
            revalidateReadyMs,
            revalidateDomContentLoadedMs,
            revalidated304Count,
          } = await measureRevalidatingVisit(
            browser,
            serverHandle,
            serverHandle.port,
            slug,
            timeoutMs,
          );
          const swStats = await measureSwLifecycleForDemo(
            browser,
            serverHandle.port,
            slug,
            manifest,
            manifestJson,
            timeoutMs,
          );
          const ratios = computeRepeatVisitRatios({
            coldReadyMs: swStats.coldReadyMs,
            firstVisitNoSwReadyMs,
            revalidateReadyMs,
            revalidateDomContentLoadedMs,
            warmReadyMs: swStats.warmReadyMs,
            warmDomContentLoadedMs: swStats.warmDomContentLoadedMs,
          });

          demosOut[slug] = {
            coldReadyMs: swStats.coldReadyMs,
            firstVisitNoSwReadyMs,
            firstVisitOverheadRatio: ratios.firstVisitOverheadRatio,
            revalidateReadyMs,
            revalidateDomContentLoadedMs,
            revalidated304Count,
            warmReadyMs: swStats.warmReadyMs,
            warmDomContentLoadedMs: swStats.warmDomContentLoadedMs,
            speedupVsRevalidate: ratios.speedupVsRevalidate,
            domContentLoadedSpeedup: ratios.domContentLoadedSpeedup,
            offlineReady: swStats.offlineReady,
            offlineReadyMs: swStats.offlineReadyMs,
            networkBytesBeforeReady: swStats.networkBytesBeforeReady,
            networkMbBeforeReady: swStats.networkMbBeforeReady,
            swServedResponsesChecked: swStats.swServedResponsesChecked,
            cacheEntriesChecked: swStats.cacheEntriesChecked,
            servedBytesMatchManifest: swStats.servedBytesMatchManifest,
          };
        }

        const stillFrameDiff = await measureStillFrameParity(
          browser,
          serverHandle.port,
          "glaciers",
          manifestJson,
          timeoutMs,
        );

        return {
          recordedAt: new Date().toISOString(),
          manifestVersion: manifest.version,
          manifestFileCount: Object.keys(manifest.files).length,
          network: {
            downMbps: REPEAT_VISIT_NETWORK.downMbps,
            rttMs: REPEAT_VISIT_NETWORK.rttMs,
          },
          browser: `Chromium ${browser.version()}`,
          machine: `${os.type()} ${os.arch()}`,
          demos: demosOut,
          stillFrameDiff,
        };
      } finally {
        await browser.close();
        await serverHandle.close();
      }
    });

    const outPath = path.resolve(rootDir, opts.out || "site/status/bench.json");
    let existing = [];
    if (fs.existsSync(outPath)) {
      try {
        existing = JSON.parse(fs.readFileSync(outPath, "utf8"));
      } catch {
        existing = [];
      }
    }
    const merged = mergeRepeatVisitIntoBench(existing, summary);
    fs.mkdirSync(path.dirname(outPath), { recursive: true });
    fs.writeFileSync(outPath, `${JSON.stringify(merged, null, 2)}\n`);
    return summary;
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}
