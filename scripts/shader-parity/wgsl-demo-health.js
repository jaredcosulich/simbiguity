// wgsl-demo-health.js — Headless Chromium sweep verifying WebGL2 fallback when
// `navigator.gpu` is hidden, zero `.frag`/`.vert` fetches on the WebGPU path,
// and ready-time delta across every migrated 3D demo.

import path from "node:path";

import { withChromiumLock } from "../browser-bench/chromium-lock.js";
import { loadDemoCaptureSpec } from "../realism/demo-manifest.js";
import { WEBGPU_HEADLESS_ARGS, startStaticRouteServer } from "../webgpu-prototype/webgpu-harness.js";
import { loadPlaywright } from "./webgl2-harness.js";
import { discoverPickExecutorDemos, formatDemoUrl } from "./wgsl-demo-inventory.js";

async function probeSingleDemoHealth(browser, origin, slug, hash, query, hideGpu, timeoutMs) {
  const context = await browser.newContext({ viewport: { width: 320, height: 200 }, deviceScaleFactor: 1 });
  if (hideGpu) {
    await context.addInitScript(() => {
      Object.defineProperty(navigator, "gpu", { value: undefined, configurable: true });
    });
  }
  const page = await context.newPage();
  page.setDefaultTimeout(timeoutMs);
  const pageErrors = [];
  const glslRequests = [];
  page.on("pageerror", (err) => pageErrors.push(err.message));
  page.on("request", (req) => {
    const u = req.url();
    if (/\.(frag|vert)(?:[?#]|$)/i.test(u)) glslRequests.push(u);
  });
  const t0 = performance.now();
  try {
    await page.goto(formatDemoUrl(origin, slug, query, hash), { waitUntil: "domcontentloaded" });
    await page.waitForFunction(
      () => Boolean(document.body?.dataset?.renderer) && document.body?.dataset?.ready === "true",
      null,
      { timeout: timeoutMs },
    );
    const readyMs = performance.now() - t0;
    const info = await page.evaluate(() => {
      const canvases = [...document.querySelectorAll("canvas")];
      const best = canvases.reduce(
        (acc, c) => (c.width * c.height > acc.w * acc.h ? { w: c.width, h: c.height } : acc),
        { w: 0, h: 0 },
      );
      return {
        renderer: document.body.dataset.renderer || "",
        rendererLabel: document.body.dataset.rendererLabel || "",
        canvasW: best.w,
        canvasH: best.h,
      };
    });
    return { ok: true, ...info, readyMs, pageErrors, glslRequests };
  } catch (err) {
    return {
      ok: false,
      error: err.message,
      renderer: "",
      rendererLabel: "",
      canvasW: 0,
      canvasH: 0,
      readyMs: performance.now() - t0,
      pageErrors,
      glslRequests,
    };
  } finally {
    await context.close();
  }
}

/**
 * Verifies every demo in `demos` (defaults to all `pickExecutor` demos):
 *   1. Falls back to WebGL2 with zero page errors when `navigator.gpu` is hidden.
 *   2. Optionally loads on WebGPU (`?embed&webgpu=1`), checking zero `.frag`/`.vert`
 *      requests and recording ready-time delta vs WebGL2.
 */
export async function checkDemosFallbackAndWebGpuHealth({
  repoRoot,
  demos = null,
  checkWebGpuPath = true,
  perDemoTimeoutMs = 60_000,
  concurrency = 4,
} = {}) {
  const pw = loadPlaywright(repoRoot);
  if (!pw) return { available: false, reason: "Playwright not installed" };
  const slugList = demos ?? discoverPickExecutorDemos(repoRoot);

  return withChromiumLock("shared", async () => {
    const srv = await startStaticRouteServer({}, { staticDirs: { "/": path.join(repoRoot, "site") }, cors: true });
    const results = {};
    let fallbackPassedCount = 0;
    let totalGlslRequests = 0;
    let nextIdx = 0;

    const worker = async () => {
      const browser = await pw.chromium.launch({ headless: true, args: [...WEBGPU_HEADLESS_ARGS] });
      try {
        while (nextIdx < slugList.length) {
          const slug = slugList[nextIdx++];
          const spec = loadDemoCaptureSpec(repoRoot, slug);
          const hash = spec?.hash ?? "";
          const fallbackNoGpu = await probeSingleDemoHealth(
            browser,
            srv.origin,
            slug,
            hash,
            "?embed",
            true,
            perDemoTimeoutMs,
          );
          const passedFallback =
            fallbackNoGpu.ok &&
            fallbackNoGpu.renderer === "webgl2" &&
            fallbackNoGpu.canvasW > 0 &&
            fallbackNoGpu.canvasH > 0 &&
            fallbackNoGpu.pageErrors.length === 0;
          if (passedFallback) fallbackPassedCount += 1;

          let forcedWebGpu = null;
          let readyDeltaMs = null;
          if (checkWebGpuPath) {
            forcedWebGpu = await probeSingleDemoHealth(
              browser,
              srv.origin,
              slug,
              hash,
              "?embed&webgpu=1",
              false,
              perDemoTimeoutMs,
            );
            totalGlslRequests += forcedWebGpu.glslRequests.length;
            if (forcedWebGpu.ok && fallbackNoGpu.ok) {
              readyDeltaMs = forcedWebGpu.readyMs - fallbackNoGpu.readyMs;
            }
          }
          results[slug] = {
            passedFallback,
            fallbackNoGpu,
            forcedWebGpu,
            readyDeltaMs,
          };
        }
      } finally {
        await browser.close();
      }
    };

    try {
      const nWorkers = Math.max(1, Math.min(concurrency, slugList.length));
      await Promise.all(Array.from({ length: nWorkers }, () => worker()));
      return {
        available: true,
        demos: slugList,
        fallbackPassedCount,
        totalGlslRequests,
        results,
      };
    } finally {
      await srv.close();
    }
  });
}
