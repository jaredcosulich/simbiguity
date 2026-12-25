// repeat-visit-verify.js — CDP network emulation, manifest route wiring,
// Cache Storage SHA-256 verification, and still-frame pixel parity checks for
// the `--repeat-visit` benchmark.

import {
  REPEAT_VISIT_NETWORK,
  computeMeanAbsPixelDiff,
  relPathFromSiteUrl,
} from "./repeat-visit-metrics.js";

/** Applies throttled/unthrottled or offline network emulation to a CDP session. */
export async function applyNetworkConditions(cdp, { offline = false, throttled = true } = {}) {
  await cdp.send("Network.enable");
  await cdp.send("Network.emulateNetworkConditions", {
    offline,
    latency: throttled ? REPEAT_VISIT_NETWORK.rttMs : 0,
    downloadThroughput: throttled ? REPEAT_VISIT_NETWORK.downloadThroughput : -1,
    uploadThroughput: throttled ? REPEAT_VISIT_NETWORK.uploadThroughput : -1,
  });
}

/** Serves the generated `sw-manifest.json` from memory for the local static server origin. */
export async function installManifestRoute(page, port, manifestJson) {
  const exactUrl = `http://127.0.0.1:${port}/site/sw-manifest.json`;
  await page.route(exactUrl, async (route) => {
    await route.fulfill({
      status: 200,
      contentType: "application/json; charset=utf-8",
      headers: { "Cache-Control": "no-store" },
      body: manifestJson,
    });
  });
}

/** Waits until a demo page sets `document.body.dataset.ready = "true"`. */
export async function waitForDemoReady(page, timeoutMs) {
  await page.waitForFunction(() => document.body?.dataset?.ready === "true", {
    timeout: timeoutMs,
  });
}

/**
 * Re-hashes every cached entry in `simbiguity-v<manifest.version>` inside the
 * browser context and compares both hash16 and byte length against `manifest`.
 */
export async function verifyCacheHashesInContext(page, manifest, scopeHref) {
  const entries = await page.evaluate(
    async ({ version, scope }) => {
      const cache = await caches.open(`simbiguity-v${version}`);
      const keys = await cache.keys();
      const out = [];
      for (const req of keys) {
        const res = await cache.match(req);
        if (!res) continue;
        const buf = await res.arrayBuffer();
        const bytes = new Uint8Array(buf);
        const digest = await crypto.subtle.digest("SHA-256", bytes);
        const hex = Array.from(new Uint8Array(digest))
          .map((b) => b.toString(16).padStart(2, "0"))
          .join("")
          .slice(0, 16);
        out.push({ url: req.url, hash16: hex, bytes: bytes.byteLength, scope });
      }
      return out;
    },
    { version: manifest.version, scope: scopeHref },
  );

  let checked = 0;
  const mismatches = [];
  for (const item of entries) {
    const rel = relPathFromSiteUrl(item.url, scopeHref);
    const expected = rel ? manifest.files[rel] : null;
    if (!expected) {
      mismatches.push({ url: item.url, reason: "unlisted-in-manifest" });
      continue;
    }
    checked += 1;
    if (expected[0] !== item.hash16 || expected[1] !== item.bytes) {
      mismatches.push({
        rel,
        expectedHash: expected[0],
        actualHash: item.hash16,
        expectedBytes: expected[1],
        actualBytes: item.bytes,
      });
    }
  }
  return { checked, mismatches };
}

/**
 * Captures the deterministic still frame (`?still=1#still=1`) of `slug` once
 * from the network (`?sw=0`) and once from the warm service-worker cache, and
 * returns the mean absolute RGB pixel difference (0–255).
 */
export async function measureStillFrameParity(browser, port, slug, manifestJson, timeoutMs) {
  const scopeHref = `http://127.0.0.1:${port}/site/`;
  const netCtx = await browser.newContext({ viewport: { width: 960, height: 600 } });
  let netPng;
  try {
    const page = await netCtx.newPage();
    await page.goto(`${scopeHref}demos/${slug}/index.html?still=1&sw=0#still=1`, {
      waitUntil: "domcontentloaded",
      timeout: timeoutMs,
    });
    await waitForDemoReady(page, timeoutMs);
    await page.waitForTimeout(200);
    const canvas = page.locator("canvas").first();
    netPng = await canvas.screenshot();
  } finally {
    await netCtx.close();
  }

  const swCtx = await browser.newContext({ viewport: { width: 960, height: 600 } });
  await swCtx.addInitScript(() => {
    globalThis.__SIMBIGUITY_SW__ = true;
  });
  let swPng;
  try {
    const prime = await swCtx.newPage();
    await installManifestRoute(prime, port, manifestJson);
    await prime.goto(`${scopeHref}demos/${slug}/index.html?still=1#still=1`, {
      waitUntil: "domcontentloaded",
      timeout: timeoutMs,
    });
    await waitForDemoReady(prime, timeoutMs);
    await prime.evaluate(() => globalThis.__simbiguitySwReady);
    await prime.close();

    const warm = await swCtx.newPage();
    await installManifestRoute(warm, port, manifestJson);
    const cdp = await swCtx.newCDPSession(warm);
    await cdp.send("Network.enable");
    await cdp.send("Network.clearBrowserCache");
    await warm.goto(`${scopeHref}demos/${slug}/index.html?still=1#still=1`, {
      waitUntil: "domcontentloaded",
      timeout: timeoutMs,
    });
    await waitForDemoReady(warm, timeoutMs);
    await warm.waitForTimeout(200);
    const canvas = warm.locator("canvas").first();
    swPng = await canvas.screenshot();
  } finally {
    await swCtx.close();
  }

  const meanAbsDiff = Math.round(computeMeanAbsPixelDiff(netPng, swPng) * 10000) / 10000;
  return { slug, meanAbsDiff };
}
