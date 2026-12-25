// Scripted GPU walk-mode measurement driver for the Flagship Period Room.
// Launches installed Chrome (real WebGPU adapter, 1440×900 @ DPR 2), measures
// load marks, walks with breeze on + mouse-look burst, captures canvas frames
// for picture quality evaluation, records rAF intervals and page readouts,
// verifies still-camera governor recovery, and refuses SwiftShader software
// usability numbers unless explicitly opted in.

import { evaluatePictureCaptures } from "./picture-metrics.js";
import { isSoftwareAdapterDescription } from "./scorecard.js";
import { summarizeSamples } from "./stats.js";
import { measureTour } from "./tour.js";
import {
  computeSpeckleFraction,
  parseFrameReadoutMs,
  parseRenderScaleReadout,
  selectPeakQualityRung,
  summarizePerPassMs,
  summarizeWalkScales,
} from "./walk-metrics.js";
import {
  WALK_VIEWPORT,
  buildWalkProbeInitScript,
} from "./walk-probe.js";

export {
  WALK_VIEWPORT,
  buildWalkProbeInitScript,
  computeSpeckleFraction,
  parseFrameReadoutMs,
  parseRenderScaleReadout,
  selectPeakQualityRung,
  summarizePerPassMs,
  summarizeWalkScales,
};

/**
 * Launches Playwright on installed Chrome with WebGPU enabled (no SwiftShader
 * override) so walk mode measures the real hardware GPU. Falls back to the
 * bundled Chromium binary only when the `chrome` channel is not installed.
 */
export async function launchRealGpuBrowser(chromium, { headed = false } = {}) {
  const args = ["--enable-unsafe-webgpu", "--ignore-gpu-blocklist"];
  try {
    return await chromium.launch({
      channel: "chrome",
      headless: !headed,
      args,
    });
  } catch {
    return chromium.launch({
      headless: !headed,
      args,
    });
  }
}

async function captureCanvasPng(page, phase, cameraMoved, capturedFrames) {
  const canvas = page.locator("#view");
  if (!canvas || typeof canvas.screenshot !== "function") return;
  await page.evaluate(() => window.__flagshipWalkProbe?.pauseWalk?.());
  try {
    const png = await canvas.screenshot({ type: "png" });
    if (png && png.length > 0) {
      capturedFrames.push({ phase, cameraMoved, png });
    }
  } finally {
    await page.evaluate(() => window.__flagshipWalkProbe?.resumeWalk?.());
  }
}

async function performMouseLookDrag(page, box, dxPerStep = 18, dyPerStep = -3, steps = 8) {
  if (!box) return;
  const cx = box.x + box.width * 0.5;
  const cy = box.y + box.height * 0.5;
  await page.mouse.move(cx, cy);
  await page.mouse.down();
  for (let i = 1; i <= steps; i++) {
    await page.mouse.move(cx + i * dxPerStep, cy + i * dyPerStep);
    await new Promise((r) => setTimeout(r, 25));
  }
  await page.mouse.up();
}

async function performScriptedWalk(page, walkMs, capturedFrames) {
  const canvas = page.locator("#view");
  const box = await canvas.boundingBox();
  const segments = [
    { key: "KeyW", frac: 0.35, captureWalk: true },
    { key: "KeyD", frac: 0.15, captureWalk: false },
    { key: "KeyS", frac: 0.35, captureWalk: false },
    { key: "KeyA", frac: 0.15, captureWalk: false },
  ];
  let didLookBurst = false;
  for (const seg of segments) {
    const dur = Math.max(150, Math.round(walkMs * seg.frac));
    await page.keyboard.down(seg.key);
    if (seg.captureWalk) {
      const half = Math.max(80, Math.round(dur * 0.5));
      await new Promise((r) => setTimeout(r, half));
      await captureCanvasPng(page, "walk", true, capturedFrames);
      const rem = dur - half;
      if (rem > 0) await new Promise((r) => setTimeout(r, rem));
    } else if (!didLookBurst && box) {
      didLookBurst = true;
      await performMouseLookDrag(page, box, 18, -3, 8);
      const rem = dur - 220;
      if (rem > 0) await new Promise((r) => setTimeout(r, rem));
    } else {
      await new Promise((r) => setTimeout(r, dur));
    }
    await page.keyboard.up(seg.key);
  }

  // Scripted sequence that broke on 2026-12-21: stop after walking, then mouse-look.
  const pauseMs = Math.min(300, Math.max(120, Math.round(walkMs * 0.08)));
  await new Promise((r) => setTimeout(r, pauseMs));
  await captureCanvasPng(page, "stop", false, capturedFrames);
  await performMouseLookDrag(page, box, 16, -2, 8);
  await captureCanvasPng(page, "look", true, capturedFrames);

  // Walk / stop toggle loop (alternating W and S so the camera never stalls on a wall).
  const toggleWalkMs = Math.min(300, Math.max(150, Math.round(walkMs * 0.1)));
  const toggleStopMs = Math.min(250, Math.max(120, Math.round(walkMs * 0.08)));
  for (const key of ["KeyW", "KeyS"]) {
    await page.keyboard.down(key);
    await new Promise((r) => setTimeout(r, toggleWalkMs));
    await captureCanvasPng(page, "toggle-walk", true, capturedFrames);
    await page.keyboard.up(key);
    await new Promise((r) => setTimeout(r, toggleStopMs));
    await captureCanvasPng(page, "toggle-stop", false, capturedFrames);
  }
}

async function readWalkAdapterInfo(page) {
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

async function readWalkEndState(page) {
  return page.evaluate(() => {
    const rec = window.__flagshipWalkProbe?.stopWalk?.() ?? {
      intervals: [],
      rungs: [],
      scales: [],
      giGpuMs: [],
      giPerPass: {},
    };
    return {
      intervals: rec.intervals,
      rungs: rec.rungs,
      scales: rec.scales ?? [],
      giGpuMs: rec.giGpuMs ?? [],
      giPerPass: rec.giPerPass ?? {},
      frameText: document.getElementById("r-frame")?.textContent ?? "",
      scaleText: document.getElementById("r-scale")?.textContent ?? "",
      qualityRung: document.body?.dataset?.qualityRung ?? "full",
    };
  });
}

async function readStillRecoveryInfo(page) {
  return page.evaluate(() => {
    const exec = window.__simbiguityLastExecutor;
    const gpuErrors = window.__flagshipWalkProbe?.readUncapturedErrors?.() ?? {
      count: 0,
      messages: [],
    };
    return {
      qualityRung: document.body?.dataset?.qualityRung ?? "full",
      useProbeGi: document.body?.dataset?.useProbeGi === "true",
      indirectText: document.getElementById("r-indirect")?.textContent ?? "",
      giGpuMs: exec?.lastGiGpuMs?.() ?? null,
      giPerPassMs: exec?.lastGiPerPassMs?.() ?? exec?.lastGiStageMs?.()?.perPassMs ?? null,
      uncapturedErrorCount: gpuErrors.count,
      uncapturedErrorMessages: gpuErrors.messages,
    };
  });
}

async function readGpuDrivenAudit(page) {
  return page.evaluate(async () => {
    const exec = window.__simbiguityLastExecutor;
    if (!exec || typeof exec.evaluateSegmentCullAndHiz !== "function") return null;
    try {
      return await exec.evaluateSegmentCullAndHiz(0);
    } catch {
      return null;
    }
  });
}

function assembleWalkMeasurement({ adapter, opts, initialInfo, wallReadyMs, walkResult, stillInfo, picture, gpuDriven = null }) {
  const intervalStats = summarizeSamples(walkResult.intervals);
  const giGpuStats = summarizeSamples(walkResult.giGpuMs);
  const giPerPassMs = summarizePerPassMs(walkResult.giPerPass);
  const { walkRenderScaleP50, walkRenderScaleMin } = summarizeWalkScales(
    walkResult.scales,
    walkResult.scaleText,
  );
  const walkFps = intervalStats.p50 > 0 ? 1000 / intervalStats.p50 : 0;
  const pageFrameMs = parseFrameReadoutMs(walkResult.frameText);
  const firstPictureMs = initialInfo.marks?.firstPictureMs ?? wallReadyMs;
  const readyMs = initialInfo.marks?.readyMs ?? wallReadyMs;

  return {
    adapter,
    config: {
      viewport: { ...WALK_VIEWPORT },
      walkSeconds: opts.walkSeconds,
      breezeOn: true,
      query: opts.walkQuery || "",
    },
    load: {
      timeToFirstPictureMs: firstPictureMs,
      timeToFirstPictureS: firstPictureMs / 1000,
      timeToReadyMs: readyMs,
      timeToReadyS: readyMs / 1000,
    },
    usability: {
      walkFrameP50Ms: intervalStats.p50,
      walkFrameP95Ms: intervalStats.p95,
      walkFrameP99Ms: intervalStats.p99,
      maxHitchMs: intervalStats.max,
      walkFps,
      walkRenderScaleP50,
      walkRenderScaleMin,
      pageFrameMs: pageFrameMs ?? intervalStats.p50,
      sampleCount: intervalStats.count,
      governorPeakRung: selectPeakQualityRung([...walkResult.rungs, walkResult.qualityRung]),
      governorStillRung: stillInfo.qualityRung,
      rtGiRestoredWhenStill: !stillInfo.useProbeGi,
      giGpuP50Ms: giGpuStats.count > 0 ? giGpuStats.p50 : null,
      giGpuP95Ms: giGpuStats.count > 0 ? giGpuStats.p95 : null,
      giPerPassMs,
      stillGiGpuMs: typeof stillInfo.giGpuMs === "number" ? stillInfo.giGpuMs : null,
      stillGiPerPassMs: stillInfo.giPerPassMs ?? null,
    },
    picture,
    ...(gpuDriven ? { gpuDriven } : {}),
  };
}

/** Runs one full Flagship Period Room scripted walk (or `--tour`) + still-recovery measurement. */
export async function measureFlagshipWalk(browser, port, opts, env) {
  if (opts?.tour) {
    const res = await measureTour(browser, port, "flagship-room", opts, env);
    const assembled = assembleWalkMeasurement({
      adapter: res.adapter,
      opts,
      initialInfo: res.initialInfo,
      wallReadyMs: res.wallReadyMs,
      walkResult: res.walkResult,
      stillInfo: res.stillInfo,
      picture: res.picture,
    });
    return { ...assembled, tour: res.tour };
  }
  const page = await browser.newPage({
    viewport: { width: WALK_VIEWPORT.width, height: WALK_VIEWPORT.height },
    deviceScaleFactor: WALK_VIEWPORT.dpr,
  });
  const slowMs = opts.slowDemo === "flagship-room" ? opts.slowMs : 0;
  await page.addInitScript(buildWalkProbeInitScript({ slowMs }));

  const query = opts.walkQuery
    ? (opts.walkQuery.startsWith("?") || opts.walkQuery.startsWith("#") ? opts.walkQuery : `?${opts.walkQuery}`)
    : "";
  const url = `http://127.0.0.1:${port}/site/demos/flagship-room/index.html${query}`;
  const loadTimeout = Math.max(opts.timeoutMs, 60_000);

  try {
    const navT0 = Date.now();
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: loadTimeout });
    await page.waitForFunction(() => document.body?.dataset?.ready === "true", {
      timeout: loadTimeout,
    });
    const wallReadyMs = Date.now() - navT0;

    const initialInfo = await readWalkAdapterInfo(page);
    const software = isSoftwareAdapterDescription(
      initialInfo.rendererDetail,
      initialInfo.rendererLabel,
      initialInfo.isFallback,
    );
    const adapter = {
      renderer: initialInfo.renderer,
      description: initialInfo.rendererDetail,
      software,
      machine: env.machine,
      browser: env.browser,
    };

    if (software && !opts.allowSoftwareWalk) {
      throw new Error(
        `Refusing to report flagship walk usability numbers from software adapter (${adapter.description}); real-GPU screenshots require hardware WebGPU (Chrome + WebGPU) or --allow-software-walk for diagnostic verification.`,
      );
    }

    const capturedFrames = [];
    await captureCanvasPng(page, "load", false, capturedFrames);

    const breezePressed = await page.locator("#breeze-toggle").getAttribute("aria-pressed");
    if (breezePressed !== "true") {
      await page.click("#breeze-toggle");
    }

    const preStillMs = Math.min(300, Math.max(100, Math.round(opts.walkSeconds * 100)));
    await new Promise((r) => setTimeout(r, preStillMs));
    await page
      .waitForFunction(
        () =>
          document.body?.dataset?.surfacesSettled === "1" ||
          document.body?.dataset?.surfacesReady === "done",
        { timeout: adapter.software ? 2000 : 1500 },
      )
      .catch(() => {});
    await captureCanvasPng(page, "still", false, capturedFrames);

    await page.evaluate(() => window.__flagshipWalkProbe?.startWalk?.());
    await performScriptedWalk(page, Math.round(opts.walkSeconds * 1000), capturedFrames);
    const walkResult = await readWalkEndState(page);
    const gpuDriven = await readGpuDrivenAudit(page);

    // Release walk keys and observe still-camera governor recovery (~2 s,
    // with extra headroom on software adapters where screenshot stalls drop rungs).
    const minStillMs = Math.min(400, Math.max(150, Math.round(opts.walkSeconds * 250)));
    await new Promise((r) => setTimeout(r, minStillMs));
    const stillRecoverMs = adapter.software ? 5000 : 2500;
    await page
      .waitForFunction(
        () => (document.body?.dataset?.qualityRung ?? "full") === "full",
        { timeout: stillRecoverMs },
      )
      .catch(() => {});
    const stillInfo = await readStillRecoveryInfo(page);
    await captureCanvasPng(page, "still", false, capturedFrames);
    const finalInfo = await readStillRecoveryInfo(page);

    const picture = evaluatePictureCaptures(capturedFrames, {
      uncapturedErrorCount: finalInfo.uncapturedErrorCount ?? stillInfo.uncapturedErrorCount ?? 0,
      uncapturedErrorMessages: finalInfo.uncapturedErrorMessages ?? stillInfo.uncapturedErrorMessages ?? [],
    });

    return assembleWalkMeasurement({
      adapter,
      opts,
      initialInfo,
      wallReadyMs,
      walkResult,
      stillInfo,
      picture,
      gpuDriven,
    });
  } finally {
    await page.close();
  }
}
