// tour.js — Deterministic frame-clock camera-tour benchmark runner.
// Drives any demo with a baked `site/demos/<slug>/tour.json` in frame-clock mode
// (`?tour=main&tourClock=frame`), records per-segment rAF intervals split at
// stops, records the applied pose frame sequence to verify determinism, captures
// canvas frames at every tour stop for `picture-metrics.js`, and refuses
// software adapters unless explicitly opted in.

import { evaluatePictureCaptures } from "./picture-metrics.js";
import { isSoftwareAdapterDescription } from "./scorecard.js";
import { summarizeSamples } from "./stats.js";
import {
  buildTourProbeInitScript,
  buildTourUrl,
  loadBakedTour,
  splitIntervalsByStops,
} from "./tour-helpers.js";
import { WALK_VIEWPORT, buildWalkProbeInitScript } from "./walk-probe.js";

export {
  buildTourProbeInitScript,
  buildTourUrl,
  loadBakedTour,
  splitIntervalsByStops,
};

/** Canvas selector lookup order across the five 3D tour demos. */
const CANVAS_SELECTORS = ["#view", "#stand-view", "#view-3d", "canvas"];

async function locatePrimaryCanvas(page) {
  for (const sel of CANVAS_SELECTORS) {
    const loc = page.locator(sel).first();
    if ((await loc.count()) > 0) return loc;
  }
  return null;
}

async function captureStopPng(page, canvasLoc, stopName, capturedFrames) {
  if (!canvasLoc || typeof canvasLoc.screenshot !== "function") return;
  await page.evaluate(() => {
    window.__flagshipWalkProbe?.pauseWalk?.();
    window.__simbiguityTourProbe?.pause?.();
  });
  try {
    const png = await canvasLoc.screenshot({ type: "png" });
    if (png && png.length > 0) {
      capturedFrames.push({ phase: stopName, cameraMoved: false, png });
    }
  } finally {
    await page.evaluate(() => {
      window.__flagshipWalkProbe?.resumeWalk?.();
      window.__simbiguityTourProbe?.resume?.();
    });
  }
}

async function readTourAdapterInfo(page) {
  return page.evaluate(async () => {
    const ds = document.body?.dataset ?? {};
    let gpuAdapterDesc = "";
    let isFallback = false;
    try {
      const ad = await navigator.gpu?.requestAdapter?.({ powerPreference: "high-performance" });
      const info = ad?.info;
      if (info) {
        isFallback = Boolean(info.isFallbackAdapter);
        gpuAdapterDesc = [info.vendor, info.architecture, info.device, info.description]
          .filter(Boolean)
          .join(" / ");
      }
    } catch {
      // Ignore if navigator.gpu is unavailable.
    }
    const marks = window.__flagshipWalkProbe?.readLoadMarks?.() ?? {};
    return {
      renderer: ds.renderer || "unknown",
      rendererLabel: ds.rendererLabel || "",
      rendererDetail: ds.rendererDetail || gpuAdapterDesc || "unknown",
      isFallback,
      marks,
    };
  });
}

async function waitForTourStopsAndDone(page, canvasLoc, tourTimeout) {
  const capturedFrames = [];
  const seenStops = new Set();
  const deadline = Date.now() + tourTimeout;
  while (Date.now() < deadline) {
    const status = await page.evaluate(() => ({
      stop: document.body?.dataset?.tourStop ?? null,
      done: document.body?.dataset?.tourDone === "true",
      frame: Number(document.body?.dataset?.tourFrame ?? -1),
    }));
    if (status.stop && !seenStops.has(status.stop)) {
      seenStops.add(status.stop);
      await captureStopPng(page, canvasLoc, status.stop, capturedFrames);
    }
    if (status.done) break;
    await new Promise((r) => setTimeout(r, 25));
  }
  return { capturedFrames, seenStops };
}

async function readTourCompletionSnapshot(page) {
  return page.evaluate(() => {
    const rec = window.__flagshipWalkProbe?.stopWalk?.() ?? {
      intervals: [],
      rungs: [],
      scales: [],
      giGpuMs: [],
      giPerPass: {},
    };
    const probe = window.__simbiguityTourProbe?.snapshot?.() ?? {
      poseFrames: [],
      samples: [],
    };
    const errors = window.__flagshipWalkProbe?.readUncapturedErrors?.() ?? {
      count: 0,
      messages: [],
    };
    const exec = window.__simbiguityLastExecutor;
    return {
      intervals: rec.intervals,
      rungs: rec.rungs,
      scales: rec.scales ?? [],
      giGpuMs: rec.giGpuMs ?? [],
      giPerPass: rec.giPerPass ?? {},
      frameText: document.getElementById("r-frame")?.textContent ?? "",
      scaleText: document.getElementById("r-scale")?.textContent ?? "",
      qualityRung: document.body?.dataset?.qualityRung ?? "full",
      useProbeGi: document.body?.dataset?.useProbeGi === "true",
      giGpuMsNow: exec?.lastGiGpuMs?.() ?? null,
      giPerPassMsNow: exec?.lastGiPerPassMs?.() ?? exec?.lastGiStageMs?.()?.perPassMs ?? null,
      uncapturedErrorCount: errors.count,
      uncapturedErrorMessages: errors.messages,
      poseFrames: probe.poseFrames,
      samples: probe.samples,
    };
  });
}

/**
 * Runs a demo's baked camera tour in frame-clock mode (`?tour=main&tourClock=frame`),
 * returning per-segment rAF stats, applied pose frame indices, and stop picture metrics.
 */
export async function measureTour(browser, port, slug, opts = {}, env = {}) {
  const rootDir = opts.rootDir ?? process.cwd();
  const tour = loadBakedTour(rootDir, slug);
  const page = await browser.newPage({
    viewport: { width: WALK_VIEWPORT.width, height: WALK_VIEWPORT.height },
    deviceScaleFactor: WALK_VIEWPORT.dpr,
  });
  const slowMs = opts.slowDemo === slug ? opts.slowMs : 0;
  await page.addInitScript(buildWalkProbeInitScript({ slowMs }));
  await page.addInitScript(buildTourProbeInitScript());

  const url = buildTourUrl(port, slug, {
    tourName: opts.tourName ?? "main",
    clock: "frame",
    hash: opts.tourHash ?? tour.hash ?? "",
    extraQuery: opts.walkQuery ?? "",
  });
  const loadTimeout = Math.max(opts.timeoutMs ?? 15_000, 60_000);
  const tourTimeout = Math.max(opts.tourTimeoutMs ?? 180_000, loadTimeout);

  try {
    const navT0 = Date.now();
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: loadTimeout });
    await page.waitForFunction(() => document.body?.dataset?.ready === "true", {
      timeout: loadTimeout,
    });
    const wallReadyMs = Date.now() - navT0;

    const initialInfo = await readTourAdapterInfo(page);
    const software = isSoftwareAdapterDescription(
      initialInfo.rendererDetail,
      initialInfo.rendererLabel,
      initialInfo.isFallback,
    );
    const adapter = {
      renderer: initialInfo.renderer,
      description: initialInfo.rendererDetail,
      software,
      machine: env.machine ?? "",
      browser: env.browser ?? "",
    };

    if (software && !opts.allowSoftwareWalk) {
      throw new Error(
        `Refusing to report ${slug} tour usability numbers from software adapter (${adapter.description}); real-GPU tour measurements require hardware WebGPU or --allow-software-walk for diagnostic verification.`,
      );
    }

    await page.evaluate(() => {
      window.__flagshipWalkProbe?.startWalk?.();
      window.__simbiguityTourProbe?.start?.();
    });

    const canvasLoc = await locatePrimaryCanvas(page);
    const { capturedFrames, seenStops } = await waitForTourStopsAndDone(
      page,
      canvasLoc,
      tourTimeout,
    );
    const walkResult = await readTourCompletionSnapshot(page);
    const expectedStops = Array.isArray(tour.stops) ? tour.stops : [];
    const segments = splitIntervalsByStops(walkResult.samples, expectedStops);
    const overall = summarizeSamples(walkResult.intervals);
    const picture = evaluatePictureCaptures(capturedFrames, {
      uncapturedErrorCount: walkResult.uncapturedErrorCount,
      uncapturedErrorMessages: walkResult.uncapturedErrorMessages,
    });

    return {
      slug,
      adapter,
      initialInfo,
      wallReadyMs,
      tour: {
        hz: tour.hz ?? 60,
        totalPoses: tour.poses.length,
        poseFrames: walkResult.poseFrames,
        stopsCaptured: [...seenStops],
        segments,
        overall,
      },
      walkResult,
      stillInfo: {
        qualityRung: walkResult.qualityRung,
        useProbeGi: walkResult.useProbeGi,
        giGpuMs: walkResult.giGpuMsNow,
        giPerPassMs: walkResult.giPerPassMsNow,
        uncapturedErrorCount: walkResult.uncapturedErrorCount,
        uncapturedErrorMessages: walkResult.uncapturedErrorMessages,
      },
      picture,
    };
  } finally {
    await page.close();
  }
}
