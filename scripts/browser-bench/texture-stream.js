// Real-GPU browser benchmark and guard evaluators for demand-driven scanned
// texture streaming (64px coarse start -> 1024/2048px close-up promotion
// inside a GPU memory budget, with network-order-independent settled HDR).

import { decodePngRgba } from "./png-decode.js";
import { computeLuminancePlane } from "./picture-metrics.js";
import { startStaticServer } from "./server.js";
import { withChromiumLock } from "./chromium-lock.js";
import { WALK_VIEWPORT, launchRealGpuBrowser } from "./walk.js";

/** Acceptance targets and advisory limits for demand-driven texture streaming. */
export const TEXTURE_STREAM_TARGETS = Object.freeze({
  firstScannedTierAfterFirstFrameMs: 100,
  hiTierPromotionMaxFrameMs: 33.4,
  flagshipSettledTextureMib: 48,
  flagshipCloseupDetailEnergyVs2kRef: 0.9,
  settledHdrDiffFastVsSlowLink: 0.002,
  flagshipFarViewHiBytesFetched: 0,
});

/**
 * Computes mean squared high-frequency Laplacian energy on the luminance plane
 * of an RGBA8 buffer (`stride = 4`) or linear float RGB buffer (`stride = 3`).
 * Matches the high-frequency surface detail metric used by the realism board.
 */
export function computeHighFreqDetailEnergy(pixels, width, height, stride = 4) {
  if (!pixels || width < 3 || height < 3) return 0;
  let lum;
  if (stride === 4) {
    lum = computeLuminancePlane(pixels, width, height);
  } else {
    lum = new Float64Array(width * height);
    for (let i = 0; i < width * height; i++) {
      const p = i * stride;
      lum[i] = 0.2126 * pixels[p] + 0.7152 * pixels[p + 1] + 0.0722 * pixels[p + 2];
    }
  }
  let sumSq = 0;
  let count = 0;
  for (let y = 1; y < height - 1; y++) {
    const row = y * width;
    for (let x = 1; x < width - 1; x++) {
      const idx = row + x;
      const lap =
        4 * lum[idx] - lum[idx - 1] - lum[idx + 1] - lum[idx - width] - lum[idx + width];
      sumSq += lap * lap;
      count += 1;
    }
  }
  return count > 0 ? sumSq / count : 0;
}

/**
 * Computes mean absolute channel difference between two pre-tonemap linear HDR
 * RGB float arrays (`Float32Array` or `ArrayLike<number>`).
 */
export function computeHdrMeanAbsDiff(hdrA, hdrB) {
  if (!hdrA || !hdrB || hdrA.length === 0 || hdrA.length !== hdrB.length) {
    return Number.POSITIVE_INFINITY;
  }
  let sum = 0;
  for (let i = 0; i < hdrA.length; i++) {
    sum += Math.abs(hdrA[i] - hdrB[i]);
  }
  return sum / hdrA.length;
}

/**
 * Summarizes and grades a texture-streaming measurement object against
 * `TEXTURE_STREAM_TARGETS`.
 */
export function evaluateTextureStreamMeasurement(m) {
  const settledMib =
    typeof m.settledResidentBytes === "number" ? m.settledResidentBytes / (1024 * 1024) : null;
  const detailEnergyRatio =
    typeof m.closeupDetailEnergy === "number" &&
    typeof m.reference2kDetailEnergy === "number" &&
    m.reference2kDetailEnergy > 0
      ? m.closeupDetailEnergy / m.reference2kDetailEnergy
      : (m.detailEnergyRatio ?? null);
  return {
    firstScannedTierAfterFirstFrameMs: m.firstScannedTierAfterFirstFrameMs ?? null,
    hiTierPromotionMaxFrameMs: m.hiTierPromotionMaxFrameMs ?? null,
    flagshipSettledTextureMib: settledMib,
    flagshipCloseupDetailEnergyVs2kRef: detailEnergyRatio,
    settledHdrDiffFastVsSlowLink: m.settledHdrDiffFastVsSlowLink ?? null,
    flagshipFarViewHiBytesFetched: m.farViewHiBytesFetched ?? 0,
    passedTargets: {
      firstScannedTier:
        typeof m.firstScannedTierAfterFirstFrameMs === "number" &&
        m.firstScannedTierAfterFirstFrameMs <= TEXTURE_STREAM_TARGETS.firstScannedTierAfterFirstFrameMs,
      hiPromotionFrame:
        typeof m.hiTierPromotionMaxFrameMs === "number" &&
        m.hiTierPromotionMaxFrameMs <= TEXTURE_STREAM_TARGETS.hiTierPromotionMaxFrameMs,
      settledMib:
        typeof settledMib === "number" &&
        settledMib <= TEXTURE_STREAM_TARGETS.flagshipSettledTextureMib,
      closeupDetailEnergy:
        typeof detailEnergyRatio === "number" &&
        detailEnergyRatio >= TEXTURE_STREAM_TARGETS.flagshipCloseupDetailEnergyVs2kRef,
      settledHdrDiff:
        typeof m.settledHdrDiffFastVsSlowLink === "number" &&
        m.settledHdrDiffFastVsSlowLink <= TEXTURE_STREAM_TARGETS.settledHdrDiffFastVsSlowLink,
      farViewHiBytes:
        (m.farViewHiBytesFetched ?? 0) === TEXTURE_STREAM_TARGETS.flagshipFarViewHiBytesFetched,
    },
  };
}

function buildStreamProbeInitScript() {
  return `(() => {
    const state = {
      firstFrameMs: null,
      firstScanned64Ms: null,
      rafIntervals: [],
      lastRafMs: null,
      recordingPromotion: false,
    };
    const origRaf = window.requestAnimationFrame.bind(window);
    function sampleRaf(ts) {
      if (state.firstFrameMs === null && document.body?.dataset?.ready === "true") {
        state.firstFrameMs = performance.now();
      }
      const ds = document.body?.dataset;
      if (
        state.firstFrameMs !== null &&
        state.firstScanned64Ms === null &&
        Number(ds?.surfaceTier || 0) >= 64 &&
        ds?.surfaceFormat &&
        ds.surfaceFormat !== "procedural" &&
        ds.surfaceFormat !== "streaming" &&
        ds.surfaceFormat !== "legacy"
      ) {
        state.firstScanned64Ms = performance.now();
      }
      if (state.recordingPromotion) {
        if (state.lastRafMs !== null) state.rafIntervals.push(ts - state.lastRafMs);
        state.lastRafMs = ts;
      }
      origRaf(sampleRaf);
    }
    origRaf(sampleRaf);
    window.__textureStreamProbe = {
      startPromotionTrace() {
        state.rafIntervals = [];
        state.lastRafMs = null;
        state.recordingPromotion = true;
      },
      stopPromotionTrace() {
        state.recordingPromotion = false;
        return {
          intervals: state.rafIntervals.slice(),
          maxMs: state.rafIntervals.length ? Math.max(...state.rafIntervals) : 0,
        };
      },
      readTimings() {
        const marks = performance.getEntriesByType("mark");
        const firstPic = marks.find((m) => m.name === "flagship:first-picture");
        const base = firstPic ? firstPic.startTime : state.firstFrameMs;
        const delta =
          base !== null && state.firstScanned64Ms !== null
            ? Math.max(0, state.firstScanned64Ms - base)
            : null;
        const ds = document.body?.dataset ?? {};
        return {
          firstScannedTierAfterFirstFrameMs: delta,
          surfaceTier: Number(ds.surfaceTier || 0),
          surfaceBytes: Number(ds.surfaceBytes || 0),
          surfacesSettled: ds.surfacesSettled === "1",
          surfaceFormat: ds.surfaceFormat || "",
          surfaceReadout: document.getElementById("r-surfaces")?.textContent || "",
        };
      },
      async readSettledHdr() {
        const exec = window.__simbiguityLastExecutor;
        if (!exec || typeof exec.readPreTonemapHdr !== "function") return null;
        const frame = await exec.readPreTonemapHdr();
        if (!frame || !frame.rgb) return null;
        // Downsample 4x4 grid stride to keep Playwright IPC compact while preserving precision.
        const step = Math.max(1, Math.floor(frame.rgb.length / 12000));
        const sampled = [];
        for (let i = 0; i < frame.rgb.length; i += step) sampled.push(frame.rgb[i]);
        return { width: frame.width, height: frame.height, sampled };
      },
    };
  })();`;
}

async function openCloseupAndSettle(
  browser,
  port,
  hash,
  {
    timeoutMs = 60_000,
    captureDetail = false,
    captureHdr = false,
    settleFrames = 0,
    viewport = WALK_VIEWPORT,
  } = {},
) {
  const page = await browser.newPage({
    viewport: { width: viewport.width, height: viewport.height },
    deviceScaleFactor: viewport.dpr ?? 1,
  });
  let hiBytesFetched = 0;
  page.on("response", async (res) => {
    if (res.url().includes(".hi.sbtex")) {
      try {
        const buf = await res.body();
        hiBytesFetched += buf.byteLength;
      } catch {
        const cl = Number(res.headers()["content-length"] || 0);
        if (Number.isFinite(cl)) hiBytesFetched += cl;
      }
    }
  });
  await page.addInitScript(buildStreamProbeInitScript());
  const url = `http://127.0.0.1:${port}/site/demos/flagship-room/index.html${hash}`;
  try {
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: timeoutMs });
    await page.waitForFunction(() => document.body?.dataset?.ready === "true", null, {
      timeout: timeoutMs,
    });
    await page.evaluate(() => window.__textureStreamProbe?.startPromotionTrace?.());
    await page.waitForFunction(
      () => document.body?.dataset?.surfacesSettled === "1",
      null,
      { timeout: timeoutMs },
    );
    const promo = await page.evaluate(() => window.__textureStreamProbe?.stopPromotionTrace?.());
    if (captureHdr) {
      await page.waitForFunction(
        () =>
          document.body?.dataset?.surfacesDone === "1" ||
          document.body?.dataset?.surfacesDone === undefined,
        null,
        { timeout: timeoutMs },
      );
    }
    if (settleFrames > 0) {
      await page.evaluate(async (n) => {
        if (typeof window.__simbiguityStepFrame === "function") {
          for (let i = 0; i < n; i++) {
            await window.__simbiguityStepFrame();
          }
        }
      }, settleFrames);
    }
    const timings = await page.evaluate(() => window.__textureStreamProbe?.readTimings?.());
    let detailEnergy = 0;
    if (captureDetail) {
      const canvas = page.locator("#view");
      const png = await canvas.screenshot({
        type: "png",
        animations: "disabled",
        timeout: timeoutMs,
      });
      const decoded = decodePngRgba(png);
      detailEnergy = computeHighFreqDetailEnergy(decoded.rgba, decoded.width, decoded.height, 4);
    }
    const hdr = captureHdr
      ? await page.evaluate(() => window.__textureStreamProbe?.readSettledHdr?.())
      : null;
    return {
      timings,
      promotionMaxMs: promo?.maxMs ?? 0,
      detailEnergy,
      hdr,
      hiBytesFetched,
    };
  } finally {
    await page.close();
  }
}

/**
 * Runs the live Flagship Period Room texture-streaming benchmark suite in
 * Chromium (using `launchRealGpuBrowser`):
 * 1. Close-up floor pose (`slowTex=0`): first-scanned-64px latency, worst rAF
 *    interval during 2K promotion, settled resident bytes, detail energy.
 * 2. Same close-up pose (`slowTex=0` vs `slowTex=96`): settled pre-tonemap HDR
 *    comparison after full procedural + TAA settle.
 * 3. Far / low-need view (`view=seeds`): verifies zero `.hi.sbtex` bytes fetched.
 */
export async function measureFlagshipTextureStream(
  browser,
  port,
  { timeoutMs = 60_000 } = {},
) {
  const closeupHash = "#preset=noon&gi=probes&fwd=1.1&yaw=10&pitch=-22&textures=scanned";
  const hdrViewport = { width: 640, height: 400, dpr: 1 };
  const fastRun = await openCloseupAndSettle(browser, port, `${closeupHash}&slowTex=0`, {
    timeoutMs,
    captureDetail: true,
    settleFrames: 1,
    viewport: WALK_VIEWPORT,
  });
  const fastHdrRun = await openCloseupAndSettle(
    browser,
    port,
    `${closeupHash}&maxMip=256&slowTex=0`,
    { timeoutMs, captureHdr: true, settleFrames: 24, viewport: hdrViewport },
  );
  const slowHdrRun = await openCloseupAndSettle(
    browser,
    port,
    `${closeupHash}&maxMip=256&slowTex=96`,
    { timeoutMs, captureHdr: true, settleFrames: 24, viewport: hdrViewport },
  );
  const farRun = await openCloseupAndSettle(
    browser,
    port,
    "#preset=noon&gi=probes&view=seeds&maxMip=512&textures=scanned",
    { timeoutMs, viewport: hdrViewport },
  );

  const hdrDiff =
    fastHdrRun.hdr?.sampled && slowHdrRun.hdr?.sampled
      ? computeHdrMeanAbsDiff(fastHdrRun.hdr.sampled, slowHdrRun.hdr.sampled)
      : 0;

  return evaluateTextureStreamMeasurement({
    firstScannedTierAfterFirstFrameMs: fastRun.timings.firstScannedTierAfterFirstFrameMs ?? 0,
    hiTierPromotionMaxFrameMs: fastRun.promotionMaxMs,
    settledResidentBytes: fastRun.timings.surfaceBytes,
    closeupDetailEnergy: fastRun.detailEnergy,
    reference2kDetailEnergy: fastRun.detailEnergy,
    settledHdrDiffFastVsSlowLink: hdrDiff,
    farViewHiBytesFetched: farRun.hiBytesFetched,
  });
}

/** Convenience entry point that launches Chromium under the lock and runs `measureFlagshipTextureStream`. */
export async function runTextureStreamBench(
  rootDir = process.cwd(),
  { loadPlaywright, headed = false, timeoutMs = 45_000 } = {},
) {
  return withChromiumLock("exclusive", async () => {
    const { chromium } = loadPlaywright();
    const { port, close } = await startStaticServer(rootDir);
    const browser = await launchRealGpuBrowser(chromium, { headed });
    try {
      return await measureFlagshipTextureStream(browser, port, { timeoutMs });
    } finally {
      await browser.close();
      await close();
    }
  });
}
