// Single-demo Playwright measurement and failure mapping for
// `scripts/browser-bench/demo-health.js`.

import { countLongFrames, parseDemoReadoutMs } from "./demo-health-metrics.js";
import { evaluateDemoPicture, findBrokenReadouts } from "./demo-health-eval.js";
import {
  buildHealthProbeInitScript,
  capturePrimaryVisualPng,
  collectDomReadouts,
  driveDemoInteraction,
} from "./demo-health-probe.js";
import { buildSkippedDemoEntry, saveGalleryCapture } from "./demo-health-gallery.js";
import { summarizeSamples } from "./stats.js";
import { WALK_VIEWPORT } from "./walk.js";

/** Builds a standardized failed demo-health entry when measuring a demo throws. */
export function buildFailedDemoEntry(demo, interaction, error) {
  return {
    slug: demo.slug,
    title: demo.title || demo.slug,
    interaction,
    ready: false,
    loadMs: null,
    interactionP50Ms: null,
    interactionP95Ms: null,
    interactionP99Ms: null,
    interactionMaxMs: null,
    longFrameCount: 0,
    sampleCount: 0,
    pageFrameMs: null,
    pageStepMs: null,
    picture: evaluateDemoPicture([]),
    brokenReadouts: [],
    error,
  };
}

/** Loads one demo in Playwright, captures load/interact frames, and returns raw health metrics. */
export async function measureSingleDemo(browser, port, demo, opts) {
  const page = await browser.newPage({
    viewport: { width: WALK_VIEWPORT.width, height: WALK_VIEWPORT.height },
    deviceScaleFactor: WALK_VIEWPORT.dpr,
  });
  await page.addInitScript(buildHealthProbeInitScript());
  const url = `http://127.0.0.1:${port}/site/demos/${demo.slug}/index.html`;
  const interaction = demo.interaction || "orbit";

  try {
    const t0 = Date.now();
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: opts.timeoutMs });
    let ready = true;
    try {
      await page.waitForFunction(() => document.body?.dataset?.ready === "true", {
        timeout: opts.timeoutMs,
      });
    } catch {
      ready = false;
    }
    const loadMs = Date.now() - t0;

    const capturedFrames = [];
    const pngBefore = await capturePrimaryVisualPng(page);
    if (pngBefore) capturedFrames.push({ phase: "load", cameraMoved: false, png: pngBefore });

    await page.evaluate(() => window.__demoHealthProbe?.start?.());
    await driveDemoInteraction(page, interaction, Math.round(opts.interactionSeconds * 1000));
    const pngAfter = await capturePrimaryVisualPng(page);
    if (pngAfter) capturedFrames.push({ phase: "interact", cameraMoved: true, png: pngAfter });
    await saveGalleryCapture(page, demo.slug, opts.screenshotDir, pngAfter || pngBefore);

    const probe = await page.evaluate(
      () =>
        window.__demoHealthProbe?.stop?.() ?? {
          intervals: [],
          uncapturedErrorCount: 0,
          uncapturedErrorMessages: [],
        },
    );
    const dom = await collectDomReadouts(page);
    const intervalStats = summarizeSamples(probe.intervals);
    const longFrameCount =
      intervalStats.count > 0 ? countLongFrames(probe.intervals, intervalStats.p50) : 0;
    const picture = evaluateDemoPicture(capturedFrames, {
      uncapturedErrorCount: probe.uncapturedErrorCount,
      uncapturedErrorMessages: probe.uncapturedErrorMessages,
    });
    const brokenReadouts = findBrokenReadouts(dom.entries);
    const pageFrameMs = parseDemoReadoutMs(dom.frameText) ?? dom.pacer?.p50 ?? null;
    const pageStepMs = parseDemoReadoutMs(dom.stepText) ?? dom.pacer?.stepP50 ?? null;

    return {
      slug: demo.slug,
      title: demo.title || demo.slug,
      interaction,
      ready,
      loadMs,
      interactionP50Ms: intervalStats.count > 0 ? intervalStats.p50 : null,
      interactionP95Ms: intervalStats.count > 0 ? intervalStats.p95 : null,
      interactionP99Ms: intervalStats.count > 0 ? intervalStats.p99 : null,
      interactionMaxMs: intervalStats.count > 0 ? intervalStats.max : null,
      longFrameCount,
      sampleCount: intervalStats.count,
      pageFrameMs,
      pageStepMs,
      picture,
      brokenReadouts,
      error: null,
    };
  } catch (err) {
    const msg = String(err?.message || err);
    if (opts.gpuMode === "webgl-only" && /webgpu.*unavailable|no.*webgpu.*adapter/i.test(msg)) {
      return buildSkippedDemoEntry(demo, "skipped: no adapter", evaluateDemoPicture([]));
    }
    return buildFailedDemoEntry(demo, interaction, msg);
  } finally {
    await page.close();
  }
}
